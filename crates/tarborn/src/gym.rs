//! The movement gym: a room of lessons, one per move, and the calibration
//! panel for tuning every number the simulation plays by while standing in
//! it. The panel reads each tuning file's parameters generically (see
//! `knobs`), so a number added to any of them appears here with no code.
//!
//! Keys (the panel opens with F2; the stick and the two buttons keep
//! playing underneath):
//!
//! | Key                    | Does                                          |
//! |------------------------|-----------------------------------------------|
//! | F2                     | open or close the panel                       |
//! | `[` `]`                | previous or next file                         |
//! | PageUp, PageDown       | previous or next value (Home, End: first, last) |
//! | `-` `=` or mouse wheel | lower or raise the value; Alt: finer, Ctrl: coarser |
//! | Delete                 | put the value back to what the file has       |
//! | F6                     | put every value back                          |
//! | F5                     | save the changes into the files, comments kept |
//! | `,` `.`                | to the previous or next lesson                |
//!
//! Values the lesson is about are listed first, marked with a star.

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tarborn_sim::Event;
use tarborn_sim::blob::Blob;
use tarborn_sim::motion::Motion;
use tarborn_sim::moves::MoveKind;

use crate::feel::{ClingTuning, FuelTuning, LaddersTuning, MovesTuning, SimTuning};
use crate::knobs::{Helps, Knobs};
use crate::screens::RunFlow;
use crate::tunable::Tunable;
use crate::{Game, PIXELS_PER_METER, Room};

/// `assets/gym.ron`: the lessons and how the panel looks.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GymFile {
    pub look: PanelLook,
    pub lessons: Vec<Lesson>,
}

/// How the panel and the lesson line look. Sizes are logical pixels, colors
/// sRGB.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PanelLook {
    pub text_size: f32,
    pub width: f32,
    pub margin: f32,
    pub padding: f32,
    /// Values shown at once.
    pub rows: usize,
    /// Space between lines, as a share of the text size.
    pub line_gap: f32,
    /// Seconds a nudge key is held before it repeats, and between repeats.
    pub repeat_delay: f32,
    pub repeat_every: f32,
    /// How much finer (Alt) and coarser (Ctrl) a nudge gets.
    pub fine: f64,
    pub coarse: f64,
    pub background: (f32, f32, f32, f32),
    pub name_color: (f32, f32, f32),
    pub chosen_color: (f32, f32, f32),
    pub value_color: (f32, f32, f32),
    pub changed_color: (f32, f32, f32),
    pub help_color: (f32, f32, f32),
    /// The last flight's path: at most this many dots of this size (metres)
    /// and color, at this height in the scene.
    pub trace_dots: usize,
    pub trace_size: f32,
    pub trace_color: (f32, f32, f32, f32),
    pub trace_z: f32,
}

/// One lesson of the gym.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Lesson {
    pub name: String,
    /// Where it starts, in metres along the room.
    pub from: f32,
    /// Where `,` and `.` put Tar.
    pub spawn: Vec2,
    pub text: String,
    /// The values it is about, as `<file>.<value>`.
    pub pinned: Vec<String>,
}

impl GymFile {
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        if file.lessons.is_empty() {
            return Err("a gym needs at least one lesson".into());
        }
        if file.lessons.windows(2).any(|w| w[0].from >= w[1].from) {
            return Err("lessons must run left to right".into());
        }
        Ok(file)
    }

    /// The lesson a point `x` metres along the room is in.
    pub fn lesson_at(&self, x: f32) -> usize {
        self.lessons
            .iter()
            .rposition(|l| l.from <= x)
            .unwrap_or_default()
    }
}

pub type GymTuning = Tunable<GymFile>;

pub fn gym() -> GymTuning {
    Tunable::load("gym.ron", include_str!("../assets/gym.ron"), GymFile::parse)
}

/// One tuning file on the panel.
pub struct Tab {
    pub name: &'static str,
    pub knobs: Knobs,
    /// The file's generation the knobs were read at; none before the first.
    seen: Option<u32>,
    /// A knob changed since the file's parameters were last written.
    edited: bool,
}

