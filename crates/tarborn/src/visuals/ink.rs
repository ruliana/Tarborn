//! The one line style the filled looks share (`ink` in `visuals.ron`).
//!
//! Every outline follows the same rules, whatever it outlines:
//!
//! - **Hue** comes from the shape itself, darkened to `line_lightness`.
//! - **Weight** comes from the tier: [`Tier::Actor`] around what you fight
//!   and touch, [`Tier::Terrain`] around the ground, [`Tier::Detail`] for
//!   lines inside a shape.
//! - **Placement**: `outside` of the weight sits outside the silhouette and
//!   the rest eats into the shape, so outlines don't change sizes much.
//! - **Small things** never get a line wider than `max_share` of their
//!   smallest radius.
//! - Effects (portals, rings, stains) and the distance (hanging parts,
//!   skyline) get no ink, so the playfield reads first.
//!
//! The toggle menu's "Ink lines" scales every weight at once.

use bevy::prelude::*;

use super::tuning::VisualTuning;
use crate::toggles::Toggles;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Actor,
    Terrain,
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

/// The ink as it stands now: the tuning with the toggle's scale applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lines {
    lightness: f32,
    actor: f32,
    terrain: f32,
    detail: f32,
    outside: f32,
    max_share: f32,
}

impl Lines {
    pub fn new(tuning: &VisualTuning, choice: &InkChoice) -> Self {
        let i = &tuning.ink;
        let scale = choice.scale(tuning);
        Self {
            lightness: i.line_lightness,
            actor: i.actor.max(0.0) * scale,
            terrain: i.terrain.max(0.0) * scale,
            detail: i.detail.max(0.0) * scale,
            outside: i.outside.clamp(0.0, 1.0),
            max_share: i.max_share.max(0.0),
        }
    }

    /// The outline color for a shape of this color: same hue, darkened.
    pub fn color(&self, shape: Color) -> Color {
        let mut c = Oklaba::from(shape);
        if c.lightness <= self.lightness {
            return shape;
        }
        c.lightness = self.lightness;
        c.into()
    }

    /// The line weight for a tier around a shape whose smallest radius is
    /// `radius` (px).
    pub fn weight(&self, tier: Tier, radius: f32) -> f32 {
        let w = match tier {
            Tier::Actor => self.actor,
            Tier::Terrain => self.terrain,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Lines {
        Lines {
            lightness: 0.3,
            actor: 5.0,
            terrain: 4.0,
            detail: 2.0,
            outside: 0.3,
            max_share: 0.5,
        }
    }

    #[test]
    fn tiers_are_ordered_and_small_things_are_capped() {
        let l = lines();
        assert!(l.weight(Tier::Actor, 100.0) > l.weight(Tier::Terrain, 100.0));
        assert!(l.weight(Tier::Terrain, 100.0) > l.weight(Tier::Detail, 100.0));
        assert_eq!(l.weight(Tier::Actor, 4.0), 2.0);
    }

    #[test]
    fn split_adds_up_and_color_keeps_dark_colors() {
        let l = lines();
        let (o, i) = l.split(5.0);
        assert!((o + i - 5.0).abs() < 1e-5 && o < i);
        let dark = Color::srgb(0.05, 0.05, 0.05);
        assert_eq!(l.color(dark), dark);
        let pale = Oklaba::from(l.color(Color::srgb(0.9, 0.9, 0.9)));
        assert!(pale.lightness <= 0.3 + 1e-4);
    }
}
