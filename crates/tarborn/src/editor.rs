//! The chunk editor's screen: a mouse-and-keyboard editor over the game's
//! own renderer. The chunk being edited is shown as the simulation world, so
//! it looks exactly as it will in play; this module adds the grid, the tools,
//! the palette and the playtest (Tab), and edits through
//! [`tarborn_pcg::editor::Editor`], which has all the rules.

use std::sync::Arc;

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use serde::Deserialize;
use tarborn_pcg::check::{CheckParams, Checker, Prepared, RouteCheck, RouteResult};
use tarborn_pcg::editor::{Editor, EditorParams, Hang};
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::tape::Tape;
use tarborn_pcg::{
    BeatParams, Chunk, ChunkParams, Feature, Pacifist, Planner, PlannerParams, RealiseParams,
    Shape, SocketKind, SurfaceProperty, Verifier, VerifyParams, assets_dir,
};
use tarborn_sim::{EnemyKind, Intent};

use crate::flow::{Screen, Signal};
use crate::screens::{RunFlow, Signals};
use crate::toolbar;
use crate::{Game, PIXELS_PER_METER, Room, rooms};

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/editor.ron");
const PARAMS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/pcg/editor.ron");
const BUILT_IN: &str = include_str!("../assets/editor.ron");

/// The tools on the palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Tool {
    Ground,
    Slope,
    Arc,
    Surface,
    Enemy,
    Socket,
    Spawn,
    Sign,
}

#[derive(Clone, Debug, Deserialize)]
struct ToolInfo {
    tool: Tool,
    icon: String,
    label: String,
    help: String,
}

/// The editor's own gizmo group, so its line width is its own.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct EditorGizmos;

/// What a button besides the tools does: the same as its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Action {
    Undo,
    Redo,
    Play,
    Check,
    Watch,
    Grid,
    Save,
    Open,
    New,
}

#[derive(Clone, Debug, Deserialize)]
struct ActionInfo {
    action: Action,
    icon: String,
    label: String,
    key: String,
    help: String,
}

/// A button of the toolbar: a tool or an action, by place in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hover {
    Tool(usize),
    Action(usize),
}

type Rgba = (f32, f32, f32, f32);

#[derive(Clone, Debug, Deserialize)]
struct Colors {
    grid_core: Rgba,
    grid_halo: Rgba,
    grid_major_core: Rgba,
    grid_major_halo: Rgba,
    bounds: Rgba,
    cursor_core: Rgba,
    cursor_halo: Rgba,
    preview: Rgba,
    erase: Rgba,
    socket_walk: Rgba,
    socket_drop: Rgba,
    socket_climb: Rgba,
    spawn: Rgba,
    via: Rgba,
    bar: Rgba,
    tool: Rgba,
    tool_chosen: Rgba,
    text: Rgba,
    problem: Rgba,
    ok: Rgba,
    pending: Rgba,
    button: Rgba,
    button_hover: Rgba,
    button_chosen: Rgba,
    button_edge: Rgba,
    button_off: Rgba,
    tooltip: Rgba,
}

#[derive(Clone, Debug, Deserialize)]
struct Texts {
    hint: String,
    playing: String,
    saved: String,
    cant_save: String,
    unsaved: String,
    valid: String,
    problems: String,
    checking: String,
    proven: String,
    not_proven: String,
    pass: String,
    fail: String,
    needs_combat: String,
    combat_quicker: String,
    no_combat_ok: String,
    sticky: String,
    run_check: String,
    watching: String,
    watch_first: String,
    new_sign_title: String,
    new_sign_text: String,
    typing: String,
}

/// Everything in `assets/editor.ron`.
#[derive(Clone, Debug, Deserialize)]
struct EditorUi {
    bar_height: f32,
    text_size: f32,
    zoom_start: f32,
    zoom_min: f32,
    zoom_max: f32,
    zoom_step: f32,
    pan_speed: f32,
    new_screens: (u32, u32),
    enemies: Vec<EnemyKind>,
    surfaces: Vec<SurfaceProperty>,
    arc_thicknesses: Vec<u32>,
    tools: Vec<ToolInfo>,
    actions: Vec<ActionInfo>,
    button: f32,
    icon: f32,
    button_gap: f32,
    group_gap: f32,
    icon_samples: u32,
    tooltip_width: f32,
    colors: Colors,
    grid_major_every: i32,
    cursor_arm: f32,
    cursor_px: u32,
    preview_px: u32,
    layer: i32,
    check_debounce: f32,
    auto_check_native: bool,
    auto_check_web: bool,
    check_lines: usize,
    panel_size: f32,
    band_names: Vec<String>,
    watch_hold: f32,
    texts: Texts,
}

fn color((r, g, b, a): Rgba) -> Color {
    Color::linear_rgba(r, g, b, a)
}

impl EditorUi {
    fn load() -> Self {
        std::fs::read_to_string(PATH)
            .map_err(|e| e.to_string())
            .and_then(|text| ron::from_str(&text).map_err(|e| e.to_string()))
            .unwrap_or_else(|e| {
                warn!("{PATH}: {e}; using the built-in editor screen");
                ron::from_str(BUILT_IN).expect("built-in assets/editor.ron is valid")
            })
    }
}

/// The checker, with the generator's own parameters: the same files the
/// chunk generator reads, or the built-in copies where there is no disk.
fn build_checker() -> Checker {
    let pcg = assets_dir().join("pcg");
    fn load<T: Default>(what: &str, r: Result<T, tarborn_pcg::ChunkError>) -> T {
        r.unwrap_or_else(|e| {
            warn!("{what}: {e}; using the built-in parameters");
            T::default()
        })
    }
    let beats = load("beats.ron", BeatParams::load(&pcg.join("beats.ron")));
    Checker::new(
        load("check.ron", CheckParams::load(&pcg.join("check.ron"))),
        ChunkParams::default(),
        Verifier::new(
            load("verify.ron", VerifyParams::load(&pcg.join("verify.ron"))),
            load("realise.ron", RealiseParams::load(&pcg.join("realise.ron"))),
            Planner::new(
                load("planner.ron", PlannerParams::load(&pcg.join("planner.ron"))),
                beats.clone(),
            ),
            Metrics::new(
                load("metrics.ron", MetricParams::load(&pcg.join("metrics.ron"))),
                beats,
            ),
        ),
    )
}

/// A button held down on the map: where, in metres and in screen pixels.
#[derive(Clone, Copy, Debug)]
struct Drag {
    world: Vec2,
}

#[derive(Resource)]
pub struct EditSession {
    ui: EditorUi,
    editor: Editor,
    tool: Tool,
    /// The tool the clicks so far belong to; switching tools drops them.
    armed: Tool,
    /// The sign being written: its place in the chunk and the words so far
    /// (the title, a line break, then the text).
    typing: Option<(usize, String)>,
    /// The first click of a two-click tool, waiting for its second.
    drag: Option<Drag>,
    erase: Option<Drag>,
    /// Panning: the pointer's pixel position and the camera centre when it began.
    pan: Option<(Vec2, Vec2)>,
    /// Camera centre in metres, and the orthographic scale.
    center: Vec2,
    scale: f32,
    /// The pointer in metres, when it is over the map.
    cursor: Option<Vec2>,
    enemy: usize,
    /// Which property the Surface tool lays, an index into `ui.surfaces`.
    surface: usize,
    /// The arc being placed: the centre, then the start, as clicked.
    arc_pts: Vec<Vec2>,
    arc_flip: bool,
    thickness: usize,
    ceiling: bool,
    socket_kind: SocketKind,
    /// The revision and playtest state the world was last built for.
    built: Option<(u64, bool, u64)>,
    /// Problems with the chunk's data, refreshed on every change.
    problems: Vec<String>,
    status: String,
    /// The file the chunk saves to, as the file list names it; `None` until
    /// a new chunk is first saved.
    file: Option<String>,
    /// The chunk file last opened with Ctrl+O, as the chunk list names it.
    opened: Option<String>,
    grid: bool,
    needs_frame: bool,
    /// A discard was asked for with unsaved changes; asking again confirms.
    confirm: bool,
    pending_tool: Option<Tool>,
    /// Actions asked for with a button, done at the next input pass.
    pending_actions: Vec<Action>,
    /// The toolbar button under the pointer.
    hover: Option<Hover>,
    checker: Arc<Checker>,
    /// The bots' check of the chunk as it stands, route by route.
    check: Option<Checking>,
    /// The revision last seen, and when it changed (seconds).
    seen: u64,
    changed_at: f32,
    check_now: bool,
    /// The route Tar is being watched on, while the bot plays it.
    watch: Option<Watch>,
    watch_serial: u64,
    watch_next: usize,
    was_playtest: bool,
}

