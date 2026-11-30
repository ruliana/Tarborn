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
mod tunable;
use tunable::Watched;
mod version;
mod visuals;

use std::path::PathBuf;

use bevy::app::RunFixedMainLoopSystems;
use bevy::prelude::*;
use camera::{CameraParams, CameraRig, Subject};
use tarborn_sim::{
    ARENA_SPAWN, AttackPhase, DT, Enemy, Event, Intent, Phase, Sim, State, TICKS_PER_SECOND,
    TarModes,
};
use toggles::{AddToggle, Toggles};
use visuals::{Ink, Look, VisualTuning};

const PIXELS_PER_METER: f32 = 48.0;
const SPAWN: Vec2 = Vec2::new(0.0, 2.0);
const STICK_DEADZONE: f32 = 0.2;
const RESTART_DELAY: f32 = 1.0;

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
        .insert_resource(Game::new(Room::Arena))
        .insert_resource(CameraTuning::load())
        .insert_resource(feel::feel())
        .insert_resource(feel::sim())
        .insert_resource(Rig(CameraRig::at(Room::Arena.spawn())))
        .init_resource::<CameraField>()
        .init_resource::<InputLatch>()
        .add_plugins(toggles::TogglesPlugin)
        .add_toggle("camera_fx", "Camera effects")
        .add_plugins(feel::MomentumPlugin)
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
        .add_systems(Update, (feel::FeelTuning::reload, feel::SimTuning::reload))
        .run();
}

/// The rooms to play in. T switches between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Room {
    /// Waves of every enemy kind.
    Arena,
    /// One of each enemy and some terrain, to try things out.
    Training,
    /// Slopes, arcs, an arch and ledges, to see the level dressing on.
    Dressing,
    /// The training room with the lights out: only eyes show.
    Dark,
    /// A stage of a run.
    Stage,
    /// The chunk editor's world: frozen while editing, played on Tab.
    Edit,
}

impl Room {
    fn spawn(self) -> Vec2 {
        match self {
            Room::Arena => ARENA_SPAWN,
            Room::Training | Room::Dressing | Room::Dark | Room::Stage | Room::Edit => SPAWN,
        }
    }

    /// How far the camera zooms out: the arena shows most of the room.
    fn zoom(self, params: &CameraParams) -> f32 {
        match self {
            Room::Arena => params.zoom.arena,
            Room::Training | Room::Dressing | Room::Dark | Room::Stage | Room::Edit => {
                params.zoom.training
            }
        }
    }

    /// The debug room named `id` on the start screen.
    fn from_id(id: &str) -> Self {
        match id {
            "arena" => Room::Arena,
            "dressing" => Room::Dressing,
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
    /// Enemy positions before the latest tick.
    previous_enemies: Vec<Vec2>,
    /// Seconds since the player died; the room restarts after a moment.
    dead_for: f32,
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
            Room::Arena => rooms::load("arena"),
            Room::Training | Room::Dark | Room::Stage | Room::Edit => rooms::load("training"),
            Room::Dressing => rooms::load("dressing"),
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
            previous_enemies: sim.enemies.iter().map(|e| e.position).collect(),
            dead_for: 0.0,
            events: Vec::new(),
            visual_events: Vec::new(),
            fresh: true,
            sim,
        }
    }

