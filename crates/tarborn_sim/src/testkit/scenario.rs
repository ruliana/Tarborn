//! Scripted scenarios: place Tar, script input, run, read.

use glam::Vec2;

use super::Room;
use crate::event::Event;
use crate::fuel::Fuel;
use crate::intent::Intent;
use crate::ladder::Rung;
use crate::moves::{MoveEvent, MoveKind};
use crate::sim::Sim;

/// A button, by verb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Shrink,
    Expand,
}

/// A moment inputs can be timed against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// The first tick Tar touches a surface after the script starts.
    Contact,
}

/// A world, a script of inputs and a record of what happened.
pub struct Scenario {
    pub sim: Sim,
    /// Every event so far, with the tick it came on.
    pub log: Vec<(u64, Event)>,
    /// Every input given, with the tick it was given on.
    pub inputs: Vec<(u64, Intent)>,
}

impl Scenario {
    /// A scenario in `room` with Tar at rest at the origin.
    pub fn new(room: Room) -> Self {
        Self {
            sim: Sim::new(room.level, Vec2::ZERO),
            log: Vec::new(),
            inputs: Vec::new(),
        }
    }

    /// Moves Tar's centre to `p`.
    pub fn tar_at(self, p: Vec2) -> Self {
        let _ = p;
        self
    }

    /// Runs with no input until Tar has rested on a surface for a moment.
    pub fn settle(self) -> Self {
        self
    }

    /// Lifts Tar `height` metres above where it rests and lets it fall,
    /// keeping any script already queued. Contact is predicted by running a
    /// copy of the world forward, so offsets from it are exact.
    pub fn drop_from(self, height: f32) -> Self {
        let _ = height;
        self
    }

    /// Queues a press of `verb` (down for one tick), on the next tick unless
    /// timed with [`at_tick`](Self::at_tick) or [`at_offset`](Self::at_offset).
    pub fn press(&mut self, verb: Verb) -> &mut Self {
        let _ = verb;
        self
    }

    /// Queues `verb` held for `ticks` ticks.
    pub fn hold(&mut self, verb: Verb, ticks: u32) -> &mut Self {
        let _ = (verb, ticks);
        self
    }

    /// Times the last queued input at an absolute tick.
    pub fn at_tick(&mut self, tick: u64) -> &mut Self {
        let _ = tick;
        self
    }

    /// Times the last queued input `offset` ticks from `anchor` (negative is
    /// before).
    pub fn at_offset(&mut self, anchor: Anchor, offset: i32) -> &mut Self {
        let _ = (anchor, offset);
        self
    }

    /// Runs `ticks` ticks, giving the queued input on their ticks.
    pub fn run(&mut self, ticks: u32) -> &mut Self {
        let _ = ticks;
        self
    }

    /// The tick of the first contact after the script started, if any.
    pub fn contact_tick(&self) -> Option<u64> {
        None
    }

    /// True when Tar rests on a surface.
    pub fn grounded(&self) -> bool {
        false
    }

    /// Every move so far, in order.
    pub fn moves(&self) -> Vec<MoveEvent> {
        Vec::new()
    }

    /// The highest Tar's centre reached above where the script started, in
    /// metres.
    pub fn peak_height(&self) -> f32 {
        0.0
    }

    /// Tar's speed now, in metres per second.
    pub fn speed(&self) -> f32 {
        0.0
    }

    /// The rung of the latest move of `kind`, if one happened.
    pub fn rung_of(&self, kind: MoveKind) -> Option<Rung> {
        let _ = kind;
        None
    }

    /// The fuel meter now.
    pub fn fuel(&self) -> Fuel {
        Fuel::default()
    }
}
