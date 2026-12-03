//! Hazards: anything that resets Tar or kills a critter for good. W4 owns it.

use serde::{Deserialize, Serialize};

/// A kind of hazard, as a tag on solids and surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hazard {
    Spikes,
    Water,
}

/// A region of one hazard, in level coordinates. Until the world owns hazards
/// in the level (W4), the simulation carries them next to it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HazardZone {
    pub hazard: Hazard,
    pub min: glam::Vec2,
    pub max: glam::Vec2,
}

impl HazardZone {
    /// Whether the box `lo`..`hi` touches this zone.
    pub fn touches(&self, lo: glam::Vec2, hi: glam::Vec2) -> bool {
        self.min.x <= hi.x && self.min.y <= hi.y && self.max.x >= lo.x && self.max.y >= lo.y
    }
}
