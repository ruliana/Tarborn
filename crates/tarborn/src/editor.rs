//! The chunk editor's screen: a mouse-and-keyboard editor over the game's
//! own renderer. The chunk being edited is shown as the simulation world, so
//! it looks exactly as it will in play; this module adds the grid, the tools,
//! the palette and the playtest (Tab), and edits through
//! [`tarborn_pcg::editor::Editor`], which has all the rules.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use serde::Deserialize;
use tarborn_pcg::editor::{Editor, EditorParams, Hang};
use tarborn_pcg::{Chunk, Shape, SocketKind};
use tarborn_sim::EnemyKind;

use crate::flow::{Screen, Signal};
use crate::screens::{RunFlow, Signals};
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
    Spikes,
    Enemy,
    Drop,
    Socket,
    Spawn,
}

#[derive(Clone, Debug, Deserialize)]
struct ToolInfo {
    tool: Tool,
    label: String,
    help: String,
}

type Rgba = (f32, f32, f32, f32);

#[derive(Clone, Debug, Deserialize)]
struct Colors {
    grid: Rgba,
    grid_major: Rgba,
    bounds: Rgba,
    cursor: Rgba,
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
    drag_slack: f32,
    pan_speed: f32,
    new_screens: (u32, u32),
    playtest_restart: f32,
    enemies: Vec<EnemyKind>,
    arc_sweeps: Vec<f32>,
    arc_thicknesses: Vec<f32>,
    tools: Vec<ToolInfo>,
    colors: Colors,
    grid_major_every: i32,
    cursor_arm: f32,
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

/// A button held down on the map: where, in metres and in screen pixels.
#[derive(Clone, Copy, Debug)]
struct Drag {
    world: Vec2,
    pixel: Vec2,
}

#[derive(Resource)]
pub struct EditSession {
    ui: EditorUi,
    editor: Editor,
    tool: Tool,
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
    sweep: usize,
    thickness: usize,
    ceiling: bool,
    socket_kind: SocketKind,
    /// The revision and playtest state the world was last built for.
    built: Option<(u64, bool)>,
    /// Problems with the chunk's data, refreshed on every change.
    problems: Vec<String>,
    status: String,
    /// The user file the chunk saves to; `None` until it is first saved (or
    /// when it was opened from a file that isn't the user's own).
    file: Option<String>,
    /// The chunk file last opened with Ctrl+O, as the chunk list names it.
    opened: Option<String>,
    grid: bool,
    needs_frame: bool,
    /// A discard was asked for with unsaved changes; asking again confirms.
    confirm: bool,
    pending_tool: Option<Tool>,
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
            drag: None,
            erase: None,
            pan: None,
            center: Vec2::ZERO,
            cursor: None,
            enemy: 0,
            sweep: 1,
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

    /// Cell-aligned box covering every grid cell between two points.
    fn cells(&self, a: Vec2, b: Vec2) -> (Vec2, Vec2) {
        let s = self.step();
        let lo = a.min(b);
        let hi = a.max(b);
        ((lo / s).floor() * s, ((hi / s).floor() + Vec2::ONE) * s)
    }

    /// The arc a drag from `from` to `to` describes: centre, outer radius,
    /// and the arc's start and end angles in degrees.
    fn arc_of(&self, from: Vec2, to: Vec2) -> Option<(Vec2, f32, f32, f32, f32)> {
        let s = self.step();
        let center = self.editor.snap(from);
        let d = to - center;
        let radius = (d.length() / s).round() * s;
        if radius < s {
            return None;
        }
        let sweep = *self.ui.arc_sweeps.get(self.sweep)?;
        let mid = d.y.atan2(d.x).to_degrees();
        let thick = self.ui.arc_thicknesses.get(self.thickness).copied()?;
        let inner = if thick <= 0.0 {
            0.0
        } else {
            (radius - thick).max(0.0)
        };
        Some((center, inner, radius, mid - sweep * 0.5, mid + sweep * 0.5))
    }

