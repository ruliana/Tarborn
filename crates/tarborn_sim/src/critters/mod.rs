//! Critters: roles, behaviour and condition. W3 fills this in.

use serde::{Deserialize, Serialize};

/// What happened to a critter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CritterEvent {
    /// Hit out of action for the pass-out time.
    KnockedOut,
    /// Got back up.
    GotUp,
    /// Killed for good by a hazard.
    Died,
}
