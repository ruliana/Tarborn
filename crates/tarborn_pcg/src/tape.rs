//! Input tapes: what a player (or a bot) does, as a list of changes to the
//! two buttons and the stick, and a headless runner that plays a tape in
//! the simulation and records what happened.
//!
//! A tape stores levels (what is held from a tick on); the runner turns two
//! consecutive levels into the [`Intent`] the simulation reads, with the
//! press and release edges, the same way the game reads a controller.

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::motion::Motion;
use tarborn_sim::{Button, Event, Intent, Sim};

use crate::ChunkError;

/// The whole controller at one moment: two buttons and a stick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Buttons {
    /// Shrink held.
    pub shrink: bool,
    /// Expand held.
    pub expand: bool,
    /// Stick direction; longer than 1 is clamped.
    pub stick: Vec2,
}

impl Buttons {
    pub const NONE: Self = Self {
        shrink: false,
        expand: false,
        stick: Vec2::ZERO,
    };

    pub fn stick(stick: Vec2) -> Self {
        Self {
            stick,
            ..Self::NONE
        }
    }

    pub fn with_shrink(mut self) -> Self {
        self.shrink = true;
        self
    }

    pub fn with_expand(mut self) -> Self {
        self.expand = true;
        self
    }
}

/// From `tick` on, the controller reads `buttons`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub tick: u64,
    pub buttons: Buttons,
}

/// A plan of input: changes sorted by tick. Before the first change nothing
/// is held.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tape {
    pub changes: Vec<Change>,
}

impl Tape {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a change at `tick`, replacing any change already at that tick.
    pub fn at(mut self, tick: u64, buttons: Buttons) -> Self {
        self.set(tick, buttons);
        self
    }

    /// Adds a change at `tick`, keeping the list sorted.
    pub fn set(&mut self, tick: u64, buttons: Buttons) {
        match self.changes.binary_search_by_key(&tick, |c| c.tick) {
            Ok(i) => self.changes[i].buttons = buttons,
            Err(i) => self.changes.insert(i, Change { tick, buttons }),
        }
    }

    /// The tick of the last change, or 0.
    pub fn last_tick(&self) -> u64 {
        self.changes.last().map_or(0, |c| c.tick)
    }

    /// What is held at `tick`.
    pub fn buttons_at(&self, tick: u64) -> Buttons {
        match self.changes.binary_search_by_key(&tick, |c| c.tick) {
            Ok(i) => self.changes[i].buttons,
            Err(0) => Buttons::NONE,
            Err(i) => self.changes[i - 1].buttons,
        }
    }

    /// The simulation input for `tick`: a button counts as pressed on the
    /// tick it goes down and released on the tick it comes up.
    pub fn intent(&self, tick: u64) -> Intent {
        self.intent_after(tick, Buttons::NONE)
    }

    /// Like [`Tape::intent`], for a tape that carries on from `last` being
    /// held on the tick before it starts.
    pub fn intent_after(&self, tick: u64, last: Buttons) -> Intent {
        let now = self.buttons_at(tick);
        let before = if tick == 0 {
            last
        } else {
            self.buttons_at(tick - 1)
        };
        intent(now, before)
    }

    /// The tape as RON text.
    pub fn to_ron(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .expect("a tape always serialises")
    }

    /// A tape from RON text.
    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        let tape: Self = ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))?;
        if tape.changes.windows(2).any(|w| w[0].tick >= w[1].tick) {
            return Err(ChunkError::Parse(
                "a tape's changes must be in strictly increasing tick order".to_string(),
            ));
        }
        Ok(tape)
    }
}

/// One button on a tick, from what was held now and the tick before.
fn button(now: bool, before: bool) -> Button {
    Button {
        held: now,
        pressed: now && !before,
        released: !now && before,
    }
}

/// The simulation input for `now`, given what was held the tick before.
pub fn intent(now: Buttons, before: Buttons) -> Intent {
    Intent {
        stick: now.stick.clamp_length_max(1.0),
        shrink: button(now.shrink, before.shrink),
        expand: button(now.expand, before.expand),
    }
}

/// What was true of Tar at the end of one tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub tick: u64,
    pub motion: Motion,
    pub position: Vec2,
    /// Speed in metres per second.
    pub speed: f32,
    /// Fuel level, from 0 to 1.
    pub fuel: f32,
    /// Links on the chain.
    pub chain: usize,
}

impl Sample {
    /// Reads the world as it stands after a tick.
    pub fn of(sim: &Sim) -> Self {
        Self {
            tick: sim.tick,
            motion: sim.motion,
            position: sim.blob.center(),
            speed: sim.blob.velocity().length(),
            fuel: sim.fuel.level,
            chain: sim.chain.len(),
        }
    }
}

/// What happened while a tape played.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    /// Ticks simulated.
    pub ticks: u64,
    /// Every simulation event, with the tick it happened on (counting from 0).
    pub events: Vec<(u64, Event)>,
    /// Tar after every tick, in order.
    pub samples: Vec<Sample>,
}

impl Run {
    /// Notes one tick the simulation just ran, with the events it returned.
    pub fn record(&mut self, sim: &Sim, events: &[Event]) {
        let tick = self.ticks;
        self.events
            .extend(events.iter().cloned().map(|e| (tick, e)));
        self.samples.push(Sample::of(sim));
        self.ticks += 1;
    }

    /// Adds `other`, played after this, to the end of this run: its ticks
    /// and events carry on from where this one stopped.
    pub fn append(&mut self, other: Run) {
        let shift = self.ticks;
        self.events
            .extend(other.events.into_iter().map(|(t, e)| (t + shift, e)));
        self.samples
            .extend(other.samples.into_iter().map(|s| Sample {
                tick: s.tick + shift,
                ..s
            }));
        self.ticks += other.ticks;
    }

    /// The names of the moves performed, in order.
    pub fn moves(&self) -> Vec<tarborn_sim::EventName> {
        self.events
            .iter()
            .filter(|(_, e)| matches!(e, Event::Move(_)))
            .map(|(_, e)| e.name())
            .collect()
    }
}

/// Plays `tape` for `ticks` ticks. `sim` is left in its final state.
pub fn play(sim: &mut Sim, tape: &Tape, ticks: u64) -> Run {
    play_until(sim, tape, ticks, |_| false)
}

/// Like [`play`], but also stops once `done` says so after a tick.
pub fn play_until(sim: &mut Sim, tape: &Tape, ticks: u64, done: impl FnMut(&Sim) -> bool) -> Run {
    play_after(sim, tape, Buttons::NONE, ticks, done)
}

/// Like [`play_until`], for a tape that carries on from `last` being held
/// on the tick before it starts.
pub fn play_after(
    sim: &mut Sim,
    tape: &Tape,
    last: Buttons,
    ticks: u64,
    mut done: impl FnMut(&Sim) -> bool,
) -> Run {
    let mut run = Run::default();
    for tick in 0..ticks {
        let events = sim.step(&tape.intent_after(tick, last));
        run.events.extend(events.into_iter().map(|e| (tick, e)));
        run.samples.push(Sample::of(sim));
        run.ticks = tick + 1;
        if done(sim) {
            break;
        }
    }
    run
}
