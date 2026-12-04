//! The look: filled geometry, a glossy tar shader, generated level dressing
//! (see [`dressing`]) and a full-screen finish. V cycles between looks so they can be compared
//! in play. Every number comes from `visuals.ron` (see [`tuning`]).

mod burn;
mod cling;
mod coats;
mod critters;
pub(crate) mod dressing;
mod embers;
mod face;
mod feedback;
mod fill;
mod flame;
pub mod ink;
mod scene;
pub mod tuning;
pub mod wfc;

use bevy::asset::embedded_asset;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::{Core2d, Core2dSystems};
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::BoxedSystem;
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};
use tarborn_sim::Event;
use tarborn_sim::form::Form;
use tarborn_sim::moves::MoveKind;

use crate::toggles::{AddToggle, Toggles};
use crate::{Game, InputLatch, Room};
pub use dressing::Dressing;
use face::{Eye, Mood};
use fill::Fill;
use ink::{InkChoice, Lines, Tier};
pub use tuning::VisualTuning;
use tuning::{linear, srgb};

const TAR_SHADER: &str = "embedded://tarborn/visuals/shaders/tar.wesl";
const POST_SHADER: &str = "embedded://tarborn/visuals/shaders/post.wesl";
/// The tar shader holds this many outline points.
const MAX_TAR_POINTS: usize = 32;

/// Above the dressing's hanging parts, below the actors.
/// Oil and cushions: over the dressing's ground, under the stains.
const COATS_Z: f32 = -8.75;
const ACTORS_Z: f32 = 1.0;
const TAR_Z: f32 = 2.0;
/// Covers everything in the dark room, except the eyes above it.
const DARK_Z: f32 = 3.0;
const EYES_Z: f32 = 3.5;
/// The flame over Tar's body, under the dark.
const FLAME_Z: f32 = 2.5;

pub struct VisualsPlugin;

impl Plugin for VisualsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/tar.wesl");
        embedded_asset!(app, "shaders/post.wesl");
        app.add_plugins((
            Material2dPlugin::<TarMaterial>::default(),
            FullscreenMaterialPlugin::<PostEffect>::default(),
            dressing::DressingPlugin,
        ))
        .init_resource::<VisualTuning>()
        .init_resource::<Look>()
        .init_resource::<Faces>()
        .init_resource::<embers::Embers>()
        .init_resource::<feedback::ChainFeedback>()
        .init_resource::<InkChoice>()
        .add_toggle("look", "Look")
        .add_toggle("ink", "Ink lines")
        .add_systems(Startup, spawn_layers)
        .add_systems(
            Update,
            (
                tuning::reload,
                cycle_look,
                ink::cycle,
                apply_look,
                dressing::systems(),
                coats::update,
                observe_events,
                build_actors,
                build_flame,
                update_dark,
                update_tar,
                update_post,
            )
                .chain()
                .after(crate::follow_camera),
        );
    }
}

/// Which look is showing.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Look {
    /// The original outline drawing.
    Lines,
    /// Filled shapes, glossy tar, grain and vignette.
    #[default]
    Pitch,
    /// Pitch, dithered down to four colors.
    PitchDither,
}

impl Look {
    pub fn filled(self) -> bool {
        self != Look::Lines
    }
}

/// Darkens mark colors (telegraphs, rings, the HUD) so they read on the pale
/// background in the filled looks, keeping their hue. A no-op for the line
/// look. Outlines use [`Lines`] instead.
#[derive(Clone, Copy)]
pub struct Ink {
    max_lightness: Option<f32>,
}

impl Ink {
    pub fn new(look: Look, tuning: &VisualTuning) -> Self {
        Self {
            max_lightness: look.filled().then_some(tuning.ink.mark_lightness),
        }
    }

    pub fn apply(self, color: Color) -> Color {
        let Some(max) = self.max_lightness else {
            return color;
        };
        let mut c = Oklaba::from(color);
        c.lightness = c.lightness.min(max);
        c.into()
    }
}

/// The toggle menu's "Look" cycles lines, Pitch and dithered Pitch.
fn cycle_look(mut toggles: ResMut<Toggles>, mut look: ResMut<Look>) {
    if toggles.pressed("look") {
        *look = match *look {
            Look::Lines => Look::Pitch,
            Look::Pitch => Look::PitchDither,
            Look::PitchDither => Look::Lines,
        };
        info!("look: {:?}", *look);
    }
    let name = match *look {
        Look::Lines => "lines",
        Look::Pitch => "Pitch",
        Look::PitchDither => "Pitch, dithered",
    };
    toggles.show("look", name);
}

