//! Every number of the look, read from `visuals.ron` and re-read while the game runs.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::Deserialize;
use tarborn_sim::EnemyKind;

use super::baton::BatonLook;
use super::dressing::shape::ShapeParams;
use super::face::{EyeSet, FaceLook};
use super::organic::OrganicLook;
use super::stains::StainLook;
use crate::tunable::{POLL, Watched};

/// The tuning file's copy compiled in, so the game still has a look when the
/// file isn't there; `assets/visuals.ron` on disk wins while the game runs.
const BUILT_IN: &str = include_str!("../../assets/visuals.ron");

pub type Rgb = (f32, f32, f32);

pub fn srgb(c: Rgb) -> Color {
    Color::srgb(c.0, c.1, c.2)
}

pub fn linear(c: Rgb) -> Vec4 {
    let l = srgb(c).to_linear();
    Vec4::new(l.red, l.green, l.blue, 1.0)
}

#[derive(Resource, Deserialize, Clone, Debug, PartialEq)]
pub struct VisualTuning {
    pub ink: InkLook,
    pub level: LevelLook,
    pub dressing: DressingLook,
    pub tar: TarLook,
    pub enemy: EnemyLook,
    pub portal: PortalLook,
    pub face: FaceLook,
    pub organic: OrganicLook,
    pub baton: BatonLook,
    pub stains: StainLook,
    pub post: PostLook,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct LevelLook {
    pub hazard: Rgb,
    pub spike_width: f32,
    pub spike_height: f32,
}

/// How the level dressing reads the shape; the pieces come from the sets in
/// `assets/dressing/`.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct DressingLook {
    /// The set shown first (B cycles sets).
    pub default_set: String,
    pub seed: u64,
    pub shape: ShapeParams,
    /// Depths up to this many px are stored for the body shader.
    pub depth_max: f32,
    /// How far past the level's bounds the outside is filled in.
    pub surround: f32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct TarLook {
    pub body: Rgb,
    pub highlight: Rgb,
    pub round: f32,
    pub bevel: f32,
    pub aa: f32,
    pub light: (f32, f32, f32),
    pub spec_power: f32,
    pub spec_strength: f32,
    pub rim_strength: f32,
    pub rim_power: f32,
    pub tint_body: f32,
    pub pickup_radius: f32,
    /// Drops that heal past the maximum are drawn this many times bigger.
    #[serde(default = "overheal_scale")]
    pub overheal_scale: f32,
    /// A pale line just inside the ink, so a dark line reads on a dark body.
    pub ink_gap: InkGap,
}

/// A pale line just inside the ink line, for things as dark as their ink
/// (the blob and its drops).
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct InkGap {
    /// Width in pixels (0 = none).
    pub width: f32,
    pub color: Rgb,
    /// How strongly it shows (0..1).
    pub strength: f32,
}

/// The ink (see `visuals::ink`): one style for characters and one for the
/// dressing, plus the toggle's scales.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct InkLook {
    pub characters: LineStyle,
    pub dressing: LineStyle,
    /// Marks and telegraph lines over the scene (not outlines) are darkened
    /// to at most this Oklab lightness, so they read on the pale background.
    pub mark_lightness: f32,
    /// Weight multipliers the toggle menu's "Ink lines" cycles (0 = off).
    pub scales: Vec<f32>,
    /// Index into `scales` used at the start.
    pub start: usize,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct LineStyle {
    /// The ink.
    pub color: Rgb,
    /// Outline weight around silhouettes, px.
    pub outline: f32,
    /// Weight of lines inside a shape, px.
    pub detail: f32,
    /// A pale line just outside every outline, px, for contrast.
    pub halo: f32,
    pub halo_color: Rgb,
    /// Share of an outline drawn outside the silhouette (0..1); the rest
    /// eats into the shape, so 0 keeps everything its true size.
    pub outside: f32,
    /// A line is never wider than this share of its shape's smallest
    /// radius, so small things don't drown in ink.
    pub max_share: f32,
}

fn overheal_scale() -> f32 {
    1.6
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct EnemyLook {
    pub fill: Rgb,
    pub open: Rgb,
    pub danger: Rgb,
    pub flash: Rgb,
    pub coat: Rgb,
    pub coat_width: f32,
    pub spit_radius_scale: f32,
    /// Health bars over hurt enemies at the start (the toggle menu flips it).
    pub health_bars: bool,
    /// Points around a round body.
    pub circle_points: usize,
    /// Every kind's body when knocked over.
    pub prone: BodyShape,
    /// Every kind's body passed out: a slumped mound whose top is where the
    /// blob stands on it (written in the radii of the collision circle).
    pub out: BodyShape,
    /// The clock over a passed-out body that shows when it wakes.
    pub out_clock: OutClock,
    /// Each kind's own look, by name.
    pub kinds: BTreeMap<EnemyKind, KindLook>,
}

impl EnemyLook {
    /// The look of `kind`. Every kind has one (checked on loading).
    pub fn kind(&self, kind: EnemyKind) -> &KindLook {
        &self.kinds[&kind]
    }
}

/// One kind of enemy's look.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct KindLook {
    pub shape: BodyShape,
    /// Its outline in the line look.
    pub line_color: Rgb,
    pub eyes: EyeSet,
    /// Share of its radius its body rises as it winds up (a slam you can read).
    pub rise: f32,
    /// It holds a baton (shield and weapon).
    pub baton: bool,
    /// A ring shows its hitbox while the attack is out.
    pub strike_ring: bool,
    /// Searching gets a mark over its head (not on kinds that always search).
    pub marks_searching: bool,
}

/// The clock over a body that is out: a ring whose wedge empties as the
/// time runs out.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct OutClock {
    /// Ring radius and the gap above the body's top, in pixels.
    pub radius: f32,
    pub lift: f32,
    /// Segments around the ring.
    pub segments: usize,
    pub ring: Rgb,
    /// The wedge of time left.
    pub left: Rgb,
    /// The wedge once it is nearly up.
    pub waking: Rgb,
    /// Below this share of the time left the wedge turns `waking`.
    pub waking_share: f32,
}