    fn enemy_position(&self, index: usize, alpha: f32) -> Vec2 {
        let now = self.sim.enemies[index].position;
        // Enemies that dropped in this tick have no previous position yet.
        let before = self.previous_enemies.get(index).copied().unwrap_or(now);
        before.lerp(now, alpha) * PIXELS_PER_METER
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
    roll: f32,
    aim: Vec2,
    jump_pressed: bool,
    jump_held: bool,
    modes: TarModes,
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
    let mut aim = Vec2::ZERO;
    if any_key(&[KeyCode::ArrowLeft, KeyCode::KeyA]) {
        aim.x -= 1.0;
    }
    if any_key(&[KeyCode::ArrowRight, KeyCode::KeyD]) {
        aim.x += 1.0;
    }
    if any_key(&[KeyCode::ArrowUp, KeyCode::KeyW]) {
        aim.y += 1.0;
    }
    if any_key(&[KeyCode::ArrowDown, KeyCode::KeyS]) {
        aim.y -= 1.0;
    }
    // Two verbs. Grip shrinks (small, sticky, charging). Jump expands: jump,
    // burst when shrunk, lunge at enemies in the air, slam with down, hold to
    // bounce, throw while holding an enemy.
    let jump_keys = [KeyCode::Space, KeyCode::KeyJ];
    let mut jump_pressed = keys.any_just_pressed(jump_keys);
    let mut jump_held = keys.any_pressed(jump_keys);
    let mut modes = TarModes {
        sticky: any_key(&[KeyCode::KeyK, KeyCode::ShiftLeft]),
        bouncy: false,
    };

    for pad in &gamepads {
        let stick = pad.left_stick();
        if stick.length() > STICK_DEADZONE {
            aim += stick;
        }
        for (button, dir) in [
            (GamepadButton::DPadLeft, Vec2::NEG_X),
            (GamepadButton::DPadRight, Vec2::X),
            (GamepadButton::DPadUp, Vec2::Y),
            (GamepadButton::DPadDown, Vec2::NEG_Y),
        ] {
            if pad.pressed(button) {
                aim += dir;
            }
        }
        jump_pressed |= pad.just_pressed(GamepadButton::South);
        jump_held |= pad.pressed(GamepadButton::South);
        modes.sticky |= [
            GamepadButton::RightTrigger2,
            GamepadButton::RightTrigger,
            GamepadButton::LeftTrigger2,
            GamepadButton::LeftTrigger,
            GamepadButton::West,
        ]
        .into_iter()
        .any(|b| pad.pressed(b));
    }

    let aim = aim.clamp_length_max(1.0);
    latch.roll = aim.x.clamp(-1.0, 1.0);
    latch.aim = aim;
    latch.jump_pressed |= jump_pressed;
    latch.jump_held = jump_held;
    latch.modes = modes;

    // Restarting and switching rooms are for the debug rooms only.
    if !screens::in_room(&flow.0) || !flow.0.simulating() {
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *game = Game::new(game.room);
    }
    if keys.just_pressed(KeyCode::KeyT) {
        let other = match game.room {
            Room::Arena => Room::Training,
            Room::Training => Room::Dressing,
            Room::Dressing => Room::Dark,
            Room::Dark | Room::Stage | Room::Edit => Room::Arena,
        };
        *game = Game::new(other);
    }
}

fn tick(
    mut game: ResMut<Game>,
    mut latch: ResMut<InputLatch>,
    mut sound: ResMut<audio::SoundCues>,
    mut music: ResMut<music::MusicCues>,
    flow: Res<screens::RunFlow>,
    (mut signals, mut bot): (ResMut<screens::Signals>, ResMut<editor::BotDrive>),
    (feel, tuning, momentum): (
        Res<feel::FeelTuning>,
        Res<feel::SimTuning>,
        Res<feel::MomentumChoice>,
    ),
) {
    // The world is frozen on the run screens and during transitions, and
    // presses made there don't carry into play.
    if !flow.0.simulating() {
        latch.jump_pressed = false;
        return;
    }
    // In the chunk editor the bot may hold the controls: it plays its tape
    // on the simulation exactly as the checker did, so no game tuning is
    // applied, and the keys are ignored.
    let driving = bot.0.is_some();
    let intent = match bot.0.as_mut().map(|drive| drive.intent()) {
        Some(Some(intent)) => intent,
        Some(None) => return,
        None => Intent {
            roll: latch.roll,
            aim: latch.aim,
            jump_pressed: latch.jump_pressed,
            jump_held: latch.jump_held,
            lunge_pressed: false,
            modes: latch.modes,
        },
    };
    latch.jump_pressed = false;
    let game = &mut *game;
    if game.sim.dead {
        game.dead_for += DT;
        if game.room == Room::Stage {
            if !game.reported {
                game.reported = true;
                signals.0.push(flow::Signal::Died);
            }
        } else if game.room != Room::Edit && game.dead_for > RESTART_DELAY {
            *game = Game::new(game.room);
        }
        return;
    }
    if game.reported {
        return;
    }
    if !driving {
        game.sim.controller.params.clone_from(&feel.params);
        game.sim.controller.params.momentum = momentum.dial(feel.params.momentum);
        game.sim.apply(&tuning.params);
    }
    game.previous.clone_from(&game.sim.blob.positions);
    game.previous_enemies.clear();
    game.previous_enemies
        .extend(game.sim.enemies.iter().map(|e| e.position));
    music.conduct(&mut game.sim);
    let events = game.sim.step(intent);
    music.observe(&game.sim, &events);
    if game.room == Room::Stage {
        signals.0.push(flow::Signal::Combo(game.sim.combo.best));
        if game
            .exit
            .as_ref()
            .is_some_and(|exit| exit.reached(&game.sim))
        {
            game.reported = true;
            signals.0.push(flow::Signal::Exit {
                health: game.sim.health,
            });
        }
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
        // Frozen during hitstop, so the zoom doesn't react to the stop.
        velocity: if game.sim.in_hitstop() || game.sim.dead {
            Vec2::ZERO
        } else {
            game.sim.blob.velocity()
        },
        gripping: game.sim.controller.is_shrunk(),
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
fn tar_state_color(game: &Game, latch: &InputLatch, now: f32) -> Option<Color> {
    let sim = &game.sim;
    // Blink while invulnerable after being hurt; white while lunging.
    let blink = ((now * 16.0) as u32).is_multiple_of(2);
    if sim.dead {
        Some(Color::srgb(0.4, 0.4, 0.4))
    } else if sim.controller.invulnerable() {
        Some(Color::WHITE)
    } else if sim.controller.is_shrunk() {
        // Green deepening to red as the shrink charges.
        let k = sim.controller.charge();
        Some(Color::srgb(0.45 + 0.5 * k, 0.85 - 0.6 * k, 0.3))
    } else if sim.player_invulnerable() && blink {
        Some(Color::srgb(0.95, 0.3, 0.3))
    } else if latch.modes.sticky {
        Some(Color::srgb(0.45, 0.85, 0.3))
    } else if latch.jump_held {
        Some(Color::srgb(0.4, 0.7, 1.0))
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    game: Res<Game>,
    latch: Res<InputLatch>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    camera: Single<(&Transform, &Projection), With<Camera2d>>,
    window: Single<&Window>,
    look: Res<Look>,
    tuning: Res<VisualTuning>,
    flow: Res<screens::RunFlow>,
    bars: Res<visuals::HealthBars>,
    mut gizmos: Gizmos,
) {
    let (camera, projection) = camera.into_inner();
    let alpha = fixed.overstep_fraction();
    let sim = &game.sim;
    let ink = Ink::new(*look, &tuning);
    // The filled looks draw the level, tar, pickups and shots as meshes;
    // gizmos keep only outlines, marks and the HUD there.
    let lines = !look.filled();
    let ground = Color::srgb(0.55, 0.5, 0.45);
    for solid in game.sim.level.solids.iter().filter(|_| lines) {
        let first = solid.vertices[0];
        gizmos.linestrip_2d(
            solid
                .vertices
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

    // Spikes: a zigzag along the top of each hazard.
    let spike = Color::srgb(0.95, 0.25, 0.25);
    for hazard in sim.hazards.iter().filter(|_| lines) {
        let (min, max) = hazard
            .vertices
            .iter()
            .fold((Vec2::MAX, Vec2::MIN), |(lo, hi), v| {
                (lo.min(*v), hi.max(*v))
            });
        let teeth = ((max.x - min.x) / 0.3).ceil().max(1.0) as usize;
        let width = (max.x - min.x) / teeth as f32;
        let points = (0..=teeth * 2).map(|i| {
            let x = min.x + width * i as f32 * 0.5;
            let y = if i % 2 == 1 { max.y } else { min.y };
            Vec2::new(x, y) * PIXELS_PER_METER
        });
        gizmos.linestrip_2d(points, spike);
    }

    // Tar drops that heal, and the bigger ones that heal past the maximum.
    for pickup in sim.pickups.iter().filter(|_| lines) {
        gizmos.circle_2d(
            *pickup * PIXELS_PER_METER,
            0.2 * PIXELS_PER_METER,
            Color::srgb(0.95, 0.75, 0.3),
        );
    }
    for pickup in sim.overheal.iter().filter(|_| lines) {
        gizmos.circle_2d(
            *pickup * PIXELS_PER_METER,
            0.32 * PIXELS_PER_METER,
            Color::srgb(0.95, 0.75, 0.3),
        );
    }

    for (i, enemy) in sim.enemies.iter().enumerate() {
        if enemy.alive() {
            draw_enemy(
                &mut gizmos,
                enemy,
                game.enemy_position(i, alpha),
                time.elapsed_secs(),
                ink,
                *look,
                game.room == Room::Dark,
                bars.shown(&tuning),
                &tuning.baton,
                &tuning.enemy,
                &sim.enemy_params,
            );
            // A tar ring on an enemy that is held or flying after a throw.
            if lines && (enemy.held || enemy.thrown) {
                gizmos.circle_2d(
                    game.enemy_position(i, alpha) * PIXELS_PER_METER,
                    (enemy.radius + 0.12) * PIXELS_PER_METER,
                    Color::srgb(0.45, 0.85, 0.3),
                );
            }
        }
    }

    // Spit in flight.
    for shot in sim.projectiles.iter().filter(|_| lines) {
        gizmos.circle_2d(
            shot.position * PIXELS_PER_METER,
            shot.radius * PIXELS_PER_METER,
            Color::srgb(1.0, 0.45, 0.2),
        );
    }

    // The HUD is laid out in screen pixels, scaled by the zoom.
    let zoom = match projection {
        Projection::Orthographic(ortho) => ortho.scale,
        _ => 1.0,
    };
    let half = Vec2::new(window.width(), window.height()) * 0.5 * zoom;
    let view = camera.translation.truncate();
    // Health pips in the top-left corner of the screen.
    let corner = view + Vec2::new(-half.x, half.y) + Vec2::new(24.0, -24.0) * zoom;
    // Pips past the maximum (from rich drops) are drawn bigger.
    for i in 0..sim.max_health.max(sim.health) {
        let at = corner + Vec2::X * (i as f32 * 22.0 * zoom);
        let color = if i < sim.health {
            Color::srgb(0.95, 0.75, 0.3)
        } else {
            Color::srgb(0.3, 0.3, 0.3)
        };
        let size = if i >= sim.max_health { 10.0 } else { 8.0 };
        gizmos.circle_2d(at, size * zoom, ink.apply(color));
    }
    draw_hud(&mut gizmos, sim, view, half, zoom, ink);

    if !lines {
        return;
    }
    let tar =
        tar_state_color(&game, &latch, time.elapsed_secs()).unwrap_or(Color::srgb(0.95, 0.75, 0.3));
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

/// Points along a clock face: the arc that covers `share` of the circle,
/// starting at the top and running clockwise. A wedge (`ring` false) comes
/// back to the centre at both ends.
fn clock_points(centre: Vec2, radius: f32, share: f32, segments: usize, ring: bool) -> Vec<Vec2> {
    let steps = ((segments as f32 * share).ceil() as usize).max(1);
    let mut points: Vec<Vec2> = (0..=steps)
        .map(|k| {
            let turn = share * k as f32 / steps as f32;
            let angle = std::f32::consts::FRAC_PI_2 - turn * std::f32::consts::TAU;
            centre + Vec2::from_angle(angle) * radius
        })
        .collect();
    if !ring {
        points.insert(0, centre);
        points.push(centre);
    }
    points
}

/// Enemies are plain shapes whose colour and marks show their state, so the
/// player can read how vulnerable each one is at a glance. In the filled
/// looks the body, eyes and state marks are meshes (see `visuals`), so only
/// the attack telegraphs are drawn here.
#[allow(clippy::too_many_arguments)]
fn draw_enemy(
    gizmos: &mut Gizmos,
    enemy: &Enemy,
    at: Vec2,
    now: f32,
    ink: Ink,
    look: Look,
    dark: bool,
    health_bar: bool,
    baton: &visuals::baton::BatonLook,
    looks: &visuals::tuning::EnemyLook,
    kinds: &tarborn_sim::EnemyParams,
) {
    let kind_look = looks.kind(enemy.kind);
    let r = enemy.radius * PIXELS_PER_METER;
    let windup = kinds.attack(enemy.kind).map_or(1.0, |a| a.windup);
    let facing = Vec2::X * enemy.facing;
    let lines = !look.filled();
    let base = ink.apply(visuals::tuning::srgb(kind_look.line_color));
    let flash = ((now * 20.0) as u32).is_multiple_of(2);
    let color = match enemy.state {
        _ if enemy.hit_cooldown > 0.0 => ink.apply(Color::WHITE),
        State::Attacking(AttackPhase::Windup) if flash => ink.apply(Color::srgb(1.0, 0.3, 0.2)),
        State::Attacking(AttackPhase::Strike) => ink.apply(Color::srgb(1.0, 0.3, 0.2)),
        State::Attacking(AttackPhase::Recover) | State::Dizzy | State::Prone => {
            ink.apply(Color::srgb(0.5, 0.5, 0.5))
        }
        State::Fleeing => ink.apply(Color::srgb(0.4, 0.9, 0.4)),
        _ => base,
    };

    // Body: the same outline the filled looks fill.
    if lines {
        let mut body = visuals::enemy_body(enemy, at, looks, kinds);
        body.extend(body.first().copied());
        gizmos.linestrip_2d(body, color);
    }
    // The reach of an attack along the ground, growing as it winds up (the
    // strike ring shows it as it lands).
    if enemy.state == State::Attacking(AttackPhase::Windup)
        && let Some((slam, _)) = enemy.attack_hitbox(0, kinds)
        && slam.ground_only
    {
        let radius = slam.radius * PIXELS_PER_METER;
        let ground = at - Vec2::Y * r;
        let k = (enemy.state_time / windup).min(1.0);
        gizmos.line_2d(
            ground - Vec2::X * radius * k,
            ground + Vec2::X * radius * k,
            ink.apply(Color::srgba(1.0, 0.3, 0.2, 0.6)),
        );
    }
    // An aim line while a shooter winds up, so you can see the shot coming.
    let shoots = kinds
        .kind(enemy.kind)
        .attack
        .as_ref()
        .is_some_and(|a| matches!(a.out, tarborn_sim::enemy::Out::Shot(_)));
    if shoots
        && enemy.state == State::Attacking(AttackPhase::Windup)
        && let Some(target) = enemy.target
    {
        let to = target * PIXELS_PER_METER;
        let k = (enemy.state_time / windup).min(1.0);
        gizmos.line_2d(
            at,
            at.lerp(to, k),
            ink.apply(Color::srgba(1.0, 0.4, 0.2, 0.5)),
        );
    }
    if lines && kind_look.eyes.count > 0 && enemy.state != State::Prone {
        // An eye on the side it faces.
        gizmos.circle_2d(at + facing * r * 0.45 + Vec2::Y * r * 0.3, 2.5, color);
    }

    // The baton (the filled looks draw it as a mesh).
    if kind_look.baton && lines {
        let (grip, dir) = baton.target(enemy).place(r, enemy.facing);
        let c = if enemy.baton_raised() {
            Color::srgb(0.4, 0.95, 1.0)
        } else {
            color
        };
        gizmos.line_2d(at + grip, at + grip + dir * baton.length * r, ink.apply(c));
    }
    // The attack's hitbox while it is out.
    if kind_look.strike_ring
        && enemy.striking()
        && let Some((hitbox, _)) = enemy.attack_hitbox(0, kinds)
    {
        gizmos.circle_2d(
            (hitbox.at - enemy.position) * PIXELS_PER_METER + at,
            hitbox.radius * PIXELS_PER_METER,
            ink.apply(Color::srgb(1.0, 0.3, 0.2)),
        );
    }

    // A mark above the head for the states that matter.
    let head = at + Vec2::Y * (r + 14.0);
    match enemy.state {
        _ if !lines => {}
        State::Surprised => {
            let white = ink.apply(Color::WHITE);
            gizmos.line_2d(head, head + Vec2::Y * 12.0, white);
            gizmos.circle_2d(head - Vec2::Y * 5.0, 1.5, white);
        }
        State::Searching if kind_look.marks_searching => {
            gizmos.circle_2d(
                head + Vec2::Y * 4.0,
                6.0,
                ink.apply(Color::srgb(1.0, 0.6, 0.2)),
            );
        }
        State::Dodging => {
            gizmos.line_2d(
                head - Vec2::X * 8.0,
                head + Vec2::X * 8.0,
                ink.apply(Color::WHITE),
            );
        }
        State::Dizzy => {
            for k in 0..3 {
                let angle = now * 6.0 + k as f32 * std::f32::consts::TAU / 3.0;
                gizmos.circle_2d(
                    head + Vec2::new(angle.cos() * 10.0, angle.sin() * 3.0),
                    2.5,
                    ink.apply(Color::srgb(1.0, 0.9, 0.3)),
                );
            }
        }
        _ => {}
    }

    // How long a passed-out body has left: a ring with a wedge that empties.
    if let Some(share) = enemy.out_share(kinds) {
        let clock = &looks.out_clock;
        let centre = at + Vec2::Y * (r + clock.lift + clock.radius);
        let wedge = if share <= clock.waking_share {
            clock.waking
        } else {
            clock.left
        };
        gizmos.linestrip_2d(
            clock_points(centre, clock.radius, 1.0, clock.segments, true),
            ink.apply(visuals::tuning::srgb(clock.ring)),
        );
        gizmos.linestrip_2d(
            clock_points(centre, clock.radius, share, clock.segments, false),
            ink.apply(visuals::tuning::srgb(wedge)),
        );
    }

    if health_bar && enemy.health < enemy.max_health && !dark {
        let left = at + Vec2::new(-r, r + 6.0);
        let full = 2.0 * r;
        let filled = full * enemy.health / enemy.max_health;
        gizmos.line_2d(
            left,
            left + Vec2::X * full,
            ink.apply(Color::srgb(0.3, 0.3, 0.3)),
        );
        gizmos.line_2d(
            left,
            left + Vec2::X * filled,
            ink.apply(Color::srgb(0.9, 0.3, 0.3)),
        );
    }
}

/// Wave and combo counters, drawn with line digits so no font is needed.
fn draw_hud(gizmos: &mut Gizmos, sim: &Sim, center: Vec2, half: Vec2, z: f32, ink: Ink) {
    let top_right = center + half - Vec2::splat(24.0 * z);
    // Combo: the chain under way, in the top middle, and the best one beside it.
    let top = center + Vec2::new(0.0, half.y - 30.0 * z);
    if sim.combo.count >= 2 {
        let fade = (sim.combo.left / sim.world.combo_window).clamp(0.3, 1.0);
        let color = ink.apply(Color::srgba(1.0, 0.85, 0.3, fade));
        draw_number(gizmos, sim.combo.count, top, 18.0 * z, color);
        // The time left in the chain, as a shrinking bar.
        let width = 60.0 * z * sim.combo.left / sim.world.combo_window;
        let y = top.y - 22.0 * z;
        gizmos.line_2d(
            Vec2::new(top.x - width * 0.5, y),
            Vec2::new(top.x + width * 0.5, y),
            color,
        );
    }
    if sim.combo.best >= 2 {
        let grey = ink.apply(Color::srgb(0.5, 0.5, 0.5));
        let at = top + Vec2::new(90.0, 4.0) * z;
        draw_number(gizmos, sim.combo.best, at, 10.0 * z, grey);
    }

    let Some(arena) = &sim.arena else {
        return;
    };
    // Waves: a box per wave, filled in once it is beaten.
    let total = arena.waves.len();
    for i in 0..total {
        let at = top_right - Vec2::X * ((total - 1 - i) as f32 * 20.0 * z);
        let done = i < arena.wave || arena.phase == Phase::Cleared;
        let current = i == arena.wave && arena.phase == Phase::Fighting;
        let color = if done {
            ink.apply(Color::srgb(0.45, 0.85, 0.3))
        } else if current {
            ink.apply(Color::srgb(1.0, 0.85, 0.3))
        } else {
            ink.apply(Color::srgb(0.35, 0.35, 0.35))
        };
        let box_at = Isometry2d::from_translation(at);
        gizmos.rect_2d(box_at, Vec2::splat(12.0 * z), color);
        if done {
            gizmos.rect_2d(box_at, Vec2::splat(6.0 * z), color);
        }
    }
    // Between waves, the number of the one coming, big in the middle.
    let middle = center + Vec2::Y * 120.0 * z;
    match arena.phase {
        Phase::Break(left) if left < sim.arena_params.wave_break - 0.3 || arena.wave == 0 => {
            let pulse = 0.5 + 0.5 * (left * 6.0).sin().abs();
            let color = ink.apply(Color::srgba(1.0, 0.85, 0.3, pulse));
            draw_number(gizmos, arena.wave as u32 + 1, middle, 40.0 * z, color);
        }
        Phase::Cleared => {
            // A big tick.
            let green = ink.apply(Color::srgb(0.45, 0.85, 0.3));
            let points = [
                Vec2::new(-40.0, 0.0),
                Vec2::new(-10.0, -30.0),
                Vec2::new(45.0, 35.0),
            ];
            gizmos.linestrip_2d(points.map(|p| middle + p * z), green);
        }
        _ => {}
    }
}

/// Draws `value` centered on `at`, in seven-segment digits `height` tall.
fn draw_number(gizmos: &mut Gizmos, value: u32, at: Vec2, height: f32, color: Color) {
    let digits: Vec<u32> = value
        .to_string()
        .chars()
        .filter_map(|c| c.to_digit(10))
        .collect();
    let w = height * 0.5;
    let gap = height * 0.25;
    let total = digits.len() as f32 * (w + gap) - gap;
    for (i, digit) in digits.iter().enumerate() {
        let left = at.x - total * 0.5 + i as f32 * (w + gap);
        draw_digit(gizmos, *digit, Vec2::new(left, at.y), w, height, color);
    }
}

fn draw_digit(gizmos: &mut Gizmos, digit: u32, left_mid: Vec2, w: f32, h: f32, color: Color) {
    // Segments: top, top-right, bottom-right, bottom, bottom-left, top-left, middle.
    const SEGMENTS: [u8; 10] = [
        0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111,
        0b1111111, 0b1101111,
    ];
    let (l, r) = (left_mid.x, left_mid.x + w);
    let (t, m, b) = (left_mid.y + h * 0.5, left_mid.y, left_mid.y - h * 0.5);
    let lines = [
        (Vec2::new(l, t), Vec2::new(r, t)),
        (Vec2::new(r, t), Vec2::new(r, m)),
        (Vec2::new(r, m), Vec2::new(r, b)),
        (Vec2::new(l, b), Vec2::new(r, b)),
        (Vec2::new(l, m), Vec2::new(l, b)),
        (Vec2::new(l, t), Vec2::new(l, m)),
        (Vec2::new(l, m), Vec2::new(r, m)),
    ];
    let mask = SEGMENTS[digit as usize % 10];
    for (k, (a, b)) in lines.iter().enumerate() {
        if mask & (1 << k) != 0 {
            gizmos.line_2d(*a, *b, color);
        }
    }
}
