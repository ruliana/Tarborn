//! The reach model: how far and how high each move carries Tar, measured
//! by playing the move in the full simulation on flat ground.
//!
//! The realiser sizes every gap, ledge and shaft from this model, so the
//! geometry it builds is possible by construction; the bots then check that
//! it really is. Because the model is measured, not written down, it moves
//! with the controls: retune a jump in `moves.ron` and the next generator
//! run sizes gaps to match.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::moves::MoveKind;

use crate::ChunkError;
use crate::tape::Tape;

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/reach.ron");

/// One move to measure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveSpec {
    pub name: String,
    /// The move it performs.
    pub kind: MoveKind,
    /// Ticks rolling toward `dir.x` before the move.
    pub run_up: u64,
    /// Ticks Shrink is held before the move.
    pub shrink: u64,
    /// Ticks Expand is held.
    pub expand: u64,
    /// Whether Shrink stays down while Expand is: a high jump.
    pub keep_shrink: bool,
    /// The stick during the move.
    pub dir: Vec2,
}

impl MoveSpec {
    /// The tape that performs the move, starting from rest at tick 0. W5.
    pub fn tape(&self) -> Tape {
        Tape::new()
    }

    /// Ticks until the move's own input is over. W5.
    pub fn input_ticks(&self) -> u64 {
        0
    }
}

/// Tunables for the reach model, from `assets/pcg/reach.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReachParams {
    pub settle_ticks: u64,
    pub follow_ticks: u64,
    pub bin: f32,
    pub drop_depth: f32,
    pub moves: Vec<MoveSpec>,
}

impl Default for ReachParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/reach.ron is valid")
    }
}

impl ReachParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// What one move does, measured.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveReach {
    pub spec: MoveSpec,
    /// Highest Tar's centre rose above where it started.
    pub peak: f32,
    /// `envelope[i]` is the furthest forward (metres from the launch point)
    /// the centre was while at least `-drop_depth + i * bin` above the start.
    pub envelope: Vec<f32>,
    /// Ticks from launch to the peak.
    pub rise_ticks: u64,
    /// Horizontal speed at launch.
    pub launch_speed: f32,
    /// Ground covered before the launch: the run-up and the shrink.
    pub run_up_distance: f32,
}

/// Every measured move.
#[derive(Clone, Debug, PartialEq)]
pub struct ReachModel {
    pub params: ReachParams,
    pub moves: Vec<MoveReach>,
}

impl ReachModel {
    /// Measures every move in the parameters.
    pub fn measure(params: ReachParams) -> Self {
        let moves = params.moves.iter().map(|m| measure(&params, m)).collect();
        Self { params, moves }
    }

    /// Measures with the built-in parameters.
    pub fn standard() -> Self {
        Self::measure(ReachParams::default())
    }

    pub fn get(&self, name: &str) -> Option<&MoveReach> {
        self.moves.iter().find(|m| m.spec.name == name)
    }

    /// The furthest forward `name` carries Tar's centre while staying at
    /// least `dy` above its start (negative `dy` is below). 0 if the move
    /// never gets that high, or is unknown.
    pub fn reach(&self, name: &str, dy: f32) -> f32 {
        self.get(name).map_or(0.0, |m| m.reach(&self.params, dy))
    }

    /// The furthest any measured move carries Tar while staying at least
    /// `dy` above its start: what no move alone can cross is wider.
    pub fn furthest(&self, dy: f32) -> f32 {
        self.moves
            .iter()
            .map(|m| m.reach(&self.params, dy))
            .fold(0.0, f32::max)
    }

    /// The highest `name` lifts Tar's centre.
    pub fn peak(&self, name: &str) -> f32 {
        self.get(name).map_or(0.0, |m| m.peak)
    }

    /// The best reach at height `dy` over a set of moves.
    pub fn best(&self, names: &[&str], dy: f32) -> f32 {
        names.iter().map(|n| self.reach(n, dy)).fold(0.0, f32::max)
    }
}

impl MoveReach {
    /// See [`ReachModel::reach`].
    pub fn reach(&self, params: &ReachParams, dy: f32) -> f32 {
        if dy > self.peak {
            return 0.0;
        }
        let i = ((dy + params.drop_depth) / params.bin).ceil();
        if i < 0.0 {
            return self.envelope.first().copied().unwrap_or(0.0);
        }
        self.envelope.get(i as usize).copied().unwrap_or(0.0)
    }
}

/// Measures one move on flat ground. W5.
fn measure(params: &ReachParams, spec: &MoveSpec) -> MoveReach {
    MoveReach {
        spec: spec.clone(),
        peak: 0.0,
        envelope: vec![0.0; ((params.drop_depth + 40.0) / params.bin).ceil() as usize],
        rise_ticks: 0,
        launch_speed: 0.0,
        run_up_distance: 0.0,
    }
}