impl Tab {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            knobs: Knobs::empty(),
            seen: None,
            edited: false,
        }
    }

    /// Keeps the knobs and the file's parameters together. A freshly read
    /// file wins (so a reload brings back what the file says, and unsaved
    /// edits go); otherwise knob edits are written into the parameters,
    /// which the simulation reads on its next tick.
    pub fn sync<T: Serialize + DeserializeOwned + Send + Sync + 'static>(
        &mut self,
        file: &mut Tunable<T>,
    ) {
        if self.seen != Some(file.generation()) {
            match Knobs::new(&file.params, &Helps::read(file.text())) {
                Ok(knobs) => self.knobs = knobs,
                Err(e) => warn!("{}: {e}", self.name),
            }
            self.seen = Some(file.generation());
            self.edited = false;
        } else if self.edited {
            self.edited = false;
            match self.knobs.params() {
                Ok(params) => file.params = params,
                Err(e) => warn!("{}: {e}; edit not applied", self.name),
            }
        }
    }

    /// Writes the changes into the file's text, comments kept.
    pub fn save<T: Send + Sync + 'static>(&mut self, file: &Tunable<T>) -> Result<usize, String> {
        let changes = self.knobs.changes();
        if changes == 0 {
            return Ok(0);
        }
        let (text, missed) = self.knobs.saved(file.text());
        if !missed.is_empty() {
            return Err(format!("could not place {} in the file", missed.join(", ")));
        }
        file.save(&text)?;
        Ok(changes)
    }

    pub fn nudge(&mut self, knob: usize, direction: f64, scale: f64) {
        self.knobs.nudge(knob, direction, scale);
        self.edited = true;
    }

    pub fn reset(&mut self, knob: usize) {
        self.knobs.reset(knob);
        self.edited = true;
    }

    pub fn reset_all(&mut self) {
        self.knobs.reset_all();
        self.edited = true;
    }
}

/// The files on the panel, in the order `[` and `]` step through them.
pub const FILES: [&str; 5] = ["sim", "moves", "ladders", "cling", "fuel"];

/// Where one row of the panel's list points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub tab: usize,
    pub knob: usize,
    /// Listed because the lesson is about it.
    pub pinned: bool,
}

/// The panel: every tuning file's knobs, what is selected, whether it shows.
#[derive(Resource)]
pub struct Calibration {
    pub tabs: Vec<Tab>,
    pub open: bool,
    /// The file `[` and `]` are on.
    pub active: usize,
    /// Index in the list of rows.
    pub selected: usize,
    held: f32,
    /// What the last save did, for the footer.
    pub note: String,
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            tabs: FILES.iter().map(|name| Tab::new(name)).collect(),
            open: false,
            active: 0,
            selected: 0,
            held: 0.0,
            note: String::new(),
        }
    }
}

impl Calibration {
    /// The list shown: the lesson's pinned values first, then every value of
    /// the active file.
    pub fn rows(&self, lesson: &Lesson) -> Vec<Row> {
        let mut rows = Vec::new();
        for pin in &lesson.pinned {
            if let Some(row) = self.find(pin) {
                rows.push(Row {
                    pinned: true,
                    ..row
                });
            }
        }
        if let Some(tab) = self.tabs.get(self.active) {
            rows.extend((0..tab.knobs.knobs.len()).map(|knob| Row {
                tab: self.active,
                knob,
                pinned: false,
            }));
        }
        rows
    }

    /// The knob named `<file>.<value>`.
    pub fn find(&self, name: &str) -> Option<Row> {
        let (file, value) = name.split_once('.')?;
        let tab = self.tabs.iter().position(|t| t.name == file)?;
        let knob = self.tabs[tab]
            .knobs
            .knobs
            .iter()
            .position(|k| k.name == value)?;
        Some(Row {
            tab,
            knob,
            pinned: false,
        })
    }

    pub fn changes(&self) -> usize {
        self.tabs.iter().map(|t| t.knobs.changes()).sum()
    }
}

/// What the readouts show about Tar's last flight and moves.
#[derive(Resource, Default)]
pub struct Readouts {
    /// Events of the game's list already looked at.
    seen: usize,
    /// The last move and the rung it reached.
    pub last_move: Option<(MoveKind, usize, usize)>,
    airborne_since: Option<(u64, Vec2)>,
    peak: f32,
    /// The last flight: height above where it left, distance along, seconds.
    pub flight: Option<(f32, f32, f32)>,
    /// Where Tar was on each tick of the current or last flight, in metres.
    pub trace: Vec<Vec2>,
}

