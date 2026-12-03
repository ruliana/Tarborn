//! Hazards: anything that resets Tar or kills a critter for good. W4 owns it.

use serde::{Deserialize, Serialize};

use crate::level::Solid;

/// A kind of hazard, as a tag on solids and surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

/// A region of the level that carries a hazard tag, as a shape. One concept
/// for every hazard: the world stage asks it, and nothing special-cases
/// spikes or water. The critters read it as its bounding box.
#[derive(Clone, Debug, PartialEq)]
pub struct HazardRegion {
    pub hazard: Hazard,
    pub shape: Solid,
}

impl HazardRegion {
    /// The box round the region, as the critters' zone.
    pub fn zone(&self) -> HazardZone {
        let (min, max) = self.shape.bounds();
        HazardZone {
            hazard: self.hazard,
            min,
            max,
        }
    }
}
