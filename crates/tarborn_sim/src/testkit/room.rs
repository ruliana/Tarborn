//! Room builders: floor, wall, ceiling, slope, gap and pit.
//!
//! Room geometry is layout, not tuning, so the numbers here are exempt from
//! the no-magic-numbers scan (as `fixtures.rs` is).

use glam::Vec2;

use crate::level::{Level, Solid};

/// Half the width of every room, in metres.
const HALF_WIDTH: f32 = 100.0;
/// How far the floor reaches down, so nothing slips past its sides.
const DEEP: f32 = 1000.0;
/// Thickness of walls and ceilings.
const THICKNESS: f32 = 2.0;

/// A level under construction. The floor's top is at y = 0.
#[derive(Clone, Debug)]
pub struct Room {
    pub level: Level,
    /// Floor cuts: start x, width, and depth (None for bottomless).
    cuts: Vec<(f32, f32, Option<f32>)>,
    extras: Vec<Solid>,
}

impl Room {
    /// A wide flat floor, its top at y = 0.
    pub fn floor() -> Self {
        let mut room = Self {
            level: Level::default(),
            cuts: Vec::new(),
            extras: Vec::new(),
        };
        room.rebuild();
        room
    }

    /// Adds a wall whose near face is at `x` (a positive `x` is a wall to the
    /// right, a negative one to the left), rising to `height`.
    pub fn with_wall(mut self, x: f32, height: f32) -> Self {
        let (lo, hi) = if x >= 0.0 {
            (x, x + THICKNESS)
        } else {
            (x - THICKNESS, x)
        };
        self.extras
            .push(Solid::rect(Vec2::new(lo, 0.0), Vec2::new(hi, height)));
        self.rebuild();
        self
    }

    /// Adds a ceiling whose underside is at `y`, over the whole room.
    pub fn with_ceiling(mut self, y: f32) -> Self {
        self.extras.push(Solid::rect(
            Vec2::new(-HALF_WIDTH, y),
            Vec2::new(HALF_WIDTH, y + THICKNESS),
        ));
        self.rebuild();
        self
    }

    /// Adds a straight slope rising `rise` over `run` metres from `from`
    /// (a point on the floor), a wedge sitting on the floor.
    pub fn with_slope(mut self, from: Vec2, run: f32, rise: f32) -> Self {
        self.extras.push(Solid::convex(vec![
            from,
            from + Vec2::new(run, 0.0),
            from + Vec2::new(run, rise),
        ]));
        self.rebuild();
        self
    }

    /// Cuts a gap in the floor from `x` that is `width` wide (and bottomless).
    pub fn with_gap(mut self, x: f32, width: f32) -> Self {
        self.cuts.push((x, width, None));
        self.rebuild();
        self
    }

    /// Cuts a pit in the floor from `x`, `width` wide and `depth` deep.
    pub fn with_pit(mut self, x: f32, width: f32, depth: f32) -> Self {
        self.cuts.push((x, width, Some(depth)));
        self.rebuild();
        self
    }

    fn rebuild(&mut self) {
        let mut cuts = self.cuts.clone();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut solids = Vec::new();
        let mut from = -HALF_WIDTH;
        for &(x, width, depth) in &cuts {
            if x > from {
                solids.push(Solid::rect(Vec2::new(from, -DEEP), Vec2::new(x, 0.0)));
            }
            if let Some(depth) = depth {
                solids.push(Solid::rect(
                    Vec2::new(x, -DEEP),
                    Vec2::new(x + width, -depth),
                ));
            }
            from = from.max(x + width);
        }
        solids.push(Solid::rect(
            Vec2::new(from, -DEEP),
            Vec2::new(HALF_WIDTH, 0.0),
        ));
        solids.extend(self.extras.iter().cloned());
        self.level = Level {
            solids,
            ..Level::default()
        };
    }
}
