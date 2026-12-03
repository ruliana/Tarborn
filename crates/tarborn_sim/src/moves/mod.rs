//! The movement vocabulary. [`MoveKind`] is the whole list of moves; each
//! move's numbers live in `moves.ron` under its kind, and its code lives in
//! one module in this directory. W1 fills them in.

pub mod bounce;
pub mod cling;
pub mod ground;
pub mod lunge;
pub mod slam;

use std::sync::OnceLock;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::fuel::FuelBonus;
use crate::ladder::{Rung, SkillLadder};

const BUILT_IN: &str = include_str!("../../../tarborn/assets/moves.ron");

/// Every move Tar can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MoveKind {
    Roll,
    Hop,
    Jump,
    HighJump,
    PinballBounce,
    TimedBounce,
    ShrinkBounce,
    Cling,
    WallKick,
    CeilingKick,
    ShrinkKick,
    Lunge,
    Slam,
}

/// The single door for move speed: every move leaves through one of these.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Launch {
    /// Velocity added to the body.
    pub velocity: Vec2,
    pub kind: MoveKind,
    pub rung: Rung,
}

/// A move happened.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveEvent {
    pub kind: MoveKind,
    pub rung: Rung,
    pub launch: Launch,
}

/// Applies the skill ladder's gain, then the fuel bonus, to a launch. Every
/// move's speed passes through here exactly once.
pub fn resolve_launch(base: Launch, ladder: &SkillLadder, bonus: FuelBonus) -> Launch {
    Launch {
        velocity: base.velocity * ladder.gain(base.rung) * bonus.jump,
        ..base
    }
}

/// Everything in `moves.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveParams {
    /// Upward speed of a jump, in metres per second.
    pub jump_speed: f32,
}

impl MoveParams {
    /// The tuning built into the binary (a copy of `moves.ron`).
    pub fn built_in() -> &'static MoveParams {
        static PARAMS: OnceLock<MoveParams> = OnceLock::new();
        PARAMS.get_or_init(|| ron::from_str(BUILT_IN).expect("built-in moves.ron is valid"))
    }
}
