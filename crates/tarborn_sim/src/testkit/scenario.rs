//! Scripted scenarios: place Tar, script input, run, read.
//!
//! Test tooling, not game tuning: tolerances here are exempt from the
//! no-magic-numbers scan.

use glam::Vec2;

use super::Room;
use crate::blob::Blob;
use crate::event::Event;
use crate::fuel::Fuel;
use crate::intent::{Button, Intent};
use crate::ladder::Rung;
use crate::moves::{MoveEvent, MoveKind};
use crate::sim::Sim;

/// Speed under which Tar counts as at rest, in metres per second.
const REST_SPEED: f32 = 0.05;
/// Ticks Tar must stay at rest for a settle to finish.
const REST_TICKS: u32 = 30;
/// The most ticks a settle or a landing prediction runs.
const MAX_TICKS: u32 = 2000;

/// A button, by verb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Shrink,
    Expand,
}

/// A moment inputs can be timed against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// The first tick Tar touches a surface after being dropped.
    Contact,
}

#[derive(Clone, Copy, Debug)]
enum When {
    Tick(u64),
    Offset(Anchor, i32),
}

/// A queued input: `verb` goes down at `when` and stays down `len` ticks.
#[derive(Clone, Copy, Debug)]
struct Queued {
    when: When,
    verb: Verb,
    len: u32,
}

/// A world, a script of inputs and a record of what happened.
#[derive(Clone)]
pub struct Scenario {
    pub sim: Sim,
    /// Every event so far, with the tick it came on.
    pub log: Vec<(u64, Event)>,
    /// Every input given, with the tick it was given on.
    pub inputs: Vec<(u64, Intent)>,
    queue: Vec<Queued>,
    /// Stick pushes: first tick, length in ticks, direction.
    sticks: Vec<(u64, u32, Vec2)>,
    /// Where Tar rested when the script started.
    baseline: f32,
    peak: f32,
    /// Predicted by `drop_from`, so offsets from it can be placed exactly.
    predicted_contact: Option<u64>,
    airborne_seen: bool,
    contact: Option<u64>,
}

fn is_grounded(sim: &Sim) -> bool {
    sim.blob.support_normal().is_some()
}

impl Scenario {
    /// A scenario in `room` with Tar at rest at the origin.
    pub fn new(room: Room) -> Self {
        let sim = Sim::new(room.level, Vec2::ZERO);
        Self {
            baseline: sim.blob.center().y,
            peak: sim.blob.center().y,
            sim,
            log: Vec::new(),
            inputs: Vec::new(),
            queue: Vec::new(),
            sticks: Vec::new(),
            predicted_contact: None,
            airborne_seen: false,
            contact: None,
        }
    }

    /// Moves Tar's centre to `p`, at rest.
    pub fn tar_at(mut self, p: Vec2) -> Self {
        self.sim.blob = Blob::new(p, self.sim.blob.params.clone());
        self.baseline = p.y;
        self.peak = p.y;
        self
    }

    /// Runs with no input until Tar has rested on a surface for a moment.
    pub fn settle(mut self) -> Self {
        let mut at_rest = 0;
        for _ in 0..MAX_TICKS {
            self.step_once(Intent::default());
            let still = is_grounded(&self.sim) && self.speed() < REST_SPEED;
            at_rest = if still { at_rest + 1 } else { 0 };
            if at_rest >= REST_TICKS {
                break;
            }
        }
        self.baseline = self.sim.blob.center().y;
        self.peak = self.baseline;
        self.airborne_seen = false;
        self.contact = None;
        // What happened while settling (the landing) is not part of the test.
        self.log.clear();
        self
    }

    /// Lifts Tar `height` metres above where it rests and lets it fall,
    /// keeping any script already queued. Contact is predicted by running a
    /// copy of the world forward, so offsets from it are exact.
    pub fn drop_from(mut self, height: f32) -> Self {
        let lifted = self.sim.blob.center() + Vec2::new(0.0, height);
        self.sim.blob = Blob::new(lifted, self.sim.blob.params.clone());
        let mut copy = self.sim.clone();
        let mut airborne = false;
        self.predicted_contact = None;
        for _ in 0..MAX_TICKS {
            copy.step(&Intent::default());
            if !is_grounded(&copy) {
                airborne = true;
            } else if airborne {
                self.predicted_contact = Some(copy.tick);
                break;
            }
        }
        self.airborne_seen = false;
        self.contact = None;
        self
    }

    fn queue(&mut self, verb: Verb, len: u32) -> &mut Self {
        let next = self.sim.tick + 1;
        self.queue.push(Queued {
            when: When::Tick(next),
            verb,
            len,
        });
        self
    }

