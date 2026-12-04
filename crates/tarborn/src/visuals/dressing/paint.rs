//! Flat colour on the ground. A chunk paints blocks, triangles and arcs with
//! names from the set's palette. The dressing is one of the palette's
//! entries: ground painted a flat colour is drawn flat, with a line round it,
//! and gets none of the dressing; ground painted with the dressing, or not
//! painted, gets it. A few flat shapes read as a keyboard, a mug or a book.
//! Looks only: nothing here collides.

use bevy::prelude::*;
use tarborn_sim::{Paint, Solid};

use super::set::{DressingSet, Swatch};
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

/// The patches for a level's paints. A paint of a solid's shape is drawn in
/// the order the solids were placed (a later solid lies over an earlier
/// one, as it does in the level); free paints lie over all of them, in the
/// order they were painted. Arcs are flattened within `tolerance` metres. A paint that names
/// the dressing makes no patch: it only says the ground under it is dressed.
pub fn patches(
    solids: &[Solid],
    paints: &[Paint],
    set: &DressingSet,
    tolerance: f32,
) -> Vec<Patch> {
    let scale =
        |poly: Vec<Vec2>| -> Vec<Vec2> { poly.into_iter().map(|v| v * PIXELS_PER_METER).collect() };
    let on_solid = |paint: &Paint| {
        solids
            .iter()
            .position(|s| s.vertices == paint.shape.vertices && s.bulges == paint.shape.bulges)
    };
    // Paints of solids by the solid's place, then free paints in their order.
    let mut order: Vec<(usize, usize)> = paints
        .iter()
        .enumerate()
        .map(|(i, p)| (on_solid(p).unwrap_or(usize::MAX), i))
        .collect();
    order.sort();
    order
        .into_iter()
        .filter_map(|(_, i)| {
            let paint = &paints[i];
            match set.swatch(&paint.color) {
                Swatch::Dressed => None,
                Swatch::Flat(color) => Some(Patch {
                    parts: paint
                        .shape
                        .convex_parts(tolerance)
                        .into_iter()
                        .map(scale)
                        .collect(),
                    outline: scale(paint.shape.outline(tolerance)),
                    color,
                }),
            }
        })
        .collect()
}

