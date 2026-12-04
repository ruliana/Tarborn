//! Moves: cling and kick. Touching a wall or ceiling holds Tar for a
//! moment; Expand kicks off it, worth more the earlier it comes.

use glam::Vec2;

use super::state::{Hold, MoveState, Press};
use super::{Ctx, Launch, MoveEvent, MoveKind, MoveParams, Outcome, wants_pinball};
use crate::DT;
use crate::blob::Blob;
use crate::cling::{Cling, ClingParams, ClingPhase};
use crate::event::Event;
use crate::intent::Intent;
use crate::ladder::SkillLadderSet;
use crate::props::MaterialSet;

/// True when `normal` faces down: a ceiling, not a wall.
pub fn is_ceiling(normal: Vec2, ceiling_normal_y: f32) -> bool {
    normal.y < -ceiling_normal_y
}

/// Counts down the time before a surface let go of may be clung to again.
pub fn tick_recling(state: &mut MoveState) {
    state.recling = match state.recling {
        Some((normal, left)) if left > DT => Some((normal, left - DT)),
        _ => None,
    };
}

/// A cling's turn: it starts one if Tar meets a clingy surface, kicks off
/// it on a press, lets go for pinball mode, or holds on. Returns true when
/// the cling owns this tick (a kick, or still held), so no other move runs.
pub fn tick(state: &mut MoveState, blob: &mut Blob, cx: &Ctx, out: &mut Outcome) -> bool {
    let (params, mp, ladders) = (cx.params, &cx.params.moves, &cx.params.ladders);
    let grounded = cx.grounded();
    tick_recling(state);
    let mut started = false;
    if let Some((cling, launch)) = begin(
        state,
        blob,
        grounded,
        wants_pinball(state, mp),
        ladders,
        &params.materials,
    ) {
        state.cling = Some(cling);
        state.lunge_spent = false;
        out.events.push(Event::Move(MoveEvent {
            kind: launch.kind,
            rung: launch.rung,
            launch,
        }));
        started = true;
    }
    if let (Some(press), true) = (state.press, state.cling.is_some())
        && let Some(launch) = kick(
            state,
            press,
            cx.intent,
            mp,
            ladders,
            blob.params.ceiling_normal_y,
            params.cling.recling_time,
        )
    {
        state.press = None;
        blob.set_velocity(Vec2::ZERO);
        out.emit(launch, &ladders.wall, cx.bonus);
        state.coyote_spent = true;
        state.steer_pause = mp.steer.steer_pause;
        return true;
    }
    // Pinball mode wins over a cling it finds Tar in: let go and bounce.
    if wants_pinball(state, mp)
        && let Some(held) = state.cling.take()
    {
        end(state, &held, params.cling.recling_time);
    }
    if state.cling.is_some() {
        hold(
            state,
            blob,
            grounded,
            &params.cling,
            &params.materials,
            started,
        );
        return state.cling.is_some();
    }
    false
}

/// Starts a cling when a clingy surface is touched in the air. Returns the
/// new cling, if there is one.
pub fn begin(
    state: &MoveState,
    blob: &Blob,
    grounded: bool,
    pinball: bool,
    ladders: &SkillLadderSet,
    materials: &MaterialSet,
) -> Option<(Cling, Launch)> {
    // In pinball mode walls bounce Tar, they do not hold it.
    if grounded || pinball || state.cling.is_some() {
        return None;
    }
    let (normal, kind) = blob.wall_contact(materials)?;
    if materials.surface(kind).cling_gain <= 0.0 {
        return None;
    }
    if state.recling.is_some_and(|(n, _)| n.dot(normal) > 0.0) {
        return None;
    }
    let cling = Cling {
        normal,
        elapsed: 0.0,
        deform: 0.0,
        phase: ClingPhase::Hold,
    };
    let rung = ladders.wall.miss();
    let launch = Launch {
        velocity: Vec2::ZERO,
        kind: MoveKind::Cling,
        rung,
    };
    Some((cling, launch))
}

