//! Engine-free simulation core for Tarborn.
//!
//! Everything that decides how the game plays lives here, with no Bevy
//! dependency, so it can be unit tested headlessly and stays deterministic.
//! The game crate only feeds it input and draws the result.

pub mod beat;
pub mod blob;
pub mod chain;
pub mod cling;
pub mod critters;
pub mod event;
pub mod form;
pub mod fuel;
pub mod hazard;
pub mod hit;
pub mod intent;
pub mod ladder;
pub mod level;
pub mod motion;
pub mod moves;
pub mod params;
pub mod props;
pub mod sim;
pub mod testkit;

pub use beat::{BeatClock, BeatPosition, BeatSnap};
pub use blob::{Blob, BlobParams, TarModes};
pub use event::{Event, EventName};
pub use intent::{Button, Intent};
pub use level::{Level, Solid, SurfaceKind};
pub use params::{SimParams, WorldParams};
pub use sim::{Params, Sim, Stage};

/// The fixed simulation rate. Gameplay always advances in steps of this size,
/// regardless of the display's frame rate.
// fixed: tapes, replays and generated chunks are recorded at this rate.
pub const TICKS_PER_SECOND: f32 = 120.0;
pub const DT: f32 = 1.0 / TICKS_PER_SECOND;

/// Which side of `from` (along x) `x` is on: 1 for right, -1 for left. Right
/// on it counts as right, so something always has a side to go to.
pub fn side(x: f32, from: f32) -> f32 {
    if x >= from { 1.0 } else { -1.0 }
}