/// A body outline in body radii, written facing right: x toward the facing
/// side, y up.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum BodyShape {
    Circle,
    /// Corners, counter-clockwise.
    Polygon(Vec<Vec2>),
}

/// Portals: a swirl of particles flowing into a mouth. While a portal
/// telegraphs, the swirl speeds up, tightens, grows and turns to danger red,
/// then a ring bursts out as it spits.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct PortalLook {
    pub particles: usize,
    /// Outer radius of the swirl, in metres.
    pub radius: f32,
    /// Share of `radius` where particles vanish into the mouth.
    pub inner: f32,
    /// Particle radius in pixels, idle and at full charge.
    pub particle_size: f32,
    pub charged_particle_size: f32,
    /// Turns per second around the mouth, idle and at full charge.
    pub swirl_hz: f32,
    pub charged_swirl_hz: f32,
    /// Trips per second from the edge into the mouth, idle and charged.
    pub inflow_hz: f32,
    pub charged_inflow_hz: f32,
    /// How much the swirl tightens at full charge (share of `radius` kept).
    pub charged_radius: f32,
    /// Radians a particle turns per unit of the radius it travels in:
    /// higher values curl the arms more.
    pub curl: f32,
    /// How many spiral arms the particles are spread over.
    pub arms: f32,
    /// Share of the trip (rim to mouth) spent fading in, and again fading out.
    pub fade: f32,
    pub color: Rgb,
    pub charged_color: Rgb,
    /// The dark mouth at full charge, as a share of `radius`.
    pub mouth: f32,
    pub mouth_color: Rgb,
    /// Seconds the spit ring lasts, how far it grows (share of `radius`)
    /// and its line width in pixels.
    pub burst_time: f32,
    pub burst_radius: f32,
    pub burst_width: f32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct PostLook {
    pub grain: f32,
    pub grain_fps: f32,
    pub vignette: f32,
    pub vignette_start: f32,
    pub vignette_end: f32,
    pub dither_pixel: f32,
    pub dither_spread: f32,
    pub palette: [Rgb; 4],
    pub danger: Rgb,
    pub red_keep: f32,
}

impl Default for VisualTuning {
    fn default() -> Self {
        VisualTuning::parse(BUILT_IN).expect("the built-in visuals.ron parses")
    }
}

impl VisualTuning {
    /// Parses a `visuals.ron`, checking every enemy kind has a look.
    pub fn parse(text: &str) -> Result<Self, String> {
        let tuning: VisualTuning = ron::from_str(text).map_err(|e| e.to_string())?;
        if let Some(kind) = EnemyKind::ALL
            .iter()
            .find(|k| !tuning.enemy.kinds.contains_key(k))
        {
            return Err(format!("enemy.kinds: {kind:?} has no look"));
        }
        Ok(tuning)
    }
}

/// Re-reads the tuning file when it changes. A broken edit is reported and
/// the last good tuning stays in place.
pub fn reload(time: Res<Time>, mut tuning: ResMut<VisualTuning>, mut file: Local<Option<Watched>>) {
    let file = file.get_or_insert_with(|| Watched::asset("visuals.ron"));
    let Some(text) = file.poll(time.delta_secs(), POLL) else {
        return;
    };
    match VisualTuning::parse(&text) {
        Ok(new) if new != *tuning => {
            info!("visuals.ron reloaded");
            *tuning = new;
        }
        Ok(_) => {}
        Err(err) => warn!("visuals.ron: {err}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn built_in_tuning_parses() {
        let _ = super::VisualTuning::default();
    }

    #[test]
    fn a_kind_without_a_look_is_refused() {
        let text = super::BUILT_IN.replace("Brute: (", "Unknown: (");
        assert!(super::VisualTuning::parse(&text).is_err());
    }
}
