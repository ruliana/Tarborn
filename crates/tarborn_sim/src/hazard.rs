//! Hazards: anything that resets Tar or kills a critter for good. W4 owns it.

use serde::{Deserialize, Serialize};

/// A kind of hazard, as a tag on solids and surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hazard {
    Spikes,
    Water,
}
