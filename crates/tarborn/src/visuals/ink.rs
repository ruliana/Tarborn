//! The line style the filled looks share (`ink` in `visuals.ron`). Two
//! styles with the same rules: one for characters (Tar, enemies, what they
//! hold and throw, drops) and one for the dressing (the ground's contour,
//! hazards, seams and dressing pieces).
//!
//! - **Outlines** go around silhouettes: black ink, `outline` px, with a
//!   thin pale `halo` just outside it so the line reads on any background.
//! - **Detail** lines sit inside a shape (eye rims, seams, piece edges):
//!   the same ink, `detail` px, no halo.
//! - **Placement**: `outside` of an outline sits outside the silhouette and
//!   the rest eats into the shape, so outlines don't change sizes much.
//! - **Small things** never get a line wider than `max_share` of their
//!   smallest radius.
//! - Effects (portals, rings, stains) and the distance (hanging parts,
//!   skyline) get no ink, so the playfield reads first.
//!
//! The toggle menu's "Ink lines" scales every weight at once.

use bevy::prelude::*;

use super::face::grow;
use super::fill::Fill;
use super::tuning::{LineStyle, VisualTuning, srgb};
use crate::toggles::Toggles;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Around a silhouette, with the halo outside.
    Outline,
    /// Inside a shape.
    Detail,
}

/// Which of `ink.scales` is in use. Starts at `ink.start`; the toggle menu's
/// "Ink lines" cycles it.
#[derive(Resource, Default)]
pub struct InkChoice {
    picked: Option<usize>,
}

impl InkChoice {
    pub fn index(&self, tuning: &VisualTuning) -> usize {
        self.picked.unwrap_or(tuning.ink.start)
    }

    pub fn scale(&self, tuning: &VisualTuning) -> f32 {
        tuning
            .ink
            .scales
            .get(self.index(tuning))
            .copied()
            .unwrap_or(1.0)
            .max(0.0)
    }
}

pub fn cycle(
    mut toggles: ResMut<Toggles>,
    tuning: Res<VisualTuning>,
    mut choice: ResMut<InkChoice>,
) {
    let count = tuning.ink.scales.len().max(1);
    if toggles.pressed("ink") {
        choice.picked = Some((choice.index(&tuning) + 1) % count);
    }
    let scale = choice.scale(&tuning);
    let label = if scale <= 0.0 {
        "off".to_string()
    } else {
        format!("x{scale:.2}")
    };
    toggles.show("ink", &label);
}

/// A line style as it stands now: the tuning with the toggle's scale applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lines {
    color: Color,
    halo_color: Color,
    outline: f32,
    detail: f32,
    halo: f32,
    outside: f32,
    max_share: f32,
}

impl Lines {
    pub fn new(style: &LineStyle, scale: f32) -> Self {
        Self {
            color: srgb(style.color),
            halo_color: srgb(style.halo_color),
            outline: style.outline.max(0.0) * scale,
            detail: style.detail.max(0.0) * scale,
            // The halo keeps its width; it goes when the ink does.
            halo: if scale > 0.0 {
                style.halo.max(0.0)
            } else {
                0.0
            },
            outside: style.outside.clamp(0.0, 1.0),
            max_share: style.max_share.max(0.0),
        }
    }

    /// The characters' lines.
    pub fn characters(tuning: &VisualTuning, choice: &InkChoice) -> Self {
        Self::new(&tuning.ink.characters, choice.scale(tuning))
    }

    /// The dressing's lines.
    pub fn dressing(tuning: &VisualTuning, choice: &InkChoice) -> Self {
        Self::new(&tuning.ink.dressing, choice.scale(tuning))
    }

    pub fn color(&self) -> Color {
        self.color
    }

    pub fn halo_color(&self) -> Color {
        self.halo_color
    }

    /// The halo's width outside an outline of weight `w` (none without one).
    pub fn halo(&self, w: f32) -> f32 {
        if w > 0.0 { self.halo } else { 0.0 }
    }

    /// The line weight for a tier around a shape whose smallest radius is
    /// `radius` (px).
    pub fn weight(&self, tier: Tier, radius: f32) -> f32 {
        let w = match tier {
            Tier::Outline => self.outline,
            Tier::Detail => self.detail,
        };
        w.min(radius.max(0.0) * self.max_share)
    }

    /// How a line of weight `w` splits around the silhouette: (outside,
    /// inside) in px.
    pub fn split(&self, w: f32) -> (f32, f32) {
        (w * self.outside, w * (1.0 - self.outside))
    }
}

/// A star-shaped polygon (fanned from `middle`) with its outline and halo.
/// `radius` is the shape's smallest radius, which caps the line.
pub fn star(
    fill: &mut Fill,
    lines: &Lines,
    middle: Vec2,
    body: &[Vec2],
    radius: f32,
    color: Color,
) {
    let w = lines.weight(Tier::Outline, radius);
    let (out, inside) = lines.split(w);
    let halo = lines.halo(w);
    if halo > 0.0 {
        fill.star(middle, &grow(body, out + halo), lines.halo_color());
    }
    if w > 0.0 {
        fill.star(middle, &grow(body, out), lines.color());
    }
    fill.star(middle, &grow(body, -inside), color);
}

/// A disc with its outline and halo. Returns the radius left for the body.
pub fn circle(
    fill: &mut Fill,
    lines: &Lines,
    at: Vec2,
    r: f32,
    segments: usize,
    color: Color,
) -> f32 {
    let w = lines.weight(Tier::Outline, r);
    let (out, inside) = lines.split(w);
    let halo = lines.halo(w);
    if halo > 0.0 {
        fill.circle(at, r + out + halo, segments, lines.halo_color());
    }
    if w > 0.0 {
        fill.circle(at, r + out, segments, lines.color());
    }
    fill.circle(at, r - inside, segments, color);
    r - inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> LineStyle {
        LineStyle {
            color: (0.0, 0.0, 0.0),
            outline: 4.0,
            detail: 2.0,
            halo: 1.0,
            halo_color: (1.0, 1.0, 1.0),
            outside: 0.3,
            max_share: 0.5,
        }
    }

    #[test]
    fn outlines_beat_detail_and_small_things_are_capped() {
        let l = Lines::new(&style(), 1.0);
        assert!(l.weight(Tier::Outline, 100.0) > l.weight(Tier::Detail, 100.0));
        assert_eq!(l.weight(Tier::Outline, 4.0), 2.0);
        let (o, i) = l.split(5.0);
        assert!((o + i - 5.0).abs() < 1e-5 && o < i);
    }

    #[test]
    fn off_means_no_ink_and_no_halo() {
        let l = Lines::new(&style(), 0.0);
        let w = l.weight(Tier::Outline, 100.0);
        assert_eq!(w, 0.0);
        assert_eq!(l.halo(w), 0.0);
        let on = Lines::new(&style(), 1.5);
        assert_eq!(on.halo(on.weight(Tier::Outline, 100.0)), 1.0);
    }
}
