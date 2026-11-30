//! Portals: the only way an enemy comes back.
//!
//! Dead enemies stay dead. A room that needs a renewable enemy (say, one to
//! bounce off to reach a ledge) places a portal instead. A portal keeps one
//! enemy of its kind in the world: once that enemy dies it waits, then
//! telegraphs (it swirls up and the game shows and plays it), then spits a
//! fresh enemy out of its mouth. Nothing ever pops into existence unseen.
//!
//! A portal holds its spit while the blob is in front of its mouth, so an
//! enemy is never spat into the player (and if one ever overlaps anyway, the
//! contact rule in [`crate::contact`] separates them).

use glam::Vec2;

use crate::controller::Event;
use crate::enemy::{Enemy, EnemyKind, EnemyParams};
use crate::{Blob, Level};

/// Tuning for one portal; the defaults are in `sim.ron`. Chunk files can set
/// any of these per portal; whatever they leave out takes the default.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PortalParams {
    /// Seconds after its enemy dies before the portal starts to telegraph.
    #[serde(default = "default_delay")]
    pub delay: f32,
    /// Seconds of telegraph before the spit.
    #[serde(default = "default_telegraph")]
    pub telegraph: f32,
    /// Speed, in m/s, the enemy leaves the mouth at.
    #[serde(default = "default_spit_speed")]
    pub spit_speed: f32,
    /// The blob's edge must be at least this far, in metres, from the edge of
    /// the enemy about to come out, or the portal keeps telegraphing.
    #[serde(default = "default_clearance")]
    pub clearance: f32,
}

impl Default for PortalParams {
    fn default() -> Self {
        crate::SimParams::built_in().portal.clone()
    }
}

// Field by field, so a chunk file can leave any of them out. (A missing
// field reads the built-in `sim.ron`, which always has all of them.)
fn default_delay() -> f32 {
    PortalParams::default().delay
}
fn default_telegraph() -> f32 {
    PortalParams::default().telegraph
}
fn default_spit_speed() -> f32 {
    PortalParams::default().spit_speed
}
fn default_clearance() -> f32 {
    PortalParams::default().clearance
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PortalPhase {
    /// Its enemy is in the world. Seconds since it was spat out.
    Open(f32),
    /// Its enemy is dead: seconds left before the telegraph starts.
    Waiting(f32),
    /// About to spit: seconds left. Stays at 0 while the mouth is blocked.
    Telegraph(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Portal {
    pub kind: EnemyKind,
    /// The centre of the mouth.
    pub at: Vec2,
    /// The way enemies come out (normalised when used).
    pub spit: Vec2,
    pub params: PortalParams,
    pub phase: PortalPhase,
    /// Index into `Sim::enemies` of the enemy it keeps. Each new enemy
    /// reuses the slot, so the list never grows.
    pub child: Option<usize>,
}

impl Portal {
    /// A portal with no enemy yet: it telegraphs right away and spits its
    /// first one when the telegraph ends.
    pub fn new(kind: EnemyKind, at: Vec2, spit: Vec2, params: PortalParams) -> Self {
        Self {
            kind,
            at,
            spit,
            phase: PortalPhase::Telegraph(params.telegraph),
            params,
            child: None,
        }
    }

    /// A portal at `at` that takes over enemy `child`, already in the world,
    /// and replaces it whenever it dies.
    pub fn keeping(
        child: usize,
        enemy: &Enemy,
        at: Vec2,
        spit: Vec2,
        params: PortalParams,
    ) -> Self {
        Self {
            kind: enemy.kind,
            at,
            spit,
            phase: PortalPhase::Open(f32::INFINITY),
            params,
            child: Some(child),
        }
    }

    /// 0 while idle, rising to 1 as the spit nears. For drawing.
    pub fn charge(&self) -> f32 {
        match self.phase {
            PortalPhase::Telegraph(left) => {
                1.0 - (left / self.params.telegraph.max(f32::EPSILON)).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    /// True while the blob is too close to the mouth to spit safely.
    fn blocked(&self, blob: &Blob, kinds: &EnemyParams) -> bool {
        let radius = kinds.body(self.kind).radius;
        let blob_radius = blob.params.radius * blob.scale;
        blob.center().distance(self.at) < radius + blob_radius + self.params.clearance
            || blob.contains(self.at)
    }

    /// Advances one tick. `index` is this portal's place in `Sim::portals`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step(
        &mut self,
        index: usize,
        enemies: &mut Vec<Enemy>,
        blob: &Blob,
        level: &Level,
        dt: f32,
        kinds: &EnemyParams,
        events: &mut Vec<Event>,
    ) {
        let alive = self.child.is_some_and(|i| enemies[i].alive());
        self.phase = match self.phase {
            // Its enemy is (still or again) in the world: nothing to replace.
            PortalPhase::Waiting(_) | PortalPhase::Telegraph(_) if alive => PortalPhase::Open(0.0),
            PortalPhase::Open(_) if !alive => PortalPhase::Waiting(self.params.delay),
            PortalPhase::Open(since) => PortalPhase::Open(since + dt),
            PortalPhase::Waiting(left) if left - dt > 0.0 => PortalPhase::Waiting(left - dt),
            PortalPhase::Waiting(_) => {
                events.push(Event::PortalOpening {
                    portal: index,
                    at: self.at,
                });
                PortalPhase::Telegraph(self.params.telegraph)
            }
            PortalPhase::Telegraph(left) if left - dt > 0.0 => PortalPhase::Telegraph(left - dt),
            PortalPhase::Telegraph(_) if self.blocked(blob, kinds) => PortalPhase::Telegraph(0.0),
            PortalPhase::Telegraph(_) => {
                let enemy = self.spat(kinds);
                let i = match self.child {
                    Some(i) => {
                        enemies[i] = enemy;
                        i
                    }
                    None => {
                        enemies.push(enemy);
                        enemies.len() - 1
                    }
                };
                enemies[i].collide_with_level(level, kinds);
                self.child = Some(i);
                events.push(Event::PortalSpat {
                    portal: index,
                    enemy: i,
                    at: self.at,
                });
                PortalPhase::Open(0.0)
            }
        };
    }

    fn spat(&self, kinds: &EnemyParams) -> Enemy {
        let direction = self.spit.try_normalize().unwrap_or(Vec2::Y);
        let mut enemy = Enemy::with_params(self.kind, self.at, kinds);
        enemy.velocity = direction * self.params.spit_speed;
        // math: a float epsilon (not straight up or down).
        if direction.x.abs() > 1e-3 {
            enemy.facing = direction.x.signum();
        }
        enemy
    }
}