impl Readouts {
    /// Takes one tick's state: events since the last look, and Tar.
    pub fn observe(&mut self, events: &[Event], motion: Motion, at: Vec2, tick: u64, hz: f32) {
        if events.len() < self.seen {
            self.seen = 0;
        }
        for event in &events[self.seen..] {
            if let Event::Move(m) = event {
                self.last_move = Some((m.kind, m.rung.index, m.rung.of));
            }
        }
        self.seen = events.len();
        match (motion, self.airborne_since) {
            (Motion::Airborne, None) => {
                self.airborne_since = Some((tick, at));
                self.peak = at.y;
                self.trace.clear();
            }
            (Motion::Airborne, Some(_)) => self.peak = self.peak.max(at.y),
            (_, Some((since, from))) => {
                self.flight = Some((
                    self.peak - from.y,
                    (at.x - from.x).abs(),
                    (tick - since) as f32 / hz,
                ));
                self.airborne_since = None;
            }
            (_, None) => {}
        }
        if self.airborne_since.is_some() {
            self.trace.push(at);
        }
    }
}

/// Puts Tar at `at`, at rest and at full size, with an empty meter.
pub fn place(game: &mut Game, at: Vec2) {
    let sim = &mut game.sim;
    sim.blob = Blob::new(at, sim.blob.params.clone());
    sim.form = Default::default();
    sim.motion = Default::default();
    sim.movement = Default::default();
    sim.chain = Default::default();
    sim.fuel = Default::default();
    game.previous.clone_from(&game.sim.blob.positions);
    game.fresh = true;
}

pub struct GymPlugin;

impl Plugin for GymPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(gym())
            .init_resource::<Calibration>()
            .init_resource::<Readouts>()
            .add_systems(Startup, spawn_ui)
            .add_systems(
                Update,
                (GymTuning::reload, sync_tabs, keys, draw, draw_trace).chain(),
            )
            .add_systems(FixedUpdate, watch.after(crate::tick));
    }
}

#[allow(clippy::type_complexity)]
fn sync_tabs(
    mut cal: ResMut<Calibration>,
    mut files: (
        ResMut<SimTuning>,
        ResMut<MovesTuning>,
        ResMut<LaddersTuning>,
        ResMut<ClingTuning>,
        ResMut<FuelTuning>,
    ),
) {
    let cal = &mut *cal;
    let (sim, moves, ladders, cling, fuel) = &mut files;
    cal.tabs[0].sync(&mut **sim);
    cal.tabs[1].sync(&mut **moves);
    cal.tabs[2].sync(&mut **ladders);
    cal.tabs[3].sync(&mut **cling);
    cal.tabs[4].sync(&mut **fuel);
}

fn watch(game: Res<Game>, mut readouts: ResMut<Readouts>) {
    if game.room != Room::Gym {
        return;
    }
    readouts.observe(
        &game.events,
        game.sim.motion,
        game.sim.blob.center(),
        game.sim.tick,
        tarborn_sim::TICKS_PER_SECOND,
    );
}

