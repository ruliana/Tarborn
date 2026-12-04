//! Every number in a tuning file as a knob: found by walking the parameters
//! themselves, so a field added to `FeelParams` or `SimParams` shows up in
//! the calibration panel with no further work. Nothing here knows any field
//! by name.
//!
//! A [`Knobs`] holds a parameter set as a RON value tree. Knobs are its
//! numbers and flags, named by their path (`blob.gravity[1]`). Changing one
//! edits the tree; [`Knobs::params`] turns the tree back into the real
//! type, so an edit the type refuses never gets out. [`Knobs::saved`]
//! writes the edits into the tuning file's own text, keeping its comments,
//! and [`Helps`] reads those comments back as each knob's explanation.

use std::collections::HashMap;

use ron::Value;
use ron::value::Number;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// How a knob's value is edited and shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Float,
    Int,
    Flag,
}

/// One step into a parameter tree.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Field(String),
    Index(usize),
}

/// One adjustable number or flag.
#[derive(Clone, Debug)]
pub struct Knob {
    /// The path, as shown: `jump_speed`, `blob.gravity[1]`.
    pub name: String,
    path: Vec<Step>,
    pub kind: Kind,
    pub value: f64,
    /// What the knob held when the tree was read, or last saved.
    pub baseline: f64,
    /// The comment above it in the tuning file, if the file has one.
    pub help: String,
}

impl Knob {
    pub fn changed(&self) -> bool {
        self.value != self.baseline
    }

    /// The value as text: `12`, `0.45`, `on`.
    pub fn show(&self) -> String {
        show(self.value, self.kind)
    }

    /// The baseline as text.
    pub fn show_baseline(&self) -> String {
        show(self.baseline, self.kind)
    }
}

fn show(value: f64, kind: Kind) -> String {
    match kind {
        Kind::Flag => if value != 0.0 { "on" } else { "off" }.to_string(),
        Kind::Int => format!("{value:.0}"),
        Kind::Float => {
            let text = format!("{value:.4}");
            let text = text.trim_end_matches('0').trim_end_matches('.');
            if text.is_empty() || text == "-" {
                "0".to_string()
            } else {
                text.to_string()
            }
        }
    }
}

/// The comments of a tuning file, by field name.
#[derive(Clone, Debug, Default)]
pub struct Helps(HashMap<String, String>);

impl Helps {
    /// Collects the `//` comment lines above each `name: value` line. The
    /// first field of a block takes the block's heading comment; a field
    /// with no comment of its own has none.
    pub fn read(text: &str) -> Self {
        let mut found = HashMap::new();
        let mut pending: Vec<&str> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if let Some(comment) = line.strip_prefix("//") {
                pending.push(comment.trim());
            } else if line.is_empty() {
                // A blank line ends a comment that belongs to the next
                // paragraph, but a heading may precede its fields.
                continue;
            } else {
                if let Some(name) = field_name(line) {
                    let help = pending.join(" ");
                    if !help.is_empty() {
                        found.entry(name.to_string()).or_insert(help);
                    }
                }
                pending.clear();
            }
        }
        Self(found)
    }

    fn of(&self, path: &[Step]) -> String {
        match path.iter().rev().find_map(|s| match s {
            Step::Field(name) => Some(name),
            Step::Index(_) => None,
        }) {
            Some(name) => self.0.get(name).cloned().unwrap_or_default(),
            None => String::new(),
        }
    }
}

/// The `name` of a line that starts `name:`.
fn field_name(line: &str) -> Option<&str> {
    let (name, _) = line.split_once(':')?;
    let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok.then_some(name)
}

/// A parameter set as knobs.
#[derive(Clone, Debug)]
pub struct Knobs {
    tree: Value,
    pub knobs: Vec<Knob>,
}

impl Knobs {
    /// No knobs yet.
    pub fn empty() -> Self {
        Self {
            tree: Value::Unit,
            knobs: Vec::new(),
        }
    }

