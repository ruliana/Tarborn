//! Scenery items: things on a stage described as data. A set says what its
//! world is full of (a working desk: screens, paper, drinks, stationery; a
//! garage: tools, tyres, cans) as recipes of simple parts in a unit box.
//! The engine draws any recipe; a new stage is new data, not new code.
//!
//! A recipe is drawn into a box `width` by `height` px (each picked from its
//! range) standing on the floor. Part coordinates are shares of that box:
//! x from 0 (left) to 1 (right), y from 0 (bottom) to 1 (top).

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::Deserialize;

use super::set::Rgba;
use crate::visuals::fill::Fill;
use crate::visuals::wfc::Rng;

/// A point in the unit box.
pub type Pt = (f32, f32);

/// How far a part may stray outside the unit box (a handle, a cable).
pub const BOX_MARGIN: f32 = 0.05;

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum Part {
    /// A box, with its corners rounded by `round` (a share of the shorter side).
    Rect {
        from: Pt,
        to: Pt,
        color: String,
        #[serde(default)]
        round: f32,
    },
    Ellipse {
        center: Pt,
        radii: Pt,
        color: String,
    },
    /// A convex polygon.
    Poly { points: Vec<Pt>, color: String },
    /// A stroke through `points`, `width` a share of the box's width.
    Line {
        points: Vec<Pt>,
        width: f32,
        color: String,
    },
    /// `part` drawn `count` times (a number from the range), each copy moved
    /// on by `step` and by up to `jitter` either way. With `recolor`, every
    /// copy picks its colours again.
    Repeat {
        part: Box<Part>,
        count: (usize, usize),
        step: Pt,
        #[serde(default)]
        jitter: Pt,
        #[serde(default)]
        recolor: bool,
    },
}

/// One kind of scenery item.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Recipe {
    /// What kind of thing it is (electronics, paper, drink...): a set should
    /// mix several, so a stage reads as a place and not a pile of one thing.
    pub category: String,
    /// Box size in px.
    pub width: (f32, f32),
    pub height: (f32, f32),
    /// Colour slots: each drawn item picks one entry per slot.
    pub colors: BTreeMap<String, Vec<Rgba>>,
    pub parts: Vec<Part>,
}

impl Recipe {
    /// Checks a recipe is drawable: every slot has a colour, every part names
    /// a slot, and everything stays in the unit box (plus a small margin).
    pub fn validate(&self) -> Result<(), String> {
        if self.width.0 <= 0.0 || self.height.0 <= 0.0 {
            return Err("sizes must be above zero".into());
        }
        for (slot, colors) in &self.colors {
            if colors.is_empty() {
                return Err(format!("colour slot {slot} has no colour"));
            }
        }
        for part in &self.parts {
            self.check(part)?;
            let (lo, hi) = extent(part);
            let (min, max) = (-BOX_MARGIN - TOLERANCE, 1.0 + BOX_MARGIN + TOLERANCE);
            if lo.0 < min || lo.1 < min || hi.0 > max || hi.1 > max {
                return Err(format!(
                    "a part reaches ({:.2}, {:.2}) to ({:.2}, {:.2}), outside the box",
                    lo.0, lo.1, hi.0, hi.1
                ));
            }
        }
        Ok(())
    }

    fn check(&self, part: &Part) -> Result<(), String> {
        let slot = match part {
            Part::Rect { color, .. }
            | Part::Ellipse { color, .. }
            | Part::Poly { color, .. }
            | Part::Line { color, .. } => Some(color),
            Part::Repeat { part, count, .. } => {
                if count.0 > count.1 || count.1 == 0 {
                    return Err(format!("repeat count {count:?} is empty or backwards"));
                }
                return self.check(part);
            }
        };
        match slot {
            Some(slot) if !self.colors.contains_key(slot) => Err(format!(
                "a part uses colour slot {slot}, which is not defined"
            )),
            _ => Ok(()),
        }
    }
}

/// Slack for float error in the box check.
const TOLERANCE: f32 = 1e-4;
/// Segments in a rounded corner and in an ellipse.
const CORNER_SEGMENTS: usize = 5;
const ELLIPSE_SEGMENTS: usize = 20;

