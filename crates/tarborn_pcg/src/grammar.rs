//! The chunk grammar over situations.
//!
//! A *situation* is a named piece of parkour a chunk practises (a bounce
//! run, a wall-kick shaft, ...). Each lives in `assets/situations/*.ron`:
//! which [`Template`] builds it, how intense it is and the numbers the
//! template reads, each as a range over difficulty.
//!
//! A chunk is a derivation of the grammar in `assets/pcg/grammar.ron`:
//!
//! ```text
//! Chunk := Mood  Difficulty  Situation{3..6}
//! ```
//!
//! The grammar only decides *what* a chunk practises. [`crate::realise`]
//! turns a [`Derivation`] into geometry, and the bots decide whether the
//! result is any good.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{ChunkError, Rng};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/grammar.ron");

/// The situation files, built in so the browser and tests need no disk.
const BUILT_IN_SITUATIONS: [&str; 8] = [
    include_str!("../../tarborn/assets/situations/bounce_run.ron"),
    include_str!("../../tarborn/assets/situations/wall_kick_shaft.ron"),
    include_str!("../../tarborn/assets/situations/critter_ladder.ron"),
    include_str!("../../tarborn/assets/situations/slam_pit.ron"),
    include_str!("../../tarborn/assets/situations/burst_gap.ron"),
    include_str!("../../tarborn/assets/situations/ceiling_ricochet.ron"),
    include_str!("../../tarborn/assets/situations/slick_ramp.ron"),
    include_str!("../../tarborn/assets/situations/hazard_threading.ron"),
];

/// How a situation is built. One variant per situation; the geometry is in
/// [`crate::realise`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Template {
    BounceRun,
    WallKickShaft,
    CritterLadder,
    SlamPit,
    BurstGap,
    CeilingRicochet,
    SlickRamp,
    HazardThreading,
}

impl Template {
    pub const ALL: [Template; 8] = [
        Template::BounceRun,
        Template::WallKickShaft,
        Template::CritterLadder,
        Template::SlamPit,
        Template::BurstGap,
        Template::CeilingRicochet,
        Template::SlickRamp,
        Template::HazardThreading,
    ];

    /// The numbers the template reads. A situation file gives each of them
    /// and nothing else.
    pub fn keys(self) -> &'static [&'static str] {
        match self {
            Template::BounceRun => &["bumps", "pitch", "bump_h", "bump_w", "prop_lift"],
            Template::WallKickShaft => &["height", "step_h", "step_w", "top_w"],
            Template::CritterLadder => &["rungs", "rung_h", "plat_w", "gap"],
            Template::SlamPit => &["pit_w", "depth", "ramp_w", "cushion_w"],
            Template::BurstGap => &["gap_w", "span", "pillar_w", "depth"],
            Template::CeilingRicochet => &["length", "clearance", "pool_w"],
            Template::SlickRamp => &["run", "rise", "plateau", "oil"],
            Template::HazardThreading => &["strips", "strip_w", "pitch", "strip_h", "pool_w"],
        }
    }
}

/// One situation, from `assets/situations/<name>.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Situation {
    /// The tag a chunk carries, such as `bounce run`.
    pub name: String,
    pub template: Template,
    /// How demanding it is, 0 (a breather) to 1 (all chaining).
    pub intensity: f32,
    /// What the template reads: `(value at difficulty 0, value at
    /// difficulty 1)` for each of [`Template::keys`].
    pub numbers: BTreeMap<String, (f32, f32)>,
    /// What its props are made of, by name in `materials.ron`.
    pub materials: Vec<String>,
}

impl Situation {
    /// What is wrong with the file, if anything.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.name.trim().is_empty() {
            out.push("has no name".to_string());
        }
        if !(0.0..=1.0).contains(&self.intensity) {
            out.push(format!("intensity {} is not in 0 to 1", self.intensity));
        }
        for key in self.template.keys() {
            if !self.numbers.contains_key(*key) {
                out.push(format!("is missing the number {key}"));
            }
        }
        for key in self.numbers.keys() {
            if !self.template.keys().contains(&key.as_str()) {
                out.push(format!(
                    "has {key}, which {:?} does not read",
                    self.template
                ));
            }
        }
        out
    }
}

/// Every situation, by name.
#[derive(Clone, Debug, PartialEq)]
pub struct SituationSet {
    pub situations: Vec<Situation>,
}

impl SituationSet {
    /// The built-in situation files.
    pub fn built_in() -> Self {
        let situations = BUILT_IN_SITUATIONS
            .iter()
            .map(|text| ron::from_str(text).expect("a built-in situation file is valid"))
            .collect();
        Self { situations }
    }

    /// Every `*.ron` file in `dir`, in name order. A file that does not
    /// parse, or whose numbers don't match its template, is an error.
    pub fn load_dir(dir: &Path) -> Result<Self, ChunkError> {
        let mut paths: Vec<_> = std::fs::read_dir(dir)
            .map_err(|e| ChunkError::Io(format!("{}: {e}", dir.display())))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "ron"))
            .collect();
        paths.sort();
        let mut situations = Vec::new();
        for path in paths {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| ChunkError::Io(format!("{}: {e}", path.display())))?;
            let s: Situation = ron::from_str(&text)
                .map_err(|e| ChunkError::Parse(format!("{}: {e}", path.display())))?;
            let problems = s.problems();
            if !problems.is_empty() {
                return Err(ChunkError::Invalid(
                    problems
                        .into_iter()
                        .map(|p| format!("{} {p}", path.display()))
                        .collect(),
                ));
            }
            situations.push(s);
        }
        Ok(Self { situations })
    }

    pub fn get(&self, name: &str) -> Option<&Situation> {
        self.situations.iter().find(|s| s.name == name)
    }

    pub fn names(&self) -> Vec<&str> {
        self.situations.iter().map(|s| s.name.as_str()).collect()
    }
}

