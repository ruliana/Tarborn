//! Every number of the look, read from `visuals.ron` and re-read while the game runs.

use std::path::Path;
use std::time::SystemTime;

use bevy::prelude::*;
use serde::Deserialize;

use super::baton::BatonLook;
use super::dressing::shape::ShapeParams;
use super::face::FaceLook;
use super::organic::OrganicLook;
use super::stains::StainLook;

/// The tuning file next to this crate's Cargo.toml. Its contents are also
/// compiled in, so the game still has a look when the file isn't there.
const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/visuals.ron");
const BUILT_IN: &str = include_str!("../../assets/visuals.ron");
/// Seconds between checks for an edited file.
const POLL: f32 = 0.5;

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

/// The one line style every outline in the filled looks shares. A line
/// takes its hue from the shape it outlines, darkened to `line_lightness`,
/// and its weight from its tier: thickest around what you fight and touch,
/// a step thinner around the ground, thin for lines inside a shape. Effects
/// (portals, rings, stains) and the distance (hanging parts, skyline) get no
/// ink, so the playfield reads first.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct InkLook {
    /// Outlines keep their hue but are darkened to at most this Oklab
    /// lightness.
    pub line_lightness: f32,
    /// Marks and telegraph lines over the scene (not outlines) are darkened
    /// to at most this Oklab lightness, so they read on the pale background.
    pub mark_lightness: f32,
    /// Silhouettes of Tar, enemies, what they hold and throw, and drops, px.
    pub actor: f32,
    /// The ground's open-air contour and hazards, px.
    pub terrain: f32,
    /// Lines inside a shape: eye rims, seams, edges of dressing pieces, px.
    pub detail: f32,
    /// Share of an outline drawn outside the silhouette (0..1); the rest
    /// eats into the shape, so 0 keeps everything its true size.
    pub outside: f32,
    /// A line is never wider than this share of its shape's smallest
    /// radius, so small things don't drown in ink.
    pub max_share: f32,
    /// Weight multipliers the toggle menu's "Ink lines" cycles (0 = off).
    pub scales: Vec<f32>,
    /// Index into `scales` used at the start.
    pub start: usize,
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
        ron::from_str(BUILT_IN).expect("the built-in visuals.ron parses")
    }
}

/// Re-reads the tuning file when it changes. A broken edit is reported and
/// the last good tuning stays in place.
pub fn reload(
    time: Res<Time>,
    mut tuning: ResMut<VisualTuning>,
    mut since: Local<f32>,
    mut seen: Local<Option<SystemTime>>,
) {
    *since += time.delta_secs();
    if *since < POLL {
        return;
    }
    *since = 0.0;
    let Ok(modified) = std::fs::metadata(Path::new(PATH)).and_then(|m| m.modified()) else {
        return;
    };
    if *seen == Some(modified) {
        return;
    }
    let first = seen.is_none();
    *seen = Some(modified);
    let text = match std::fs::read_to_string(PATH) {
        Ok(text) => text,
        Err(err) => return warn!("visuals.ron: {err}"),
    };
    match ron::from_str::<VisualTuning>(&text) {
        Ok(new) if new != *tuning => {
            if !first {
                info!("visuals.ron reloaded");
            }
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
}
