//! Moves: the bounces. A timed bounce is an Expand pressed at the moment
//! of landing (early or late, graded by the landing ladder); the pinball
//! bounce is Expand held through a landing.

use glam::Vec2;

use super::state::Press;
use super::{Launch, MoveKind, MoveParams};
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

/// A pinball bounce happened (the body already rebounded): works out how
/// much faster than that rebound Tar leaves. The speed the surface threw
/// back (along its normal) leaves `gain` faster than it arrived, so a chain
/// compounds; what Tar had along the surface is left alone. The limit is
/// the blob's terminal speed. A bounce off a wall also lifts, so a shaft is
/// a way up. Returns the extra launch.
pub fn pinball(
    incoming: Vec2,
    normal: Vec2,
    velocity: Vec2,
    params: &MoveParams,
    ladders: &SkillLadderSet,
) -> Launch {
    let p = &params.pinball;
    let arrived = (-incoming.dot(normal)).max(0.0);
    let left = velocity.dot(normal);
    Launch {
        velocity: normal * (arrived * (1.0 + p.gain) - left).max(0.0)
            // A wall faces sideways (normal.x of 1); a floor or ceiling,
            // up or down, lifts nothing.
            + Vec2::Y * p.wall_lift * normal.x.abs(),
        kind: MoveKind::PinballBounce,
        rung: Rung {
            index: 0,
            of: ladders.landing.rungs.len(),
        },
    }
}