    pub fn new<T: Serialize>(params: &T, helps: &Helps) -> Result<Self, String> {
        let text = ron::ser::to_string(params).map_err(|e| e.to_string())?;
        let tree: Value = ron::from_str(&text).map_err(|e| e.to_string())?;
        let mut knobs = Vec::new();
        collect(&tree, &mut Vec::new(), helps, &mut knobs);
        Ok(Self { tree, knobs })
    }

    /// The parameters with every knob's current value.
    pub fn params<T: DeserializeOwned>(&self) -> Result<T, String> {
        self.tree.clone().into_rust().map_err(|e| e.to_string())
    }

    /// Sets knob `i` to `value` (rounded for whole numbers, 0 or 1 for flags).
    pub fn set(&mut self, i: usize, value: f64) {
        let knob = &mut self.knobs[i];
        let value = match knob.kind {
            Kind::Float => value,
            Kind::Int => value.round(),
            Kind::Flag => f64::from(value > 0.5),
        };
        knob.value = value;
        if let Some(slot) = slot(&mut self.tree, &knob.path) {
            write(slot, value);
        }
    }

    /// Moves knob `i` one step up or down (`direction` is +1 or -1): about a
    /// tenth of its value (see `step`), times `scale`. Whole numbers move by at least one; flags flip.
    pub fn nudge(&mut self, i: usize, direction: f64, scale: f64) {
        let knob = &self.knobs[i];
        let value = match knob.kind {
            Kind::Flag => f64::from(knob.value == 0.0),
            Kind::Int => knob.value + direction * (step(knob.value) * scale).round().max(1.0),
            Kind::Float => {
                let step = step(knob.value) * scale;
                // Whole steps from zero, so repeated nudges don't pick up
                // rounding noise.
                ((knob.value / step).round() + direction) * step
            }
        };
        self.set(i, value);
    }

    /// Puts knob `i` back to its baseline.
    pub fn reset(&mut self, i: usize) {
        self.set(i, self.knobs[i].baseline);
    }

    pub fn reset_all(&mut self) {
        for i in 0..self.knobs.len() {
            self.reset(i);
        }
    }

    pub fn changes(&self) -> usize {
        self.knobs.iter().filter(|k| k.changed()).count()
    }

    /// `file`, the tuning file's text, with every changed knob's value
    /// written in place, comments and layout untouched. Returns the new text
    /// and the names of changed knobs it could not place, which stay unsaved.
    pub fn saved(&self, file: &str) -> (String, Vec<String>) {
        let spans = spans(file);
        let mut edits: Vec<((usize, usize), String)> = Vec::new();
        let mut missed = Vec::new();
        for knob in self.knobs.iter().filter(|k| k.changed()) {
            match spans.get(&knob.path_key()) {
                Some(&span) => edits.push((span, number_text(knob))),
                None => missed.push(knob.name.clone()),
            }
        }
        // From the end, so earlier spans stay where they are.
        edits.sort_by_key(|((start, _), _)| std::cmp::Reverse(*start));
        let mut text = file.to_string();
        for ((start, end), new) in edits {
            text.replace_range(start..end, &new);
        }
        (text, missed)
    }
}

impl Knob {
    fn path_key(&self) -> String {
        path_name(&self.path)
    }
}

/// A step of about a tenth of the value, rounded down to 1, 2 or 5 times a
/// power of ten, so values move in even steps and reach any size in a few
/// presses (a tenth of a unit at zero).
fn step(value: f64) -> f64 {
    let tenth = value.abs() / 10.0;
    if tenth < 1e-3 {
        return 0.01;
    }
    let decade = 10f64.powf(tenth.log10().floor());
    [5.0, 2.0, 1.0]
        .into_iter()
        .map(|m| m * decade)
        .find(|s| *s <= tenth)
        .unwrap_or(decade)
}

fn number_text(knob: &Knob) -> String {
    match knob.kind {
        Kind::Flag => (knob.value != 0.0).to_string(),
        Kind::Int => format!("{:.0}", knob.value),
        // The shortest text that reads back as the same f32.
        Kind::Float => format!("{:?}", knob.value as f32),
    }
}

fn path_name(path: &[Step]) -> String {
    let mut name = String::new();
    for step in path {
        match step {
            Step::Field(f) => {
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(f);
            }
            Step::Index(i) => name.push_str(&format!("[{i}]")),
        }
    }
    name
}

