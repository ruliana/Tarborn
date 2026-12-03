//! What the player has done lately: a fold over the event stream.
//!
//! Not a second vocabulary. Each tick the chain keeps the events whose name
//! is listed in `fuel.ron` and pushes `(tick, name)` onto the trail; the
//! window and the maximum length prune it. W2 owns the behaviour.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::event::{Event, EventName};

/// A tick count since the start of the run.
pub type Tick = u64;

/// The trail of events that count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Chain {
    /// Oldest first.
    pub trail: VecDeque<(Tick, EventName)>,
}

impl Chain {
    /// Notes this tick's events. Which names count, the window and the
    /// maximum length come from the fuel parameters.
    pub fn push(&mut self, tick: Tick, events: &[Event], links: &[EventName]) {
        let _ = (tick, events, links);
    }

    /// How many links are on the trail.
    pub fn len(&self) -> usize {
        0
    }

    /// True when nothing has been done lately.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many different names are on the trail.
    pub fn variety(&self) -> usize {
        0
    }
}