fn in_gym(game: &Game, flow: &RunFlow) -> bool {
    game.room == Room::Gym && crate::screens::in_room(&flow.0)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn keys(
    time: Res<Time>,
    pressed: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    window: Single<&Window>,
    gym: Res<GymTuning>,
    flow: Res<RunFlow>,
    mut game: ResMut<Game>,
    mut cal: ResMut<Calibration>,
    files: (
        Res<SimTuning>,
        Res<MovesTuning>,
        Res<LaddersTuning>,
        Res<ClingTuning>,
        Res<FuelTuning>,
    ),
) {
    if !in_gym(&game, &flow) {
        cal.open = false;
        return;
    }
    let look = &gym.params.look;
    let lessons = &gym.params;
    let here = lessons.lesson_at(game.sim.blob.center().x);

    // Lessons.
    let jump_to = if pressed.just_pressed(KeyCode::Period) {
        Some((here + 1).min(lessons.lessons.len() - 1))
    } else if pressed.just_pressed(KeyCode::Comma) {
        Some(here.saturating_sub(1))
    } else {
        None
    };
    if let Some(i) = jump_to {
        place(&mut game, lessons.lessons[i].spawn);
    }

    if pressed.just_pressed(KeyCode::F2) {
        cal.open = !cal.open;
    }
    if !cal.open {
        return;
    }
    let cal = &mut *cal;

    // Which file, which value.
    if pressed.just_pressed(KeyCode::BracketRight) {
        cal.active = (cal.active + 1) % cal.tabs.len();
        cal.selected = 0;
    }
    if pressed.just_pressed(KeyCode::BracketLeft) {
        cal.active = (cal.active + cal.tabs.len() - 1) % cal.tabs.len();
        cal.selected = 0;
    }
    let rows = cal.rows(&lessons.lessons[here]);
    let last = rows.len().saturating_sub(1);
    if pressed.just_pressed(KeyCode::PageDown) {
        cal.selected += 1;
    }
    if pressed.just_pressed(KeyCode::PageUp) {
        cal.selected = cal.selected.saturating_sub(1);
    }
    if pressed.just_pressed(KeyCode::Home) {
        cal.selected = 0;
    }
    if pressed.just_pressed(KeyCode::End) {
        cal.selected = last;
    }
    cal.selected = cal.selected.min(last);
    let Some(row) = rows.get(cal.selected).copied() else {
        return;
    };

    // Raise or lower, with a repeat while the key stays down.
    let up = [KeyCode::Equal, KeyCode::NumpadAdd];
    let down = [KeyCode::Minus, KeyCode::NumpadSubtract];
    let mut steps: Vec<f64> = Vec::new();
    if pressed.any_just_pressed(up) {
        steps.push(1.0);
    }
    if pressed.any_just_pressed(down) {
        steps.push(-1.0);
    }
    if pressed.any_pressed(up) || pressed.any_pressed(down) {
        let before = cal.held;
        cal.held += time.delta_secs();
        let again = |t: f32| ((t - look.repeat_delay) / look.repeat_every).floor();
        if cal.held > look.repeat_delay && again(cal.held) > again(before) {
            steps.push(if pressed.any_pressed(up) { 1.0 } else { -1.0 });
        }
    } else {
        cal.held = 0.0;
    }
    // The wheel counts when the pointer is over the panel.
    let over = window
        .cursor_position()
        .is_some_and(|p| p.x < look.width + look.margin);
    if over && scroll.delta.y != 0.0 {
        steps.push(f64::from(scroll.delta.y.signum()));
    }
    let scale = if pressed.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) {
        look.fine
    } else if pressed.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        look.coarse
    } else {
        1.0
    };
    for step in steps {
        cal.tabs[row.tab].nudge(row.knob, step, scale);
    }
    if pressed.just_pressed(KeyCode::Delete) || pressed.just_pressed(KeyCode::Backspace) {
        cal.tabs[row.tab].reset(row.knob);
    }
    if pressed.just_pressed(KeyCode::F6) {
        for tab in &mut cal.tabs {
            tab.reset_all();
        }
        cal.note = "all values put back".into();
    }
    if pressed.just_pressed(KeyCode::F5) {
        let (sim, moves, ladders, cling, fuel) = &files;
        let results = [
            cal.tabs[0].save(&**sim),
            cal.tabs[1].save(&**moves),
            cal.tabs[2].save(&**ladders),
            cal.tabs[3].save(&**cling),
            cal.tabs[4].save(&**fuel),
        ];
        cal.note = match results.iter().find_map(|r| r.as_ref().err()) {
            Some(e) => format!("not saved: {e}"),
            None => format!(
                "saved {} values",
                results
                    .iter()
                    .map(|r| r.as_ref().copied().unwrap_or(0))
                    .sum::<usize>()
            ),
        };
    }
}

/// The panel's root, its rows' text, and the lesson line.
#[derive(Component)]
struct PanelRoot;

#[derive(Component)]
struct HudRoot;

#[derive(Component)]
struct ValueRow(usize);

#[derive(Component)]
struct HelpText;

#[derive(Component)]
struct FooterText;

#[derive(Component)]
struct TitleText;

#[derive(Component)]
struct LessonText;

#[derive(Component)]
struct ReadoutText;

#[derive(Component)]
struct TraceDot(usize);

fn rgb((r, g, b): (f32, f32, f32)) -> Color {
    Color::srgb(r, g, b)
}