    /// Queues a press of `verb` (down for one tick), on the next tick unless
    /// timed with [`at_tick`](Self::at_tick) or [`at_offset`](Self::at_offset).
    pub fn press(&mut self, verb: Verb) -> &mut Self {
        self.queue(verb, 1)
    }

    /// Queues `verb` held for `ticks` ticks.
    pub fn hold(&mut self, verb: Verb, ticks: u32) -> &mut Self {
        self.queue(verb, ticks)
    }

    /// Pushes the stick toward `(x, y)` for `ticks` ticks from the next tick
    /// on. Later pushes win where they overlap.
    pub fn push(&mut self, x: f32, y: f32, ticks: u32) -> &mut Self {
        let next = self.sim.tick + 1;
        self.sticks.push((next, ticks, Vec2::new(x, y)));
        self
    }

    /// Releases the stick from the next tick on (a push of nothing).
    pub fn release_stick(&mut self) -> &mut Self {
        let next = self.sim.tick + 1;
        self.sticks.push((next, u32::MAX, Vec2::ZERO));
        self
    }

    /// Times the last queued input at an absolute tick.
    pub fn at_tick(&mut self, tick: u64) -> &mut Self {
        if let Some(last) = self.queue.last_mut() {
            last.when = When::Tick(tick);
        }
        self
    }

    /// Times the last queued input `offset` ticks from `anchor` (negative is
    /// before).
    pub fn at_offset(&mut self, anchor: Anchor, offset: i32) -> &mut Self {
        if let Some(last) = self.queue.last_mut() {
            last.when = When::Offset(anchor, offset);
        }
        self
    }

    fn start_of(&self, queued: &Queued) -> Option<u64> {
        match queued.when {
            When::Tick(t) => Some(t),
            When::Offset(Anchor::Contact, offset) => self
                .predicted_contact
                .or(self.contact)
                .map(|c| c.saturating_add_signed(i64::from(offset))),
        }
    }

    fn intent_at(&self, tick: u64) -> Intent {
        let mut intent = Intent::default();
        for &(start, len, stick) in &self.sticks {
            if tick >= start && tick - start < u64::from(len) {
                intent.stick = stick;
            }
        }
        for queued in &self.queue {
            let Some(start) = self.start_of(queued) else {
                continue;
            };
            let button = if tick == start {
                Button::press()
            } else if tick > start && tick < start + u64::from(queued.len) {
                Button::hold()
            } else if tick == start + u64::from(queued.len) {
                Button::release()
            } else {
                continue;
            };
            match queued.verb {
                Verb::Shrink => intent.shrink = button,
                Verb::Expand => intent.expand = button,
            }
        }
        intent
    }

    fn step_once(&mut self, intent: Intent) {
        let tick = self.sim.tick + 1;
        self.inputs.push((tick, intent));
        let events = self.sim.step(&intent);
        self.log.extend(events.into_iter().map(|e| (tick, e)));
        self.peak = self.peak.max(self.sim.blob.center().y);
        if !is_grounded(&self.sim) {
            self.airborne_seen = true;
        } else if self.airborne_seen && self.contact.is_none() {
            self.contact = Some(tick);
        }
    }

    /// Runs `ticks` ticks, giving the queued input on their ticks.
    pub fn run(&mut self, ticks: u32) -> &mut Self {
        for _ in 0..ticks {
            let intent = self.intent_at(self.sim.tick + 1);
            self.step_once(intent);
        }
        self
    }

    /// The tick of the first landing since Tar was placed or dropped, if any.
    pub fn contact_tick(&self) -> Option<u64> {
        self.contact
    }

    /// True when Tar rests on a surface.
    pub fn grounded(&self) -> bool {
        is_grounded(&self.sim)
    }

    /// Every move so far, in order.
    pub fn moves(&self) -> Vec<MoveEvent> {
        self.log
            .iter()
            .filter_map(|(_, e)| match e {
                Event::Move(m) => Some(*m),
                _ => None,
            })
            .collect()
    }

    /// The highest Tar's centre reached above where it rested when the
    /// script started, in metres.
    pub fn peak_height(&self) -> f32 {
        self.peak - self.baseline
    }

    /// Tar's speed now, in metres per second.
    pub fn speed(&self) -> f32 {
        self.sim.blob.velocity().length()
    }

    /// The rung of the latest move of `kind`, if one happened.
    pub fn rung_of(&self, kind: MoveKind) -> Option<Rung> {
        self.moves()
            .iter()
            .rev()
            .find(|m| m.kind == kind)
            .map(|m| m.rung)
    }

    /// The fuel meter now.
    pub fn fuel(&self) -> Fuel {
        self.sim.fuel
    }
}