type AnyLayer = Or<(
    With<coats::CoatLayer>,
    With<ActorsLayer>,
    With<TarLayer>,
    With<EyesLayer>,
    With<FlameLayer>,
)>;

#[derive(Component)]
struct ActorsLayer;
#[derive(Component)]
struct TarLayer;
#[derive(Component)]
struct EyesLayer;
#[derive(Component)]
struct FlameLayer;
#[derive(Component)]
struct DarkLayer;

fn spawn_layers(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut colors: ResMut<Assets<ColorMaterial>>,
    mut tars: ResMut<Assets<TarMaterial>>,
) {
    let plain = colors.add(ColorMaterial::default());
    let blend = colors.add(ColorMaterial {
        alpha_mode: AlphaMode2d::Blend,
        ..default()
    });
    commands.spawn((
        EyesLayer,
        Mesh2d(meshes.add(Fill::default().into_mesh())),
        MeshMaterial2d(blend.clone()),
        Transform::from_xyz(0.0, 0.0, EYES_Z),
    ));
    commands.spawn((
        FlameLayer,
        Mesh2d(meshes.add(Fill::default().into_mesh())),
        MeshMaterial2d(blend.clone()),
        Transform::from_xyz(0.0, 0.0, FLAME_Z),
    ));
    commands.spawn((
        DarkLayer,
        Mesh2d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial2d(colors.add(ColorMaterial {
            color: Color::BLACK,
            alpha_mode: AlphaMode2d::Blend,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.0, DARK_Z),
        Visibility::Hidden,
    ));
    commands.spawn((
        coats::CoatLayer,
        Mesh2d(meshes.add(Fill::default().into_mesh())),
        MeshMaterial2d(plain.clone()),
        Transform::from_xyz(0.0, 0.0, COATS_Z),
    ));
    commands.spawn((
        ActorsLayer,
        Mesh2d(meshes.add(Fill::default().into_mesh())),
        MeshMaterial2d(plain),
        Transform::from_xyz(0.0, 0.0, ACTORS_Z),
    ));
    commands.spawn((
        TarLayer,
        Mesh2d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial2d(tars.add(TarMaterial::default())),
        Transform::from_xyz(0.0, 0.0, TAR_Z),
    ));
}

/// Shows or hides the filled layers and the finish to match the look.
fn apply_look(
    look: Res<Look>,
    tuning: Res<VisualTuning>,
    mut clear: ResMut<ClearColor>,
    mut layers: Query<&mut Visibility, AnyLayer>,
    camera: Single<(Entity, Has<PostEffect>), With<Camera2d>>,
    mut commands: Commands,
    mut lines_clear: Local<Option<Color>>,
) {
    if !look.is_changed() && !tuning.is_changed() {
        return;
    }
    // The filled looks take the background from the dressing set.
    let lines = *lines_clear.get_or_insert(clear.0);
    if !look.filled() {
        clear.0 = lines;
    }
    for mut visibility in &mut layers {
        *visibility = if look.filled() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    let (camera, has_post) = *camera;
    if look.filled() && !has_post {
        commands.entity(camera).insert(PostEffect::default());
    } else if !look.filled() && has_post {
        commands.entity(camera).remove::<PostEffect>();
    }
}

// ---------------------------------------------------------------- level

// ---------------------------------------------------------------- actors

/// What faces remember between frames, so they blend instead of snapping.
#[derive(Resource, Default)]
struct Faces {
    blob: Option<BlobMemory>,
    /// Seconds of wide eyes left on the blob.
    wide_left: f32,
    last_tick: u64,
}

struct BlobMemory {
    mood: Mood,
    gaze: Vec2,
    /// Where the eyes sit (world px) and how fast they move: they lag the
    /// body on a spring.
    eyes: Vec2,
    velocity: Vec2,
}

/// The dark room's opacity, or 0 elsewhere.
fn darkness(game: &Game, tuning: &VisualTuning) -> f32 {
    if game.room == Room::Dark {
        tuning.face.dark.alpha
    } else {
        0.0
    }
}

/// Feeds this frame's simulation events to the blob's face.
fn observe_events(
    mut game: ResMut<Game>,
    tuning: Res<VisualTuning>,
    time: Res<Time>,
    mut faces: ResMut<Faces>,
    mut chain: ResMut<feedback::ChainFeedback>,
) {
    let events = std::mem::take(&mut game.visual_events);
    let points = &game.sim.blob.positions;
    let at =
        points.iter().copied().sum::<Vec2>() / points.len().max(1) as f32 * crate::PIXELS_PER_METER;
    let links = game.sim.chain.len();
    chain.observe(&events, at, links, &game.sim.params.fuel, &tuning.chain);
    chain.advance(time.delta_secs(), &tuning.chain);
    let wide = events.iter().any(|e| {
        matches!(
            e,
            Event::Move(m) if matches!(
                m.kind,
                MoveKind::Lunge
                    | MoveKind::PinballBounce
                    | MoveKind::TimedBounce
                    | MoveKind::ShrinkBounce
            )
        )
    });
    if wide {
        faces.wide_left = tuning.face.blob.wide_time;
    }
    faces.wide_left = (faces.wide_left - time.delta_secs()).max(0.0);
}

/// Tar's outline in px, squashed against the surface it clings to. Fuel
/// never enters: the flame is light, not size.
fn tar_outline(game: &Game, alpha: f32, tuning: &VisualTuning) -> Vec<Vec2> {
    cling::clung_outline(
        &game.blob_outline(alpha),
        game.sim.movement.cling.as_ref(),
        &tuning.cling,
    )
}

type CameraOnly = (With<Camera2d>, Without<DarkLayer>);

/// Keeps the dark over the view in the dark room.
fn update_dark(
    game: Res<Game>,
    tuning: Res<VisualTuning>,
    look: Res<Look>,
    camera: Single<(&Transform, &Projection), CameraOnly>,
    window: Single<&Window>,
    layer: Single<
        (
            &MeshMaterial2d<ColorMaterial>,
            &mut Transform,
            &mut Visibility,
        ),
        With<DarkLayer>,
    >,
    mut colors: ResMut<Assets<ColorMaterial>>,
) {
    let (material, mut transform, mut visibility) = layer.into_inner();
    let alpha = darkness(&game, &tuning);
    if alpha <= 0.0 || !look.filled() {
        *visibility = Visibility::Hidden;
        return;
    }
    *visibility = Visibility::Inherited;
    let (camera, projection) = *camera;
    let zoom = match projection {
        Projection::Orthographic(ortho) => ortho.scale,
        _ => 1.0,
    };
    // Generous, so camera shake and rotation never show an edge.
    let size = Vec2::new(window.width(), window.height()) * zoom * 2.0;
    transform.translation = camera.translation.truncate().extend(DARK_Z);
    transform.scale = size.extend(1.0);
    if let Some(mut m) = colors.get_mut(&material.0) {
        m.color = srgb(tuning.face.dark.color).with_alpha(alpha);
    }
}

#[allow(clippy::too_many_arguments)]
fn build_actors(
    game: Res<Game>,
    latch: Res<InputLatch>,
    tuning: Res<VisualTuning>,
    look: Res<Look>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    ink_choice: Res<InkChoice>,
    chain: Res<feedback::ChainFeedback>,
    mut faces: ResMut<Faces>,
    actors: Single<&Mesh2d, With<ActorsLayer>>,
    eyes_layer: Single<&Mesh2d, With<EyesLayer>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if !look.filled() {
        return;
    }
    let alpha = fixed.overstep_fraction();
    let now = time.elapsed_secs();
    let blend = 1.0 - (-tuning.face.blend * time.delta_secs()).exp();
    let sim = &game.sim;
    let dark = darkness(&game, &tuning);
    let lines = Lines::characters(&tuning, &ink_choice);
    let mut fill = Fill::default();
    let mut eyes = Fill::default();
    let secs = time.elapsed_secs();
    scene::water(
        &mut fill,
        sim,
        &tuning.water,
        tuning.level.arc_tolerance,
        secs,
    );
    scene::props(&mut fill, sim, &tuning, secs);
    scene::rings(&mut fill, &chain, &tuning.chain);
    let outline = tar_outline(&game, alpha, &tuning);
    let level = flame::flame_look(sim.fuel.level, &tuning.flame);
    scene::halo(&mut fill, &outline, level, &tuning.flame);
    let border = lines.weight(Tier::Detail, 8.0);
    for enemy in &sim.critters.enemies {
        scene::critter(&mut fill, &mut eyes, enemy, &tuning.critters, secs, border);
    }

    if sim.tick < faces.last_tick {
        *faces = Faces::default();
    }
    faces.last_tick = sim.tick;
    blob_eyes(
        &mut eyes,
        &game,
        &latch,
        &tuning,
        &mut faces,
        alpha,
        now,
        time.delta_secs(),
        blend,
        dark,
        &lines,
    );

    for (layer, mesh) in [(&actors.0, fill), (&eyes_layer.0, eyes)] {
        if let Some(mut handle) = meshes.get_mut(layer) {
            *handle = mesh.into_mesh();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blob_eyes(
    eyes: &mut Fill,
    game: &Game,
    latch: &InputLatch,
    tuning: &VisualTuning,
    faces: &mut Faces,
    alpha: f32,
    now: f32,
    dt: f32,
    blend: f32,
    dark: f32,
    lines: &Lines,
) {
    let sim = &game.sim;
    let b = &tuning.face.blob;
    let outline = tar_outline(game, alpha, tuning);
    if outline.len() < 3 {
        return;
    }
    let center = outline.iter().copied().sum::<Vec2>() / outline.len() as f32;
    // Radius of a disc with the outline's area.
    let area = outline
        .iter()
        .zip(outline.iter().cycle().skip(1))
        .map(|(a, b)| a.perp_dot(*b))
        .sum::<f32>()
        .abs()
        * 0.5;
    let radius = (area / std::f32::consts::PI).sqrt().max(1.0);
    let facing = if sim.blob.velocity().x < 0.0 {
        -1.0
    } else {
        1.0
    };
    let home = center + Vec2::new(b.eyes.offset.0 * facing, b.eyes.offset.1) * radius;

    let look = b.look(|situation| match situation {
        face::Situation::Hurt => false,
        face::Situation::Wide => faces.wide_left > 0.0,
        face::Situation::ClingLimit => false,
        face::Situation::Shrunk => sim.form == Form::Shrunk,
        face::Situation::Idle => true,
    });
    let target = look.mood;

    let velocity = sim.blob.velocity();
    let free_gaze = if latch.stick != Vec2::ZERO {
        latch.stick.normalize_or_zero()
    } else if velocity.length() > 1.0 {
        velocity.normalize_or_zero() * 0.6
    } else {
        Vec2::new(facing * 0.4, (now * 0.4).sin() * 0.3)
    };
    let gaze = match look.gaze_at(now) {
        face::GazeTarget::Free => free_gaze,
        // Straight out of the screen: the eyes sit in the middle.
        face::GazeTarget::Viewer => Vec2::ZERO,
        // Toward the surface it is stopped at: the way the stick pushes.
        face::GazeTarget::Edge => latch.stick.normalize_or(Vec2::new(facing, 0.0)),
    };

    let mem = faces.blob.get_or_insert(BlobMemory {
        mood: b.idle().mood,
        gaze: Vec2::ZERO,
        eyes: home,
        velocity: Vec2::ZERO,
    });
    mem.mood = mem.mood.lerp(target, blend);
    mem.gaze = mem.gaze.lerp(gaze, blend);
    // A spring pulls the eyes home; they lag behind sudden moves.
    if mem.eyes.distance(home) > radius * 3.0 {
        mem.eyes = home;
        mem.velocity = Vec2::ZERO;
    }
    mem.velocity += (home - mem.eyes) * b.slosh_stiffness * dt;
    mem.velocity *= (-b.slosh_damping * dt).exp();
    mem.eyes += mem.velocity * dt;
    let lag = (mem.eyes - home).clamp_length_max(b.slosh_max * radius);
    mem.eyes = home + lag;

    let mood = mem.mood;
    let shut = if look.blinks {
        face::blink(now, 0.71, tuning.face.blink_every, tuning.face.blink_time)
    } else {
        0.0
    };
    let size = Vec2::new(b.eyes.size.0, b.eyes.size.1) * radius * mood.scale;
    let white = srgb(b.white);
    for off in face::eye_offsets(&b.eyes) {
        let local = Vec2::new(off.x * facing, off.y) * radius;
        let pos = mem.eyes + local + mem.gaze.clamp_length_max(1.0) * b.gaze_shift * radius;
        let side = if local.x.abs() > 1e-3 {
            local.x.signum()
        } else {
            -facing
        };
        if dark > 0.0 {
            face::draw_glow(
                eyes,
                pos,
                size.min_element() * tuning.face.dark.glow_radius,
                white,
                tuning.face.dark.glow_alpha,
            );
        }
        face::draw_eye(
            eyes,
            &Eye {
                center: pos,
                size,
                open: mood.open * (1.0 - shut),
                slant: mood.slant * side,
                gaze: mem.gaze,
                pupil: b.eyes.pupil * size.min_element() * mood.pupil,
                white,
                iris: srgb(b.pupil),
                lid: srgb(tuning.tar.body),
                crossed: false,
                x_width: tuning.face.x_width,
                border: lines.weight(Tier::Detail, size.min_element() * 0.5),
                border_color: srgb(b.border_color),
            },
        );
    }
}

/// The flame over Tar: embers born behind it, from the Fuel level.
#[allow(clippy::too_many_arguments)]
fn build_flame(
    game: Res<Game>,
    tuning: Res<VisualTuning>,
    look: Res<Look>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    mut embers: ResMut<embers::Embers>,
    layer: Single<&Mesh2d, With<FlameLayer>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if !look.filled() {
        embers.clear();
        return;
    }
    let outline = tar_outline(&game, fixed.overstep_fraction(), &tuning);
    if outline.len() < 3 {
        return;
    }
    let (lo, hi) = outline.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
        (lo.min(*p), hi.max(*p))
    });
    let source = embers::Source {
        center: (lo + hi) * 0.5,
        radius: (hi - lo).min_element() * 0.5,
        velocity: game.sim.blob.velocity() * crate::PIXELS_PER_METER,
    };
    let level = flame::flame_look(game.sim.fuel.level, &tuning.flame);
    embers.step(time.delta_secs(), source, level, &tuning.flame.embers);
    let mut fill = Fill::default();
    scene::embers(&mut fill, &embers, &tuning.flame);
    if let Some(mut mesh) = meshes.get_mut(&layer.0) {
        *mesh = fill.into_mesh();
    }
}

// ---------------------------------------------------------------- tar

#[derive(ShaderType, Clone, Debug, Default)]
pub struct TarUniform {
    points: [Vec4; MAX_TAR_POINTS / 2],
    count: u32,
    round: f32,
    bevel: f32,
    aa: f32,
    body: Vec4,
    highlight: Vec4,
    tint: Vec4,
    light: Vec4,
    strength: Vec4,
    /// rgb = ink color, a = ink width in pixels.
    outline: Vec4,
    /// rgb = pale inner line color, a = its strength.
    gap: Vec4,
    /// x = pale inner line width in pixels, y = share of the ink outside
    /// the silhouette.
    gap_width: Vec4,
    /// rgb = halo color, a = halo width in pixels outside the ink.
    halo: Vec4,
    /// x = glow, y = crack brightness, z = time (s), w = crack cell (px).
    flame: Vec4,
    /// rgb = ember color, a = crack width (px).
    ember: Vec4,
    /// rgb = hot color, a = unused.
    hot: Vec4,
    /// xy = body centre (px).
    center: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct TarMaterial {
    #[uniform(0)]
    tar: TarUniform,
}

impl Material2d for TarMaterial {
    fn fragment_shader() -> ShaderRef {
        TAR_SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

#[allow(clippy::too_many_arguments)]
fn update_tar(
    game: Res<Game>,
    tuning: Res<VisualTuning>,
    look: Res<Look>,
    ink_choice: Res<InkChoice>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    layer: Single<(&MeshMaterial2d<TarMaterial>, &mut Transform), With<TarLayer>>,
    mut materials: ResMut<Assets<TarMaterial>>,
) {
    if !look.filled() {
        return;
    }
    let (handle, mut transform) = layer.into_inner();
    let Some(mut material) = materials.get_mut(&handle.0) else {
        return;
    };
    let t = &tuning.tar;
    let outline = tar_outline(&game, fixed.overstep_fraction(), &tuning);
    let count = outline.len().min(MAX_TAR_POINTS);
    let u = &mut material.tar;
    u.points = [Vec4::ZERO; MAX_TAR_POINTS / 2];
    for (i, p) in outline.iter().take(count).enumerate() {
        let v = &mut u.points[i / 2];
        if i % 2 == 0 {
            v.x = p.x;
            v.y = p.y;
        } else {
            v.z = p.x;
            v.w = p.y;
        }
    }
    u.count = count as u32;
    u.round = t.round;
    u.bevel = t.bevel;
    u.aa = t.aa;
    u.body = linear(t.body);
    u.highlight = linear(t.highlight);
    u.light = Vec4::new(t.light.0, t.light.1, t.light.2, t.spec_power);
    u.strength = Vec4::new(t.spec_strength, t.rim_strength, t.rim_power, t.tint_body);
    // The ink: the actor tier around the blob, capped by its size.
    let lines = Lines::characters(&tuning, &ink_choice);
    let (lo, hi) = outline.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), v| {
        (lo.min(*v), hi.max(*v))
    });
    let radius = (hi - lo).min_element() * 0.5 + t.round;
    let ink = lines.weight(Tier::Outline, radius);
    let (outside, _) = lines.split(ink);
    let ink_color = lines.color().to_linear();
    let halo = lines.halo(ink);
    let halo_color = lines.halo_color().to_linear();
    u.halo = Vec4::new(halo_color.red, halo_color.green, halo_color.blue, halo);
    u.outline = Vec4::new(ink_color.red, ink_color.green, ink_color.blue, ink);
    // The pale line only makes sense alongside the ink.
    let gap = if ink > 0.0 {
        t.ink_gap.width.max(0.0)
    } else {
        0.0
    };
    u.gap = linear(t.ink_gap.color)
        .truncate()
        .extend(t.ink_gap.strength.clamp(0.0, 1.0));
    u.gap_width = Vec4::new(gap, if ink > 0.0 { outside / ink } else { 0.0 }, 0.0, 0.0);
    let flame = flame::flame_look(game.sim.fuel.level, &tuning.flame);
    let ember = linear(tuning.flame.ember);
    let centre = (lo + hi) * 0.5;
    u.flame = Vec4::new(
        flame.glow,
        flame.crack,
        time.elapsed_secs(),
        tuning.flame.crack_cell,
    );
    u.ember = ember.truncate().extend(tuning.flame.crack_width);
    u.hot = linear(tuning.flame.hot);
    u.center = Vec4::new(centre.x, centre.y, 0.0, 0.0);
    u.tint = match crate::tar_state_color(&game) {
        Some(color) => {
            let l = color.to_linear();
            Vec4::new(l.red, l.green, l.blue, 1.0)
        }
        None => Vec4::ZERO,
    };

    // Cover the outline plus the rounding, the ink and a margin for soft edges.
    let pad = t.round + outside + halo + t.aa + 2.0;
    let (lo, hi) = (lo - pad, hi + pad);
    transform.translation = ((lo + hi) * 0.5).extend(TAR_Z);
    transform.scale = (hi - lo).extend(1.0);
}

// ---------------------------------------------------------------- finish

/// The full-screen pass. Field order must match `Post` in post.wesl.
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default)]
#[extract_app(RenderApp)]
pub struct PostEffect {
    p0: Vec4,
    p1: Vec4,
    p2: Vec4,
    p3: Vec4,
    danger: Vec4,
    time: f32,
    grain: f32,
    grain_fps: f32,
    vignette: f32,
    vignette_start: f32,
    vignette_end: f32,
    dither: f32,
    dither_pixel: f32,
    dither_spread: f32,
    red_keep: f32,
}

impl FullscreenMaterial for PostEffect {
    fn fragment_shader() -> ShaderRef {
        POST_SHADER.into()
    }

    fn schedule() -> impl bevy::ecs::schedule::ScheduleLabel + Clone {
        Core2d
    }

    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system
            .in_set(Core2dSystems::PostProcess)
            .before(bevy::core_pipeline::tonemapping::tonemapping)
    }
}

fn update_post(
    tuning: Res<VisualTuning>,
    look: Res<Look>,
    time: Res<Time>,
    mut effects: Query<&mut PostEffect>,
) {
    let p = &tuning.post;
    for mut effect in &mut effects {
        *effect = PostEffect {
            p0: linear(p.palette[0]),
            p1: linear(p.palette[1]),
            p2: linear(p.palette[2]),
            p3: linear(p.palette[3]),
            danger: linear(p.danger),
            time: time.elapsed_secs(),
            grain: p.grain,
            grain_fps: p.grain_fps,
            vignette: p.vignette,
            vignette_start: p.vignette_start,
            vignette_end: p.vignette_end,
            dither: if *look == Look::PitchDither { 1.0 } else { 0.0 },
            dither_pixel: p.dither_pixel,
            dither_spread: p.dither_spread,
            red_keep: p.red_keep,
        };
    }
}
