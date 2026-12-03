//! Hits: one rule decides every hit. W3 owns the behaviour.

use serde::{Deserialize, Serialize};

/// What the hit rule decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HitEvent {
    /// A hit landed.
    Landed,
    /// A hit was shrugged off.
    Shrugged,
}
