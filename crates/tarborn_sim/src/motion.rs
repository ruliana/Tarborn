//! What Tar is doing, answered once per tick.
//!
//! Fuel drain, camera, music and the stop score all read [`Motion`]; none of
//! them works it out for itself. W1 owns the classifier that sets it.

use serde::{Deserialize, Serialize};

/// Tar's way of moving right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motion {
    /// Off every surface.
    #[default]
    Airborne,
    /// On a surface and moving along it.
    Rolling,
    /// On a surface and (nearly) still.
    Stopped,
    /// Held to a wall or ceiling by the slime.
    Clinging,
}
