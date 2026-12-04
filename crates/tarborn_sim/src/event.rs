//! What happened, named.
//!
//! The simulation names what it did: [`Event::Move`], [`Event::Hit`] and so
//! on. Fuel, chain, sound, music, camera and bots read events; nobody
//! re-infers a move from physics. Each workstream owns its own nested enum,
//! in its own module, so no two streams edit this file. An event lives one
//! tick; anything that remembers folds events into state.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::critters::CritterEvent;
use crate::fuel::FuelEvent;
use crate::hit::HitEvent;
use crate::motion::MotionEvent;
use crate::moves::MoveEvent;
use crate::props::WorldEvent;

/// The shared key for an event: `fuel.ron`, `sfx.ron`, `camera.ron` and
/// `music.ron` all name events this way, for example `Move.TimedBounce`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EventName(pub String);

impl fmt::Display for EventName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for EventName {
    fn from(name: &str) -> Self {
        Self(name.to_owned())
    }
}

/// Everything the simulation can announce.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    Move(MoveEvent),
    Motion(MotionEvent),
    Hit(HitEvent),
    Critter(CritterEvent),
    World(WorldEvent),
    Fuel(FuelEvent),
}

impl Event {
    /// The event's name: `Category.Name`. A move is named by its kind
    /// (`Move.Jump`); every other event by its variant
    /// (`Critter.KnockedOut`).
    pub fn name(&self) -> EventName {
        let (category, name) = match self {
            Event::Move(e) => ("Move", format!("{:?}", e.kind)),
            Event::Motion(e) => ("Motion", variant(e)),
            Event::Hit(e) => ("Hit", variant(e)),
            Event::Critter(e) => ("Critter", variant(e)),
            Event::World(e) => ("World", variant(e)),
            Event::Fuel(e) => ("Fuel", variant(e)),
        };
        EventName(format!("{category}.{name}"))
    }
}

/// The variant's name from its `Debug` text, without any fields.
fn variant(value: &impl fmt::Debug) -> String {
    format!("{value:?}")
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect()
}
