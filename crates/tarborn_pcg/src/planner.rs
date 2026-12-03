//! The planner bot: finds input tapes that take Tar to a goal, by searching
//! over macro-actions in the full simulation.
//!
//! The search is Go-Explore style: it keeps an archive of cells (bucketed
//! positions), each holding the quickest simulation state found that
//! reaches it, and each iteration expands the most promising cells plus a
//! few at random with every macro-action. Everything is deterministic: the
//! archive is ordered and the random picks come from a seeded generator.
//!
//! The macro-actions are generated from the move vocabulary
//! ([`tarborn_sim::moves::MoveKind`]): see [`library`]. A move with a timing
//! (a timed bounce, a kick) is a family of macros that differ in the press
//! offset, in ticks.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::moves::MoveKind;
use tarborn_sim::{Event, EventName, Sim};

use crate::ChunkError;
use crate::tape::{Buttons, Tape};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/planner.ron");

/// A stretch of ticks, `from` up to but not including `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub from: u64,
    pub to: u64,
}

impl Span {
    pub fn contains(&self, k: u64) -> bool {
        (self.from..self.to).contains(&k)
    }
}

/// One macro-action: a stick direction held throughout, and when each
/// button is down, in ticks from the start of the macro.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    /// For reports: the move and its timing, such as `TimedBounce@4`.
    pub name: String,
    /// The move this macro goes for.
    pub kind: MoveKind,
    pub stick: Vec2,
    pub shrink: Vec<Span>,
    pub expand: Vec<Span>,
}

impl Macro {
    /// What is held `k` ticks into the macro.
    pub fn buttons(&self, k: u64) -> Buttons {
        let _ = k;
        Buttons::NONE // W5
    }

    /// Ticks until the last button comes up: the shortest the macro runs.
    pub fn len(&self) -> u64 {
        0 // W5
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the macro presses any button: moves other than rolling.
    pub fn uses_buttons(&self) -> bool {
        !self.shrink.is_empty() || !self.expand.is_empty()
    }
}

/// How the macro library is built from the moves, from the `library` block
/// of `assets/pcg/planner.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryParams {
    /// Stick x directions to try: -1 left, 0 none, 1 right.
    pub directions: Vec<f32>,
    /// Ticks an Expand press is held down.
    pub tap_ticks: u64,
    /// Ticks Shrink is held before it is let go (a hop) or before Expand
    /// (a high jump).
    pub shrink_holds: Vec<u64>,
    /// Ticks into a macro that a timed Expand goes down: the press offset
    /// of the timed moves. The first offset is the plain press.
    pub press_offsets: Vec<u64>,
    /// How far down the stick is pushed for a slam.
    pub stick_down: f32,
}

/// Every macro for the given moves. The match is exhaustive: a new
/// [`MoveKind`] cannot be added without saying how a bot plays it.
///
/// Moves that only ever happen on their own (a cling, a landing) are the
/// plain stick macro, a push toward the surface.
pub fn library(kinds: &[MoveKind], p: &LibraryParams) -> Vec<Macro> {
    let _ = (kinds, p);
    Vec::new() // W5
}

/// Tunables for the planner, from `assets/pcg/planner.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlannerParams {
    pub cell: f32,
    pub beam: usize,
    pub explore: usize,
    pub iterations: usize,
    pub tick_budget: u64,
    pub settle_ticks: u64,
    pub goal_half: Vec2,
    pub goal_contact: bool,
    pub goal_max_speed: f32,
    pub time_weight: f32,
    pub visit_weight: f32,
    /// How long each macro-action runs at least, in ticks (a macro that
    /// needs longer runs to its own end).
    pub durations: Vec<u64>,
    pub library: LibraryParams,
    pub solutions: usize,
    pub enemy_seeds: u64,
    pub pass_share: f32,
    pub enemy_jitter: f32,
    pub replay_slack: u64,
}

impl Default for PlannerParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/planner.ron is valid")
    }
}

impl PlannerParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// Where a route ends and what counts as arriving there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    /// The middle of the goal region.
    pub at: Vec2,
    /// Half its size: Tar's centre must be inside the box...
    pub half: Vec2,
    /// ...while touching something, so flying past doesn't count...
    pub contact: bool,
    /// ...and moving no faster than this, so rolling across doesn't either.
    pub max_speed: f32,
}

