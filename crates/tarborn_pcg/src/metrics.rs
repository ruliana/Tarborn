//! Route metrics, all measured from what the bots actually did and what the
//! simulation said happened: a [`FlowReport`] per route.
//!
//! - **Speed kept, stops, chain potential, variety**: read from the run of
//!   the quickest solution ([`FlowReport::of`]).
//! - **Lines**: how many distinct ways through the search found (different
//!   sequences of moves) within `line_slack` of the quickest, and the gap
//!   in ticks to the slowest of them.
//! - **Leniency**: each button input is moved a few ticks earlier and later;
//!   leniency is the share of those tapes that still get through. High is
//!   forgiving. It replaces timing strictness as the measure of precision.

use std::path::Path;

use serde::{Deserialize, Serialize};
use tarborn_sim::Sim;

use crate::ChunkError;
use crate::flow::{FlowParams, FlowReport};
use crate::planner::{Goal, Plan, Solution};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/metrics.ron");

/// Tunables for scoring, from `assets/pcg/metrics.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MetricParams {
    pub flow: FlowParams,
    pub shifts: Vec<i64>,
    pub replay_slack: u64,
    pub max_inputs: usize,
    pub line_slack: f32,
}

impl Default for MetricParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/metrics.ron is valid")
    }
}

impl MetricParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// Everything measured on one route.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    /// The quickest solution.
    pub best: Solution,
    pub flow: FlowReport,
    pub pass_rate: f32,
}

/// Scores routes using replays in the full simulation.
#[derive(Clone, Debug, Default)]
pub struct Metrics {
    pub params: MetricParams,
}

impl Metrics {
    pub fn new(params: MetricParams) -> Self {
        Self { params }
    }

    /// Measures a planned route from `start` (where the plan began). `None`
    /// if the plan found nothing. W5.
    pub fn measure(&self, start: &Sim, goal: Goal, plan: &Plan) -> Option<Measured> {
        let _ = (start, goal, plan);
        None
    }

    /// Share of shifted tapes that still reach `goal`: each input that
    /// presses or lets go of a button is moved by each of the parameter
    /// shifts, one at a time. 1 when the route has no such input. W5.
    pub fn leniency(&self, start: &Sim, goal: Goal, solution: &Solution) -> f32 {
        let _ = (start, goal, solution);
        0.0
    }
}
