//! Contact between the blob and enemies.
//!
//! The blob is a ring of points, so the obvious contact rule is per point:
//! push any point that is inside an enemy back out of it. That rule only
//! knows which way is "out" while the enemy's centre is outside the ring.
//! Once the centre is inside (an enemy spawned on the blob, or one that
//! moved further than its own radius into the blob in a single tick) every
//! point is pushed *away from the enemy*, which wraps the ring around it and
//! holds it there: both bodies are stuck for good.
//!
//! So contact works on two levels, and keeps one invariant:
//!
//! **An enemy's centre is never inside the blob at the end of a tick.**
//!
//! 1. Body contact (deep). Each tick checks, for every enemy, whether its
//!    centre is inside the blob's outline, or whether its path relative to
//!    the blob since the last tick crossed the outline (so a fast pass, which
//!    a per-point check misses, still counts). If so, the two bodies are
//!    separated along one axis: the side the enemy came from when that is
//!    known, otherwise the line between the two centres. The level always
//!    wins: whatever share one body can't take because a wall is in the way
//!    goes to the other.
//! 2. Point contact (shallow). With the centre outside, any point still inside
//!    the enemy is pushed back out, as before. This is what the blob stands
//!    on and rolls against.
//!
//! Nothing here depends on how the overlap happened, so spawning, respawning,
//! throwing and every move are covered by the same rule.

use glam::Vec2;

use crate::Sim;
use crate::enemy::State;

/// Tuning for blob-enemy contact, from `sim.ron`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ContactParams {
    /// 0..1 share of a deep separation the enemy takes; the blob takes the
    /// rest. Either body's share moves to the other if the level blocks it.
    pub enemy_share: f32,
    /// Gap left between the bodies after a deep separation, in metres, so the
    /// point contact starts the next tick just touching, not inside.
    pub separation_gap: f32,
    /// 0..1 share of the closing speed along the separation axis removed by
    /// a deep separation (1 stops them moving into each other).
    pub separation_damping: f32,
}

impl Default for ContactParams {
    fn default() -> Self {
        crate::SimParams::built_in().contact.clone()
    }
}

/// Runs after the blob and the enemies have moved this tick.
pub(crate) fn resolve(sim: &mut Sim) {
    for i in 0..sim.enemies.len() {
        if let Some(axis) = deep_contact(sim, i) {
            separate(sim, i, axis);
        }
        push_blob_out(sim, i);
    }
    remember(sim);
}

/// Enemies taking part in contact: alive and not in the blob's grip (the
/// carry code places a held enemy outside the blob itself).
fn in_contact(sim: &Sim, i: usize) -> bool {
    let e = &sim.enemies[i];
    e.alive() && !e.held
}

/// The axis to separate along, pointing from the blob toward the enemy, if
/// the enemy's centre is inside the blob or passed through its outline since
/// the last tick.
fn deep_contact(sim: &Sim, i: usize) -> Option<Vec2> {
    if !in_contact(sim, i) {
        return None;
    }
    let center = sim.blob.center();
    let at = sim.enemies[i].position;
    // Where the enemy was relative to the blob at the end of the last tick,
    // placed in the blob's frame now: the start of its relative path.
    let from = sim
        .contact_offsets
        .get(i)
        .copied()
        .flatten()
        .map(|offset| center + offset)
        .filter(|from| !sim.blob.contains(*from));
    let inside = sim.blob.contains(at);
    let passed = from.is_some_and(|from| sim.blob.crosses(from, at));
    if !(inside || passed) {
        return None;
    }
    let axis = from
        .and_then(|from| (from - center).try_normalize())
        .or_else(|| (at - center).try_normalize())
        .unwrap_or(Vec2::Y);
    Some(axis)
}

/// How far the bodies overlap along `axis` (positive means overlapping).
fn overlap(sim: &Sim, i: usize, axis: Vec2) -> f32 {
    let e = &sim.enemies[i];
    let reach = e.radius + sim.blob.params.point_radius + sim.contact.separation_gap;
    sim.blob.extent(axis) - (e.position.dot(axis) - reach)
}

/// Pushes the enemy and the blob apart along `axis` until the enemy is
/// clear of the whole blob, each taking its share where the level allows.
fn separate(sim: &mut Sim, i: usize, axis: Vec2) {
    let share = sim.contact.enemy_share.clamp(0.0, 1.0);
    let depth = overlap(sim, i, axis);
    if depth > 0.0 {
        move_enemy(sim, i, axis * depth * share);
    }
    // The blob takes the rest, including whatever the level stopped the
    // enemy from taking.
    let depth = overlap(sim, i, axis);
    if depth > 0.0 {
        sim.blob.shift(-axis * depth, &sim.level);
    }
    // And whatever the level stopped the blob from taking goes back to the
    // enemy.
    let depth = overlap(sim, i, axis);
    if depth > 0.0 {
        move_enemy(sim, i, axis * depth);
    }

    // Stop them moving back into each other, split the same way.
    let closing = (sim.enemies[i].velocity - sim.blob.velocity()).dot(axis);
    if closing < 0.0 {
        let undo = -closing * sim.contact.separation_damping;
        sim.enemies[i].velocity += axis * undo * share;
        sim.blob.add_velocity(-axis * undo * (1.0 - share));
    }
}

fn move_enemy(sim: &mut Sim, i: usize, by: Vec2) {
    let enemy = &mut sim.enemies[i];
    enemy.position += by;
    enemy.collide_with_level(&sim.level, &sim.enemy_params);
}

/// Enemies are solid to the blob: push any point inside one back out.
fn push_blob_out(sim: &mut Sim, i: usize) {
    let enemy = &sim.enemies[i];
    if !in_contact(sim, i) || enemy.state == State::Dodging {
        return;
    }
    let reach = enemy.radius + sim.blob.params.point_radius;
    let footing = sim.controller.params.enemy_footing_normal_y;
    for (q, v) in sim
        .blob
        .positions
        .iter_mut()
        .zip(sim.blob.velocities.iter_mut())
    {
        let offset = *q - enemy.position;
        let distance = offset.length();
        if distance >= reach {
            continue;
        }
        let normal = offset.try_normalize().unwrap_or(Vec2::Y);
        if normal.y > footing {
            sim.on_enemy_left = sim.controller.params.enemy_footing_memory;
        }
        *q = enemy.position + normal * reach;
        let into = (*v - enemy.velocity).dot(normal);
        if into < 0.0 {
            *v -= normal * into;
        }
    }
}

/// Records where every enemy is relative to the blob, for the next tick's
/// pass-through check.
fn remember(sim: &mut Sim) {
    let center = sim.blob.center();
    sim.contact_offsets = (0..sim.enemies.len())
        .map(|i| in_contact(sim, i).then(|| sim.enemies[i].position - center))
        .collect();
}
