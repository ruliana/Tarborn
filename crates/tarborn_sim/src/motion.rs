//! What Tar is doing, answered once per tick.
//!
//! Fuel drain, camera, music and the stop score all read [`Motion`]; none of
//! them works it out for itself. `classify` is the one place it is worked out.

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

/// Works out Tar's [`Motion`] from what the body is doing. Called once per
/// tick, after the body has stepped; everything else reads the result.
pub fn classify(clinging: bool, on_floor: bool, speed: f32, rest_speed: f32) -> Motion {
    if clinging {
        Motion::Clinging
    } else if !on_floor {
        Motion::Airborne
    } else if speed > rest_speed {
        Motion::Rolling
    } else {
        Motion::Stopped
    }
}
