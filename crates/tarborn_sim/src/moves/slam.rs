//! Moves: slam. Expand pressed in the air with the stick pushed down.

use glam::Vec2;

use super::{Launch, MoveKind, MoveParams};
use crate::ladder::SkillLadderSet;

/// A slam: straight down, hard. Not timed, so a miss on the ladder.
pub fn slam(params: &MoveParams, ladders: &SkillLadderSet) -> Launch {
    Launch {
        velocity: Vec2::new(0.0, -params.slam.speed),
        kind: MoveKind::Slam,
        rung: ladders.landing.miss(),
    }
}
