//! The reach model: how far and how high each move carries the blob,
//! measured by playing the move in the full simulation on flat ground.
//!
//! The realiser sizes every gap, ledge and shaft from this model, so the
//! geometry it builds is possible by construction; the bots then check that
//! it really is. Because the model is measured, not written down, it moves
//! with the controls: retune a jump in `feel.ron` and the next generator run
//! sizes gaps to match.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::{Level, Sim, Solid};

use crate::ChunkError;
use crate::beats::BeatKind;
use crate::tape::{Buttons, intent};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/reach.ron");

/// One move to measure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveSpec {
    pub name: String,
    /// The beat the move performs.
    pub beat: BeatKind,
    /// Ticks rolling toward `dir.x` before the move.
    pub run_up: u64,
    /// Ticks shrunk (Grip held) before Jump goes down.
    pub charge: u64,
    /// Ticks Jump is held.
    pub jump: u64,
    /// The stick during the move.
    pub dir: Vec2,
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
    /// Highest the blob's centre rose above where it started.
    pub peak: f32,
    /// `envelope[i]` is the furthest forward (metres from the launch point)
    /// the centre was while at least `-drop_depth + i * bin` above the start.
    pub envelope: Vec<f32>,
    /// Ticks from launch to the peak.
    pub rise_ticks: u64,
    /// Horizontal speed at launch.
    pub launch_speed: f32,
    /// Ground covered by the run-up (and the charge, if it rolls).
    pub run_up_distance: f32,
}

/// Every measured move.
#[derive(Clone, Debug, PartialEq)]
pub struct ReachModel {
    pub params: ReachParams,
    pub moves: Vec<MoveReach>,
}

/// Flat ground for measuring. With `edge`, the ground ends there (in the
/// direction of travel) and a deep floor lies below, so drops are measured
/// too.
fn ground(edge: Option<(f32, f32)>, depth: f32) -> Level {
    let v = Vec2::new;
    match edge {
        None => Level {
            solids: vec![Solid::rect(v(-400.0, -2.0), v(400.0, 0.0))],
        },
        Some((x, forward)) => {
            let (a, b) = if forward > 0.0 {
                (-400.0, x)
            } else {
                (x, 400.0)
            };
            Level {
                solids: vec![
                    Solid::rect(v(a, -2.0), v(b, 0.0)),
                    Solid::rect(v(-400.0, -depth - 12.0), v(400.0, -depth - 10.0)),
                ],
            }
        }
    }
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

    /// The furthest forward `name` carries the blob's centre while staying
    /// at least `dy` above its start (negative `dy` is below). 0 if the move
    /// never gets that high, or is unknown.
    pub fn reach(&self, name: &str, dy: f32) -> f32 {
        self.get(name).map_or(0.0, |m| m.reach(&self.params, dy))
    }

    /// The furthest any measured move carries the blob while staying at
    /// least `dy` above its start: what no move alone can cross is wider.
    pub fn furthest(&self, dy: f32) -> f32 {
        self.moves
            .iter()
            .map(|m| m.reach(&self.params, dy))
            .fold(0.0, f32::max)
    }

    /// The highest `name` lifts the blob's centre.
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

fn measure(params: &ReachParams, spec: &MoveSpec) -> MoveReach {
    // First on flat ground, to find where the move leaves it; then again
    // with the ground ending just past that point, so the fall is followed
    // below the start height too.
    let forward = if spec.dir.x < 0.0 { -1.0 } else { 1.0 };
    let flat = measure_on(params, spec, ground(None, 0.0));
    if spec.dir.x == 0.0 {
        return flat.0;
    }
    let radius = tarborn_sim::BlobParams::default().radius;
    let edge = flat.1 + forward * radius;
    measure_on(
        params,
        spec,
        ground(Some((edge, forward)), params.drop_depth),
    )
    .0
}

/// Measures `spec` on `level`; also returns the launch point's x.
fn measure_on(params: &ReachParams, spec: &MoveSpec, level: Level) -> (MoveReach, f32) {
    let mut sim = Sim::new(level, Vec2::new(0.0, 1.0));
    let mut last = Buttons::NONE;
    let mut step = |sim: &mut Sim, now: Buttons| {
        sim.step(intent(now, last));
        last = now;
    };
    for _ in 0..params.settle_ticks {
        step(&mut sim, Buttons::NONE);
    }
    let rest = sim.blob.center();
    let roll = Buttons::dir(Vec2::new(
        if spec.dir.x == 0.0 {
            0.0
        } else {
            spec.dir.x.signum()
        },
        0.0,
    ));
    for _ in 0..spec.run_up {
        step(&mut sim, roll);
    }
    let hold = Buttons::dir(spec.dir);
    for _ in 0..spec.charge {
        step(&mut sim, hold.with_grip());
    }
    let start = sim.blob.center();
    let launch_speed = sim.blob.velocity().x.abs();
    let forward = if spec.dir.x < 0.0 { -1.0 } else { 1.0 };
    // Where the blob leaves the ground: the last tick it touched it.
    let mut launch_x = start.x;
    let bins = ((params.drop_depth + 40.0) / params.bin).ceil() as usize;
    let mut envelope = vec![0.0f32; bins];
    let mut peak = 0.0f32;
    let mut rise_ticks = 0;
    for tick in 0..params.follow_ticks {
        let mut now = hold;
        if tick < spec.jump {
            now = now.with_jump();
            if spec.charge > 0 {
                now = now.with_grip();
            }
        }
        step(&mut sim, now);
        let c = sim.blob.center();
        if sim.blob.touching_count() > 0 && c.y > start.y - 0.5 && tick < spec.jump.max(12) {
            launch_x = c.x;
        }
        let (dx, dy) = ((c.x - start.x) * forward, c.y - start.y);
        if dy > peak {
            peak = dy;
            rise_ticks = tick + 1;
        }
        // Every bin at or below this height is reached this far forward.
        let top = ((dy + params.drop_depth) / params.bin).floor();
        if top >= 0.0 {
            for e in envelope.iter_mut().take((top as usize + 1).min(bins)) {
                *e = e.max(dx);
            }
        }
    }
    (
        MoveReach {
            spec: spec.clone(),
            peak,
            envelope,
            rise_ticks,
            launch_speed,
            run_up_distance: (start.x - rest.x).abs(),
        },
        launch_x,
    )
}