/// A route being replayed by the bot.
#[derive(Clone)]
struct Watch {
    from: usize,
    to: usize,
    tape: Tape,
    /// Ticks the bot took to get through.
    ticks: u64,
    serial: u64,
}

/// The bot at the controls: while this holds a tape, the game's tick plays
/// it instead of reading the keys.
#[derive(Resource, Default)]
pub struct BotDrive(pub Option<Drive>);

pub struct Drive {
    tape: Tape,
    tick: u64,
    until: u64,
}

impl Drive {
    /// The next tick's input, or `None` once the tape and its hold are done.
    pub fn intent(&mut self) -> Option<Intent> {
        if self.tick >= self.until {
            return None;
        }
        let intent = self.tape.intent(self.tick);
        self.tick += 1;
        Some(intent)
    }

    pub fn finished(&self) -> bool {
        self.tick >= self.until
    }
}

/// A check in progress: one task per route, and what has come back.
struct Checking {
    revision: u64,
    prepared: Arc<Prepared>,
    pending: Vec<(usize, usize, Task<RouteCheck>)>,
    done: Vec<RouteCheck>,
    total: usize,
}

impl EditSession {
    fn new() -> Self {
        let ui = EditorUi::load();
        let editor = Self::blank(&ui);
        let mut session = Self {
            scale: ui.zoom_start,
            ui,
            editor,
            tool: Tool::Ground,
            armed: Tool::Ground,
            typing: None,
            drag: None,
            erase: None,
            pan: None,
            center: Vec2::ZERO,
            cursor: None,
            enemy: 0,
            surface: 0,
            arc_pts: Vec::new(),
            arc_flip: false,
            thickness: 0,
            ceiling: false,
            socket_kind: SocketKind::Walk,
            built: None,
            problems: Vec::new(),
            status: String::new(),
            file: None,
            opened: None,
            grid: true,
            needs_frame: true,
            confirm: false,
            pending_tool: None,
            pending_actions: Vec::new(),
            hover: None,
            checker: Arc::new(build_checker()),
            check: None,
            seen: 0,
            changed_at: 0.0,
            check_now: false,
            watch: None,
            watch_serial: 0,
            watch_next: 0,
            was_playtest: false,
        };
        session.refresh();
        session
    }

    fn params() -> EditorParams {
        EditorParams::load(std::path::Path::new(PARAMS_PATH)).unwrap_or_else(|e| {
            warn!("{PARAMS_PATH}: {e}; using the built-in editor rules");
            EditorParams::default()
        })
    }

    fn blank(ui: &EditorUi) -> Editor {
        Editor::blank(
            "draft",
            ui.new_screens,
            rooms::screen_size(),
            Self::params(),
            rooms::chunk_params(),
        )
    }

    fn refresh(&mut self) {
        self.problems = self.editor.problems();
    }

    fn step(&self) -> f32 {
        self.editor.step()
    }

    /// The map point under a pixel position.
    fn world_at(&self, pixel: Vec2, window: Vec2) -> Vec2 {
        let offset = (pixel - window * 0.5) * Vec2::new(1.0, -1.0);
        self.center + offset * self.scale / PIXELS_PER_METER
    }

    /// Fits the whole chunk on screen.
    fn frame(&mut self, window: Vec2) {
        let (min, max) = self.editor.chunk.bounds;
        self.center = (min + max) * 0.5;
        let size = (max - min) * PIXELS_PER_METER;
        let room = Vec2::new(window.x, (window.y - self.ui.bar_height * 2.0).max(1.0));
        let fit = (size / room).max_element() * 1.12;
        self.scale = fit.clamp(self.ui.zoom_min, self.ui.zoom_max);
        self.center.y -= self.ui.bar_height * 0.5 * self.scale / PIXELS_PER_METER;
    }

    fn set_editor(&mut self, editor: Editor) {
        self.editor = editor;
        self.built = None;
        self.needs_frame = true;
        self.drag = None;
        self.erase = None;
        self.confirm = false;
        self.refresh();
    }

    /// The arc being placed, as far as the clicks and the pointer define
    /// it: the same feature the last click will add.
    fn arc_of(&self, pointer: Vec2) -> Option<Feature> {
        let [center, start] = self.arc_pts[..] else {
            return None;
        };
        let squares = *self.ui.arc_thicknesses.get(self.thickness)?;
        self.editor
            .arc_feature(center, start, pointer, squares, self.arc_flip)
    }

    /// Applies the keys typed into the sign being written. Returns whether
    /// the typing still owns the keyboard (false once it is finished).
    fn write(&mut self, typed: &mut MessageReader<KeyboardInput>, ctrl: bool) -> bool {
        for event in typed.read() {
            if !event.state.is_pressed() {
                continue;
            }
            let Some((_, words)) = self.typing.as_mut() else {
                break;
            };
            match &event.logical_key {
                Key::Enter if ctrl => {
                    self.finish_typing();
                    return false;
                }
                Key::Enter => words.push('\n'),
                Key::Backspace => {
                    words.pop();
                }
                Key::Space => words.push(' '),
                Key::Character(c) if !ctrl => words.push_str(c),
                _ => {}
            }
        }
        true
    }

    /// Keeps what was typed: the first line is the sign's title, the rest
    /// its words.
    fn finish_typing(&mut self) {
        if let Some((i, words)) = self.typing.take() {
            let (title, text) = words.split_once('\n').unwrap_or((&words, ""));
            self.editor.set_notice(i, title, text);
        }
    }

    /// Starts the bots on every route of the chunk as it is now, one task
    /// per route so each result shows as soon as it is in.
    fn start_check(&mut self) {
        self.check = None;
        let Ok(prepared) = self.checker.prepare(&self.editor.chunk) else {
            return;
        };
        let prepared = Arc::new(prepared);
        let pairs = prepared.pairs(self.checker.verifier.params.all_pairs);
        let pool = AsyncComputeTaskPool::get();
        let pending = pairs
            .iter()
            .map(|&(from, to)| {
                let (checker, prepared) = (self.checker.clone(), prepared.clone());
                let task = pool.spawn(async move { checker.check_route(&prepared, from, to) });
                (from, to, task)
            })
            .collect();
        self.check = Some(Checking {
            revision: self.editor.revision,
            prepared,
            pending,
            total: pairs.len(),
            done: Vec::new(),
        });
    }

    /// Picks the next route the bots passed and sets Tar to play it. False
    /// when there is nothing checked to watch yet.
    fn start_watch(&mut self) -> bool {
        let passed: Vec<(usize, usize, Tape, u64)> = self
            .check_complete()
            .into_iter()
            .flatten()
            .filter_map(|r| match &r.result {
                RouteResult::Passed(p) => {
                    Some((r.from, r.to, p.tape.clone(), p.scores.length as u64))
                }
                _ => None,
            })
            .collect();
        if passed.is_empty() {
            self.status = self.ui.texts.watch_first.clone();
            return false;
        }
        let (from, to, tape, ticks) = passed[self.watch_next % passed.len()].clone();
        self.watch_next += 1;
        self.watch_serial += 1;
        self.status.clear();
        self.watch = Some(Watch {
            from,
            to,
            tape,
            ticks,
            serial: self.watch_serial,
        });
        true
    }

    fn auto_check(&self) -> bool {
        if cfg!(target_arch = "wasm32") {
            self.ui.auto_check_web
        } else {
            self.ui.auto_check_native
        }
    }