fn collect(value: &Value, path: &mut Vec<Step>, helps: &Helps, out: &mut Vec<Knob>) {
    let mut leaf = |kind, number: f64, path: &Vec<Step>| {
        out.push(Knob {
            name: path_name(path),
            path: path.clone(),
            kind,
            value: number,
            baseline: number,
            help: helps.of(path),
        });
    };
    match value {
        Value::Bool(b) => leaf(Kind::Flag, f64::from(*b), path),
        Value::Number(n) => {
            let (kind, number) = read(n);
            leaf(kind, number, path);
        }
        Value::Option(Some(inner)) => collect(inner, path, helps, out),
        Value::Map(map) => {
            for (key, inner) in map.iter() {
                if let Value::String(name) = key {
                    path.push(Step::Field(name.clone()));
                    collect(inner, path, helps, out);
                    path.pop();
                }
            }
        }
        Value::Seq(items) => {
            for (i, inner) in items.iter().enumerate() {
                path.push(Step::Index(i));
                collect(inner, path, helps, out);
                path.pop();
            }
        }
        _ => {}
    }
}

fn read(number: &Number) -> (Kind, f64) {
    match number {
        Number::F32(v) => (Kind::Float, f64::from(v.get())),
        Number::F64(v) => (Kind::Float, v.get()),
        Number::I8(v) => (Kind::Int, f64::from(*v)),
        Number::I16(v) => (Kind::Int, f64::from(*v)),
        Number::I32(v) => (Kind::Int, f64::from(*v)),
        Number::I64(v) => (Kind::Int, *v as f64),
        Number::U8(v) => (Kind::Int, f64::from(*v)),
        Number::U16(v) => (Kind::Int, f64::from(*v)),
        Number::U32(v) => (Kind::Int, f64::from(*v)),
        Number::U64(v) => (Kind::Int, *v as f64),
        _ => (Kind::Int, 0.0),
    }
}

fn slot<'a>(tree: &'a mut Value, path: &[Step]) -> Option<&'a mut Value> {
    let mut at = tree;
    for step in path {
        at = match (step, at) {
            (Step::Field(name), Value::Map(map)) => map.get_mut(&Value::String(name.clone()))?,
            (Step::Index(i), Value::Seq(items)) => items.get_mut(*i)?,
            (_, Value::Option(Some(inner))) => inner,
            _ => return None,
        };
    }
    Some(at)
}

fn write(slot: &mut Value, value: f64) {
    match slot {
        Value::Bool(b) => *b = value != 0.0,
        Value::Number(n) => {
            *n = match &*n {
                Number::F32(_) => Number::from(value as f32),
                Number::F64(_) => Number::from(value),
                Number::I8(_) => Number::from(value as i8),
                Number::I16(_) => Number::from(value as i16),
                Number::I32(_) => Number::from(value as i32),
                Number::I64(_) => Number::from(value as i64),
                Number::U8(_) => Number::from(value as u8),
                Number::U16(_) => Number::from(value as u16),
                Number::U32(_) => Number::from(value as u32),
                Number::U64(_) => Number::from(value as u64),
                other => *other,
            }
        }
        _ => {}
    }
}

/// How many numbers and flags a tuning file's text holds.
#[cfg(test)]
pub fn leaf_count(text: &str) -> usize {
    spans(text).len()
}

/// One piece of RON text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Open(char),
    Close,
    Comma,
    Colon,
    Word,
    Text,
}

/// The tokens of RON text with their byte spans; comments and spaces are
/// dropped.
fn tokens(text: &str) -> Vec<(Tok, usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let start = i;
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            }
            b'(' | b'[' | b'{' => {
                out.push((Tok::Open(c as char), start, start + 1));
                i += 1;
            }
            b')' | b']' | b'}' => {
                out.push((Tok::Close, start, start + 1));
                i += 1;
            }
            b',' => {
                out.push((Tok::Comma, start, start + 1));
                i += 1;
            }
            b':' => {
                out.push((Tok::Colon, start, start + 1));
                i += 1;
            }
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
                out.push((Tok::Text, start, i.min(bytes.len())));
            }
            _ => {
                while i < bytes.len()
                    && !matches!(
                        bytes[i],
                        b' ' | b'\t'
                            | b'\r'
                            | b'\n'
                            | b'('
                            | b')'
                            | b'['
                            | b']'
                            | b'{'
                            | b'}'
                            | b','
                            | b':'
                            | b'"'
                    )
                {
                    i += 1;
                }
                out.push((Tok::Word, start, i));
            }
        }
    }
    out
}

