//! Moves: lunge. Expand in the air with an awake enemy in reach is a
//! straight, gravity-free dash at it, once per air time. A hit gives it
//! back.

use glam::Vec2;

use super::state::{Hold, Lunging, MoveState};
use super::{Ctx, Launch, LungeParams, MoveKind, Outcome};
use crate::DT;
use crate::blob::Blob;
use crate::intent::Intent;
use crate::ladder::SkillLadderSet;

/// The enemy to lunge at: the nearest in reach (and, with the stick pushed,
/// within the aim angle of it), not too far below. Returns the launch and
/// how long the dash lasts.
pub fn pick(
    from: Vec2,
    stick: Vec2,
    targets: &[Vec2],
    p: &LungeParams,
    ladders: &SkillLadderSet,
) -> Option<(Launch, f32)> {
    let aimed = stick.length() > 0.5; // math: half a push counts as aiming.
    let (to, distance) = targets
        .iter()
        .map(|&t| (t, t.distance(from)))
        .filter(|&(t, d)| d <= p.range && t.y >= from.y - p.down_reach)
        .filter(|&(t, _)| {
            let toward = (t - from).normalize_or(Vec2::X);
            !aimed || toward.dot(stick.normalize()).clamp(-1.0, 1.0).acos() <= p.aim_angle
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let direction = (to - from).normalize_or(Vec2::X);
    let launch = Launch {
        velocity: direction * p.speed,
        kind: MoveKind::Lunge,
        rung: ladders.landing.miss(),
    };
    Some((launch, (distance / p.speed).min(p.max_time)))
}

/// Starts a lunge off a fresh press in open air, if one is allowed and an
/// enemy is in reach. Returns whether it did.
pub fn start(
    state: &mut MoveState,
    blob: &mut Blob,
    cx: &Ctx,
    out: &mut Outcome,
    fresh_in_air: bool,
) -> bool {
    let (mp, ladders) = (&cx.params.moves, &cx.params.ladders);
    let Some((launch, left)) = fresh_in_air
        .then(|| {
            allowed(state, cx.intent, mp.slam.stick_down)
                .then(|| {
                    pick(
                        blob.center(),
                        cx.intent.stick,
                        cx.around.targets,
                        &mp.lunge,
                        ladders,
                    )
                })
                .flatten()
        })
        .flatten()
    else {
        return false;
    };
    blob.set_velocity(Vec2::ZERO);
    out.emit(launch, &ladders.landing, cx.bonus);
    let velocity = out.launches.last().map_or(launch.velocity, |l| l.velocity);
    state.lunge = Some(Lunging { left, velocity });
    state.held = Some(Hold {
        velocity: None,
        friction_scale: 1.0,
    });
    state.lunge_spent = true;
    state.press = None;
    true
}

/// Keeps a lunge going one tick; true while it does.
pub fn drive(state: &mut MoveState, blob: &mut Blob, p: &LungeParams) -> bool {
    let Some(mut lunge) = state.lunge.take() else {
        return false;
    };
    lunge.left -= DT;
    if lunge.left <= 0.0 {
        blob.set_velocity(lunge.velocity * p.exit_keep);
        return false;
    }
    state.held = Some(Hold {
        velocity: Some(lunge.velocity),
        friction_scale: 1.0,
    });
    state.lunge = Some(lunge);
    true
}

/// A hit ends the lunge early and gives it back.
pub fn hit(state: &mut MoveState, blob: &mut Blob, p: &LungeParams) {
    if let Some(lunge) = state.lunge.take() {
        blob.set_velocity(lunge.velocity * p.exit_keep);
    }
    state.lunge_spent = false;
}

/// Whether this press may lunge: in the air, not already spent, and the
/// stick not asking for a slam.
pub fn allowed(state: &MoveState, intent: &Intent, slam_stick_down: f32) -> bool {
    !state.lunge_spent && state.lunge.is_none() && intent.stick.y >= -slam_stick_down
}