    /// Whether the check covers the chunk as it is now, and every route is in.
    fn check_complete(&self) -> Option<&[RouteCheck]> {
        let c = self.check.as_ref()?;
        (c.revision == self.editor.revision && c.pending.is_empty()).then_some(&c.done[..])
    }

    fn save(&mut self) {
        // A chunk the bots have checked keeps what they measured.
        if let Some(done) = self.check_complete() {
            let check = tarborn_pcg::check::Check {
                problems: Vec::new(),
                routes: done.to_vec(),
            };
            let routes = self.checker.with_routes(&self.editor.chunk, &check).routes;
            self.editor.chunk.routes = routes;
        }
        // Over the file it came from, or a new one in the user's folder.
        let path = match &self.file {
            Some(path) => path.clone(),
            None => {
                let id = rooms::next_user_id();
                self.editor.chunk.id.clone_from(&id);
                format!("{}/{id}", rooms::USER_SET)
            }
        };
        match rooms::save_edited(&path, &self.editor.chunk) {
            Ok(()) => {
                self.status = format!("{} {path}", self.ui.texts.saved);
                self.file = Some(path);
                self.editor.saved();
            }
            Err(e) => self.status = format!("{}: {e}", self.ui.texts.cant_save),
        }
    }

    /// What to say when a click found no surface to cover.
    /// The property the Surface tool lays now.
    fn property(&self) -> SurfaceProperty {
        self.ui
            .surfaces
            .get(self.surface)
            .copied()
            .unwrap_or(SurfaceProperty::Spikes)
    }

    fn no_surface(&self) -> String {
        format!(
            "No surface within {} m of the click",
            self.editor.params.pick_radius
        )
    }

    /// Does what a key or a toolbar button asks.
    fn act(&mut self, action: Action, signals: &mut Signals) {
        match action {
            Action::Undo => {
                self.editor.undo();
            }
            Action::Redo => {
                self.editor.redo();
            }
            Action::Play => signals.0.push(Signal::Playtest(true)),
            Action::Check => self.check_now = true,
            Action::Watch => {
                if self.start_watch() {
                    signals.0.push(Signal::Playtest(true));
                }
            }
            Action::Grid => self.grid = !self.grid,
            Action::Save => self.save(),
            Action::Open => self.open_next(),
            Action::New => self.new_chunk(),
        }
    }

    /// Whether an action can do anything just now (the toolbar dims the
    /// ones that can't).
    fn can(&self, action: Action) -> bool {
        match action {
            Action::Undo => self.editor.can_undo(),
            Action::Redo => self.editor.can_redo(),
            _ => true,
        }
    }

    fn new_chunk(&mut self) {
        if self.editor.dirty && !self.confirm {
            self.confirm = true;
            self.status = "Unsaved changes: press again to discard them".into();
            return;
        }
        let editor = Self::blank(&self.ui);
        self.file = None;
        self.opened = None;
        self.set_editor(editor);
        self.status = "New chunk".into();
    }

    fn open_next(&mut self) {
        if self.editor.dirty && !self.confirm {
            self.confirm = true;
            self.status = "Unsaved changes: press again to discard them".into();
            return;
        }
        let files = rooms::editable_files();
        if files.is_empty() {
            return;
        }
        let at = self
            .opened
            .as_ref()
            .and_then(|o| files.iter().position(|f| f == o))
            .map_or(0, |i| i + 1);
        let path = files[at % files.len()].clone();
        match rooms::load_for_editing(&path) {
            Ok(chunk) => {
                let editor = Editor::new(chunk, Self::params(), rooms::chunk_params());
                // Saving writes back over the file it was opened from.
                self.file = Some(path.clone());
                self.opened = Some(path.clone());
                self.set_editor(editor);
                self.status = format!("Opened {path}");
            }
            Err(e) => self.status = e,
        }
    }
}

pub struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_gizmo_group::<EditorGizmos>()
            .insert_resource(EditSession::new())
            .init_resource::<BotDrive>()
            .add_systems(Startup, spawn_ui)
            .add_systems(
                Update,
                (
                    editor_input,
                    editor_sync,
                    editor_check,
                    editor_camera,
                    editor_gizmo_width,
                    editor_draw,
                    update_ui,
                    toolbar_style,
                )
                    .chain()
                    .after(crate::follow_camera),
            );
    }
}

/// Called when the flow opens the editor: the chunk being edited stays,
/// unsaved work included.
pub fn open(session: &mut EditSession) {
    session.built = None;
    session.needs_frame = true;
}

fn editing(flow: &RunFlow) -> bool {
    flow.0.screen == Screen::Editor
}