/// For each solid, whether the dressing applies to it: not when it is
/// painted a flat colour. A solid is painted by a paint of exactly its
/// shape (the editor's Paint tool makes those); the last such paint
/// decides, and one that names the dressing puts it back. A paint of some
/// other shape lies over the ground without changing it.
pub fn dressed(solids: &[Solid], paints: &[Paint], set: &DressingSet) -> Vec<bool> {
    solids
        .iter()
        .map(|solid| {
            let last = paints
                .iter()
                .rev()
                .find(|p| p.shape.vertices == solid.vertices && p.shape.bulges == solid.bulges);
            !matches!(last.map(|p| set.swatch(&p.color)), Some(Swatch::Flat(_)))
        })
        .collect()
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

    fn desk() -> DressingSet {
        let at = crate::visuals::dressing::set::BUILT_IN
            .iter()
            .position(|(name, _)| *name == "desk")
            .expect("the desk set is built in");
        Dressing::default().sets.swap_remove(at)
    }

    fn flat(set: &DressingSet, name: &str) -> Rgb {
        match set.palette[name] {
            Swatch::Flat(c) => c,
            Swatch::Dressed => panic!("{name} is not flat"),
        }
    }

    fn block(color: &str) -> Paint {
        Paint {
            color: color.to_string(),
            shape: Solid::rect(Vec2::new(0.0, 0.0), Vec2::new(2.0, 1.0)),
        }
    }

    #[test]
    fn a_patch_takes_the_color_its_name_has_in_the_palette() {
        let set = desk();
        let p = patches(&[], &[block("mug")], &set, 0.05);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].color, flat(&set, "mug"));
        assert_ne!(p[0].color, set.body.fill);
    }

    #[test]
    fn an_unknown_name_is_a_flat_body_fill_so_the_mistake_shows() {
        let set = desk();
        let p = patches(&[], &[block("no-such-colour")], &set, 0.05);
        assert_eq!(p[0].color, set.body.fill);
        assert_eq!(
            dressed(&[block("x").shape], &[block("no-such-colour")], &set),
            vec![false]
        );
    }

    #[test]
    fn patches_are_in_pixels_and_keep_their_order() {
        let set = desk();
        let p = patches(&[], &[block("mug"), block("key")], &set, 0.05);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].color, flat(&set, "mug"));
        assert_eq!(p[1].color, flat(&set, "key"));
        let (lo, hi) = p[0]
            .outline
            .iter()
            .fold((Vec2::MAX, Vec2::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!((hi - lo - Vec2::new(2.0, 1.0) * PIXELS_PER_METER).length() < 0.01);
    }

    #[test]
    fn an_arc_is_flattened_into_a_smooth_outline() {
        let set = desk();
        let half = Paint {
            color: "mug".into(),
            shape: Solid::with_bulges(
                vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)],
                vec![1.0, 0.0],
            ),
        };
        let p = patches(&[], &[half], &set, 0.01);
        assert!(p[0].outline.len() > 8, "{} points", p[0].outline.len());
        assert!(!p[0].parts.is_empty());
    }

    #[test]
    fn drawing_fills_flat_in_the_palette_colour() {
        let set = desk();
        let tuning = VisualTuning::default();
        let lines = Lines::dressing(&tuning, &InkChoice::default());
        let mut fill = Fill::default();
        draw(
            &patches(&[], &[block("coffee")], &set, 0.05),
            &lines,
            &mut fill,
        );
        let c = flat(&set, "coffee");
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
    fn ground_painted_flat_gets_no_dressing_and_the_rest_does() {
        let set = desk();
        let a = Solid::rect(Vec2::new(0.0, 0.0), Vec2::new(2.0, 1.0));
        let b = Solid::rect(Vec2::new(3.0, 0.0), Vec2::new(5.0, 1.0));
        let paints = [Paint {
            color: "case".into(),
            shape: a.clone(),
        }];
        assert_eq!(dressed(&[a, b], &paints, &set), vec![false, true]);
    }

    #[test]
    fn painting_with_the_dressing_puts_it_back_and_the_last_paint_wins() {
        let set = desk();
        let a = Solid::rect(Vec2::new(0.0, 0.0), Vec2::new(2.0, 1.0));
        let paint = |name: &str| Paint {
            color: name.into(),
            shape: a.clone(),
        };
        let solids = [a.clone()];
        assert_eq!(dressed(&solids, &[paint("wood")], &set), vec![true]);
        assert_eq!(
            dressed(&solids, &[paint("case"), paint("wood")], &set),
            vec![true]
        );
        assert_eq!(
            dressed(&solids, &[paint("wood"), paint("case")], &set),
            vec![false]
        );
        // The dressing is not a patch of colour.
        assert!(patches(&[], &[paint("wood")], &set, 0.05).is_empty());
    }

    #[test]
    fn a_free_paint_over_ground_leaves_the_ground_dressed() {
        let set = desk();
        let ground = Solid::rect(Vec2::new(-5.0, -1.0), Vec2::new(9.0, 0.0));
        let keys = Paint {
            color: "key".into(),
            shape: Solid::rect(Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.5)),
        };
        assert_eq!(dressed(&[ground], &[keys], &set), vec![true]);
    }

    #[test]
    fn patches_follow_the_order_the_solids_were_placed_and_free_paint_goes_last() {
        let set = desk();
        let low = Solid::rect(Vec2::new(0.0, 0.0), Vec2::new(4.0, 2.0));
        let high = Solid::rect(Vec2::new(1.0, 1.0), Vec2::new(3.0, 3.0));
        let on = |solid: &Solid, color: &str| Paint {
            color: color.into(),
            shape: solid.clone(),
        };
        let free = Paint {
            color: "key".into(),
            shape: Solid::rect(Vec2::new(1.0, 1.0), Vec2::new(2.0, 2.0)),
        };
        // Painted in the opposite order to how the solids lie.
        let paints = [free, on(&high, "mug"), on(&low, "case")];
        let p = patches(&[low.clone(), high.clone()], &paints, &set, 0.05);
        let colors: Vec<Rgb> = p.iter().map(|p| p.color).collect();
        assert_eq!(
            colors,
            vec![flat(&set, "case"), flat(&set, "mug"), flat(&set, "key")]
        );
    }

    #[test]
    fn the_desk_palette_has_the_dressing_and_the_flat_colors_a_desk_needs() {
        let set = desk();
        assert_eq!(set.palette.get("wood"), Some(&Swatch::Dressed));
        for name in ["case", "key", "paper", "mug", "coffee", "metal"] {
            assert!(
                matches!(set.palette.get(name), Some(Swatch::Flat(_))),
                "desk palette lacks flat {name}"
            );
        }
        for (name, swatch) in &set.palette {
            if let Swatch::Flat(c) = swatch {
                assert!(
                    [c.0, c.1, c.2].iter().all(|v| (0.0..=1.0).contains(v)),
                    "{name} is outside 0..1"
                );
            }
        }
    }
}
