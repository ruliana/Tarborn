//! Tarborn's Bevy shell. It samples input, advances the simulation at a fixed
//! rate, and draws the result. All gameplay rules live in `tarborn_sim`.

mod audio;
mod camera;
mod editor;
mod feel;
mod flow;
mod magnet;
mod moment;
mod music;
mod rooms;
mod screens;
mod toggles;
mod toolbar;
mod tunable;
use tunable::Watched;
mod version;
mod visuals;

use std::path::PathBuf;

use bevy::app::RunFixedMainLoopSystems;
use bevy::prelude::*;
use camera::{CameraParams, CameraRig, Subject};
use tarborn_sim::form::Form;
use tarborn_sim::{Button, Event, Intent, Sim, TICKS_PER_SECOND};
use toggles::{AddToggle, Toggles};
use visuals::{Ink, Look, VisualTuning};

const PIXELS_PER_METER: f32 = 48.0;
const SPAWN: Vec2 = Vec2::new(0.0, 2.0);
const STICK_DEADZONE: f32 = 0.2;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Tarborn".into(),
                // In the browser: draw into the page's canvas, fill the page,
                // and keep keys like Space and the arrows from scrolling it.
                // Desktop builds ignore these.
                canvas: Some("#tarborn".into()),
                fit_canvas_to_parent: true,
                prevent_default_event_handling: true,
                ..default()
            }),
            ..default()
        }))
        .insert_resource(Time::<Fixed>::from_hz(TICKS_PER_SECOND as f64))
        .insert_resource(ClearColor(Color::srgb(0.07, 0.06, 0.08)))
        .insert_resource(Game::new(Room::Training))
        .insert_resource(CameraTuning::load())
        .add_plugins(feel::TuningPlugin)
        .insert_resource(Rig(CameraRig::at(Room::Training.spawn())))
        .init_resource::<CameraField>()
        .init_resource::<InputLatch>()
        .add_plugins(toggles::TogglesPlugin)
        .add_toggle("camera_fx", "Camera effects")
        .add_plugins(audio::SoundPlugin)
        .add_plugins(music::MusicPlugin)
        .add_plugins(visuals::VisualsPlugin)
        .add_plugins(screens::ScreensPlugin)
        .add_plugins(editor::EditorPlugin)
        .add_plugins(version::VersionPlugin)
        .add_systems(Startup, spawn_camera)
        // Sample input after Bevy has updated devices this frame but before the
        // fixed ticks run, so a press is simulated in the same frame it happened.
        .add_systems(
            RunFixedMainLoop,
            read_input.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop),
        )
        .add_systems(FixedUpdate, tick)
        .add_systems(Update, (reload_camera, follow_camera, draw).chain())
        .run();
}

/// The rooms to play in. T switches between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Room {
    /// One of each enemy and some terrain, to try things out.
    Training,
    /// Slopes, arcs, an arch and ledges, to see the level dressing on.
    Dressing,
    /// Oil, cushions and spikes along floors, walls and blocks.
    Surfaces,
    /// The training room with the lights out: only eyes show.
    Dark,
    /// A stage of a run.
    Stage,
    /// The chunk editor's world: frozen while editing, played on Tab.
    Edit,
}

impl Room {
    fn spawn(self) -> Vec2 {
        SPAWN
    }

    /// How far the camera zooms out.
    fn zoom(self, params: &CameraParams) -> f32 {
        params.zoom.training
    }

    /// The debug room named `id` on the start screen.
    fn from_id(id: &str) -> Self {
        match id {
            "dressing" => Room::Dressing,
            "surfaces" => Room::Surfaces,
            "dark" => Room::Dark,
            _ => Room::Training,
        }
    }
}