#[allow(clippy::too_many_arguments)]
fn editor_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    window: Single<&Window>,
    flow: Res<RunFlow>,
    mut signals: ResMut<Signals>,
    mut session: ResMut<EditSession>,
    mut typed: MessageReader<KeyboardInput>,
) {
    if !editing(&flow) {
        return;
    }
    if !flow.0.playtest && session.typing.is_some() {
        let held = keys.any_pressed([
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
        ]);
        if session.write(&mut typed, held) {
            return;
        }
    }
    typed.clear();
    // Keys and toolbar buttons are the same actions.
    let mut acts: Vec<Action> = std::mem::take(&mut session.pending_actions);
    if keys.just_pressed(KeyCode::Tab) {
        acts.push(Action::Play);
    }
    if flow.0.playtest {
        if acts.contains(&Action::Play) {
            signals.0.push(Signal::Playtest(false));
        }
        return;
    }
    let s = &mut *session;
    let size = Vec2::new(window.width(), window.height());
    let ctrl = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let revision = s.editor.revision;

    if let Some(tool) = s.pending_tool.take() {
        s.tool = tool;
    }
    if s.armed != s.tool {
        s.finish_typing();
        s.armed = s.tool;
        s.drag = None;
        s.erase = None;
        s.arc_pts.clear();
    }
    if ctrl {
        if keys.just_pressed(KeyCode::KeyZ) {
            acts.push(if shift { Action::Redo } else { Action::Undo });
        }
        if keys.just_pressed(KeyCode::KeyY) {
            acts.push(Action::Redo);
        }
        if keys.just_pressed(KeyCode::KeyS) {
            acts.push(Action::Save);
        }
        if keys.just_pressed(KeyCode::KeyN) {
            acts.push(Action::New);
        }
        if keys.just_pressed(KeyCode::KeyO) {
            acts.push(Action::Open);
        }
    } else {
        let digits = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ];
        for (i, key) in digits.into_iter().enumerate() {
            if keys.just_pressed(key)
                && let Some(info) = s.ui.tools.get(i)
            {
                s.tool = info.tool;
                s.arc_pts.clear();
            }
        }
        if keys.just_pressed(KeyCode::KeyG) {
            acts.push(Action::Grid);
        }
        if keys.just_pressed(KeyCode::KeyV) {
            acts.push(Action::Check);
        }
        if keys.just_pressed(KeyCode::KeyB) {
            acts.push(Action::Watch);
        }
        if keys.just_pressed(KeyCode::KeyC) {
            s.ceiling = !s.ceiling;
            s.arc_flip = !s.arc_flip;
        }
        if keys.just_pressed(KeyCode::KeyT) {
            s.thickness = (s.thickness + 1) % s.ui.arc_thicknesses.len().max(1);
        }
        if keys.just_pressed(KeyCode::KeyK) {
            s.socket_kind = match s.socket_kind {
                SocketKind::Walk => SocketKind::Drop,
                SocketKind::Drop => SocketKind::Climb,
                SocketKind::Climb => SocketKind::Walk,
            };
        }
        let cycle = |i: usize, len: usize, back: bool| {
            let len = len.max(1);
            if back {
                (i + len - 1) % len
            } else {
                (i + 1) % len
            }
        };
        for (key, back) in [(KeyCode::BracketLeft, true), (KeyCode::BracketRight, false)] {
            if keys.just_pressed(key) && s.tool == Tool::Enemy {
                s.enemy = cycle(s.enemy, s.ui.enemies.len(), back);
            }
            if keys.just_pressed(key) && s.tool == Tool::Surface {
                s.surface = cycle(s.surface, s.ui.surfaces.len(), back);
            }
        }
        if keys.just_pressed(KeyCode::KeyF) || keys.just_pressed(KeyCode::Home) {
            s.frame(size);
        }
    }
    for act in acts {
        s.act(act, &mut signals);
    }
    // Arrow keys pan.
    let mut pan = Vec2::ZERO;
    for (key, dir) in [
        (KeyCode::ArrowLeft, Vec2::NEG_X),
        (KeyCode::ArrowRight, Vec2::X),
        (KeyCode::ArrowUp, Vec2::Y),
        (KeyCode::ArrowDown, Vec2::NEG_Y),
    ] {
        if keys.pressed(key) {
            pan += dir;
        }
    }
    s.center += pan * s.ui.pan_speed * s.scale * time.delta_secs();

    // The pointer.
    let Some(pixel) = window.cursor_position() else {
        s.cursor = None;
        return;
    };
    let over_bar = pixel.y > size.y - s.ui.bar_height || s.hover.is_some();
    let world = s.world_at(pixel, size);
    s.cursor = (!over_bar).then_some(world);

    // Zoom about the pointer.
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    if lines != 0.0 && !over_bar {
        let before = s.scale;
        s.scale = (s.scale * (1.0 - s.ui.zoom_step * lines)).clamp(s.ui.zoom_min, s.ui.zoom_max);
        let offset = (pixel - size * 0.5) * Vec2::new(1.0, -1.0);
        s.center += offset * (before - s.scale) / PIXELS_PER_METER;
    }

    // Panning: middle button, or Space and the left button.
    let panning = mouse.pressed(MouseButton::Middle)
        || (mouse.pressed(MouseButton::Left) && keys.pressed(KeyCode::Space));
    if panning {
        let (from, center) = *s.pan.get_or_insert((pixel, s.center));
        let delta = (pixel - from) * Vec2::new(-1.0, 1.0) * s.scale / PIXELS_PER_METER;
        s.center = center + delta;
        s.drag = None;
        return;
    }
    s.pan = None;

    if over_bar && !mouse.pressed(MouseButton::Left) {
        s.drag = None;
    }
    // Left button: the current tool. Every tool works by clicks: one for a
    // thing, two for a box, a ramp, an opening or a stretch of spikes, three
    // for an arc.
    if mouse.just_pressed(MouseButton::Left) && !over_bar {
        s.finish_typing();
        let first = s.drag.take();
        match (s.tool, first) {
            (Tool::Enemy, _) => {
                let kind =
                    s.ui.enemies
                        .get(s.enemy)
                        .copied()
                        .unwrap_or(EnemyKind::Grub);
                s.editor
                    .add_enemy(kind, world, if shift { -1.0 } else { 1.0 });
            }
            (Tool::Spawn, _) => {
                s.editor.set_spawn(world);
            }
            (Tool::Sign, _) => {
                let found = match s.editor.pick(world) {
                    Some(tarborn_pcg::editor::Picked::Notice(i)) => Some(i),
                    _ => None,
                };
                let i = found.or_else(|| {
                    let (title, text) = (&s.ui.texts.new_sign_title, &s.ui.texts.new_sign_text);
                    s.editor.add_notice(world, &title.clone(), &text.clone())
                });
                if let Some(i) = i {
                    let n = &s.editor.chunk.notices[i];
                    s.typing = Some((i, format!("{}\n{}", n.title, n.text)));
                }
            }
            (Tool::Arc, _) => {
                if s.arc_pts.len() < 2 {
                    s.arc_pts.push(world);
                } else {
                    let squares = s.ui.arc_thicknesses.get(s.thickness).copied().unwrap_or(0);
                    let (start, flip) = (s.arc_pts[1], s.arc_flip);
                    let center = s.arc_pts[0];
                    s.editor.add_arc_points(center, start, world, squares, flip);
                    s.arc_pts.clear();
                }
            }
            // Spikes, oil, cushions: one click covers the whole surface;
            // Shift-click, then click, covers just the stretch between.
            (Tool::Surface, None) if shift => s.drag = Some(Drag { world }),
            (Tool::Surface, None) => {
                if !s.editor.add_surface(s.property(), world, None) {
                    s.status = s.no_surface();
                }
            }
            (Tool::Surface, Some(a)) => {
                if !s.editor.add_surface(s.property(), a.world, Some(world)) {
                    s.status = s.no_surface();
                }
            }
            (_, None) => s.drag = Some(Drag { world }),
            (Tool::Ground, Some(a)) => {
                s.editor.paint_box(a.world, world);
            }
            (Tool::Slope, Some(a)) => {
                let hang = if s.ceiling {
                    Hang::Ceiling
                } else {
                    Hang::Floor
                };
                s.editor.add_slope(a.world, world, hang);
            }
            (Tool::Socket, Some(a)) => {
                let kind = s.socket_kind;
                s.editor.add_socket(a.world, world, kind);
            }
        }
    }
    // Right button, the same way: click removes what is under the pointer,
    // or marks one corner of a box to cut away, and a second click cuts it.
    // A right click while something is half placed calls that off instead.
    if mouse.just_pressed(MouseButton::Right) && !over_bar {
        if !s.arc_pts.is_empty() || s.drag.is_some() {
            s.arc_pts.clear();
            s.drag = None;
        } else if let Some(first) = s.erase.take() {
            s.editor.erase_box(first.world, world);
        } else if !s.editor.delete_at(world) {
            s.erase = Some(Drag { world });
        }
    }
    if keys.just_pressed(KeyCode::Delete)
        && let Some(p) = s.cursor
    {
        s.editor.delete_at(p);
    }
    if s.editor.revision != revision {
        s.confirm = false;
    }
}

/// Keeps the simulation world in step with the chunk, and the playtest with
/// the flow.
fn editor_sync(
    flow: Res<RunFlow>,
    window: Single<&Window>,
    mut session: ResMut<EditSession>,
    mut game: ResMut<Game>,
    mut drive: ResMut<BotDrive>,
    mut signals: ResMut<Signals>,
) {
    if !editing(&flow) {
        return;
    }
    let s = &mut *session;
    if s.needs_frame {
        s.needs_frame = false;
        s.frame(Vec2::new(window.width(), window.height()));
    }
    let playtest = flow.0.playtest;
    // The flow takes a frame to start a playtest after B asks for one, so
    // the bot is let go only when a playtest has just ended.
    if !playtest && s.was_playtest {
        s.watch = None;
        drive.0 = None;
    }
    s.was_playtest = playtest;
    let watching = s.watch.is_some();
    // The bot's run is over: back to editing.
    if playtest
        && game.room == Room::Edit
        && watching
        && drive.0.as_ref().is_some_and(Drive::finished)
    {
        signals.0.push(Signal::Playtest(false));
    }
    let serial = s.watch.as_ref().map_or(0, |w| w.serial);
    let now = (s.editor.revision, playtest, serial);
    if s.built == Some(now) {
        return;
    }
    s.built = Some(now);
    s.refresh();
    // Watching Tar: the chunk with its stubs, from where the route starts,
    // exactly as the bots played it.
    let watched = s
        .watch
        .clone()
        .zip(s.check.as_ref().map(|c| c.prepared.clone()));
    let sim = if let (true, Some((w, prepared))) = (playtest, watched) {
        drive.0 = Some(Drive {
            tape: w.tape,
            tick: 0,
            until: w.ticks + (s.ui.watch_hold * tarborn_sim::TICKS_PER_SECOND) as u64,
        });
        s.checker.start(&prepared, w.from)
    } else if playtest {
        drive.0 = None;
        s.editor.chunk.sealed(flow.0.params.seal_thickness).sim()
    } else {
        s.editor.chunk.sim()
    };
    let notices = s
        .editor
        .chunk
        .notices
        .iter()
        .enumerate()
        .map(|(i, n)| (i + 1, n.clone()))
        .collect();
    let exit = rooms::Exit {
        doors: Vec::new(),
        signs: Vec::new(),
        notices,
    };
    *game = Game::with(Room::Edit, sim, Some(exit));
}

