//! What the player has done lately: a fold over the event stream.
//!
//! Not a second vocabulary. Each tick the chain keeps the events whose name
//! is listed in `fuel.ron` and pushes `(tick, name)` onto the trail; the
//! window and the maximum length prune it. W2 owns the behaviour.

use std::collections::{BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::TICKS_PER_SECOND;
use crate::event::{Event, EventName};
use crate::fuel::FuelParams;

/// A tick count since the start of the run.
pub type Tick = u64;

/// The trail of events that count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Chain {
    /// Oldest first.
    pub trail: VecDeque<(Tick, EventName)>,
}

impl Chain {
    /// Notes this tick's events: the ones `params` lists become links,
    /// links older than the window drop off, and the trail is cut to the
    /// maximum length. Returns the fuel the new links are worth.
    ///
    /// A link is worth `links[name] * (1 + length_gain * len) * (1 +
    /// variety_gain * variety)`, with `len` and `variety` as the chain
    /// stood just before it: longer chains and mixed moves pay more.
    pub fn push(&mut self, tick: Tick, events: &[Event], params: &FuelParams) -> f32 {
        let window = (params.window * TICKS_PER_SECOND).round() as Tick;
        while self
            .trail
            .front()
            .is_some_and(|(at, _)| tick.saturating_sub(*at) > window)
        {
            self.trail.pop_front();
        }
        let mut gain = 0.0;
        for event in events {
            let name = event.name();
            let Some(base) = params.links.get(&name.0) else {
                continue;
            };
            let longer = 1.0 + params.length_gain * self.len() as f32;
            let mixed = 1.0 + params.variety_gain * self.variety() as f32;
            gain += base * longer * mixed;
            self.trail.push_back((tick, name));
            if self.trail.len() > params.max_len {
                self.trail.pop_front();
            }
        }
        gain
    }

    /// How many links are on the trail.
    pub fn len(&self) -> usize {
        self.trail.len()
    }

    /// True when nothing has been done lately.
    pub fn is_empty(&self) -> bool {
        self.trail.is_empty()
    }

    /// How many different names are on the trail.
    pub fn variety(&self) -> usize {
        self.trail
            .iter()
            .map(|(_, name)| name)
            .collect::<BTreeSet<_>>()
            .len()
    }
}
