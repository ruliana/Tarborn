//! Moves: slam. Expand pressed in the air with the stick pushed down.

use glam::Vec2;

use super::state::Press;
use super::{Ctx, Launch, MoveKind, MoveParams};
use crate::ladder::SkillLadderSet;

/// A slam: straight down, hard. Not timed, so a miss on the ladder.
pub fn slam(params: &MoveParams, ladders: &SkillLadderSet) -> Launch {
    Launch {
        velocity: Vec2::new(0.0, -params.slam.speed),
        kind: MoveKind::Slam,
        rung: ladders.landing.miss(),
    }
}

/// Whether this press is a slam: a fresh Expand in the air with the stick
/// pushed down.
pub fn wanted(cx: &Ctx, press: Press, floor_ok: bool) -> bool {
    !floor_ok && press.tick == cx.tick && cx.intent.stick.y < -cx.params.moves.slam.stick_down
}