/// Runs the bots on the chunk: automatically a moment after the last edit
/// where the machine can spare a thread, or on V where it can't (the browser
/// has one thread, and the bots take seconds).
fn editor_check(time: Res<Time>, flow: Res<RunFlow>, mut session: ResMut<EditSession>) {
    if !editing(&flow) {
        return;
    }
    let s = &mut *session;
    let now = time.elapsed_secs();
    if s.editor.revision != s.seen {
        s.seen = s.editor.revision;
        s.changed_at = now;
        // What was measured describes the chunk as it was.
        s.check = None;
    }
    if let Some(check) = &mut s.check {
        let mut i = 0;
        while i < check.pending.len() {
            if let Some(result) = block_on(poll_once(&mut check.pending[i].2)) {
                drop(check.pending.remove(i));
                check.done.push(result);
            } else {
                i += 1;
            }
        }
        if check.pending.is_empty() && check.done.len() == check.total {
            check.done.sort_by_key(|r| (r.from, r.to));
            let mut done = std::mem::take(&mut check.done);
            s.checker.fill_novelty(&mut done);
            check.done = done;
        }
    }
    let settled = now - s.changed_at >= s.ui.check_debounce;
    let force = s.check_now;
    let wanted = force || (s.auto_check() && settled);
    if wanted && (s.check.is_none() || force) && s.problems.is_empty() && !flow.0.playtest {
        s.start_check();
    }
    s.check_now = false;
}

/// While editing, the camera is ours; in a playtest it follows the blob.
fn editor_camera(
    flow: Res<RunFlow>,
    session: Res<EditSession>,
    camera: Single<(&mut Transform, &mut Projection), With<Camera2d>>,
) {
    if !editing(&flow) || flow.0.playtest {
        return;
    }
    let (mut transform, mut projection) = camera.into_inner();
    if let Projection::Orthographic(ortho) = &mut *projection {
        ortho.scale = session.scale;
    }
    transform.translation = (session.center * PIXELS_PER_METER).extend(transform.translation.z);
    transform.rotation = Quat::IDENTITY;
}

fn px(p: Vec2) -> Vec2 {
    p * PIXELS_PER_METER
}

/// A line `width` pixels wide with a one pixel halo either side, drawn halo
/// first so the core stays on top. `px` is one screen pixel in the units of
/// the points.
fn haloed(
    gizmos: &mut Gizmos<EditorGizmos>,
    a: Vec2,
    b: Vec2,
    (core, halo_color): (Rgba, Rgba),
    px: f32,
    width: u32,
) {
    let across = (b - a).normalize_or_zero().perp() * px;
    let n = width.max(1) as f32;
    let halo = n * 0.5 + 0.5;
    for side in [halo, -halo] {
        gizmos.line_2d(a + across * side, b + across * side, color(halo_color));
    }
    for k in 0..width.max(1) {
        let side = k as f32 - (n - 1.0) * 0.5;
        gizmos.line_2d(a + across * side, b + across * side, color(core));
    }
}

/// How the editor draws what it adds to the map: a core `width` pixels wide
/// with a one pixel halo of a contrasting colour all round it, so it reads on
/// pale ground and on dark. `unit` is one screen pixel in the units of the
/// points.
#[derive(Clone, Copy)]
struct Pen {
    core: Color,
    halo: Color,
    unit: f32,
    width: u32,
}

impl Pen {
    fn new((core, halo): (Rgba, Rgba), unit: f32, width: u32) -> Self {
        Self {
            core: color(core),
            halo: color(halo),
            unit,
            width: width.max(1),
        }
    }

    /// The same pen in another core colour.
    fn with_core(self, core: Rgba) -> Self {
        Self {
            core: color(core),
            ..self
        }
    }

    /// A line through `points` (not closed).
    fn strip(&self, gizmos: &mut Gizmos<EditorGizmos>, points: &[Vec2]) {
        let spread = (self.width as f32 - 1.0) * 0.5 * self.unit;
        let edge = (self.width as f32 - 1.0) * 0.5;
        // Two rings a half pixel apart, so the halo is a full pixel wide
        // however the lines fall on the screen's pixels.
        for ring in [edge + 1.0, edge + 1.5] {
            for k in 0..8 {
                let d = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4) * ring * self.unit;
                gizmos.linestrip_2d(points.iter().map(|p| *p + d), self.halo);
            }
        }
        let mut offsets = vec![Vec2::ZERO];
        if spread > 0.0 {
            offsets.extend([Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].map(|d| d * spread));
        }
        for d in offsets {
            gizmos.linestrip_2d(points.iter().map(|p| *p + d), self.core);
        }
    }

    fn line(&self, gizmos: &mut Gizmos<EditorGizmos>, a: Vec2, b: Vec2) {
        self.strip(gizmos, &[a, b]);
    }

    /// A closed outline.
    fn closed(&self, gizmos: &mut Gizmos<EditorGizmos>, points: &[Vec2]) {
        if let Some(first) = points.first() {
            let mut all = points.to_vec();
            all.push(*first);
            self.strip(gizmos, &all);
        }
    }

    /// A circle of `radius` round `at`.
    fn ring(&self, gizmos: &mut Gizmos<EditorGizmos>, at: Vec2, radius: f32) {
        let points: Vec<Vec2> = (0..16)
            .map(|k| at + Vec2::from_angle(k as f32 * std::f32::consts::TAU / 16.0) * radius)
            .collect();
        self.closed(gizmos, &points);
    }
}

/// An outline of metre-space vertices.
fn outline(gizmos: &mut Gizmos<EditorGizmos>, vertices: &[Vec2], pen: &Pen) {
    let points: Vec<Vec2> = vertices.iter().map(|v| px(*v)).collect();
    pen.closed(gizmos, &points);
}

/// A shape's outline as a polygon, its arcs drawn within `tolerance` of true.
fn shape_vertices(shape: &Shape, tolerance: f32) -> Vec<Vec2> {
    shape.solid().outline(tolerance)
}

/// A solid's outline as a polygon, its arcs drawn within `tolerance` of true.
fn solid_outline(solid: &tarborn_sim::Solid, tolerance: f32) -> Vec<Vec2> {
    solid.outline(tolerance)
}