#[derive(Resource)]
struct Game {
    room: Room,
    sim: Sim,
    /// Blob points before the latest tick, for interpolating between ticks.
    previous: Vec<Vec2>,
    /// Simulation events since the camera last looked, for screen shake.
    events: Vec<Event>,
    /// Simulation events since the visuals last looked, for stains and faces.
    visual_events: Vec<Event>,
    /// Just (re)started: the camera jumps to the spawn instead of gliding.
    fresh: bool,
    /// Reaching this ends a run stage.
    exit: Option<rooms::Exit>,
    /// The flow has been told the blob died or left.
    reported: bool,
}

impl Game {
    fn new(room: Room) -> Self {
        // Rooms are read from their chunk files each time, so an edited file
        // takes effect on the next restart (R) or room switch (T).
        let sim = match room {
            Room::Training | Room::Dark | Room::Stage | Room::Edit => rooms::load("training"),
            Room::Dressing => rooms::load("dressing"),
            Room::Surfaces => rooms::load("surfaces"),
        };
        Self::with(room, sim, None)
    }

    /// A run stage, built by the loader.
    fn stage(sim: Sim, exit: Option<rooms::Exit>) -> Self {
        Self::with(Room::Stage, sim, exit)
    }

    fn with(room: Room, sim: Sim, exit: Option<rooms::Exit>) -> Self {
        Self {
            room,
            exit,
            reported: false,
            previous: sim.blob.positions.clone(),
            events: Vec::new(),
            visual_events: Vec::new(),
            fresh: true,
            sim,
        }
    }

    /// Blob outline in world pixels, interpolated `alpha` of the way from the
    /// previous tick to the current one so motion is smooth at any frame rate.
    fn blob_outline(&self, alpha: f32) -> Vec<Vec2> {
        self.previous
            .iter()
            .zip(&self.sim.blob.positions)
            .map(|(a, b)| a.lerp(*b, alpha) * PIXELS_PER_METER)
            .collect()
    }
}

/// Input gathered every frame and consumed by the fixed tick. A jump press is
/// latched until a tick consumes it, so no press is ever lost between ticks.
#[derive(Resource, Default)]
struct InputLatch {
    stick: Vec2,
    /// Hold to get small.
    shrink: Button,
    /// Press to expand.
    expand: Button,
}

impl InputLatch {
    /// Takes this frame's button state: a press or release seen in any frame
    /// since the last tick is kept until a tick consumes it.
    fn feed(button: &mut Button, held: bool) {
        button.pressed |= held && !button.held;
        button.released |= !held && button.held;
        button.held = held;
    }

    /// The intent for one tick, and clears what it consumed.
    fn take(&mut self) -> Intent {
        let intent = Intent {
            stick: self.stick,
            shrink: self.shrink,
            expand: self.expand,
        };
        for button in [&mut self.shrink, &mut self.expand] {
            button.pressed = false;
            button.released = false;
        }
        intent
    }
}

fn spawn_camera(mut commands: Commands, game: Res<Game>, tuning: Res<CameraTuning>) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scale: game.room.zoom(&tuning.params),
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_translation((game.room.spawn() * PIXELS_PER_METER).extend(0.0)),
    ));
}

