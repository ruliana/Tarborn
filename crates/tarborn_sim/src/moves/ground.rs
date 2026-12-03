//! Moves from the floor. W1 fills this in; W0 holds the first one, the jump.

use glam::Vec2;

use super::{Launch, MoveKind, MoveParams};
use crate::form::Form;
use crate::intent::Intent;
use crate::ladder::{Rung, SkillLadderSet};

/// A plain jump: Expand pressed on the floor at full size. Returns the
/// launch before the ladder gain and the fuel bonus are applied.
pub fn jump(
    intent: &Intent,
    grounded: bool,
    form: Form,
    params: &MoveParams,
    ladders: &SkillLadderSet,
) -> Option<Launch> {
    if !(intent.expand.pressed && grounded && form == Form::Normal) {
        return None;
    }
    Some(Launch {
        velocity: Vec2::new(0.0, params.jump_speed),
        kind: MoveKind::Jump,
        // A jump is not timed: a miss on the landing ladder.
        rung: Rung {
            index: 0,
            of: ladders.landing.rungs.len(),
        },
    })
}