fn editor_draw(
    flow: Res<RunFlow>,
    session: Res<EditSession>,
    window: Single<&Window>,
    mut gizmos: Gizmos<EditorGizmos>,
) {
    if !editing(&flow) || flow.0.playtest {
        return;
    }
    let s = &*session;
    let c = &s.ui.colors;
    let chunk = &s.editor.chunk;
    let (min, max) = chunk.bounds;
    let size = Vec2::new(window.width(), window.height());
    let step = s.step();

    // The grid, over the part of the map on screen, and only while its
    // lines are far enough apart to read.
    let pixels_per_cell = step * PIXELS_PER_METER / s.scale;
    if s.grid && pixels_per_cell >= 5.0 {
        let lo = s.world_at(Vec2::new(0.0, size.y), size).max(min);
        let hi = s.world_at(Vec2::new(size.x, 0.0), size).min(max);
        let (i0, i1) = ((lo.x / step).ceil() as i32, (hi.x / step).floor() as i32);
        let (j0, j1) = ((lo.y / step).ceil() as i32, (hi.y / step).floor() as i32);
        let major = s.ui.grid_major_every.max(1);
        let halo = s.scale;
        let ink = |major: bool| {
            if major {
                (c.grid_major_core, c.grid_major_halo)
            } else {
                (c.grid_core, c.grid_halo)
            }
        };
        // The thin lines first, then the strong ones over them, so a halo
        // never cuts across a stronger line.
        for pass in [false, true] {
            for i in i0..=i1 {
                if (i % major == 0) == pass {
                    let x = i as f32 * step;
                    haloed(
                        &mut gizmos,
                        px(Vec2::new(x, lo.y)),
                        px(Vec2::new(x, hi.y)),
                        ink(pass),
                        halo,
                        1,
                    );
                }
            }
            for j in j0..=j1 {
                if (j % major == 0) == pass {
                    let y = j as f32 * step;
                    haloed(
                        &mut gizmos,
                        px(Vec2::new(lo.x, y)),
                        px(Vec2::new(hi.x, y)),
                        ink(pass),
                        halo,
                        1,
                    );
                }
            }
        }
    }
    outline(
        &mut gizmos,
        &[min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)],
        &Pen::new((c.bounds, c.cursor_halo), s.scale, 1),
    );

    // Openings: a bar across each socket with an arrow into the chunk.
    for socket in &chunk.sockets {
        let (a, b) = socket.ends(chunk.bounds);
        let col = color(match socket.kind {
            SocketKind::Walk => c.socket_walk,
            SocketKind::Drop => c.socket_drop,
            SocketKind::Climb => c.socket_climb,
        });
        let inward = socket.inward();
        for k in 0..3 {
            let o = inward * (k as f32 * 0.06);
            gizmos.line_2d(px(a + o), px(b + o), col);
        }
        let mid = (a + b) * 0.5;
        let tip = mid + inward * 1.0;
        let side = inward.perp() * 0.35;
        gizmos.linestrip_2d([mid - side, tip, mid + side].map(px), col);
    }
    // Where Tar starts.
    if let Some(p) = chunk.spawn {
        let col = color(c.spawn);
        gizmos.circle_2d(px(p), 0.5 * PIXELS_PER_METER, col);
        gizmos.line_2d(px(p - Vec2::X * 0.3), px(p + Vec2::X * 0.3), col);
        gizmos.line_2d(px(p - Vec2::Y * 0.3), px(p + Vec2::Y * 0.3), col);
    }
    for via in &chunk.via {
        gizmos.circle_2d(px(via.at), 0.25 * PIXELS_PER_METER, color(c.via));
    }

    let Some(world) = s.cursor else { return };
    // What a right click would remove, shown before it happens.
    if s.drag.is_none() && s.erase.is_none() {
        let faint = Pen::new(
            (
                (c.erase.0, c.erase.1, c.erase.2, c.erase.3 * 0.6),
                c.cursor_halo,
            ),
            s.scale,
            s.ui.preview_px,
        );
        match s.editor.pick(world) {
            Some(tarborn_pcg::editor::Picked::Feature(i)) => {
                for (_, shape) in s
                    .editor
                    .built
                    .solids
                    .iter()
                    .chain(&s.editor.built.hazards)
                    .filter(|(f, _)| *f == i)
                {
                    outline(
                        &mut gizmos,
                        &shape_vertices(shape, s.editor.chunk_params.arc_tolerance),
                        &faint,
                    );
                }
                for (_, _, shape) in s.editor.built.coats.iter().filter(|(f, ..)| *f == i) {
                    outline(
                        &mut gizmos,
                        &shape_vertices(shape, s.editor.chunk_params.arc_tolerance),
                        &faint,
                    );
                }
            }
            Some(tarborn_pcg::editor::Picked::Enemy(i)) => {
                faint.ring(&mut gizmos, px(chunk.enemies[i].at), 0.6 * PIXELS_PER_METER);
            }
            _ => {}
        }
    }
    // The cursor cross, snapped: a bright core with a thin dark halo, so it
    // reads on pale ground and on dark.
    let at = s.editor.snap(world);
    let arm = s.ui.cursor_arm;
    let cursor = Pen::new((c.cursor_core, c.cursor_halo), s.scale, s.ui.cursor_px);
    for (da, db) in [(Vec2::X, -Vec2::X), (Vec2::Y, -Vec2::Y)] {
        cursor.line(&mut gizmos, px(at + da * arm), px(at + db * arm));
    }

    // Previews of the drag in progress.
    let preview = Pen::new((c.preview, c.cursor_halo), s.scale, s.ui.preview_px);
    let erase = preview.with_core(c.erase);
    let boxed = |gizmos: &mut Gizmos<EditorGizmos>, lo: Vec2, hi: Vec2, col: &Pen| {
        outline(
            gizmos,
            &[lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)],
            col,
        );
    };
    if s.tool == Tool::Arc
        && let Some(&center) = s.arc_pts.first()
    {
        let center = s.editor.snap(center);
        preview.ring(&mut gizmos, px(center), 0.15 * PIXELS_PER_METER);
        match s.arc_pts.get(1) {
            None => {
                preview.line(&mut gizmos, px(center), px(world));
            }
            Some(&start) => {
                preview.line(&mut gizmos, px(center), px(start));
                if let Some(arc) = s.arc_of(world) {
                    for solid in arc.ground(&s.editor.chunk_params) {
                        let tolerance = s.editor.chunk_params.arc_tolerance;
                        outline(&mut gizmos, &solid_outline(&solid, tolerance), &preview);
                    }
                }
            }
        }
    }
    // Spikes: the surface they would cover, lit before the click.
    if s.tool == Tool::Surface && s.drag.is_none() {
        let tolerance = s.editor.chunk_params.arc_tolerance;
        for edge in s.editor.surface_at(world).unwrap_or_default() {
            let points: Vec<Vec2> = edge
                .flatten(tolerance)
                .into_iter()
                .chain([edge.to()])
                .collect();
            for w in points.windows(2) {
                preview.line(&mut gizmos, px(w[0]), px(w[1]));
            }
        }
    }
    if let Some(drag) = s.drag {
        match s.tool {
            Tool::Ground => {
                boxed(&mut gizmos, s.editor.snap(drag.world), at, &preview);
            }
            Tool::Surface => {
                preview.line(&mut gizmos, px(drag.world), px(world));
            }
            Tool::Slope => {
                let (a, b) = (s.editor.snap(drag.world), at);
                if a.x != b.x && a.y != b.y {
                    let (lo, hi) = if a.y < b.y { (a, b) } else { (b, a) };
                    let ramp = Feature::Ramp {
                        from: lo,
                        to: hi,
                        base: if s.ceiling { hi.y } else { lo.y },
                    };
                    for solid in ramp.ground(&s.editor.chunk_params) {
                        let tolerance = s.editor.chunk_params.arc_tolerance;
                        outline(&mut gizmos, &solid_outline(&solid, tolerance), &preview);
                    }
                }
            }
            Tool::Socket => {
                preview.line(&mut gizmos, px(drag.world), px(world));
            }
            _ => {}
        }
    }
    if let Some(drag) = s.erase {
        boxed(&mut gizmos, s.editor.snap(drag.world), at, &erase);
    }
}

#[derive(Component)]
struct Bar;

#[derive(Component)]
struct ToolbarButton(Hover);

#[derive(Component)]
struct ButtonIcon(Hover);

#[derive(Component)]
struct TooltipFor(Hover);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Label {
    Status,
    Help,
    Hint,
    /// The words of the sign being written, or of the one under the pointer.
    Words,
}

/// A gizmo line is one physical pixel wide by default; the editor's pens count
/// in logical pixels, so one stroke is as many physical pixels as the screen
/// has per logical one. Thicker lines are drawn side by side.
fn editor_gizmo_width(window: Single<&Window>, mut store: ResMut<GizmoConfigStore>) {
    store.config_mut::<EditorGizmos>().0.line.width = window.scale_factor();
}

