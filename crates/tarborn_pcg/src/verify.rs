//! Bot verification of a chunk: both bots play it from its start to its
//! exit in the full simulation, and the measurements come back as flow
//! reports.
//!
//! A stage is linear, so a chunk has one way in and one way out: the bots
//! start at the chunk's start point and must bring Tar's centre inside the
//! exit opening. The **no-chain bot** proves the chunk can be finished by
//! anyone; the **chain bot** measures how fast it can be played. Tapes in a
//! verdict start from the chunk's own simulation (they include the idle
//! settle ticks), so they replay with [`Chunk::sim`].

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::Sim;

use crate::ChunkError;
use crate::bots::Bot;
use crate::chunk::{Chunk, Gate};
use crate::metrics::{Measured, Metrics};
use crate::planner::Goal;
use crate::tape::Tape;

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/verify.ron");

/// Tunables for verification, from `assets/pcg/verify.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifyParams {
    /// The exit counts as reached once Tar's centre is this deep inside it.
    pub exit_depth: f32,
    /// Share of enemy variations the no-chain bot's route must hold on.
    pub pass_target: f32,
}

impl Default for VerifyParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/verify.ron is valid")
    }
}

impl VerifyParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// The goal for leaving `chunk` through its exit: Tar's centre inside the
/// opening, `depth` metres deep. `None` if the chunk has no exit.
pub fn exit_goal(chunk: &Chunk, depth: f32) -> Option<Goal> {
    let exit = chunk.sockets.iter().find(|s| s.gate == Gate::Exit)?;
    let (at, half) = exit.region(chunk.bounds, depth);
    Some(Goal::region(at, half))
}

/// What one bot made of a chunk.
#[derive(Clone, Debug)]
pub struct Finish {
    /// The measured route, if the bot got through.
    pub measured: Option<Measured>,
    /// The tape, from the chunk's own start (the idle settle ticks are in
    /// it), to replay live.
    pub tape: Option<Tape>,
    /// How close the search got to the exit, in metres (0 if it got there).
    pub closest: f32,
}

impl Finish {
    pub fn finished(&self) -> bool {
        self.measured.is_some()
    }

    /// Ticks the route takes, from the chunk's start, if it finished.
    pub fn ticks(&self) -> Option<u64> {
        self.measured.as_ref().map(|m| m.best.ticks)
    }
}

/// Both bots on one chunk.
#[derive(Clone, Debug)]
pub struct Verdict {
    pub id: String,
    /// The no-chain bot: the line anyone can play.
    pub safe: Finish,
    /// The chain bot: the fast line.
    pub fast: Finish,
}

impl Verdict {
    /// A chunk is proven when the no-chain bot finished it on enough enemy
    /// variations.
    pub fn proven(&self, params: &VerifyParams) -> bool {
        self.safe
            .measured
            .as_ref()
            .is_some_and(|m| m.pass_rate >= params.pass_target)
    }
}

/// Plays chunks with the bots.
#[derive(Clone)]
pub struct Verifier {
    pub params: VerifyParams,
    pub no_chain: Bot,
    pub chain: Bot,
    pub metrics: Metrics,
}

impl Verifier {
    /// A verifier with the built-in parameters.
    pub fn standard() -> Self {
        Self {
            params: VerifyParams::default(),
            no_chain: Bot::no_chain(),
            chain: Bot::chain(),
            metrics: Metrics::default(),
        }
    }

    /// Both bots on `chunk`, from its start to its exit.
    pub fn verify(&self, chunk: &Chunk) -> Verdict {
        let start = chunk.sim();
        let goal = exit_goal(chunk, self.params.exit_depth);
        Verdict {
            id: chunk.id.clone(),
            safe: self.finish(&self.no_chain, &start, goal),
            fast: self.finish(&self.chain, &start, goal),
        }
    }

    /// One bot from `start` to `goal`.
    pub fn finish(&self, bot: &Bot, start: &Sim, goal: Option<Goal>) -> Finish {
        let Some(goal) = goal else {
            return Finish {
                measured: None,
                tape: None,
                closest: f32::INFINITY,
            };
        };
        let settled = bot.start(start);
        let plan = bot.plan(&settled, goal);
        let measured = self.metrics.measure(&settled, goal, &plan);
        let delay = bot.planner.params.settle_ticks;
        Finish {
            tape: measured.as_ref().map(|m| delayed(&m.best.tape, delay)),
            closest: if measured.is_some() {
                0.0
            } else {
                plan.closest
            },
            measured,
        }
    }

    /// Where Tar comes in, for a chunk's replay.
    pub fn start_point(chunk: &Chunk) -> Vec2 {
        chunk.start_point()
    }
}

/// `tape` with `ticks` of nothing held in front of it.
pub fn delayed(tape: &Tape, ticks: u64) -> Tape {
    let mut out = Tape::new();
    for c in &tape.changes {
        out.set(c.tick + ticks, c.buttons);
    }
    out
}
