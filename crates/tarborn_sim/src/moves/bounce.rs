//! Moves: the bounces. A timed bounce is an Expand pressed at the moment
//! of landing (early or late, graded by the landing ladder); the pinball
//! bounce is Expand held through a landing.

use glam::Vec2;

use super::state::{MoveState, Press};
use super::{Launch, MoveKind, MoveParams};
use crate::DT;
use crate::ladder::{Rung, SkillLadderSet};

/// A timed bounce: a press that reached a rung of the landing ladder. It
/// leaves at least as fast as the pinball rebound would, so a timed press
/// always beats holding; the ladder's gain and the shrink gain come on top.
pub fn timed(
    press: Press,
    rung: Rung,
    floor_normal: Vec2,
    impact: f32,
    params: &MoveParams,
) -> Launch {
    let l = &params.landing;
    let base = params.jump_speed.max(l.impact_share * impact);
    let (kind, shrink) = if press.shrunk {
        (MoveKind::ShrinkBounce, l.shrink_gain)
    } else {
        (MoveKind::TimedBounce, 1.0)
    };
    Launch {
        velocity: (floor_normal + Vec2::Y).normalize_or(Vec2::Y) * base * shrink,
        kind,
        rung,
    }
}

/// True when Expand has been held long enough to count as held, not
/// pressed.
pub fn is_held(state: &MoveState, params: &MoveParams) -> bool {
    state.expand_ticks as f32 * DT >= params.pinball.hold_time
}

/// A pinball bounce happened (the body already rebounded): works out how
/// much faster than the rebound this bounce leaves. Each bounce in a chain
/// leaves a gain faster than the last, as a share of the first, up to the
/// cap. Returns the extra launch, along the way Tar now moves.
pub fn pinball(
    state: &mut MoveState,
    velocity: Vec2,
    tick: u64,
    params: &MoveParams,
    ladders: &SkillLadderSet,
) -> Launch {
    let p = &params.pinball;
    let speed = velocity.length();
    let window = (p.window / DT) as u64;
    let live = state
        .pinball
        .last_tick
        .is_some_and(|last| tick.saturating_sub(last) <= window);
    if !live {
        state.pinball.count = 0;
        state.pinball.reference = speed;
    }
    let share = (p.gain * state.pinball.count as f32).min(p.cap);
    let target = (state.pinball.reference * (1.0 + share)).max(speed);
    state.pinball.count += 1;
    state.pinball.last_tick = Some(tick);
    Launch {
        velocity: velocity.normalize_or_zero() * (target - speed),
        kind: MoveKind::PinballBounce,
        rung: Rung {
            index: 0,
            of: ladders.landing.rungs.len(),
        },
    }
}
