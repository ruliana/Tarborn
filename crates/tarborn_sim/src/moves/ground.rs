//! Moves from the floor: the jump, the high jump and the hop.

use glam::Vec2;

use super::bounce;
use super::state::{MoveState, Press};
use super::{Ctx, Launch, MoveKind, MoveParams, Outcome, ticks};
use crate::DT;
use crate::blob::Blob;
use crate::ladder::SkillLadderSet;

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
    let miss = ladders.landing.miss();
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
    side: f32,
    vx: f32,
    tick: u64,
    params: &MoveParams,
    ladders: &SkillLadderSet,
) -> Launch {
    let h = &params.hop;
    let rung = ladders.landing.miss();
    let dir = side;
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

/// A press with a floor under it: a timed bounce if it landed on a rung of
/// the landing ladder, else a jump (or high jump).
pub fn press_off_floor(
    state: &mut MoveState,
    blob: &mut Blob,
    cx: &Ctx,
    out: &mut Outcome,
    press: Press,
    normal: Vec2,
) {
    let (mp, ladders) = (&cx.params.moves, &cx.params.ladders);
    let offset = state.contact.map(|c| press.tick as i64 - c as i64);
    let rung = offset.map_or(ladders.landing.miss(), |o| {
        ladders.landing.rung_for(o as f32 * DT)
    });
    let launch = if rung.index > 0 {
        bounce::timed(press, rung, normal, state.impact, mp)
    } else {
        jump(press, normal, mp, ladders)
    };
    blob.cancel_along(normal);
    out.emit(launch, &ladders.landing, cx.bonus);
    state.press = None;
    state.sprung = true;
}

/// The hop a released Shrink buffered: made once there is a floor, dropped
/// when it expires or another move launched. Returns whether it hopped.
pub fn hop_buffered(
    state: &mut MoveState,
    blob: &mut Blob,
    cx: &Ctx,
    out: &mut Outcome,
    floor_ok: bool,
    normal: Vec2,
    launched: bool,
) -> bool {
    let (mp, ladders) = (&cx.params.moves, &cx.params.ladders);
    let Some(at) = state.hop_buffer else {
        return false;
    };
    if launched || cx.tick.saturating_sub(at) > ticks(mp.hop.buffer_time) {
        state.hop_buffer = None;
        return false;
    }
    if !floor_ok {
        return false;
    }
    let vx = blob.velocity().x;
    let launch = hop(
        state,
        cx.intent.side(mp.steer.deadzone),
        vx,
        cx.tick,
        mp,
        ladders,
    );
    blob.cancel_along(normal);
    out.emit(launch, &ladders.landing, cx.bonus);
    state.hop_buffer = None;
    true
}