fn read_input(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut latch: ResMut<InputLatch>,
    mut game: ResMut<Game>,
    flow: Res<screens::RunFlow>,
) {
    let any_key = |codes: &[KeyCode]| keys.any_pressed(codes.iter().copied());
    let mut stick = Vec2::ZERO;
    if any_key(&[KeyCode::ArrowLeft, KeyCode::KeyA]) {
        stick.x -= 1.0;
    }
    if any_key(&[KeyCode::ArrowRight, KeyCode::KeyD]) {
        stick.x += 1.0;
    }
    if any_key(&[KeyCode::ArrowUp, KeyCode::KeyW]) {
        stick.y += 1.0;
    }
    if any_key(&[KeyCode::ArrowDown, KeyCode::KeyS]) {
        stick.y -= 1.0;
    }
    // Two verbs: Shrink (hold) and Expand (press).
    let mut expand = any_key(&[KeyCode::Space, KeyCode::KeyJ]);
    let mut shrink = any_key(&[KeyCode::KeyK, KeyCode::ShiftLeft]);

    for pad in &gamepads {
        let axis = pad.left_stick();
        if axis.length() > STICK_DEADZONE {
            stick += axis;
        }
        for (button, dir) in [
            (GamepadButton::DPadLeft, Vec2::NEG_X),
            (GamepadButton::DPadRight, Vec2::X),
            (GamepadButton::DPadUp, Vec2::Y),
            (GamepadButton::DPadDown, Vec2::NEG_Y),
        ] {
            if pad.pressed(button) {
                stick += dir;
            }
        }
        expand |= pad.pressed(GamepadButton::South);
        shrink |= [
            GamepadButton::RightTrigger2,
            GamepadButton::RightTrigger,
            GamepadButton::LeftTrigger2,
            GamepadButton::LeftTrigger,
            GamepadButton::West,
        ]
        .into_iter()
        .any(|b| pad.pressed(b));
    }

    latch.stick = stick.clamp_length_max(1.0);
    InputLatch::feed(&mut latch.expand, expand);
    InputLatch::feed(&mut latch.shrink, shrink);

    // Restarting and switching rooms are for the debug rooms only.
    if !screens::in_room(&flow.0) || !flow.0.simulating() {
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *game = Game::new(game.room);
    }
    if keys.just_pressed(KeyCode::KeyT) {
        let other = match game.room {
            Room::Training => Room::Dressing,
            Room::Dressing => Room::Surfaces,
            Room::Surfaces => Room::Dark,
            Room::Dark | Room::Stage | Room::Edit => Room::Training,
        };
        *game = Game::new(other);
    }
}

#[allow(clippy::type_complexity)]
fn tick(
    mut game: ResMut<Game>,
    mut latch: ResMut<InputLatch>,
    mut sound: ResMut<audio::SoundCues>,
    mut music: ResMut<music::MusicCues>,
    flow: Res<screens::RunFlow>,
    mut signals: ResMut<screens::Signals>,
    (tuning, moves, ladders, cling, fuel): (
        Res<feel::SimTuning>,
        Res<feel::MovesTuning>,
        Res<feel::LaddersTuning>,
        Res<feel::ClingTuning>,
        Res<feel::FuelTuning>,
    ),
) {
    // The world is frozen on the run screens and during transitions, and
    // presses made there don't carry into play.
    if !flow.0.simulating() {
        latch.take();
        return;
    }
    let intent = latch.take();
    let game = &mut *game;
    if game.reported {
        return;
    }
    game.sim.params = feel::rules(&moves, &ladders, &cling, &fuel);
    game.sim.apply(&tuning.params);
    game.previous.clone_from(&game.sim.blob.positions);
    music.conduct(&mut game.sim);
    let events = game.sim.step(&intent);
    music.observe(&game.sim, &events);
    if !game.sim.chain.is_empty() {
        signals
            .0
            .push(flow::Signal::Combo(game.sim.chain.len() as u32));
    }
    if game.room == Room::Stage
        && game
            .exit
            .as_ref()
            .is_some_and(|exit| exit.reached(&game.sim))
    {
        game.reported = true;
        signals.0.push(flow::Signal::Exit);
    }
    sound.observe(&game.sim, &events);
    game.visual_events.extend_from_slice(&events);
    game.events.extend(events);
}

/// The camera rig's state between frames.
#[derive(Resource)]
struct Rig(CameraRig);

/// The level's solids as a grid for the camera's magnetic frame, rebuilt
/// only when the level or the grid resolution changes.
#[derive(Resource, Default)]
struct CameraField(Option<magnet::SolidGrid>);

/// Camera tuning, loaded from `camera.ron` (or `$TARBORN_CAMERA`) and
/// reloaded whenever the file changes.
#[derive(Resource)]
struct CameraTuning {
    params: CameraParams,
    file: Watched,
    /// Set by the C key; wins over the file's `effects` until restart.
    effects_override: Option<bool>,
}

