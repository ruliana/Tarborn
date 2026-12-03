//! Flow: how a route feels to play, measured from what the simulation said
//! happened. It replaces timing-strictness difficulty.
//!
//! Everything here reads the event stream and the per-tick [`Sample`]s (Tar's
//! [`Motion`], speed and fuel); none of it re-infers a move from physics.
//! Grades are flow first, speed second, with the thresholds in `grades.ron`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tarborn_sim::motion::Motion;
use tarborn_sim::props::WorldEvent;
use tarborn_sim::{Event, TICKS_PER_SECOND};

use crate::ChunkError;
use crate::tape::Run;

const BUILT_IN_GRADES: &str = include_str!("../../tarborn/assets/grades.ron");

/// Tunables for measuring flow, the `flow` block of `assets/pcg/metrics.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowParams {
    /// The speed (m/s) that counts as full speed for `speed_kept`.
    pub speed_ref: f32,
    /// Ticks Tar must stay stopped for it to count as a stop.
    pub stop_min_ticks: u64,
    /// How many moves there are, for normalising `variety`.
    pub variety_kinds: usize,
}

/// How a route flows, measured on one run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowReport {
    /// Mean speed as a share of `speed_ref`, each tick capped at it: 1 is
    /// full speed all the way.
    pub speed_kept: f32,
    /// Stops (Tar still on a surface, or sent back by a hazard) per minute
    /// of play. The start and the finish are not stops.
    pub stops_per_min: f32,
    /// The most fuel the run reached, from 0 to 1: what chaining could feed.
    pub chain_potential: f32,
    /// Distinct ways through, each a different sequence of moves.
    pub lines: usize,
    /// Share of small timing shifts of the inputs that still get through:
    /// 1 is forgiving, 0 is exact. Measured by [`crate::metrics::Metrics`].
    pub leniency: f32,
    /// How varied the moves are, from 0 (one move) to 1 (all of them
    /// equally).
    pub variety: f32,
    /// Seconds the run took.
    pub seconds: f32,
    /// Mean speed over the run, in m/s.
    pub mean_speed: f32,
    /// Ticks between the quickest line and the slowest one found.
    pub line_gap: u64,
}

impl FlowReport {
    /// Measures one run. `lines`, `leniency` and `line_gap` need more than
    /// one run and are left for the caller to set (see
    /// [`crate::metrics::Metrics`]); here they are 1, 1 and 0.
    pub fn of(run: &Run, params: &FlowParams) -> Self {
        let n = run.samples.len().max(1) as f32;
        let seconds = run.ticks as f32 / TICKS_PER_SECOND;
        let mean_speed = run.samples.iter().map(|s| s.speed).sum::<f32>() / n;
        let speed_kept = run
            .samples
            .iter()
            .map(|s| s.speed.min(params.speed_ref))
            .sum::<f32>()
            / n
            / params.speed_ref;
        Self {
            speed_kept,
            stops_per_min: stops(run, params) as f32 / (seconds / 60.0).max(f32::EPSILON),
            chain_potential: run.samples.iter().map(|s| s.fuel).fold(0.0, f32::max),
            lines: 1,
            leniency: 1.0,
            variety: variety(run, params),
            seconds,
            mean_speed,
            line_gap: 0,
        }
    }
}

/// How many times Tar stopped: stood still for `stop_min_ticks` or more
/// after having moved (the rest at the start is not a stop, and neither is
/// the rest at the end), plus every time a hazard sent Tar back.
pub fn stops(run: &Run, params: &FlowParams) -> usize {
    let mut count = run
        .events
        .iter()
        .filter(|(_, e)| matches!(e, Event::World(WorldEvent::Reset { .. })))
        .count();
    let mut moved = false;
    let mut still = 0u64;
    for s in &run.samples {
        if s.motion == Motion::Stopped {
            still += 1;
            continue;
        }
        if moved && still >= params.stop_min_ticks {
            count += 1;
        }
        still = 0;
        moved = true;
    }
    count
}

/// Shannon entropy of the moves performed, over the entropy of using every
/// kind of move equally often.
pub fn variety(run: &Run, params: &FlowParams) -> f32 {
    let mut counts: BTreeMap<_, usize> = BTreeMap::new();
    for name in run.moves() {
        *counts.entry(name).or_default() += 1;
    }
    let total: usize = counts.values().sum();
    if total == 0 || params.variety_kinds < 2 {
        return 0.0;
    }
    let entropy = counts
        .values()
        .map(|&c| {
            let p = c as f32 / total as f32;
            -p * p.ln()
        })
        .sum::<f32>()
        .abs();
    (entropy / (params.variety_kinds as f32).ln()).clamp(0.0, 1.0)
}

/// A letter grade, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Grade {
    S,
    A,
    B,
    C,
    D,
}

/// How much each part of a report counts toward the flow score, from
/// `grades.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowWeights {
    pub speed_kept: f32,
    /// Stops hurt: a report with this many stops per minute (or more) gets
    /// nothing for this part.
    pub stops_limit: f32,
    pub stops: f32,
    pub chain_potential: f32,
    pub variety: f32,
}

/// Grades: flow first, speed second.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradeTable {
    pub flow: FlowWeights,
    /// What counts as a good pace (m/s mean speed). The speed score is the
    /// mean speed as a share of this, capped at 1.
    pub par_speed: f32,
    /// How much of the final score the flow score is; speed gets the rest.
    pub flow_share: f32,
    /// The lowest final score for each grade, best first. Anything lower is
    /// the last grade.
    pub thresholds: Vec<(Grade, f32)>,
}

impl Default for GradeTable {
    fn default() -> Self {
        ron::from_str(BUILT_IN_GRADES).expect("built-in assets/grades.ron is valid")
    }
}

impl GradeTable {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    /// The flow score, from 0 to 1.
    pub fn flow_score(&self, r: &FlowReport) -> f32 {
        let w = &self.flow;
        let total = w.speed_kept + w.stops + w.chain_potential + w.variety;
        if total <= 0.0 {
            return 0.0;
        }
        let calm = (1.0 - r.stops_per_min / w.stops_limit).clamp(0.0, 1.0);
        (w.speed_kept * r.speed_kept.clamp(0.0, 1.0)
            + w.stops * calm
            + w.chain_potential * r.chain_potential.clamp(0.0, 1.0)
            + w.variety * r.variety.clamp(0.0, 1.0))
            / total
    }

    /// The speed score, from 0 to 1.
    pub fn speed_score(&self, r: &FlowReport) -> f32 {
        (r.mean_speed / self.par_speed).clamp(0.0, 1.0)
    }

    /// The final score: flow first, speed second.
    pub fn score(&self, r: &FlowReport) -> f32 {
        self.flow_share * self.flow_score(r) + (1.0 - self.flow_share) * self.speed_score(r)
    }

    /// The grade for a report.
    pub fn grade(&self, r: &FlowReport) -> Grade {
        let score = self.score(r);
        self.thresholds
            .iter()
            .find(|(_, min)| score >= *min)
            .or(self.thresholds.last())
            .map_or(Grade::D, |(g, _)| *g)
    }
}