impl Goal {
    /// Arriving anywhere in the box counts, at any speed: an opening to go
    /// through, such as a chunk's exit.
    pub fn region(at: Vec2, half: Vec2) -> Self {
        Self {
            at,
            half,
            contact: false,
            max_speed: f32::INFINITY,
        }
    }

    pub fn reached(&self, sim: &Sim) -> bool {
        let _ = sim;
        false // W5
    }

    /// How far Tar's centre is from the goal region, 0 inside it.
    pub fn distance(&self, sim: &Sim) -> f32 {
        let _ = sim;
        f32::INFINITY // W5
    }

    /// The same rules around another point.
    pub fn moved_to(self, at: Vec2) -> Self {
        Self { at, ..self }
    }
}

/// A tape that reached the goal.
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    pub tape: Tape,
    /// Ticks from the start until Tar was within reach of the goal.
    pub ticks: u64,
    /// The moves performed on the way, in order.
    pub moves: Vec<EventName>,
    /// Share of enemy variations the tape also works on, from 0 to 1.
    pub pass_rate: f32,
}

impl Solution {
    pub fn passes(&self, params: &PlannerParams) -> bool {
        self.pass_rate >= params.pass_share
    }
}

/// What the search found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Distinct solutions, quickest first.
    pub solutions: Vec<Solution>,
    /// Iterations run and cells reached, for reports.
    pub iterations: usize,
    pub cells: usize,
    /// The closest the search got to the goal.
    pub closest: f32,
}

impl Plan {
    pub fn reached(&self) -> bool {
        !self.solutions.is_empty()
    }

    pub fn quickest(&self) -> Option<&Solution> {
        self.solutions.first()
    }
}

/// Moves each critter sideways by up to `jitter` metres and picks its
/// facing at random. Seed 0 leaves the critters as they are. W5.
pub fn vary_enemies(sim: &mut Sim, seed: u64, jitter: f32) {
    let _ = (sim, seed, jitter);
}

/// Whether Tar met a critter this tick: hit one, was bumped by one, or
/// lunged at one. A bot that never uses an enemy treats this as a dead end.
/// W5.
pub fn met_enemy(events: &[Event]) -> bool {
    let _ = events;
    false
}

/// Whether a hazard sent Tar back to the start this tick. W5.
pub fn was_reset(events: &[Event]) -> bool {
    let _ = events;
    false
}

/// Plans routes from a starting simulation to goals.
#[derive(Clone)]
pub struct Planner {
    pub params: PlannerParams,
    /// The macro-actions the search may use.
    pub macros: Vec<Macro>,
    /// Never meet an enemy (see [`met_enemy`]).
    pub avoid_enemies: bool,
}

impl Planner {
    /// A planner that plays the given moves.
    pub fn new(params: PlannerParams, kinds: &[MoveKind]) -> Self {
        let macros = library(kinds, &params.library);
        Self {
            params,
            macros,
            avoid_enemies: false,
        }
    }

    /// The same planner, avoiding enemies or not.
    pub fn with_avoid_enemies(mut self, avoid: bool) -> Self {
        self.avoid_enemies = avoid;
        self
    }

    /// `sim` after `settle_ticks` with nothing held, so plans start from
    /// Tar at rest rather than one still dropping in at the spawn.
    pub fn settle(&self, sim: &Sim) -> Sim {
        sim.clone() // W5
    }

    /// A goal at `at`, with the arrival rules from the parameters.
    pub fn goal(&self, at: Vec2) -> Goal {
        Goal {
            at,
            half: self.params.goal_half,
            contact: self.params.goal_contact,
            max_speed: self.params.goal_max_speed,
        }
    }

    /// Searches for up to `solutions` distinct tapes that take Tar in
    /// `start` to `goal`, then checks each against enemy variations. W5.
    pub fn plan(&self, start: &Sim, goal: Goal) -> Plan {
        self.search(start, goal, Buttons::NONE)
    }

    /// The search alone, without checking enemy variations: up to
    /// `solutions` distinct tapes from `start`, where `last` was held on the
    /// tick before. Pass rates are left at 0. W5.
    pub fn search(&self, start: &Sim, goal: Goal, last: Buttons) -> Plan {
        let _ = (start, goal, last);
        Plan {
            closest: f32::INFINITY,
            ..Plan::default()
        }
    }

    /// Replays a solution on every enemy variation, for its pass rate. W5.
    pub fn verify(&self, start: &Sim, goal: Goal, solution: Solution) -> Solution {
        let _ = (start, goal);
        solution
    }
}