/// Where each number and flag sits in a tuning file's text: its path (as a
/// knob names it) to the byte span of its value. Reads any layout: structs,
/// pairs, lists, maps and `Some(..)`, on one line or many.
fn spans(text: &str) -> HashMap<String, (usize, usize)> {
    let toks = tokens(text);
    let mut found = HashMap::new();
    if !toks.is_empty() {
        walk(text, &toks, 0, &mut Vec::new(), &mut found);
    }
    found
}

/// Reads the value starting at token `i`; returns the token after it.
fn walk(
    text: &str,
    toks: &[(Tok, usize, usize)],
    mut i: usize,
    path: &mut Vec<Step>,
    found: &mut HashMap<String, (usize, usize)>,
) -> usize {
    let Some(&(tok, start, end)) = toks.get(i) else {
        return i;
    };
    match tok {
        Tok::Word => {
            let word = &text[start..end];
            // `Some(x)` is its content; any other name before a bracket is
            // just a label for the group.
            if matches!(toks.get(i + 1), Some((Tok::Open(_), _, _))) {
                return walk(text, toks, i + 1, path, found);
            }
            if word == "true" || word == "false" || word.parse::<f64>().is_ok() {
                found.insert(path_name(path), (start, end));
            }
            i + 1
        }
        Tok::Open(open) => {
            i += 1;
            let named = open != '[' && {
                matches!(
                    (toks.get(i), toks.get(i + 1)),
                    (
                        Some((Tok::Word | Tok::Text, _, _)),
                        Some((Tok::Colon, _, _))
                    )
                )
            };
            let mut n = 0;
            while let Some(&(tok, _, _)) = toks.get(i) {
                match tok {
                    Tok::Close => return i + 1,
                    Tok::Comma => i += 1,
                    _ => {
                        if named {
                            let (_, ks, ke) = toks[i];
                            let key = text[ks..ke].trim_matches('"').to_string();
                            path.push(Step::Field(key));
                            // Skip the key and its colon.
                            i = walk(text, toks, i + 2, path, found);
                        } else {
                            path.push(Step::Index(n));
                            n += 1;
                            i = walk(text, toks, i, path, found);
                        }
                        path.pop();
                    }
                }
            }
            i
        }
        _ => i + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Inner {
        size: (f32, f32),
        count: usize,
        on: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Outer {
        speed: f32,
        inner: Inner,
    }

    const FILE: &str = "// A test file.\n(\n    // How fast.\n    speed: 12.0, // metres per second\n\n    // The inner block.\n    inner: (\n        // Width and height.\n        size: (1.5, 2.0),\n        count: 20,\n        on: true,\n    ),\n)\n";

    fn outer() -> Outer {
        ron::from_str(FILE).unwrap()
    }

    fn knobs() -> Knobs {
        Knobs::new(&outer(), &Helps::read(FILE)).unwrap()
    }

    fn named(k: &Knobs, name: &str) -> usize {
        k.knobs.iter().position(|n| n.name == name).unwrap()
    }

    #[test]
    fn every_number_and_flag_is_a_knob_in_field_order() {
        let names: Vec<_> = knobs().knobs.iter().map(|k| k.name.clone()).collect();
        assert_eq!(
            names,
            [
                "speed",
                "inner.size[0]",
                "inner.size[1]",
                "inner.count",
                "inner.on"
            ]
        );
    }

    #[test]
    fn comments_explain_the_knobs() {
        let k = knobs();
        assert_eq!(k.knobs[0].help, "How fast.");
        assert_eq!(k.knobs[1].help, "Width and height.");
        assert_eq!(k.knobs[3].help, "");
    }

    #[test]
    fn edits_come_back_as_real_parameters() {
        let mut k = knobs();
        let (speed, count, on) = (
            named(&k, "speed"),
            named(&k, "inner.count"),
            named(&k, "inner.on"),
        );
        k.set(speed, 15.5);
        k.nudge(count, 1.0, 1.0);
        k.nudge(on, 1.0, 1.0);
        let params: Outer = k.params().unwrap();
        assert_eq!(params.speed, 15.5);
        assert_eq!(params.inner.count, 22);
        assert!(!params.inner.on);
        assert_eq!(k.changes(), 3);
        k.reset_all();
        assert_eq!(k.params::<Outer>().unwrap(), outer());
    }

    #[test]
    fn steps_follow_the_size_of_the_number() {
        let mut k = knobs();
        let speed = named(&k, "speed");
        k.nudge(speed, 1.0, 1.0);
        assert_eq!(k.knobs[speed].value, 13.0);
        k.nudge(speed, -1.0, 0.1);
        assert!((k.knobs[speed].value - 12.9).abs() < 1e-9);
        k.set(speed, 0.0);
        k.nudge(speed, 1.0, 1.0);
        assert!((k.knobs[speed].value - 0.01).abs() < 1e-9);
    }

    #[test]
    fn saving_changes_only_the_numbers() {
        let mut k = knobs();
        k.set(named(&k, "speed"), 13.5);
        k.set(named(&k, "inner.size[1]"), 2.25);
        k.set(named(&k, "inner.count"), 24.0);
        let (text, missed) = k.saved(FILE);
        assert!(missed.is_empty(), "{missed:?}");
        assert_eq!(
            text,
            FILE.replace("speed: 12.0,", "speed: 13.5,")
                .replace("(1.5, 2.0)", "(1.5, 2.25)")
                .replace("count: 20", "count: 24")
        );
        let saved: Outer = ron::from_str(&text).unwrap();
        assert_eq!(saved, k.params::<Outer>().unwrap());
    }

    /// Every number of a real tuning file is a knob, the file survives a
    /// save with nothing changed, and with every knob nudged each change is
    /// placed in the text and reads back as the edited parameters.
    fn real_file<T>(name: &str, text: &str, parse: fn(&str) -> Result<T, String>)
    where
        T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        let params = parse(text).unwrap();
        let mut knobs = Knobs::new(&params, &Helps::read(text)).unwrap();
        assert!(!knobs.knobs.is_empty(), "{name}");
        assert_eq!(knobs.params::<T>().unwrap(), params, "{name}");
        assert_eq!(knobs.saved(text), (text.to_string(), vec![]), "{name}");
        for i in 0..knobs.knobs.len() {
            knobs.nudge(i, 1.0, 1.0);
        }
        let (saved, missed) = knobs.saved(text);
        assert!(missed.is_empty(), "{name}: {missed:?}");
        assert_eq!(
            parse(&saved).unwrap(),
            knobs.params::<T>().unwrap(),
            "{name}"
        );
    }

    #[test]
    fn the_real_tuning_files_are_knobs_and_save_in_place() {
        use tarborn_sim::cling::ClingParams;
        use tarborn_sim::fuel::FuelParams;
        use tarborn_sim::ladder::SkillLadderSet;
        use tarborn_sim::moves::MoveParams;
        real_file(
            "sim.ron",
            include_str!("../assets/sim.ron"),
            tarborn_sim::SimParams::from_ron,
        );
        real_file(
            "moves.ron",
            include_str!("../assets/moves.ron"),
            crate::tunable::ron::<MoveParams>,
        );
        real_file(
            "skill_ladders.ron",
            include_str!("../assets/skill_ladders.ron"),
            crate::tunable::ron::<SkillLadderSet>,
        );
        real_file(
            "cling.ron",
            include_str!("../assets/cling.ron"),
            crate::tunable::ron::<ClingParams>,
        );
        real_file(
            "fuel.ron",
            include_str!("../assets/fuel.ron"),
            crate::tunable::ron::<FuelParams>,
        );
    }
}