impl CameraTuning {
    fn load() -> Self {
        let mut tuning = Self {
            params: CameraParams::default(),
            file: Watched::env_or("TARBORN_CAMERA", Watched::new(PathBuf::from("camera.ron"))),
            effects_override: None,
        };
        if let Some(text) = tuning.file.changed() {
            tuning.take(&text);
        }
        tuning
    }

    /// A broken file keeps the last good tuning, so a typo mid-edit never
    /// wrecks the camera.
    fn take(&mut self, text: &str) {
        match ron::from_str::<CameraParams>(text) {
            Ok(params) => {
                self.params = params;
                if let Some(effects) = self.effects_override {
                    self.params.effects = effects;
                }
                info!("camera tuning loaded from {}", self.file.path.display());
            }
            Err(e) => warn!("{}: {e}", self.file.path.display()),
        }
    }
}

fn reload_camera(time: Res<Time>, mut toggles: ResMut<Toggles>, mut tuning: ResMut<CameraTuning>) {
    if let Some(text) = tuning.file.poll(time.delta_secs(), tunable::POLL) {
        tuning.take(&text);
    }
    if toggles.pressed("camera_fx") {
        tuning.params.effects = !tuning.params.effects;
        tuning.effects_override = Some(tuning.params.effects);
        info!(
            "camera effects {}",
            if tuning.params.effects { "on" } else { "off" }
        );
    }
    toggles.show(
        "camera_fx",
        if tuning.params.effects { "on" } else { "off" },
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn follow_camera(
    mut game: ResMut<Game>,
    mut rig: ResMut<Rig>,
    tuning: Res<CameraTuning>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    mut field: ResMut<CameraField>,
    window: Single<&Window>,
    camera: Single<(&mut Transform, &mut Projection), With<Camera2d>>,
) {
    let params = &tuning.params;
    let cell = params.magnet.cell;
    if !field
        .0
        .as_ref()
        .is_some_and(|g| g.matches(&game.sim.level, cell))
    {
        field.0 = magnet::SolidGrid::build(&game.sim.level, cell);
    }
    let (mut camera, mut projection) = camera.into_inner();
    let outline = game.blob_outline(fixed.overstep_fraction());
    let center = outline.iter().copied().sum::<Vec2>() / outline.len() as f32 / PIXELS_PER_METER;
    if game.fresh {
        game.fresh = false;
        rig.0 = CameraRig::at(center);
    }
    for event in std::mem::take(&mut game.events) {
        rig.0
            .react(&moment::moment(&event, &game.sim), center, params);
    }
    let subject = Subject {
        position: center,
        velocity: game.sim.blob.velocity(),
        gripping: game.sim.form == Form::Shrunk,
        base_zoom: game.room.zoom(params),
        half_view: Vec2::new(window.width(), window.height()) / (2.0 * PIXELS_PER_METER),
        field: field.0.as_ref(),
    };
    let pose = rig.0.update(subject, params, time.delta_secs());
    if let Projection::Orthographic(ortho) = &mut *projection {
        ortho.scale = pose.zoom;
    }
    let at = pose.center * PIXELS_PER_METER + pose.shake * pose.zoom;
    camera.translation = at.extend(camera.translation.z);
    camera.rotation = Quat::from_rotation_z(pose.angle);
}

/// The blob's state as a color, or `None` in its resting state. The line look
/// colors the outline with it; the filled looks show it as a rim on the tar.
fn tar_state_color(game: &Game) -> Option<Color> {
    match game.sim.form {
        Form::Normal => None,
        // Green while small.
        Form::Shrinking | Form::Shrunk | Form::Expanding => Some(Color::srgb(0.45, 0.85, 0.3)),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    look: Res<Look>,
    tuning: Res<VisualTuning>,
    flow: Res<screens::RunFlow>,
    mut gizmos: Gizmos,
) {
    let alpha = fixed.overstep_fraction();
    let sim = &game.sim;
    let ink = Ink::new(*look, &tuning);
    // The filled looks draw the level, tar, pickups and shots as meshes;
    // gizmos keep only outlines, marks and the HUD there.
    let lines = !look.filled();
    let ground = Color::srgb(0.55, 0.5, 0.45);
    for solid in game.sim.level.solids.iter().filter(|_| lines) {
        let outline = solid.outline(tuning.level.arc_tolerance);
        let first = outline[0];
        gizmos.linestrip_2d(
            outline
                .iter()
                .chain(std::iter::once(&first))
                .map(|v| *v * PIXELS_PER_METER),
            ground,
        );
    }

    for door in game.exit.iter().flat_map(|exit| &exit.doors) {
        draw_exit(
            &mut gizmos,
            door,
            &flow.0.params.exit_marker,
            time.elapsed_secs(),
            ink,
        );
    }

    // Oil and cushions: the outline of each coat.
    for solid in sim
        .level
        .solids
        .iter()
        .filter(|s| s.surface != tarborn_sim::SurfaceKind::Plain && lines)
    {
        let color = match solid.surface {
            tarborn_sim::SurfaceKind::Slippery => Color::srgb(0.3, 0.8, 0.5),
            _ => Color::srgb(0.4, 0.5, 0.95),
        };
        let outline = solid.outline(tuning.level.arc_tolerance);
        let first = outline[0];
        gizmos.linestrip_2d(
            outline
                .iter()
                .chain(std::iter::once(&first))
                .map(|v| *v * PIXELS_PER_METER),
            color,
        );
    }

    if !lines {
        return;
    }
    let tar = tar_state_color(&game).unwrap_or(Color::srgb(0.95, 0.75, 0.3));
    let outline = game.blob_outline(alpha);
    gizmos.linestrip_2d(
        outline.iter().copied().chain(std::iter::once(outline[0])),
        tar,
    );
    for point in &outline {
        gizmos.circle_2d(*point, 2.0, tar);
    }
}

/// A way out of a stage: a frame around the exit region, with arrows
/// sliding out through the opening and fading as they go.
fn draw_exit(
    gizmos: &mut Gizmos,
    exit: &rooms::ExitDoor,
    marker: &flow::ExitMarker,
    now: f32,
    ink: Ink,
) {
    let (r, g, b) = marker.color;
    let color = ink.apply(Color::linear_rgb(r, g, b));
    let goal = &exit.goal;
    // Gizmo lines are a pixel wide: thick strokes are several lines side by side.
    let strokes = marker.strokes.max(1);
    let step = marker.stroke / strokes as f32;
    for k in 0..strokes {
        let inset = Vec2::splat(k as f32 * step);
        gizmos.rect_2d(
            Isometry2d::from_translation(goal.at * PIXELS_PER_METER),
            (goal.half - inset) * 2.0 * PIXELS_PER_METER,
            color,
        );
    }
    let out = exit.outward;
    let across = Vec2::new(-out.y, out.x);
    let width = goal.half.dot(across.abs()) * 2.0;
    let size = marker.arrow_size * width;
    let travel = marker.travel.max(1e-3);
    let n = marker.arrows.max(1);
    for i in 0..n {
        // Evenly across the opening, each a little behind the one before.
        let side = (i as f32 + 0.5) / n as f32 - 0.5;
        let phase = (now * marker.speed + i as f32 * travel / n as f32) % travel;
        let tip = goal.at + across * side * width * 0.7 + out * (phase - travel * 0.5);
        let fade = color.with_alpha(1.0 - phase / travel);
        for k in 0..strokes {
            let tip = tip - out * (k as f32 * step);
            let points = [
                tip - out * size + across * size,
                tip,
                tip - out * size - across * size,
            ];
            gizmos.linestrip_2d(points.map(|p| p * PIXELS_PER_METER), fade);
        }
    }
}
