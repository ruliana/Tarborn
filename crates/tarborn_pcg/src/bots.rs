//! The two bots: the planner with a different set of moves.
//!
//! - The **no-chain bot** proves that anyone can finish a chunk. It only
//!   rolls, jumps and hops, never aims a press at a timing (the only press
//!   offset is 0) and never meets an enemy.
//! - The **chain bot** plays the whole vocabulary, timed presses included,
//!   and is the measure of how fast a chunk can be played when the player
//!   chains moves.
//!
//! Which moves each bot may use is data (`assets/pcg/bots.ron`).

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::Sim;
use tarborn_sim::moves::MoveKind;

use crate::ChunkError;
use crate::planner::{Goal, Plan, Planner, PlannerParams};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/bots.ron");

/// What one bot may do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BotSpec {
    pub moves: Vec<MoveKind>,
    /// Ticks into a macro that a timed press may go down; replaces the
    /// planner's list for this bot.
    pub press_offsets: Vec<u64>,
    /// Whether the bot treats meeting an enemy as a dead end.
    pub avoid_enemies: bool,
}

/// Both bots, from `assets/pcg/bots.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BotParams {
    pub no_chain: BotSpec,
    pub chain: BotSpec,
}

impl Default for BotParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/bots.ron is valid")
    }
}

impl BotParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// A bot: a planner that only uses its moves.
#[derive(Clone)]
pub struct Bot {
    pub name: &'static str,
    pub planner: Planner,
}

impl Bot {
    /// A bot of the given kind.
    pub fn new(name: &'static str, spec: &BotSpec, planner: &PlannerParams) -> Self {
        let mut params = planner.clone();
        params.library.press_offsets = spec.press_offsets.clone();
        Self {
            name,
            planner: Planner::new(params, &spec.moves).with_avoid_enemies(spec.avoid_enemies),
        }
    }

    /// The no-chain bot with the built-in parameters.
    pub fn no_chain() -> Self {
        Self::no_chain_with(&BotParams::default(), &PlannerParams::default())
    }

    /// The chain bot with the built-in parameters.
    pub fn chain() -> Self {
        Self::chain_with(&BotParams::default(), &PlannerParams::default())
    }

    pub fn no_chain_with(bots: &BotParams, planner: &PlannerParams) -> Self {
        Self::new("no-chain", &bots.no_chain, planner)
    }

    pub fn chain_with(bots: &BotParams, planner: &PlannerParams) -> Self {
        Self::new("chain", &bots.chain, planner)
    }

    /// `sim` at rest (after the planner's settle ticks), the start every
    /// plan and replay of this bot's runs from.
    pub fn start(&self, sim: &Sim) -> Sim {
        self.planner.settle(sim)
    }

    /// Plans from `start` (already settled) to `goal`.
    pub fn plan(&self, start: &Sim, goal: Goal) -> Plan {
        self.planner.plan(start, goal)
    }

    /// A goal at `at` with the planner's arrival rules.
    pub fn goal(&self, at: Vec2) -> Goal {
        self.planner.goal(at)
    }
}
