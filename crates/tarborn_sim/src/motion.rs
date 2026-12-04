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

/// What Tar's [`Motion`] changed into, said once.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum MotionEvent {
    /// Tar touched down on a surface after a real fall, with no move of its
    /// own to say so (a bounce, a slam or a cling is the move). `speed` is
    /// how hard it came in, along the way in, in metres per second.
    Landed { speed: f32 },
}

/// The landing, if this tick had one: Tar was airborne, is on a surface
/// now, had been up for at least `min_air_time` seconds and came in at
/// `min_impact` or faster, and no move happened this tick.
pub fn landed(
    before: Motion,
    after: Motion,
    air_time: f32,
    impact: f32,
    a_move_happened: bool,
    p: &crate::moves::LandingParams,
) -> Option<MotionEvent> {
    let touched = matches!(after, Motion::Rolling | Motion::Stopped);
    (before == Motion::Airborne
        && touched
        && !a_move_happened
        && air_time >= p.min_air_time
        && impact >= p.min_impact)
        .then_some(MotionEvent::Landed { speed: impact })
}