fn spawn_ui(mut commands: Commands, gym: Res<GymTuning>) {
    let look = &gym.params.look;
    let (tr, tg, tb, ta) = look.trace_color;
    for i in 0..look.trace_dots {
        commands.spawn((
            TraceDot(i),
            Sprite::from_color(
                Color::srgba(tr, tg, tb, ta),
                Vec2::splat(look.trace_size * PIXELS_PER_METER),
            ),
            Transform::from_xyz(0.0, 0.0, look.trace_z),
            Visibility::Hidden,
        ));
    }
    let font = || TextFont {
        font_size: bevy::text::FontSize::Px(look.text_size),
        ..default()
    };
    let (r, g, b, a) = look.background;
    // The lesson line and readouts, top centre.
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(look.margin),
                right: Val::Px(look.margin),
                width: Val::Px(look.width),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(look.text_size * look.line_gap),
                padding: UiRect::all(Val::Px(look.padding)),
                ..default()
            },
            BackgroundColor(Color::srgba(r, g, b, a)),
            GlobalZIndex(105),
            Visibility::Hidden,
            HudRoot,
            Pickable::IGNORE,
        ))
        .with_children(|hud| {
            hud.spawn((
                LessonText,
                Text::new(""),
                font(),
                TextColor(rgb(look.chosen_color)),
                Pickable::IGNORE,
            ));
            hud.spawn((
                ReadoutText,
                Text::new(""),
                font(),
                TextColor(rgb(look.value_color)),
                Pickable::IGNORE,
            ));
        });
    // The panel, left.
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(look.margin),
                top: Val::Percent(50.0),
                width: Val::Px(look.width),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(look.text_size * look.line_gap),
                padding: UiRect::all(Val::Px(look.padding)),
                ..default()
            },
            UiTransform::from_translation(Val2::percent(0.0, -50.0)),
            BackgroundColor(Color::srgba(r, g, b, a)),
            GlobalZIndex(110),
            Visibility::Hidden,
            PanelRoot,
            Pickable::IGNORE,
        ))
        .with_children(|panel| {
            panel.spawn((
                TitleText,
                Text::new(""),
                font(),
                TextColor(rgb(look.name_color)),
                Pickable::IGNORE,
            ));
            for i in 0..look.rows {
                panel
                    .spawn((
                        ValueRow(i),
                        Text::new(""),
                        font(),
                        TextColor(rgb(look.name_color)),
                        Pickable::IGNORE,
                    ))
                    .with_children(|row| {
                        for color in [look.name_color, look.value_color, look.changed_color] {
                            row.spawn((TextSpan::default(), font(), TextColor(rgb(color))));
                        }
                    });
            }
            panel.spawn((
                HelpText,
                Text::new(""),
                font(),
                TextColor(rgb(look.help_color)),
                Pickable::IGNORE,
            ));
            panel.spawn((
                FooterText,
                Text::new(""),
                font(),
                TextColor(rgb(look.name_color)),
                Pickable::IGNORE,
            ));
        });
}