/// Advances a cling one tick: its phase, and how Tar is held. Returns true
/// while it goes on.
pub fn hold(
    state: &mut MoveState,
    blob: &mut Blob,
    grounded: bool,
    p: &ClingParams,
    materials: &MaterialSet,
    started_now: bool,
) -> bool {
    let Some(mut cling) = state.cling.take() else {
        return false;
    };
    if !started_now {
        cling.elapsed += DT;
    }
    let ceiling = is_ceiling(cling.normal, blob.params.ceiling_normal_y);
    let droop_end = p.hold_time + p.droop_time;
    let (phase, over) = if cling.elapsed < p.hold_time {
        (ClingPhase::Hold, false)
    } else if ceiling {
        (ClingPhase::Droop, cling.elapsed >= droop_end)
    } else {
        // A wall holds until the floor or the end of the wall.
        (ClingPhase::Slide, false)
    };
    cling.phase = phase;
    cling.deform = (cling.elapsed / p.hold_time).min(1.0);
    // Sagging pulls Tar off the ceiling, so only a wall (or a ceiling that
    // has not begun to sag) can lose its contact.
    let touching = blob.wall_contact(materials).is_some();
    state.cling_lost = if touching || phase == ClingPhase::Droop {
        0
    } else {
        state.cling_lost + 1
    };
    if over || grounded || state.cling_lost > p.lost_ticks {
        end(state, &cling, p.recling_time);
        return false;
    }
    // The stick has no say: a cling is held by the slime, not steered.
    let into = -cling.normal * p.press_speed;
    let velocity = if ceiling {
        // Sagging pulls Tar off the ceiling: no pressing into it then.
        if phase == ClingPhase::Droop {
            Vec2::new(0.0, -p.sag_speed)
        } else {
            into
        }
    } else if phase == ClingPhase::Slide {
        Vec2::new(0.0, -p.slide_speed) + into
    } else {
        into
    };
    state.held = Some(Hold {
        velocity: Some(velocity),
        friction_scale: 0.0,
    });
    state.cling = Some(cling);
    true
}

/// Lets go: the surface cannot be clung to again for a moment.
pub fn end(state: &mut MoveState, cling: &Cling, recling_time: f32) {
    state.cling = None;
    state.cling_lost = 0;
    state.recling = Some((cling.normal, recling_time));
}

/// A kick: Expand pressed while clinging. Ends the cling.
pub fn kick(
    state: &mut MoveState,
    press: Press,
    intent: &Intent,
    params: &MoveParams,
    ladders: &SkillLadderSet,
    ceiling_normal_y: f32,
    recling_time: f32,
) -> Option<Launch> {
    let cling = state.cling.take()?;
    let rung = ladders.wall.rung_for(cling.elapsed);
    let ceiling = is_ceiling(cling.normal, ceiling_normal_y);
    let k = &params.kick;
    let share = if rung.of == 0 {
        0.0
    } else {
        rung.index as f32 / rung.of as f32
    };
    let angle = k.angle_slide + (k.angle_instant - k.angle_slide) * share;
    let out = if ceiling {
        if intent.stick.x != 0.0 {
            intent.stick.x.signum()
        } else if state.facing != 0.0 {
            state.facing
        } else {
            1.0
        }
    } else {
        cling.normal.x.signum()
    };
    let up = if ceiling { -1.0 } else { 1.0 };
    let direction = Vec2::new(out * angle.cos(), up * angle.sin());
    let shrink = if press.shrunk { k.shrink_gain } else { 1.0 };
    let kind = if press.shrunk {
        MoveKind::ShrinkKick
    } else if ceiling {
        MoveKind::CeilingKick
    } else {
        MoveKind::WallKick
    };
    state.recling = Some((cling.normal, recling_time));
    state.cling_lost = 0;
    Some(Launch {
        velocity: direction * k.speed * shrink,
        kind,
        rung,
    })
}
