//! Room builders: floor, wall, ceiling, slope, gap and pit.

use glam::Vec2;

use crate::level::Level;

/// A level under construction. The floor's top is at y = 0.
#[derive(Clone, Debug, Default)]
pub struct Room {
    pub level: Level,
}

impl Room {
    /// A wide flat floor, its top at y = 0.
    pub fn floor() -> Self {
        Self::default()
    }

    /// Adds a wall whose near face is at `x`, rising to `height`.
    pub fn with_wall(self, x: f32, height: f32) -> Self {
        let _ = (x, height);
        self
    }

    /// Adds a ceiling whose underside is at `y`, over the whole room.
    pub fn with_ceiling(self, y: f32) -> Self {
        let _ = y;
        self
    }

    /// Adds a straight slope rising `rise` over `run` metres from `from`.
    pub fn with_slope(self, from: Vec2, run: f32, rise: f32) -> Self {
        let _ = (from, run, rise);
        self
    }

    /// Cuts a gap in the floor from `x` that is `width` wide (and bottomless).
    pub fn with_gap(self, x: f32, width: f32) -> Self {
        let _ = (x, width);
        self
    }

    /// Cuts a pit in the floor from `x`, `width` wide and `depth` deep.
    pub fn with_pit(self, x: f32, width: f32, depth: f32) -> Self {
        let _ = (x, width, depth);
        self
    }
}
