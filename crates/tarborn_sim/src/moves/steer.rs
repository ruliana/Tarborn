//! Steer: the stick's share of Tar's speed, capped, and Dead Cells
//! responsive at momentum 0. Together with `Launch` it is the only way
//! velocity enters.

use glam::Vec2;

use super::SteerParams;
use super::state::MoveState;
use crate::DT;
use crate::blob::Blob;
use crate::intent::Intent;

/// How Tar is pushed this tick (before the blob steps): sets the body's
/// roll push and moves its speed toward what the stick asks for.
pub fn steer(
    state: &mut MoveState,
    blob: &mut Blob,
    intent: &Intent,
    grounded: bool,
    bouncy: bool,
    p: &SteerParams,
) {
    state.steer_pause = (state.steer_pause - DT).max(0.0);
    let dial = p.momentum.clamp(0.0, 1.0);
    let authority = 1.0 - dial;
    let stick = if intent.stick.x.abs() > p.deadzone {
        intent.stick.x.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let vx = blob.velocity().x;
    // The rolling push keeps the body turning as it runs, whatever the dial
    // says, but never pushes Tar past the cap.
    blob.drive_scale = if stick * vx >= p.roll_cap {
        0.0
    } else {
        p.responsive_roll_share + (1.0 - p.responsive_roll_share) * dial
    };
    if authority <= 0.0 {
        return;
    }
    // Faster than the cap the way the stick points: a launch's speed,
    // which carries.
    if stick * vx >= p.roll_cap {
        return;
    }
    // Coasting in the air: no stick, no change.
    if stick == 0.0 && !grounded {
        return;
    }
    // Steering pushes off the ground: none on oil, little on a cushion.
    let rate = authority * p.control * blob.traction();
    let change = (stick * p.roll_cap - vx).clamp(-rate * DT, rate * DT);
    let slows = (vx + change).abs() < vx.abs();
    let opposed = stick * vx < 0.0;
    let coasts = bouncy && !opposed;
    if slows && (state.steer_pause > 0.0 || coasts) {
        return;
    }
    // Standing still on a steep slope is not on offer: it slides.
    if stick == 0.0
        && blob
            .support_normal()
            .is_some_and(|n| n.y < p.stand_normal_y)
    {
        return;
    }
    // Steering never pushes into a wall it is already touching: the surface
    // takes that speed away each tick, and the push would squeeze the soft
    // body up the face instead.
    let floor_y = blob.params.floor_normal_y;
    let into_wall = blob
        .contacts
        .iter()
        .flatten()
        .any(|n| n.y < floor_y && n.x * change < 0.0);
    if into_wall {
        return;
    }
    blob.add_velocity(Vec2::new(change, 0.0));
}
