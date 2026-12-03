//! Hazards: anything that resets Tar or kills a critter for good. W4 owns it.

use serde::{Deserialize, Serialize};

use crate::level::Solid;

/// A kind of hazard, as a tag on solids and surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hazard {
    Spikes,
    Water,
}

/// A region of the level that carries a hazard tag. One concept for every
/// hazard: the world stage asks it, and nothing special-cases spikes or
/// water.
#[derive(Clone, Debug, PartialEq)]
pub struct HazardZone {
    pub hazard: Hazard,
    pub shape: Solid,
}
