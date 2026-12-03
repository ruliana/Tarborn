//! Moves from the floor: the jump, the high jump and the hop.

use glam::Vec2;

use super::state::{MoveState, Press};
use super::{Launch, MoveKind, MoveParams};
use crate::DT;
use crate::ladder::{Rung, SkillLadderSet};

/// The direction a launch off the floor takes: up, leaning a little toward
/// the floor's normal so slopes push Tar along them.
fn lift(normal: Vec2) -> Vec2 {
    (normal + Vec2::Y).normalize_or(Vec2::Y)
}

/// A press that missed every window on the landing ladder: a jump, or with
/// Shrink held first a high jump. Returns the launch before the ladder gain
/// and the fuel bonus are applied.
pub fn jump(
    press: Press,
    floor_normal: Vec2,
    params: &MoveParams,
    ladders: &SkillLadderSet,
) -> Launch {
    let miss = Rung {
        index: 0,
        of: ladders.landing.rungs.len(),
    };
    if !press.shrunk {
        return Launch {
            velocity: lift(floor_normal) * params.jump_speed,
            kind: MoveKind::Jump,
            rung: miss,
        };
    }
    let held = (press.shrink_ticks as f32 * DT / params.high_jump.hold_time).min(1.0);
    let speed = params.jump_speed * (1.0 + (params.high_jump.gain - 1.0) * held);
    Launch {
        velocity: lift(floor_normal) * speed,
        kind: MoveKind::HighJump,
        rung: miss,
    }
}

/// Shrink let go on the floor: a hop. Its horizontal speed starts from the
/// speed Tar has (or the base, from standing) and adds a gain, up to the
/// limit. A chain of hops to the same side keeps what it gained; a pause
/// or a turn starts again from the base.
pub fn hop(
    state: &mut MoveState,
    stick_x: f32,
    vx: f32,
    tick: u64,
    deadzone: f32,
    params: &MoveParams,
    ladders: &SkillLadderSet,
) -> Launch {
    let h = &params.hop;
    let rung = Rung {
        index: 0,
        of: ladders.landing.rungs.len(),
    };
    let dir = if stick_x.abs() > deadzone {
        stick_x.signum()
    } else {
        0.0
    };
    let mut horizontal = 0.0;
    if dir == 0.0 {
        state.hop = Default::default();
    } else {
        let window = (h.chain_window / DT) as u64;
        let chained = state.hop.dir == dir
            && state
                .hop
                .last_tick
                .is_some_and(|last| tick.saturating_sub(last) <= window);
        let forward = (vx * dir).max(0.0);
        let from = if chained {
            forward.max(state.hop.speed)
        } else {
            forward.max(h.base)
        };
        let target = (from + h.gain).min(h.limit);
        state.hop.speed = target;
        state.hop.dir = dir;
        state.hop.last_tick = Some(tick);
        horizontal = dir * target - vx;
    }
    state.steer_pause = state.steer_pause.max(h.chain_window);
    Launch {
        velocity: Vec2::new(horizontal, h.speed),
        kind: MoveKind::Hop,
        rung,
    }
}