fn spawn_ui(mut commands: Commands, session: Res<EditSession>, mut images: ResMut<Assets<Image>>) {
    let ui = &session.ui;
    let font = |size: f32| TextFont {
        font_size: bevy::text::FontSize::Px(size),
        ..default()
    };
    commands
        .spawn((
            Bar,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(0.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Px(ui.bar_height),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                column_gap: Val::Px(ui.button_gap),
                ..default()
            },
            BackgroundColor(color(ui.colors.bar)),
            GlobalZIndex(ui.layer),
            Visibility::Hidden,
        ))
        .with_children(|bar| {
            let icons: toolbar::Icons = ron::from_str(include_str!("../assets/editor_icons.ron"))
                .expect("editor_icons.ron");
            let mut make = |bar: &mut ChildSpawnerCommands,
                            which: Hover,
                            icon: &str,
                            badge: String,
                            tip: String| {
                let shapes = icons.0.get(icon).cloned().unwrap_or_default();
                let handle =
                    images.add(toolbar::image(&shapes, ui.icon as u32 * 2, ui.icon_samples));
                bar.spawn((
                    ToolbarButton(which),
                    Node {
                        width: Val::Px(ui.button),
                        height: Val::Px(ui.button),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(color(ui.colors.button)),
                    BorderColor::all(color(ui.colors.button_edge)),
                ))
                .with_children(|b| {
                    b.spawn((
                        ButtonIcon(which),
                        ImageNode::new(handle).with_color(color(ui.colors.tool)),
                        Node {
                            width: Val::Px(ui.icon),
                            height: Val::Px(ui.icon),
                            ..default()
                        },
                    ));
                    b.spawn((
                        Text::new(badge),
                        font(ui.text_size * 0.6),
                        TextColor(color(ui.colors.tool)),
                        Node {
                            position_type: PositionType::Absolute,
                            top: Val::Px(1.0),
                            left: Val::Px(4.0),
                            ..default()
                        },
                    ));
                    b.spawn((
                        TooltipFor(which),
                        Text::new(tip),
                        font(ui.text_size * 0.85),
                        TextColor(color(ui.colors.text)),
                        BackgroundColor(color(ui.colors.tooltip)),
                        BorderColor::all(color(ui.colors.button_edge)),
                        Node {
                            position_type: PositionType::Absolute,
                            bottom: Val::Px(ui.button + 10.0),
                            width: Val::Px(ui.tooltip_width),
                            padding: UiRect::all(Val::Px(8.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(6.0)),
                            ..default()
                        },
                        GlobalZIndex(ui.layer + 1),
                        Visibility::Hidden,
                    ));
                })
                .observe(move |_: On<PointerOver>, mut s: ResMut<EditSession>| {
                    s.hover = Some(which)
                })
                .observe(move |_: On<PointerOut>, mut s: ResMut<EditSession>| {
                    if s.hover == Some(which) {
                        s.hover = None;
                    }
                })
                .observe(
                    move |_: On<PointerClick>, mut s: ResMut<EditSession>| match which {
                        Hover::Tool(i) => s.pending_tool = s.ui.tools.get(i).map(|t| t.tool),
                        Hover::Action(i) => {
                            if let Some(a) = s.ui.actions.get(i).map(|a| a.action) {
                                s.pending_actions.push(a);
                            }
                        }
                    },
                );
            };
            for (i, info) in ui.tools.iter().enumerate() {
                let key = (i + 1).to_string();
                let tip = format!("{}   [{key}]\n{}", info.label, info.help);
                make(bar, Hover::Tool(i), &info.icon, key, tip);
            }
            bar.spawn(Node {
                width: Val::Px(ui.group_gap - ui.button_gap * 2.0),
                ..default()
            });
            for (i, info) in ui.actions.iter().enumerate() {
                let tip = format!("{}   [{}]\n{}", info.label, info.key, info.help);
                make(bar, Hover::Action(i), &info.icon, String::new(), tip);
            }
        });
    // Status top-left, the tool's help above the bar, the key hint top-right.
    let label = |commands: &mut Commands, label: Label, node: Node, size: f32| {
        commands.spawn((
            label,
            Text::new(""),
            font(size),
            TextColor(color(ui.colors.text)),
            node,
            GlobalZIndex(60),
            Visibility::Hidden,
        ));
    };
    let pad = Val::Px(ui.text_size);
    label(
        &mut commands,
        Label::Status,
        Node {
            position_type: PositionType::Absolute,
            top: pad,
            left: pad,
            ..default()
        },
        ui.text_size,
    );
    label(
        &mut commands,
        Label::Hint,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(ui.text_size * 2.4),
            left: pad,
            ..default()
        },
        ui.text_size * 0.75,
    );
    label(
        &mut commands,
        Label::Words,
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(ui.bar_height + 8.0 + ui.text_size * 1.6),
            left: pad,
            ..default()
        },
        ui.text_size,
    );
    label(
        &mut commands,
        Label::Help,
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(ui.bar_height + 8.0),
            left: pad,
            ..default()
        },
        ui.text_size * 0.9,
    );
    // The bots' verdict on each route, top left.
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            // Under the status and hint lines.
            top: Val::Px(ui.text_size * 3.6),
            left: pad,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            row_gap: Val::Px(3.0),
            ..default()
        })
        .with_children(|panel| {
            for i in 0..ui.check_lines {
                panel.spawn((
                    CheckLine(i),
                    Text::new(""),
                    font(ui.panel_size),
                    TextColor(color(ui.colors.text)),
                    GlobalZIndex(60),
                    Visibility::Hidden,
                ));
            }
        });
}

#[derive(Component)]
struct CheckLine(usize);

/// The sockets' names for the panel: the side, numbered when a side has
/// more than one.
fn socket_names(chunk: &Chunk) -> Vec<String> {
    chunk
        .sockets
        .iter()
        .enumerate()
        .map(|(i, socket)| {
            let same = chunk
                .sockets
                .iter()
                .filter(|o| o.side == socket.side)
                .count();
            let before = chunk.sockets[..i]
                .iter()
                .filter(|o| o.side == socket.side)
                .count();
            if same > 1 {
                format!("{:?} {}", socket.side, before + 1)
            } else {
                format!("{:?}", socket.side)
            }
        })
        .collect()
}

/// One route's line in the panel: its words, and whether it passed.
fn route_line(ui: &EditorUi, names: &[String], r: &RouteCheck) -> (String, bool) {
    let t = &ui.texts;
    let name = |i: usize| names.get(i).cloned().unwrap_or_default();
    let head = format!("{} > {}", name(r.from), name(r.to));
    match &r.result {
        RouteResult::Passed(p) => {
            let band = ui
                .band_names
                .get(p.band)
                .cloned()
                .unwrap_or_else(|| p.band.to_string());
            let combat = match p.pacifist {
                Pacifist::Blocked => t.needs_combat.clone(),
                Pacifist::Through { .. } if p.combat_wins => t.combat_quicker.clone(),
                Pacifist::Through { .. } => t.no_combat_ok.clone(),
            };
            let sticky = if p.sticky {
                format!("  {}", t.sticky)
            } else {
                String::new()
            };
            (
                format!(
                    "{head}  {}  {band}  {:.1} s  variety {:.1}  moves {}  timing {:.2}  novel {:.2}  {combat}{sticky}",
                    t.pass,
                    p.scores.length / tarborn_sim::TICKS_PER_SECOND,
                    p.scores.diversity,
                    p.scores.complexity,
                    p.scores.difficulty,
                    p.scores.novelty,
                ),
                true,
            )
        }
        RouteResult::Failed { closest, .. } => {
            (format!("{head}  {}  {:.1} m short", t.fail, closest), false)
        }
    }
}

