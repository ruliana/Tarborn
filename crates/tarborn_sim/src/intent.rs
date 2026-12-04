//! The player's two verbs, sampled once per tick.
//!
//! Tarborn is played with a stick and two buttons: Shrink (hold) and Expand
//! (press). Everything the simulation does with input starts from an
//! [`Intent`]; tapes record it.

use glam::Vec2;
use serde::{Deserialize, Serialize};

/// One button, as three facts about this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    /// Down right now.
    pub held: bool,
    /// Went down since the previous tick.
    pub pressed: bool,
    /// Went up since the previous tick.
    pub released: bool,
}

impl Button {
    /// The button on the tick it goes down.
    pub fn press() -> Self {
        Self {
            held: true,
            pressed: true,
            released: false,
        }
    }

    /// The button on a tick it stays down.
    pub fn hold() -> Self {
        Self {
            held: true,
            ..Self::default()
        }
    }

    /// The button on the tick it goes up.
    pub fn release() -> Self {
        Self {
            released: true,
            ..Self::default()
        }
    }
}

/// What the player wants this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Intent {
    /// Stick direction; each axis from -1 to 1.
    pub stick: Vec2,
    /// Hold to get small.
    pub shrink: Button,
    /// Press to expand, instantly.
    pub expand: Button,
}

impl Intent {
    /// The stick's horizontal push, or 0 while it is inside `deadzone`: the
    /// one place the deadzone is applied.
    pub fn push(&self, deadzone: f32) -> f32 {
        if self.stick.x.abs() > deadzone {
            self.stick.x
        } else {
            0.0
        }
    }

    /// Which way the stick points sideways, -1, 0 or 1, past `deadzone`.
    pub fn side(&self, deadzone: f32) -> f32 {
        let push = self.push(deadzone);
        if push == 0.0 { 0.0 } else { push.signum() }
    }
}