fn set(text: &mut Text, new: String) {
    if text.0 != new {
        text.0 = new;
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw(
    gym: Res<GymTuning>,
    game: Res<Game>,
    flow: Res<RunFlow>,
    cal: Res<Calibration>,
    readouts: Res<Readouts>,
    mut roots: (
        Query<&mut Visibility, (With<HudRoot>, Without<PanelRoot>)>,
        Query<&mut Visibility, (With<PanelRoot>, Without<HudRoot>)>,
    ),
    mut texts: ParamSet<(
        Query<&mut Text, With<TitleText>>,
        Query<&mut Text, With<HelpText>>,
        Query<&mut Text, With<FooterText>>,
        Query<&mut Text, With<LessonText>>,
        Query<&mut Text, With<ReadoutText>>,
    )>,
    rows: Query<(&ValueRow, &Children)>,
    mut spans: Query<(&mut TextSpan, &mut TextColor)>,
) {
    let in_gym = in_gym(&game, &flow);
    for mut v in &mut roots.0 {
        v.set_if_neq(if in_gym {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for mut v in &mut roots.1 {
        v.set_if_neq(if in_gym && cal.open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if !in_gym {
        return;
    }
    let look = &gym.params.look;
    let here = gym.params.lesson_at(game.sim.blob.center().x);
    let lesson = &gym.params.lessons[here];

    let speed = game.sim.blob.velocity().length();
    let last = readouts
        .last_move
        .map_or("none".to_string(), |(kind, rung, of)| {
            format!("{kind:?} {rung}/{of}")
        });
    let flight = readouts.flight.map_or("none".to_string(), |(h, d, t)| {
        format!("{h:.1} m high, {d:.1} m long, {t:.2} s")
    });
    for mut t in &mut texts.p3() {
        set(
            &mut t,
            format!(
                "{}/{}  {}: {}",
                here + 1,
                gym.params.lessons.len(),
                lesson.name.to_uppercase(),
                lesson.text
            ),
        );
    }
    for mut t in &mut texts.p4() {
        set(
            &mut t,
            format!(
                "speed {speed:.1} m/s   {:?}   fuel {:.2}   last move {last}   last flight {flight}",
                game.sim.motion, game.sim.fuel.level
            ),
        );
    }
    if !cal.open {
        return;
    }

    let list = cal.rows(lesson);
    let selected = cal.selected.min(list.len().saturating_sub(1));
    // The window of rows that keeps the selected one in view.
    let top = selected
        .saturating_sub(look.rows / 2)
        .min(list.len().saturating_sub(look.rows));
    for mut t in &mut texts.p0() {
        set(
            &mut t,
            format!(
                "TUNING  {}",
                FILES
                    .iter()
                    .enumerate()
                    .map(|(i, f)| if i == cal.active {
                        format!("<{f}>")
                    } else {
                        (*f).to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        );
    }
    for (row, children) in &rows {
        let at = top + row.0;
        let entry = list
            .get(at)
            .map(|r| (r, &cal.tabs[r.tab].knobs.knobs[r.knob]));
        let texts: [String; 3] = match entry {
            Some((r, knob)) => [
                format!(
                    "{}{} {:<34}",
                    if at == selected { ">" } else { " " },
                    if r.pinned { "*" } else { " " },
                    format!(
                        "{}{}",
                        if r.pinned {
                            format!("{}.", cal.tabs[r.tab].name)
                        } else {
                            String::new()
                        },
                        knob.name
                    )
                ),
                knob.show(),
                if knob.changed() {
                    format!("  (file {})", knob.show_baseline())
                } else {
                    String::new()
                },
            ],
            None => Default::default(),
        };
        for (i, child) in children.iter().enumerate() {
            if let Ok((mut span, mut color)) = spans.get_mut(child) {
                if span.0 != texts[i] {
                    span.0.clone_from(&texts[i]);
                }
                let wanted = match (i, entry) {
                    (0, _) if at == selected => rgb(look.chosen_color),
                    (0, _) => rgb(look.name_color),
                    (1, Some((_, knob))) if knob.changed() => rgb(look.changed_color),
                    (1, _) => rgb(look.value_color),
                    _ => rgb(look.changed_color),
                };
                color.set_if_neq(TextColor(wanted));
            }
        }
    }
    for mut t in &mut texts.p1() {
        let help = list
            .get(selected)
            .map(|r| cal.tabs[r.tab].knobs.knobs[r.knob].help.clone())
            .unwrap_or_default();
        set(&mut t, help);
    }
    for mut t in &mut texts.p2() {
        set(
            &mut t,
            format!(
                "{} changed   [ ] file  PgUp PgDn pick  -/= or wheel change  Alt finer, Ctrl coarser  Del reset  F6 reset all  F5 save  , . lesson  F2 close{}",
                cal.changes(),
                if cal.note.is_empty() {
                    String::new()
                } else {
                    format!("   [{}]", cal.note)
                }
            ),
        );
    }
}

/// The path of the last flight, as dots in the world, spread over the
/// pool of dots.
fn draw_trace(
    game: Res<Game>,
    gym: Res<GymTuning>,
    readouts: Res<Readouts>,
    mut dots: Query<(&TraceDot, &mut Transform, &mut Visibility)>,
) {
    let on = game.room == Room::Gym;
    let max = gym.params.look.trace_dots.max(1);
    let step = readouts.trace.len().div_ceil(max).max(1);
    for (dot, mut at, mut visibility) in &mut dots {
        match readouts.trace.get(dot.0 * step).filter(|_| on) {
            Some(p) => {
                at.translation.x = p.x * PIXELS_PER_METER;
                at.translation.y = p.y * PIXELS_PER_METER;
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2 as V;
    use tarborn_sim::testkit::{Room as TestRoom, Scenario, Verb};

    use super::*;
    use crate::feel;

    const GYM: &str = include_str!("../assets/gym.ron");
    const GYM_ROOM: &str = include_str!("../assets/chunks/rooms/gym.ron");

    /// Every tuning file as the game loads it.
    struct Files {
        sim: SimTuning,
        moves: MovesTuning,
        ladders: LaddersTuning,
        cling: ClingTuning,
        fuel: FuelTuning,
    }

    impl Files {
        fn new() -> Self {
            Self {
                sim: feel::sim(),
                moves: feel::moves(),
                ladders: feel::ladders(),
                cling: feel::cling(),
                fuel: feel::fuel(),
            }
        }

        fn sync(&mut self, cal: &mut Calibration) {
            cal.tabs[0].sync(&mut self.sim);
            cal.tabs[1].sync(&mut self.moves);
            cal.tabs[2].sync(&mut self.ladders);
            cal.tabs[3].sync(&mut self.cling);
            cal.tabs[4].sync(&mut self.fuel);
        }

        fn texts(&self) -> [&str; 5] {
            [
                self.sim.text(),
                self.moves.text(),
                self.ladders.text(),
                self.cling.text(),
                self.fuel.text(),
            ]
        }
    }

    fn knob(cal: &Calibration, name: &str) -> Row {
        cal.find(name).unwrap_or_else(|| panic!("no value {name}"))
    }

    #[test]
    fn the_gym_file_parses_and_runs_left_to_right() {
        let file = GymFile::parse(GYM).unwrap();
        assert!(file.lessons.len() >= 13);
        assert_eq!(file.lesson_at(-5.0), 0);
        assert_eq!(file.lesson_at(file.lessons[3].from + 0.1), 3);
    }

    /// W11.1: every number of every tuning file is on the panel, with its
    /// current value, and no file is left out.
    #[test]
    fn every_value_of_every_tuning_file_is_on_the_panel() {
        let mut files = Files::new();
        let mut cal = Calibration::default();
        files.sync(&mut cal);
        assert_eq!(cal.tabs.len(), FILES.len());
        for (tab, text) in cal.tabs.iter().zip(files.texts()) {
            assert!(!tab.knobs.knobs.is_empty(), "{} is empty", tab.name);
            assert_eq!(
                tab.knobs.knobs.len(),
                crate::knobs::leaf_count(text),
                "{}: a number in the file is not on the panel",
                tab.name
            );
        }
        let jump = cal.tabs[1]
            .knobs
            .knobs
            .iter()
            .find(|k| k.name == "jump_speed")
            .unwrap();
        assert_eq!(jump.value, f64::from(files.moves.params.jump_speed));
        assert_eq!(jump.show(), "12");
    }

    /// Every lesson's pinned values exist, and each lesson pins something.
    #[test]
    fn every_pinned_value_exists() {
        let mut files = Files::new();
        let mut cal = Calibration::default();
        files.sync(&mut cal);
        for lesson in &GymFile::parse(GYM).unwrap().lessons {
            assert!(!lesson.pinned.is_empty(), "{} pins nothing", lesson.name);
            for pin in &lesson.pinned {
                assert!(cal.find(pin).is_some(), "{}: no value {pin}", lesson.name);
            }
            let rows = cal.rows(lesson);
            assert!(rows.iter().take(lesson.pinned.len()).all(|r| r.pinned));
        }
    }

    /// W11.2: editing a value changes the running simulation: a higher
    /// jump_speed makes a higher jump.
    #[test]
    fn editing_a_value_changes_the_running_sim() {
        let jump = |moves: &MovesTuning| {
            let mut s = Scenario::new(TestRoom::floor()).settle();
            s.sim.params.moves = moves.params.clone();
            s.press(Verb::Expand).run(120);
            s.peak_height()
        };
        let mut files = Files::new();
        let mut cal = Calibration::default();
        files.sync(&mut cal);
        let before = jump(&files.moves);

        let row = knob(&cal, "moves.jump_speed");
        cal.tabs[row.tab].nudge(row.knob, 1.0, 10.0);
        files.sync(&mut cal);
        assert!(files.moves.params.jump_speed > 12.0);
        assert!(
            jump(&files.moves) > before + 0.5,
            "the edit did not reach the jump"
        );
    }

    /// W11.3: reloading the file brings back what the file says, dropping
    /// unsaved edits; resetting a value does the same for one.
    #[test]
    fn reload_restores_the_file() {
        let mut files = Files::new();
        let mut cal = Calibration::default();
        files.sync(&mut cal);
        let row = knob(&cal, "moves.hop.speed");
        let file_value = cal.tabs[row.tab].knobs.knobs[row.knob].value;

        cal.tabs[row.tab].nudge(row.knob, 1.0, 1.0);
        files.sync(&mut cal);
        assert_ne!(f64::from(files.moves.params.hop.speed), file_value);
        assert_eq!(cal.changes(), 1);

        let text = files.moves.text().to_string();
        files.moves.reread(&text);
        files.sync(&mut cal);
        assert_eq!(f64::from(files.moves.params.hop.speed), file_value);
        assert_eq!(cal.changes(), 0);

        cal.tabs[row.tab].nudge(row.knob, -1.0, 1.0);
        cal.tabs[row.tab].reset(row.knob);
        files.sync(&mut cal);
        assert_eq!(f64::from(files.moves.params.hop.speed), file_value);
    }

    /// W11.4: the panel needs no per-value code: a value in a file the
    /// panel has never seen before is on it.
    #[test]
    fn a_new_value_appears_without_code() {
        let mut files = Files::new();
        let text = files.fuel.text().replace(
            "    leak: 1.0,",
            "    leak: 1.0,\n    // A made-up value.\n    leak2: 3.0,",
        );
        assert!(text.contains("leak2"));
        // A file with an unknown field is refused as a whole by the real
        // type, so the panel is shown a type that has it.
        #[derive(serde::Serialize, serde::Deserialize)]
        struct Wider {
            leak: f32,
            leak2: f32,
        }
        let wider: Wider = ron::from_str("(leak: 1.0, leak2: 3.0)").unwrap();
        let knobs = Knobs::new(&wider, &Helps::read(&text)).unwrap();
        let leak2 = knobs.knobs.iter().find(|k| k.name == "leak2").unwrap();
        assert_eq!(leak2.value, 3.0);
        assert_eq!(leak2.help, "A made-up value.");
        files.fuel.reread(files.fuel.text().to_string().as_str());
    }

    /// The gym room: loads, and Tar can be put at every lesson's spawn and
    /// comes to rest there.
    #[test]
    fn every_lesson_spawn_is_open_ground() {
        let chunk = tarborn_pcg::Chunk::from_ron(GYM_ROOM).unwrap();
        chunk
            .validate(&tarborn_pcg::ChunkParams::default())
            .unwrap();
        let mut room = TestRoom::floor();
        room.level = chunk.sim().level;
        for lesson in &GymFile::parse(GYM).unwrap().lessons {
            let mut s = Scenario::new(room.clone()).tar_at(lesson.spawn).settle();
            let at = s.sim.blob.center();
            assert!(s.grounded(), "{}: Tar did not land", lesson.name);
            assert!(
                (at.x - lesson.spawn.x).abs() < 1.0 && at.y > -1.0,
                "{}: Tar ended up at {at}",
                lesson.name
            );
            s.run(1);
        }
    }

    /// The reach lessons can be played: from beside each ledge, the move the
    /// lesson teaches climbs it and the one before it does not.
    #[test]
    fn the_hop_jump_and_high_jump_lessons_climb_what_they_teach() {
        let chunk = tarborn_pcg::Chunk::from_ron(GYM_ROOM).unwrap();
        let mut room = TestRoom::floor();
        room.level = chunk.sim().level;
        let lessons = GymFile::parse(GYM).unwrap().lessons;
        let from = |name: &str| lessons.iter().find(|l| l.name == name).unwrap().from;
        // From some stand-off in front of a ledge whose left face is at
        // `face`, pushing toward it, does `how` end with Tar on top (centre
        // above `top`)?
        let on_top = |face: f32, top: f32, how: &dyn Fn(&mut Scenario)| {
            (2..28).any(|i| {
                let mut s = Scenario::new(room.clone())
                    .tar_at(V::new(face - 0.5 * i as f32, 1.0))
                    .settle();
                // Only from the floor, not from another ledge.
                if s.sim.blob.center().y > 1.0 {
                    return false;
                }
                how(&mut s);
                // Standing on the ledge at any moment counts.
                (0..200).any(|_| {
                    s.run(1);
                    s.grounded() && s.sim.blob.center().y > top + 0.3
                })
            })
        };
        // The stick pushes toward the ledge only once the move has begun,
        // and lets go before Tar could walk up the wall.
        let jump = |s: &mut Scenario| {
            s.press(Verb::Expand).push(1.0, 0.0, 40);
        };
        let hop = |s: &mut Scenario| {
            s.press(Verb::Shrink).push(1.0, 0.0, 40);
        };
        let high = |s: &mut Scenario| {
            let at = s.sim.tick + 61;
            s.hold(Verb::Shrink, 62).press(Verb::Expand).at_tick(at);
            s.run(61);
            s.push(1.0, 0.0, 40);
        };

        let hops = from("Hop");
        assert!(
            on_top(hops + 14.0, 0.5, &hop),
            "a hop clears the 0.5 m curb"
        );
        let jumps = from("Jump");
        assert!(
            on_top(jumps + 14.0, 1.6, &jump),
            "a jump climbs the 1.6 m block"
        );
        assert!(
            !on_top(jumps + 14.0, 1.6, &hop),
            "a hop must not climb the 1.6 m block"
        );
        let highs = from("High jump");
        assert!(
            !on_top(highs + 6.0, 3.0, &jump),
            "a plain jump must not climb 3 m"
        );
        assert!(on_top(highs + 6.0, 3.0, &high), "a high jump climbs 3 m");
        assert!(on_top(highs + 14.0, 3.5, &high), "a high jump climbs 3.5 m");
    }
}