#[allow(clippy::type_complexity)]
fn update_ui(
    flow: Res<RunFlow>,
    session: Res<EditSession>,
    mut bar: Query<&mut Visibility, (With<Bar>, Without<Label>)>,
    mut labels: Query<
        (&Label, &mut Text, &mut TextColor, &mut Visibility),
        (Without<Bar>, Without<CheckLine>, Without<TooltipFor>),
    >,
    mut lines: Query<
        (&CheckLine, &mut Text, &mut TextColor, &mut Visibility),
        (Without<Label>, Without<Bar>),
    >,
) {
    let on = editing(&flow);
    let shown = if on {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut v in &mut bar {
        v.set_if_neq(shown);
    }
    let s = &*session;
    let c = &s.ui.colors;
    let t = &s.ui.texts;
    let playtest = flow.0.playtest;
    for (label, mut text, mut tint, mut v) in &mut labels {
        v.set_if_neq(shown);
        if !on {
            continue;
        }
        let (new, col) = match label {
            Label::Status => {
                let name = s.file.clone().unwrap_or_else(|| s.editor.chunk.id.clone());
                let dirty = if s.editor.dirty {
                    format!("  ({})", t.unsaved)
                } else {
                    String::new()
                };
                let (check, col) = if s.problems.is_empty() {
                    (t.valid.clone(), c.ok)
                } else {
                    (
                        format!("{} {}: {}", s.problems.len(), t.problems, s.problems[0]),
                        c.problem,
                    )
                };
                let check = match &s.check {
                    _ if !s.problems.is_empty() => check,
                    Some(c) if c.revision == s.editor.revision && c.pending.is_empty() => {
                        let proven = c.done.iter().all(|r| r.passed()) && !c.done.is_empty();
                        format!(
                            "{check}   {}",
                            if proven { &t.proven } else { &t.not_proven }
                        )
                    }
                    Some(c) => format!("{check}   {} {}/{}", t.checking, c.done.len(), c.total),
                    None => format!("{check}   {}", t.run_check),
                };
                let say = if s.status.is_empty() {
                    String::new()
                } else {
                    format!("   {}", s.status)
                };
                (format!("{name}{dirty}   {check}{say}"), col)
            }
            Label::Hint => (
                if let Some(w) = &s.watch {
                    let names = socket_names(&s.editor.chunk);
                    let name = |i: usize| names.get(i).cloned().unwrap_or_default();
                    t.watching
                        .replace("{route}", &format!("{} > {}", name(w.from), name(w.to)))
                } else if playtest {
                    t.playing.clone()
                } else {
                    t.hint.clone()
                },
                c.tool,
            ),
            Label::Words => (
                match (&s.typing, s.cursor.and_then(|p| s.editor.pick(p))) {
                    _ if playtest => String::new(),
                    (Some((_, words)), _) => format!("{words}|\n({})", t.typing),
                    (None, Some(tarborn_pcg::editor::Picked::Notice(i))) => {
                        let n = &s.editor.chunk.notices[i];
                        format!("{}\n{}", n.title, n.text)
                    }
                    _ => String::new(),
                },
                c.text,
            ),
            Label::Help => (
                if playtest {
                    String::new()
                } else {
                    s.ui.tools
                        .iter()
                        .find(|i| i.tool == s.tool)
                        .map(|i| {
                            let state = tool_state(s);
                            let state = if state.is_empty() {
                                String::new()
                            } else {
                                format!(" ({state})")
                            };
                            format!("{}{state}: {}", i.label, i.help)
                        })
                        .unwrap_or_default()
                },
                c.text,
            ),
        };
        if text.0 != new {
            text.0 = new;
        }
        tint.set_if_neq(TextColor(color(col)));
    }
    // The bots' lines: routes in, and "checking" for the ones still running.
    let names = socket_names(&s.editor.chunk);
    let rows: Vec<(String, Rgba)> = match &s.check {
        Some(ck) if ck.revision == s.editor.revision => {
            let mut rows: Vec<(String, Rgba)> = ck
                .done
                .iter()
                .map(|r| {
                    let (line, pass) = route_line(&s.ui, &names, r);
                    (line, if pass { c.ok } else { c.problem })
                })
                .collect();
            for (from, to, _) in &ck.pending {
                let name = |i: usize| names.get(i).cloned().unwrap_or_default();
                rows.push((
                    format!("{} > {}  {}", name(*from), name(*to), t.checking),
                    c.pending,
                ));
            }
            rows
        }
        _ => Vec::new(),
    };
    for (line, mut text, mut tint, mut v) in &mut lines {
        match rows.get(line.0).filter(|_| on && !playtest) {
            Some((new, col)) => {
                v.set_if_neq(Visibility::Inherited);
                if text.0 != *new {
                    text.0.clone_from(new);
                }
                tint.set_if_neq(TextColor(color(*col)));
            }
            None => {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// The chosen tool's own settings, as a few words: the enemy kind, the arc's
/// thickness, which way the slope hangs, the opening's kind.
fn tool_state(s: &EditSession) -> String {
    match s.tool {
        Tool::Enemy => {
            s.ui.enemies
                .get(s.enemy)
                .map(|k| format!("{k:?}"))
                .unwrap_or_default()
        }
        Tool::Surface => format!("{:?}", s.property()).to_lowercase(),
        Tool::Arc => format!(
            "{}{}",
            match s.ui.arc_thicknesses.get(s.thickness) {
                Some(n) if *n > 0 => format!("{n} thick"),
                _ => "solid".to_string(),
            },
            if s.arc_flip { ", long way" } else { "" }
        ),
        Tool::Sign if s.typing.is_some() => "writing".to_string(),
        Tool::Slope if s.ceiling => "ceiling".to_string(),
        Tool::Slope => "floor".to_string(),
        Tool::Socket => format!("{:?}", s.socket_kind).to_lowercase(),
        _ => String::new(),
    }
}

/// Colours the toolbar: the chosen tool, the button under the pointer,
/// actions that can't do anything now, and the tooltip of the hovered one.
fn toolbar_style(
    session: Res<EditSession>,
    mut buttons: Query<(&ToolbarButton, &mut BackgroundColor, &mut BorderColor)>,
    mut icons: Query<(&ButtonIcon, &mut ImageNode)>,
    mut tips: Query<(&TooltipFor, &mut Visibility)>,
) {
    let s = &*session;
    let c = &s.ui.colors;
    let chosen = |h: Hover| matches!(h, Hover::Tool(i) if s.ui.tools.get(i).is_some_and(|t| t.tool == s.tool));
    let off = |h: Hover| matches!(h, Hover::Action(i) if s.ui.actions.get(i).is_some_and(|a| !s.can(a.action)));
    for (b, mut bg, mut edge) in &mut buttons {
        let (fill, line) = if chosen(b.0) {
            (c.button_chosen, c.tool_chosen)
        } else if s.hover == Some(b.0) {
            (c.button_hover, c.tool_chosen)
        } else {
            (c.button, c.button_edge)
        };
        bg.set_if_neq(BackgroundColor(color(fill)));
        edge.set_if_neq(BorderColor::all(color(line)));
    }
    for (i, mut image) in &mut icons {
        let tint = if off(i.0) {
            c.button_off
        } else if chosen(i.0) {
            c.tool_chosen
        } else {
            c.text
        };
        image.color = color(tint);
    }
    for (t, mut v) in &mut tips {
        v.set_if_neq(if s.hover == Some(t.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The chunk being edited, for other parts of the game.
#[allow(dead_code)]
pub fn chunk(session: &EditSession) -> &Chunk {
    &session.editor.chunk
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_screen_parses_and_its_tools_have_keys() {
        let ui: EditorUi = ron::from_str(BUILT_IN).expect("editor.ron parses");
        assert!(ui.tools.len() <= 9, "digit keys 1-9 pick tools");
        assert!(!ui.enemies.is_empty() && !ui.arc_thicknesses.is_empty());
        assert!(ui.check_lines >= 12);
        assert!(!ui.band_names.is_empty());
    }

    #[test]
    fn sockets_are_named_by_side_and_numbered_only_when_they_share_one() {
        let session = EditSession::new();
        let mut chunk = session.editor.chunk.clone();
        assert_eq!(socket_names(&chunk), ["Left", "Right"]);
        chunk.sockets.push(chunk.sockets[1]);
        assert_eq!(socket_names(&chunk), ["Left", "Right 1", "Right 2"]);
    }

    #[test]
    fn the_bot_drive_plays_its_tape_then_stops() {
        use tarborn_pcg::tape::Buttons;
        let tape = Tape::new()
            .at(0, Buttons::dir(Vec2::X))
            .at(2, Buttons::NONE);
        let mut drive = Drive {
            tape,
            tick: 0,
            until: 4,
        };
        let rolls: Vec<f32> = std::iter::from_fn(|| drive.intent().map(|i| i.roll)).collect();
        assert_eq!(rolls, [1.0, 1.0, 0.0, 0.0]);
        assert!(drive.finished());
        assert!(drive.intent().is_none());
    }

    #[test]
    fn a_failed_route_says_how_far_the_bots_got() {
        let session = EditSession::new();
        let names = socket_names(&session.editor.chunk);
        let failed = RouteCheck {
            from: 0,
            to: 1,
            result: RouteResult::Failed {
                leg: 0,
                closest: 3.25,
            },
        };
        let (line, pass) = route_line(&session.ui, &names, &failed);
        assert!(!pass);
        assert!(line.starts_with("Left > Right"), "{line}");
        assert!(
            line.contains("3.2 m short") || line.contains("3.3 m short"),
            "{line}"
        );
    }
}
