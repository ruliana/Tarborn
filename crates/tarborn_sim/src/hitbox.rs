//! One way for anything to hurt anything.
//!
//! Every attack in the game is a [`Hitbox`]: a circle that, while it is
//! out, hits the bodies it touches. A guard's swing, a skitter's bite, a
//! brute's quake, a glob of spit, a thrown enemy and the shockwave of the
//! player's slam are all hitboxes; they differ only in their numbers. Damage
//! ignores teams: a hitbox hits every body but its owner and what its owner
//! holds, the player included. Enemies lose health; the player loses a pip
//! per hit (Tar dies after a set number of hits, whatever hits it).

use glam::Vec2;

use crate::Sim;
use crate::combat::{Reached, dodge_or_hurt, receive};
use crate::controller::{Event, HitKind};

/// Who is behind a hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attacker {
    Player,
    /// Enemy number `i`: its attack, its spit, or its body thrown at others.
    Enemy(usize),
    /// The level itself: a thrown body splatting on a wall.
    World,
}

/// The way a hit travels into each victim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    /// Straight ahead of something facing -1 or 1 (a swing).
    Ahead(f32),
    /// Out from the hitbox's centre to the victim, or `fallback` when the
    /// victim sits right on it.
    Radial { fallback: Vec2 },
    /// One fixed way (a shot in flight).
    Along(Vec2),
}

/// How a hit shoves each victim.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Push {
    /// Along the hit's direction at `along`, plus `up`.
    Along { along: f32, up: f32 },
    /// Sideways away from the hitbox's centre at `side`, plus `up`, whatever
    /// the hit's direction (a quake throws everything outward).
    Outward { side: f32, up: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hitbox {
    pub owner: Attacker,
    pub at: Vec2,
    pub radius: f32,
    /// Reach beyond touching, for every victim.
    pub reach: f32,
    /// Only hits bodies standing on something (a quake: be in the air).
    pub ground_only: bool,
    /// Whether it can still reach the player (an attack hits the player once).
    pub hits_player: bool,
    pub kind: HitKind,
    pub damage: f32,
    pub aim: Aim,
    pub push: Push,
}

/// What a hitbox did this tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Landed {
    /// Enemies it hit (or that blocked it).
    pub enemies: Vec<usize>,
    /// What it did to the player, if it reached them.
    pub player: Option<Reached>,
}

impl Hitbox {
    /// The direction a hit travels into a body at `victim`.
    pub fn direction(&self, victim: Vec2) -> Vec2 {
        match self.aim {
            Aim::Ahead(facing) => Vec2::new(facing, 0.0),
            Aim::Radial { fallback } => (victim - self.at).normalize_or(fallback),
            Aim::Along(direction) => direction,
        }
    }

    /// The side (-1 or 1) a body at `victim` is thrown toward.
    fn side(&self, victim: Vec2, direction: Vec2) -> f32 {
        match self.push {
            Push::Along { .. } => direction.x.signum(),
            Push::Outward { .. } => {
                if victim.x >= self.at.x {
                    1.0
                } else {
                    -1.0
                }
            }
        }
    }

    /// The knockback on a body at `victim` hit along `direction`.
    pub fn knockback(&self, victim: Vec2, direction: Vec2) -> Vec2 {
        match self.push {
            Push::Along { along, up } => direction * along + Vec2::Y * up,
            Push::Outward { side, up } => Vec2::new(self.side(victim, direction) * side, up),
        }
    }

    fn touches(&self, at: Vec2, radius: f32) -> bool {
        at.distance(self.at) < self.radius + radius + self.reach
    }
}

/// Applies `hitbox` to every body it touches.
pub(crate) fn strike(sim: &mut Sim, hitbox: &Hitbox, events: &mut Vec<Event>) -> Landed {
    let mut landed = Landed::default();
    let owner = match hitbox.owner {
        Attacker::Enemy(i) => Some(i),
        Attacker::Player | Attacker::World => None,
    };
    for j in 0..sim.enemies.len() {
        let e = &sim.enemies[j];
        let held_by_owner = e.held && hitbox.owner == Attacker::Player;
        if Some(j) == owner
            || held_by_owner
            || !e.alive()
            || e.hit_cooldown > 0.0
            || (hitbox.ground_only && !e.on_ground)
            || !hitbox.touches(e.position, e.radius)
        {
            continue;
        }
        let direction = hitbox.direction(e.position);
        let knockback = hitbox.knockback(e.position, direction);
        receive(
            sim,
            j,
            hitbox.owner,
            hitbox.kind,
            direction,
            hitbox.damage,
            knockback,
            events,
        );
        landed.enemies.push(j);
    }
    if hitbox.hits_player && hitbox.owner != Attacker::Player && touches_blob(sim, hitbox) {
        let center = sim.blob.center();
        let direction = hitbox.direction(center);
        let away = hitbox.side(center, direction);
        landed.player = Some(dodge_or_hurt(sim, away, events));
    }
    landed
}

/// A hitbox touches the blob where it touches any point of its skin, or
/// when its centre is inside the body.
pub(crate) fn touches_blob(sim: &Sim, hitbox: &Hitbox) -> bool {
    if hitbox.ground_only && sim.blob.touching_count() == 0 {
        return false;
    }
    let point = sim.blob.params.point_radius;
    sim.blob.positions.iter().any(|q| hitbox.touches(*q, point)) || sim.blob.contains(hitbox.at)
}
