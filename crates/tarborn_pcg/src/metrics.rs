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
use crate::tape::{Buttons, Tape, play, play_until};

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
    /// if the plan found nothing.
    pub fn measure(&self, start: &Sim, goal: Goal, plan: &Plan) -> Option<Measured> {
        let best = plan.quickest()?.clone();
        let mut sim = start.clone();
        let run = play_until(&mut sim, &best.tape, best.ticks, |s| goal.reached(s));
        let mut flow = FlowReport::of(&run, &self.params.flow);
        let limit = best.ticks as f32 * (1.0 + self.params.line_slack);
        let lines: Vec<&Solution> = plan
            .solutions
            .iter()
            .filter(|s| s.ticks as f32 <= limit)
            .collect();
        flow.lines = lines.len().max(1);
        flow.line_gap = lines.iter().map(|s| s.ticks).max().unwrap_or(best.ticks) - best.ticks;
        flow.leniency = self.leniency(start, goal, &best);
        let pass_rate = best.pass_rate;
        Some(Measured {
            best,
            flow,
            pass_rate,
        })
    }

    /// Share of shifted tapes that still reach `goal`: each input that
    /// presses or lets go of a button is moved by each of the parameter
    /// shifts, one at a time. 1 when the route has no such input.
    pub fn leniency(&self, start: &Sim, goal: Goal, solution: &Solution) -> f32 {
        let p = &self.params;
        let inputs = button_changes(&solution.tape);
        let step = inputs.len().div_ceil(p.max_inputs.max(1)).max(1);
        let mut tried = 0usize;
        let mut passed = 0usize;
        for &index in inputs.iter().step_by(step) {
            for &shift in &p.shifts {
                let Some(tape) = shifted(&solution.tape, index, shift) else {
                    continue;
                };
                tried += 1;
                let mut sim = start.clone();
                let ticks = solution.ticks + p.replay_slack;
                play_until(&mut sim, &tape, ticks, |s| goal.reached(s));
                passed += usize::from(goal.reached(&sim));
            }
        }
        if tried == 0 {
            1.0
        } else {
            passed as f32 / tried as f32
        }
    }

    /// Plays `tape` from `start`, for reports.
    pub fn run(&self, start: &Sim, tape: &Tape, ticks: u64) -> crate::tape::Run {
        let mut sim = start.clone();
        play(&mut sim, tape, ticks)
    }
}

/// The indices of the changes that press or let go of a button.
fn button_changes(tape: &Tape) -> Vec<usize> {
    let mut before = Buttons::NONE;
    let mut out = Vec::new();
    for (i, c) in tape.changes.iter().enumerate() {
        if c.buttons.shrink != before.shrink || c.buttons.expand != before.expand {
            out.push(i);
        }
        before = c.buttons;
    }
    out
}

/// `tape` with change `index` moved by `shift` ticks. `None` if that would
/// land it on another change or before the start.
fn shifted(tape: &Tape, index: usize, shift: i64) -> Option<Tape> {
    let change = tape.changes[index];
    let tick = u64::try_from(change.tick as i64 + shift).ok()?;
    if tape.changes.iter().any(|c| c.tick == tick) {
        return None;
    }
    let mut out = tape.clone();
    out.changes.remove(index);
    out.set(tick, change.buttons);
    Some(out)
}