/// The corners of the box a part can reach, over every copy of a repeat.
fn extent(part: &Part) -> (Pt, Pt) {
    let grow = |points: &[Pt]| {
        points.iter().fold(
            ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)),
            |(lo, hi), p| {
                (
                    (lo.0.min(p.0), lo.1.min(p.1)),
                    (hi.0.max(p.0), hi.1.max(p.1)),
                )
            },
        )
    };
    match part {
        Part::Rect { from, to, .. } => grow(&[*from, *to]),
        Part::Ellipse { center, radii, .. } => grow(&[
            (center.0 - radii.0, center.1 - radii.1),
            (center.0 + radii.0, center.1 + radii.1),
        ]),
        Part::Poly { points, .. } | Part::Line { points, .. } => grow(points),
        Part::Repeat {
            part,
            count,
            step,
            jitter,
            ..
        } => {
            let (lo, hi) = extent(part);
            let n = count.1.saturating_sub(1) as f32;
            let (dx, dy) = (step.0 * n, step.1 * n);
            let (jx, jy) = (jitter.0.abs(), jitter.1.abs());
            (
                (lo.0 + dx.min(0.0) - jx, lo.1 + dy.min(0.0) - jy),
                (hi.0 + dx.max(0.0) + jx, hi.1 + dy.max(0.0) + jy),
            )
        }
    }
}

/// What a draw knows: where the box is and which colour each slot picked.
struct Canvas<'a> {
    recipe: &'a Recipe,
    origin: Vec2,
    size: Vec2,
    haze: (Color, f32),
    picks: BTreeMap<&'a str, usize>,
}

impl<'a> Canvas<'a> {
    fn repick(&mut self, rng: &mut Rng) {
        for (slot, colors) in &self.recipe.colors {
            let i = ((rng.next_f32() * colors.len() as f32) as usize).min(colors.len() - 1);
            self.picks.insert(slot, i);
        }
    }

    fn at(&self, p: Pt, offset: Pt) -> Vec2 {
        self.origin
            + Vec2::new(
                (p.0 + offset.0) * self.size.x,
                (p.1 + offset.1) * self.size.y,
            )
    }

    fn color(&self, slot: &str) -> Color {
        let colors = &self.recipe.colors[slot];
        let (r, g, b, a) = colors[self
            .picks
            .get(slot)
            .copied()
            .unwrap_or(0)
            .min(colors.len() - 1)];
        let fog = Srgba::from(self.haze.0);
        let k = self.haze.1.clamp(0.0, 1.0);
        Color::srgba(
            r + (fog.red - r) * k,
            g + (fog.green - g) * k,
            b + (fog.blue - b) * k,
            a,
        )
    }

    fn draw(&mut self, fill: &mut Fill, part: &Part, offset: Pt, rng: &mut Rng) {
        match part {
            Part::Rect {
                from,
                to,
                color,
                round,
            } => {
                let (a, b) = (self.at(*from, offset), self.at(*to, offset));
                let (lo, hi) = (a.min(b), a.max(b));
                let radius =
                    (round.max(0.0) * (hi - lo).min_element()).min((hi - lo).min_element() * 0.5);
                fill.polygon(&rounded_rect(lo, hi, radius), self.color(color));
            }
            Part::Ellipse {
                center,
                radii,
                color,
            } => {
                let radii = Vec2::new(radii.0 * self.size.x, radii.1 * self.size.y);
                fill.ellipse(
                    self.at(*center, offset),
                    radii,
                    0.0,
                    ELLIPSE_SEGMENTS,
                    self.color(color),
                );
            }
            Part::Poly { points, color } => {
                let points: Vec<Vec2> = points.iter().map(|p| self.at(*p, offset)).collect();
                fill.polygon(&points, self.color(color));
            }
            Part::Line {
                points,
                width,
                color,
            } => {
                let points: Vec<Vec2> = points.iter().map(|p| self.at(*p, offset)).collect();
                fill.polyline(&points, width * self.size.x, self.color(color));
            }
            Part::Repeat {
                part,
                count,
                step,
                jitter,
                recolor,
            } => {
                let span = count.1.saturating_sub(count.0) + 1;
                let n = count.0 + ((rng.next_f32() * span as f32) as usize).min(span - 1);
                for i in 0..n {
                    let shake = |j: f32, rng: &mut Rng| (rng.next_f32() * 2.0 - 1.0) * j;
                    let at = (
                        offset.0 + step.0 * i as f32 + shake(jitter.0, rng),
                        offset.1 + step.1 * i as f32 + shake(jitter.1, rng),
                    );
                    if *recolor {
                        self.repick(rng);
                    }
                    self.draw(fill, part, at, rng);
                }
            }
        }
    }
}

