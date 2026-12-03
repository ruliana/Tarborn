//! Flat colour on the ground. A chunk paints blocks, triangles and arcs with
//! names from the set's palette; they are drawn over the ground's texture
//! and under its outline, with a line round each, so a few shapes read as a
//! keyboard, a mug or a book. Looks only: nothing here collides.

use bevy::prelude::*;
use tarborn_sim::Paint;

use super::set::DressingSet;
use crate::PIXELS_PER_METER;
use crate::visuals::fill::Fill;
use crate::visuals::ink::{Lines, Tier};
use crate::visuals::tuning::{Rgb, srgb};

/// One painted shape, in pixels, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// Convex parts that tile the shape (a bowl's band is not convex).
    pub parts: Vec<Vec<Vec2>>,
    /// The whole outline, for the line round it.
    pub outline: Vec<Vec2>,
    pub color: Rgb,
}

/// The patches for a level's paints, in order: later ones lie over earlier
/// ones. Arcs are flattened within `tolerance` metres.
pub fn patches(paints: &[Paint], set: &DressingSet, tolerance: f32) -> Vec<Patch> {
    let scale =
        |poly: Vec<Vec2>| -> Vec<Vec2> { poly.into_iter().map(|v| v * PIXELS_PER_METER).collect() };
    let _ = (paints, set, tolerance, scale);
    Vec::new()
}

/// Draws the patches: flat fills, then a line round each in the set's ink.
pub fn draw(patches: &[Patch], lines: &Lines, fill: &mut Fill) {
    for patch in patches {
        for part in &patch.parts {
            fill.polygon(part, srgb(patch.color));
        }
        let w = lines.weight(Tier::Detail, f32::MAX);
        if w > 0.0 && patch.outline.len() > 2 {
            let mut loop_ = patch.outline.clone();
            loop_.push(loop_[0]);
            fill.polyline(&loop_, w, lines.color());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::dressing::Dressing;
    use crate::visuals::ink::InkChoice;
    use crate::visuals::tuning::VisualTuning;
    use tarborn_sim::Solid;

    fn desk() -> DressingSet {
        let at = crate::visuals::dressing::set::BUILT_IN
            .iter()
            .position(|(name, _)| *name == "desk")
            .expect("the desk set is built in");
        Dressing::default().sets.swap_remove(at)
    }

    fn block(color: &str) -> Paint {
        Paint {
            color: color.to_string(),
            shape: Solid::rect(Vec2::new(0.0, 0.0), Vec2::new(2.0, 1.0)),
        }
    }

    #[test]
    #[ignore = "W9.7"]
    fn a_patch_takes_the_color_its_name_has_in_the_palette() {
        let set = desk();
        let p = patches(&[block("mug")], &set, 0.05);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].color, set.palette["mug"]);
        assert_ne!(p[0].color, set.body.fill);
    }

    #[test]
    #[ignore = "W9.7"]
    fn an_unknown_name_falls_back_to_the_body_fill() {
        let set = desk();
        let p = patches(&[block("no-such-colour")], &set, 0.05);
        assert_eq!(p[0].color, set.body.fill);
    }

    #[test]
    #[ignore = "W9.7"]
    fn patches_are_in_pixels_and_keep_their_order() {
        let set = desk();
        let p = patches(&[block("mug"), block("key")], &set, 0.05);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].color, set.palette["mug"]);
        assert_eq!(p[1].color, set.palette["key"]);
        let (lo, hi) = p[0]
            .outline
            .iter()
            .fold((Vec2::MAX, Vec2::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!((hi - lo - Vec2::new(2.0, 1.0) * PIXELS_PER_METER).length() < 0.01);
    }

    #[test]
    #[ignore = "W9.7"]
    fn an_arc_is_flattened_into_a_smooth_outline() {
        let set = desk();
        let half = Paint {
            color: "mug".into(),
            shape: Solid::with_bulges(
                vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)],
                vec![1.0, 0.0],
            ),
        };
        let p = patches(&[half], &set, 0.01);
        assert!(p[0].outline.len() > 8, "{} points", p[0].outline.len());
        assert!(!p[0].parts.is_empty());
    }

    #[test]
    #[ignore = "W9.7"]
    fn drawing_fills_flat_in_the_palette_colour() {
        let set = desk();
        let tuning = VisualTuning::default();
        let lines = Lines::dressing(&tuning, &InkChoice::default());
        let mut fill = Fill::default();
        draw(&patches(&[block("coffee")], &set, 0.05), &lines, &mut fill);
        let c = set.palette["coffee"];
        let want = [
            (c.0 * 255.0).round() as u8,
            (c.1 * 255.0).round() as u8,
            (c.2 * 255.0).round() as u8,
            255,
        ];
        assert!(
            fill.palette().contains(&want),
            "{:?} not in {:?}",
            want,
            fill.palette()
        );
    }

    #[test]
    fn the_desk_palette_has_the_colors_a_desk_needs() {
        let set = desk();
        for name in ["case", "key", "paper", "mug", "coffee", "metal"] {
            assert!(set.palette.contains_key(name), "desk palette lacks {name}");
        }
        for (name, c) in &set.palette {
            assert!(
                [c.0, c.1, c.2].iter().all(|v| (0.0..=1.0).contains(v)),
                "{name} is outside 0..1"
            );
        }
    }
}