    fn save(&mut self) {
        let id = match &self.file {
            Some(id) => id.clone(),
            None => rooms::next_user_id(),
        };
        self.editor.chunk.id.clone_from(&id);
        match rooms::save_chunk(&self.editor.chunk) {
            Ok(()) => {
                self.file = Some(id.clone());
                self.editor.saved();
                self.status = format!("{} {id}", self.ui.texts.saved);
            }
            Err(e) => self.status = format!("{}: {e}", self.ui.texts.cant_save),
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
        let files = rooms::chunk_files();
        if files.is_empty() {
            return;
        }
        let at = self
            .opened
            .as_ref()
            .and_then(|o| files.iter().position(|f| f == o))
            .map_or(0, |i| i + 1);
        let path = files[at % files.len()].clone();
        match rooms::chunk_for_editing(&path) {
            Ok(chunk) => {
                let editor = Editor::new(chunk, Self::params(), rooms::chunk_params());
                // Only the user's own files are saved over.
                self.file = path
                    .strip_prefix(&format!("{}/", rooms::USER_SET))
                    .map(str::to_string);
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
        app.insert_resource(EditSession::new())
            .add_systems(Startup, spawn_ui)
            .add_systems(
                Update,
                (
                    editor_input,
                    editor_sync,
                    editor_camera,
                    editor_draw,
                    update_ui,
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
) {
    if !editing(&flow) {
        return;
    }
    if keys.just_pressed(KeyCode::Tab) {
        signals.0.push(Signal::Playtest(!flow.0.playtest));
    }
    if flow.0.playtest {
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
    if ctrl {
        if keys.just_pressed(KeyCode::KeyZ) {
            if shift {
                s.editor.redo();
            } else {
                s.editor.undo();
            }
        }
        if keys.just_pressed(KeyCode::KeyY) {
            s.editor.redo();
        }
        if keys.just_pressed(KeyCode::KeyS) {
            s.save();
        }
        if keys.just_pressed(KeyCode::KeyN) {
            s.new_chunk();
        }
        if keys.just_pressed(KeyCode::KeyO) {
            s.open_next();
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
            }
        }
        if keys.just_pressed(KeyCode::KeyG) {
            s.grid = !s.grid;
        }
        if keys.just_pressed(KeyCode::KeyC) {
            s.ceiling = !s.ceiling;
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
            if keys.just_pressed(key) {
                match s.tool {
                    Tool::Enemy => s.enemy = cycle(s.enemy, s.ui.enemies.len(), back),
                    Tool::Arc => s.sweep = cycle(s.sweep, s.ui.arc_sweeps.len(), back),
                    _ => {}
                }
            }
        }
        if keys.just_pressed(KeyCode::KeyF) || keys.just_pressed(KeyCode::Home) {
            s.frame(size);
        }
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
    let over_bar = pixel.y > size.y - s.ui.bar_height;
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
    // Left button: the current tool.
    if mouse.just_pressed(MouseButton::Left) && !over_bar {
        s.drag = Some(Drag { world, pixel });
        match s.tool {
            Tool::Enemy => {
                let kind =
                    s.ui.enemies
                        .get(s.enemy)
                        .copied()
                        .unwrap_or(EnemyKind::Grub);
                s.editor
                    .add_enemy(kind, world, if shift { -1.0 } else { 1.0 });
                s.drag = None;
            }
            Tool::Drop => {
                s.editor.add_pickup(world, shift);
                s.drag = None;
            }
            Tool::Spawn => {
                s.editor.set_spawn(world);
                s.drag = None;
            }
            _ => {}
        }
    }
    if mouse.just_released(MouseButton::Left)
        && let Some(drag) = s.drag.take()
    {
        let moved = drag.pixel.distance(pixel) > s.ui.drag_slack;
        let (a, b) = (drag.world, world);
        match s.tool {
            Tool::Ground | Tool::Spikes => {
                let (lo, hi) = s.cells(a, if moved { b } else { a });
                if s.tool == Tool::Ground {
                    s.editor.paint_box(lo, hi);
                } else {
                    s.editor.paint_hazard(lo, hi);
                }
            }
            Tool::Slope if moved => {
                let hang = if s.ceiling {
                    Hang::Ceiling
                } else {
                    Hang::Floor
                };
                s.editor.add_slope(a, b, hang);
            }
            Tool::Arc if moved => {
                if let Some((c, inner, outer, from, to)) = s.arc_of(a, b) {
                    s.editor.add_arc(c, inner, outer, from, to);
                }
            }
            Tool::Socket => {
                let kind = s.socket_kind;
                s.editor.add_socket(a, if moved { b } else { a }, kind);
            }
            _ => {}
        }
    }
    // Right button: erase a box, or remove the thing under a click.
    if mouse.just_pressed(MouseButton::Right) && !over_bar {
        s.erase = Some(Drag { world, pixel });
    }
    if mouse.just_released(MouseButton::Right)
        && let Some(drag) = s.erase.take()
    {
        if drag.pixel.distance(pixel) > s.ui.drag_slack {
            let (lo, hi) = s.cells(drag.world, world);
            s.editor.erase_box(lo, hi);
        } else if !s.editor.delete_at(world) {
            // Nothing there to remove: cut the cell, so the right button
            // always undoes the left.
            let (lo, hi) = s.cells(world, world);
            s.editor.erase_box(lo, hi);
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
    if playtest && game.room == Room::Edit && game.sim.dead && game.dead_for > s.ui.playtest_restart
    {
        s.built = None;
    }
    let now = (s.editor.revision, playtest);
    if s.built == Some(now) {
        return;
    }
    s.built = Some(now);
    s.refresh();
    let sim = if playtest {
        s.editor.chunk.sealed(flow.0.params.seal_thickness).sim()
    } else {
        s.editor.chunk.sim()
    };
    *game = Game::with(Room::Edit, sim, None);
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

fn outline(gizmos: &mut Gizmos, vertices: &[Vec2], c: Color) {
    if let Some(first) = vertices.first() {
        gizmos.linestrip_2d(
            vertices
                .iter()
                .chain(std::iter::once(first))
                .map(|v| px(*v)),
            c,
        );
    }
}

fn shape_vertices(shape: &Shape) -> Vec<Vec2> {
    shape.solid().vertices
}

fn editor_draw(
    flow: Res<RunFlow>,
    session: Res<EditSession>,
    window: Single<&Window>,
    mut gizmos: Gizmos,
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
        for i in i0..=i1 {
            let col = if i % major == 0 { c.grid_major } else { c.grid };
            let x = i as f32 * step;
            gizmos.line_2d(px(Vec2::new(x, lo.y)), px(Vec2::new(x, hi.y)), color(col));
        }
        for j in j0..=j1 {
            let col = if j % major == 0 { c.grid_major } else { c.grid };
            let y = j as f32 * step;
            gizmos.line_2d(px(Vec2::new(lo.x, y)), px(Vec2::new(hi.x, y)), color(col));
        }
    }
    outline(
        &mut gizmos,
        &[min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)],
        color(c.bounds),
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
        let faint = color((c.erase.0, c.erase.1, c.erase.2, c.erase.3 * 0.5));
        match s.editor.pick(world) {
            Some(tarborn_pcg::editor::Picked::Solid(i)) => {
                outline(&mut gizmos, &shape_vertices(&chunk.solids[i]), faint)
            }
            Some(tarborn_pcg::editor::Picked::Hazard(i)) => {
                outline(&mut gizmos, &shape_vertices(&chunk.hazards[i]), faint)
            }
            Some(tarborn_pcg::editor::Picked::Enemy(i)) => {
                gizmos.circle_2d(px(chunk.enemies[i].at), 0.6 * PIXELS_PER_METER, faint);
            }
            _ => {}
        }
    }
    // The cursor cross, snapped.
    let at = s.editor.snap(world);
    let arm = s.ui.cursor_arm;
    let cur = color(c.cursor);
    gizmos.line_2d(px(at - Vec2::X * arm), px(at + Vec2::X * arm), cur);
    gizmos.line_2d(px(at - Vec2::Y * arm), px(at + Vec2::Y * arm), cur);

    // Previews of the drag in progress.
    let preview = color(c.preview);
    let boxed = |gizmos: &mut Gizmos, lo: Vec2, hi: Vec2, col: Color| {
        outline(
            gizmos,
            &[lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)],
            col,
        );
    };
    if let Some(drag) = s.drag {
        match s.tool {
            Tool::Ground | Tool::Spikes => {
                let (lo, hi) = s.cells(drag.world, world);
                boxed(&mut gizmos, lo, hi, preview);
            }
            Tool::Slope => {
                let (a, b) = (s.editor.snap(drag.world), at);
                if a.x != b.x && a.y != b.y {
                    let (lo, hi) = if a.y < b.y { (a, b) } else { (b, a) };
                    let tri = if s.ceiling {
                        [hi, Vec2::new(lo.x, hi.y), lo]
                    } else {
                        [lo, Vec2::new(hi.x, lo.y), hi]
                    };
                    outline(&mut gizmos, &tri, preview);
                }
            }
            Tool::Arc => {
                if let Some((center, inner, outer, from, to)) = s.arc_of(drag.world, world) {
                    let n = ((to - from).abs() / 6.0).ceil().max(2.0) as usize;
                    let at_r = |r: f32, k: usize| {
                        let deg = from + (to - from) * k as f32 / n as f32;
                        px(center + Vec2::from_angle(deg.to_radians()) * r)
                    };
                    gizmos.linestrip_2d((0..=n).map(|k| at_r(outer, k)), preview);
                    if inner > 0.0 {
                        gizmos.linestrip_2d((0..=n).map(|k| at_r(inner, k)), preview);
                    }
                    gizmos.line_2d(px(center), px(world), preview);
                }
            }
            Tool::Socket => {
                gizmos.line_2d(px(drag.world), px(world), preview);
            }
            _ => {}
        }
    }
    if let Some(drag) = s.erase {
        let (lo, hi) = s.cells(drag.world, world);
        boxed(&mut gizmos, lo, hi, color(c.erase));
    }
}

#[derive(Component)]
struct Bar;

#[derive(Component)]
struct ToolButton(Tool);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Label {
    Status,
    Help,
    Hint,
}

fn spawn_ui(mut commands: Commands, session: Res<EditSession>) {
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
                column_gap: Val::Px(ui.text_size * 0.6),
                ..default()
            },
            BackgroundColor(color(ui.colors.bar)),
            GlobalZIndex(60),
            Visibility::Hidden,
        ))
        .with_children(|bar| {
            for (i, info) in ui.tools.iter().enumerate() {
                let tool = info.tool;
                bar.spawn((
                    ToolButton(tool),
                    Text::new(format!("{} {}", i + 1, info.label)),
                    font(ui.text_size),
                    TextColor(color(ui.colors.tool)),
                    Node {
                        padding: UiRect::axes(Val::Px(ui.text_size * 0.6), Val::Px(4.0)),
                        ..default()
                    },
                ))
                .observe(
                    move |_: On<PointerClick>, mut session: ResMut<EditSession>| {
                        session.pending_tool = Some(tool);
                    },
                );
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
        Label::Help,
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(ui.bar_height + 8.0),
            left: pad,
            ..default()
        },
        ui.text_size * 0.9,
    );
}

#[allow(clippy::type_complexity)]
fn update_ui(
    flow: Res<RunFlow>,
    session: Res<EditSession>,
    mut bar: Query<&mut Visibility, (With<Bar>, Without<Label>)>,
    mut labels: Query<
        (&Label, &mut Text, &mut TextColor, &mut Visibility),
        (Without<ToolButton>, Without<Bar>),
    >,
    mut buttons: Query<(&ToolButton, &mut Text, &mut TextColor), Without<Label>>,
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
                let say = if s.status.is_empty() {
                    String::new()
                } else {
                    format!("   {}", s.status)
                };
                (format!("{name}{dirty}   {check}{say}"), col)
            }
            Label::Hint => (
                if playtest {
                    t.playing.clone()
                } else {
                    t.hint.clone()
                },
                c.tool,
            ),
            Label::Help => (
                if playtest {
                    String::new()
                } else {
                    s.ui.tools
                        .iter()
                        .find(|i| i.tool == s.tool)
                        .map(|i| i.help.clone())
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
    for (button, mut text, mut tint) in &mut buttons {
        let Some((i, info)) =
            s.ui.tools
                .iter()
                .enumerate()
                .find(|(_, i)| i.tool == button.0)
        else {
            continue;
        };
        let extra = match button.0 {
            Tool::Enemy => {
                s.ui.enemies
                    .get(s.enemy)
                    .map(|k| format!(": {k:?}"))
                    .unwrap_or_default()
            }
            Tool::Arc => format!(
                ": {} deg{}",
                s.ui.arc_sweeps.get(s.sweep).copied().unwrap_or(0.0),
                match s.ui.arc_thicknesses.get(s.thickness) {
                    Some(t) if *t > 0.0 => format!(", {t} m"),
                    _ => String::new(),
                }
            ),
            Tool::Slope if s.ceiling => ": ceiling".to_string(),
            Tool::Socket => format!(": {:?}", s.socket_kind).to_lowercase(),
            _ => String::new(),
        };
        let new = format!("{} {}{extra}", i + 1, info.label);
        if text.0 != new {
            text.0 = new;
        }
        let chosen = s.tool == button.0;
        tint.set_if_neq(TextColor(color(if chosen {
            c.tool_chosen
        } else {
            c.tool
        })));
    }
}

/// The chunk being edited, for other parts of the game.
#[allow(dead_code)]
pub fn chunk(session: &EditSession) -> &Chunk {
    &session.editor.chunk
}