/// How chunks feel overall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mood {
    /// A long stretch of chaining moves.
    Run,
    /// Room to breathe between runs.
    Breather,
}

/// One mood's settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoodParams {
    pub weight: f32,
    pub target: f32,
    pub spread: f32,
    pub difficulty: (f32, f32),
}

/// Tunables for the grammar, from `assets/pcg/grammar.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GrammarParams {
    pub min_situations: usize,
    pub max_situations: usize,
    pub run: MoodParams,
    pub breather: MoodParams,
    pub repeat_weight: f32,
    pub adjacent_weight: f32,
}

impl Default for GrammarParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/grammar.ron is valid")
    }
}

impl GrammarParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    pub fn mood(&self, mood: Mood) -> &MoodParams {
        match mood {
            Mood::Run => &self.run,
            Mood::Breather => &self.breather,
        }
    }
}

/// One chunk's derivation: everything the realiser needs, and the record of
/// how the chunk came to be.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Derivation {
    /// Seeds the realiser's choices (the grammar's own were made from it
    /// too).
    pub seed: u64,
    pub mood: Mood,
    /// 0 to 1, to two decimals.
    pub difficulty: f32,
    /// Situation names, in order along the chunk.
    pub situations: Vec<String>,
}

impl Derivation {
    pub fn to_ron(&self) -> String {
        ron::ser::to_string(self).expect("a derivation serialises")
    }

    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    /// The derivation a generated chunk was realised from, if it carries
    /// one.
    pub fn of_chunk(chunk: &crate::chunk::Chunk) -> Option<Self> {
        Self::from_ron(chunk.meta.source.as_deref()?).ok()
    }

    /// The mean intensity of its situations; 0 if it has none or one is
    /// unknown.
    pub fn intensity(&self, set: &SituationSet) -> f32 {
        let known: Vec<f32> = self
            .situations
            .iter()
            .filter_map(|n| set.get(n))
            .map(|s| s.intensity)
            .collect();
        if known.is_empty() {
            0.0
        } else {
            known.iter().sum::<f32>() / known.len() as f32
        }
    }
}

/// The grammar: situations and the rules for drawing them.
#[derive(Clone, Debug)]
pub struct Grammar {
    pub set: SituationSet,
    pub params: GrammarParams,
}

impl Grammar {
    pub fn new(set: SituationSet, params: GrammarParams) -> Self {
        Self { set, params }
    }

    /// The built-in situations and rules.
    pub fn standard() -> Self {
        Self::new(SituationSet::built_in(), GrammarParams::default())
    }

    /// The derivation for `seed`: the same seed always gives the same one.
    pub fn derive(&self, seed: u64) -> Derivation {
        let p = &self.params;
        let mut rng = Rng::new(seed);
        let total = p.run.weight + p.breather.weight;
        let mood = if rng.unit() * total < p.run.weight {
            Mood::Run
        } else {
            Mood::Breather
        };
        let mp = p.mood(mood);
        let (lo, hi) = mp.difficulty;
        // Two decimals, so the derivation reads the same written and read
        // back.
        let difficulty = ((lo + (hi - lo) * rng.unit()) * 100.0).round() / 100.0;
        let span = p.max_situations.saturating_sub(p.min_situations) + 1;
        let count = p.min_situations + rng.below(span);
        let mut situations: Vec<String> = Vec::new();
        for _ in 0..count {
            let weights: Vec<f32> = self
                .set
                .situations
                .iter()
                .map(|s| {
                    let near = (s.intensity - mp.target) / mp.spread;
                    let used = situations.iter().filter(|n| **n == s.name).count();
                    let mut w = (-near * near).exp() * p.repeat_weight.powi(used as i32);
                    if situations.last() == Some(&s.name) {
                        w *= p.adjacent_weight;
                    }
                    w
                })
                .collect();
            let pick = weighted(&weights, &mut rng);
            situations.push(self.set.situations[pick].name.clone());
        }
        Derivation {
            seed,
            mood,
            difficulty,
            situations,
        }
    }

    /// What is wrong with `d`, if anything: unknown situations, too few or
    /// too many, a difficulty outside its mood's range.
    pub fn validate(&self, d: &Derivation) -> Result<(), Vec<String>> {
        let p = &self.params;
        let mut out = Vec::new();
        let n = d.situations.len();
        if n < p.min_situations || n > p.max_situations {
            out.push(format!(
                "{n} situations, not {} to {}",
                p.min_situations, p.max_situations
            ));
        }
        for name in &d.situations {
            if self.set.get(name).is_none() {
                out.push(format!("unknown situation {name}"));
            }
        }
        let (lo, hi) = p.mood(d.mood).difficulty;
        if d.difficulty < lo - DIFFICULTY_EPSILON || d.difficulty > hi + DIFFICULTY_EPSILON {
            out.push(format!(
                "difficulty {} is outside {lo} to {hi} for {:?}",
                d.difficulty, d.mood
            ));
        }
        if out.is_empty() { Ok(()) } else { Err(out) }
    }
}

/// How far a written difficulty may sit outside its mood's range (it is
/// rounded to two decimals).
const DIFFICULTY_EPSILON: f32 = 0.005;

/// The index drawn from `weights`, each in proportion to its weight. The
/// last one if they are all zero.
pub(crate) fn weighted(weights: &[f32], rng: &mut Rng) -> usize {
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return weights.len().saturating_sub(1);
    }
    let mut at = rng.unit() * total;
    for (i, w) in weights.iter().enumerate() {
        if at < *w {
            return i;
        }
        at -= w;
    }
    weights.len() - 1
}