/// A rectangle with rounded corners, as a convex polygon.
fn rounded_rect(lo: Vec2, hi: Vec2, radius: f32) -> Vec<Vec2> {
    if radius <= 0.0 {
        return vec![lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
    }
    let corners = [
        (
            Vec2::new(hi.x - radius, lo.y + radius),
            -std::f32::consts::FRAC_PI_2,
        ),
        (Vec2::new(hi.x - radius, hi.y - radius), 0.0),
        (
            Vec2::new(lo.x + radius, hi.y - radius),
            std::f32::consts::FRAC_PI_2,
        ),
        (
            Vec2::new(lo.x + radius, lo.y + radius),
            std::f32::consts::PI,
        ),
    ];
    let mut points = Vec::with_capacity(corners.len() * (CORNER_SEGMENTS + 1));
    for (centre, start) in corners {
        for k in 0..=CORNER_SEGMENTS {
            let a = start + std::f32::consts::FRAC_PI_2 * k as f32 / CORNER_SEGMENTS as f32;
            points.push(centre + Vec2::from_angle(a) * radius);
        }
    }
    points
}

/// Draws `recipe` standing on `base`, its left edge at `x`, no wider than
/// `lot`. `haze` is the colour to fade toward and how far (0 keeps the
/// recipe's colours, 1 draws a plain silhouette).
pub fn draw_item(
    fill: &mut Fill,
    recipe: &Recipe,
    x: f32,
    lot: f32,
    base: f32,
    haze: (Color, f32),
    rng: &mut Rng,
) {
    let span = |(lo, hi): (f32, f32), rng: &mut Rng| lo + (hi - lo) * rng.next_f32();
    let width = span(recipe.width, rng).min(lot).max(1.0);
    let height = span(recipe.height, rng);
    let mut canvas = Canvas {
        recipe,
        origin: Vec2::new(x, base),
        size: Vec2::new(width, height),
        haze,
        picks: BTreeMap::new(),
    };
    canvas.repick(rng);
    for part in &recipe.parts {
        canvas.draw(fill, part, (0.0, 0.0), rng);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::dressing::set::{BUILT_IN, DressingSet, Structure};

    const FIXTURE: &str = r#"(
        category: "test", width: (100.0, 100.0), height: (80.0, 80.0),
        colors: {"a": [(1.0, 0.0, 0.0, 1.0)], "b": [(0.0, 1.0, 0.0, 1.0), (0.0, 0.0, 1.0, 1.0)]},
        parts: [
            Rect(from: (0.0, 0.0), to: (1.0, 0.5), color: "a"),
            Ellipse(center: (0.5, 0.8), radii: (0.2, 0.2), color: "b"),
        ],
    )"#;

    fn fixture() -> Recipe {
        ron::from_str(FIXTURE).unwrap()
    }

    fn haze_none() -> (Color, f32) {
        (Color::srgb(0.5, 0.5, 0.5), 0.0)
    }

    fn drawn(recipe: &Recipe, lot: f32, haze: (Color, f32), seed: u64) -> Fill {
        let mut fill = Fill::default();
        draw_item(
            &mut fill,
            recipe,
            1000.0,
            lot,
            200.0,
            haze,
            &mut Rng::new(seed),
        );
        fill
    }

    fn sets() -> Vec<DressingSet> {
        BUILT_IN
            .iter()
            .map(|(_, text)| ron::from_str(text).unwrap())
            .collect()
    }

    #[test]
    fn an_item_fills_its_box_standing_on_the_floor() {
        let (lo, hi) = drawn(&fixture(), 500.0, haze_none(), 1)
            .bounds()
            .expect("drew nothing");
        assert!(
            (lo.x - 1000.0).abs() < 0.5 && (hi.x - 1100.0).abs() < 0.5,
            "{lo} {hi}"
        );
        assert!(
            (lo.y - 200.0).abs() < 0.5 && (hi.y - 280.0).abs() < 0.5,
            "{lo} {hi}"
        );
    }

    #[test]
    fn an_item_never_overflows_a_narrow_lot() {
        let (lo, hi) = drawn(&fixture(), 60.0, haze_none(), 1)
            .bounds()
            .expect("drew nothing");
        assert!(lo.x >= 999.5 && hi.x <= 1060.5, "{lo} {hi}");
    }

    #[test]
    fn the_same_seed_draws_the_same_item() {
        let a = drawn(&fixture(), 500.0, haze_none(), 7);
        let b = drawn(&fixture(), 500.0, haze_none(), 7);
        assert_eq!(a.bounds(), b.bounds());
        assert_eq!(a.palette(), b.palette());
    }

    #[test]
    fn colour_slots_vary_between_items_but_not_inside_one() {
        let mut seen = Vec::new();
        for seed in 0..30 {
            let palette = drawn(&fixture(), 500.0, haze_none(), seed).palette();
            // Slot a is red; slot b is green or blue, one of them per item.
            assert_eq!(palette.len(), 2, "{palette:?}");
            if !seen.contains(&palette) {
                seen.push(palette);
            }
        }
        assert_eq!(seen.len(), 2, "slot b never varied: {seen:?}");
    }

    #[test]
    fn full_haze_is_a_silhouette_and_no_haze_keeps_the_colours() {
        let colour = Color::srgb(0.5, 0.5, 0.5);
        let keep = drawn(&fixture(), 500.0, (colour, 0.0), 3).palette();
        let fog = drawn(&fixture(), 500.0, (colour, 1.0), 3).palette();
        assert_eq!(keep.len(), 2, "{keep:?}");
        assert_eq!(fog.len(), 1, "{fog:?}");
        assert_eq!(fog[0][..3], [128, 128, 128]);
    }

    #[test]
    fn repeat_makes_copies_that_march_by_the_step_and_can_recolour() {
        let text = r#"(
            category: "test", width: (100.0, 100.0), height: (100.0, 100.0),
            colors: {"a": [(1.0, 0.0, 0.0, 1.0), (0.0, 1.0, 0.0, 1.0), (0.0, 0.0, 1.0, 1.0)]},
            parts: [Repeat(part: Rect(from: (0.0, 0.0), to: (1.0, 0.2), color: "a"),
                           count: (4, 4), step: (0.0, 0.25), recolor: true)],
        )"#;
        let recipe: Recipe = ron::from_str(text).unwrap();
        let fill = drawn(&recipe, 500.0, haze_none(), 2);
        let (_, hi) = fill.bounds().expect("drew nothing");
        assert!((hi.y - (200.0 + 100.0 * 0.95)).abs() < 0.5, "{hi}");
        assert!(fill.palette().len() >= 2, "recolor kept one colour");
    }

    #[test]
    fn a_bad_recipe_is_refused() {
        assert!(fixture().validate().is_ok());
        let mut unknown = fixture();
        unknown.colors.remove("b");
        assert!(unknown.validate().is_err(), "a part names a missing slot");
        let mut empty = fixture();
        empty.colors.get_mut("a").unwrap().clear();
        assert!(empty.validate().is_err(), "a slot has no colour");
        let mut outside = fixture();
        outside.parts.push(Part::Rect {
            from: (0.0, 0.0),
            to: (1.5, 0.5),
            color: "a".into(),
            round: 0.0,
        });
        assert!(outside.validate().is_err(), "a part leaves the box");
    }

    #[test]
    fn every_shipped_recipe_is_valid_and_draws_inside_its_size() {
        let mut checked = 0;
        for set in sets() {
            for (name, recipe) in &set.items {
                recipe
                    .validate()
                    .unwrap_or_else(|e| panic!("{}/{name}: {e}", set.name));
                for seed in 0..10 {
                    let fill = drawn(recipe, 100_000.0, haze_none(), seed);
                    let (lo, hi) = fill
                        .bounds()
                        .unwrap_or_else(|| panic!("{name} drew nothing"));
                    let margin = BOX_MARGIN + 0.01;
                    assert!(
                        hi.x - lo.x <= recipe.width.1 * (1.0 + 2.0 * margin),
                        "{name}: too wide"
                    );
                    assert!(
                        hi.y - lo.y <= recipe.height.1 * (1.0 + 2.0 * margin),
                        "{name}: too tall"
                    );
                    assert!(
                        lo.y >= 200.0 - recipe.height.1 * margin,
                        "{name}: under the floor"
                    );
                }
                checked += 1;
            }
        }
        assert!(checked >= 8, "only {checked} recipes ship");
    }

    #[test]
    fn every_item_a_skyline_names_exists() {
        for set in sets() {
            for layer in &set.skyline.layers {
                for (structure, _) in &layer.structures {
                    if let Structure::Item { name } = structure {
                        assert!(set.items.contains_key(name), "{}: no item {name}", set.name);
                    }
                }
            }
        }
    }

    /// The concept of a working desk: a place made of several kinds of
    /// everyday work things, not one kind and not factory scenery.
    #[test]
    fn the_desk_mixes_kinds_of_things_and_has_no_factory_scenery() {
        let set = sets()
            .into_iter()
            .find(|s| s.name == "Desk")
            .expect("a Desk set");
        let mut categories = Vec::new();
        let mut items = Vec::new();
        for layer in &set.skyline.layers {
            for (structure, weight) in &layer.structures {
                match structure {
                    Structure::Item { name } if *weight > 0.0 => {
                        let category = set.items[name].category.clone();
                        if !categories.contains(&category) {
                            categories.push(category);
                        }
                        if !items.contains(name) {
                            items.push(name.clone());
                        }
                    }
                    Structure::Tank { .. }
                    | Structure::Stack { .. }
                    | Structure::Tower { .. }
                    | Structure::Pine { .. }
                    | Structure::Tree { .. }
                    | Structure::Snag { .. } => panic!("the desk shows scenery from another place"),
                    _ => {}
                }
            }
        }
        assert!(categories.len() >= 4, "only {categories:?}");
        assert!(items.len() >= 8, "only {items:?}");
    }
}
