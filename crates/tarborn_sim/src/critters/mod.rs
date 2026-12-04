//! Critters: roles, behaviour and condition. W3 owns it.
//!
//! One walking dummy for now. A critter is a [`Role`] from `roles/*.ron`;
//! what a hit does to it is its role's [`HitRule`](crate::hit::HitRule). It
//! has no health: a hit knocks it out for the pass-out time, and only a
//! hazard kills it for good.

pub mod enemy;
pub mod role;

use glam::Vec2;
use serde::{Deserialize, Serialize};

pub use enemy::{Behaviour, Condition, Enemy};
pub use role::{Foothold, Locomotion, Role, RoleBook, RoleError, Touch};

use crate::DT;
use crate::event::Event;
use crate::event::EventName;
use crate::hazard::HazardZone;
use crate::hit::{Hit, HitEvent, HitOutcome, HitRule, Hitter, TarHit};
use crate::level::Level;

/// What happened to a critter.
///
/// Every event says which critter (`id`, as in [`Enemy::id`]) and where it
/// was (`at`, metres), so listeners can place it: a sound, a flash.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum CritterEvent {
    /// Hit out of action for the pass-out time.
    KnockedOut { id: usize, at: Vec2 },
    /// Got back up.
    GotUp { id: usize, at: Vec2 },
    /// Killed for good by a hazard.
    Died { id: usize, at: Vec2 },
}

/// Tar as the critters see it this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TarBody {
    pub center: Vec2,
    pub radius: f32,
    pub velocity: Vec2,
    /// Off every surface.
    pub airborne: bool,
}

/// What the critters did to Tar and the world this tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub events: Vec<Event>,
    /// Added to Tar's velocity.
    pub velocity: Vec2,
    /// Tar moved out of any body it sank into.
    pub shift: Vec2,
    /// Share of the fuel meter lost.
    pub fuel_drain: f32,
}

/// Every critter in the world.
#[derive(Clone, Debug)]
pub struct Critters {
    pub roles: RoleBook,
    pub enemies: Vec<Enemy>,
    /// The moves Tar made lately, by event name and tick.
    recent: Vec<(u64, EventName)>,
}

impl Default for Critters {
    fn default() -> Self {
        Self {
            roles: RoleBook::built_in(),
            enemies: Vec::new(),
            recent: Vec::new(),
        }
    }
}

impl Critters {
    /// Puts a critter of `role` with its feet at `feet`, facing right.
    /// Returns its id, or none if there is no such role.
    pub fn spawn(&mut self, role: &str, feet: Vec2) -> Option<usize> {
        let role = self.roles.get(role)?.clone();
        let id = self.enemies.len();
        self.enemies.push(Enemy {
            id,
            role,
            pos: feet,
            facing: 1.0,
            behaviour: Behaviour::Walking,
            condition: Condition::Awake,
            bump_wait: 0.0,
        });
        Some(id)
    }

    /// What Tar does to the critters this tick (and they to it): hits,
    /// bumps, and solid bodies. Call once per tick, after Tar has moved;
    /// `events` are this tick's events so far.
    pub fn hit_stage(&mut self, tar: &TarBody, tick: u64, events: &[Event]) -> Outcome {
        let window = self
            .enemies
            .iter()
            .map(|e| e.role.hit_rule.move_window)
            .fold(0.0, f32::max);
        self.recent
            .retain(|(at, _)| (tick - at) as f32 * DT <= window);
        self.recent.extend(
            events
                .iter()
                .filter(|e| matches!(e, Event::Move(_)))
                .map(|e| (tick, e.name())),
        );
        let mut out = Outcome::default();
        let (mut center, mut velocity) = (tar.center, tar.velocity);
        for enemy in &mut self.enemies {
            enemy.bump_wait = (enemy.bump_wait - DT).max(0.0);
            let Some((normal, depth)) = enemy.contact(center, tar.radius) else {
                continue;
            };
            let role = enemy.role.clone();
            if !enemy.condition.is_body() {
                match means(&self.recent, tick, &role.hit_rule, tar, normal) {
                    Some(means) => {
                        let hit = Hit {
                            by: Hitter::Tar(means),
                            dir: normal,
                        };
                        match role.hit_rule.resolve(&hit) {
                            HitOutcome::KnockedOut => {
                                enemy.condition = Condition::Out {
                                    left: role.pass_out,
                                };
                                out.events.push(Event::Hit(HitEvent::Landed));
                                out.events.push(Event::Critter(CritterEvent::KnockedOut {
                                    id: enemy.id,
                                    at: enemy.pos,
                                }));
                            }
                            HitOutcome::Killed | HitOutcome::Shrugged => {
                                out.events.push(Event::Hit(HitEvent::Shrugged));
                            }
                        }
                    }
                    None if enemy.bump_wait <= 0.0 => {
                        // Tar leaves along the way out at the knockback
                        // speed; the meter pays. Nothing here ends a run.
                        let along = velocity.dot(normal);
                        let push = normal * (role.touch.knockback - along);
                        out.velocity += push;
                        velocity += push;
                        out.fuel_drain += role.touch.fuel_drain;
                        enemy.bump_wait = role.touch.cooldown;
                        out.events.push(Event::Hit(HitEvent::Bumped));
                    }
                    None => {}
                }
            }
            // An out (or dead) critter is solid, and the one just knocked
            // out is already: Tar is pushed out of it and comes back off it
            // by the foothold gain, or rests if it came in slowly.
            if enemy.condition.is_body() {
                out.shift += normal * depth;
                center += normal * depth;
                let into = -velocity.dot(normal);
                if into > 0.0 {
                    let foothold = role.foothold;
                    let rebound = if into >= foothold.rest_speed {
                        into * foothold.bounce_gain
                    } else {
                        0.0
                    };
                    let push = normal * (into + rebound);
                    out.velocity += push;
                    velocity += push;
                }
            }
        }
        out
    }

    /// The critters' own tick: walking, the pass-out clock, hazards.
    pub fn critter_stage(&mut self, level: &Level, hazards: &[HazardZone]) -> Vec<Event> {
        let mut events = Vec::new();
        for enemy in &mut self.enemies {
            match enemy.condition {
                Condition::Awake => match enemy.behaviour {
                    Behaviour::Walking => enemy.walk(level),
                },
                Condition::Out { left } => {
                    let left = left - DT;
                    if left <= 0.0 {
                        enemy.condition = Condition::Awake;
                        events.push(Event::Critter(CritterEvent::GotUp {
                            id: enemy.id,
                            at: enemy.pos,
                        }));
                    } else {
                        enemy.condition = Condition::Out { left };
                    }
                }
                Condition::Dead => {}
            }
            let (lo, hi) = enemy.bounds();
            let touched = hazards
                .iter()
                .find(|zone| enemy.condition != Condition::Dead && zone.touches(lo, hi));
            if let Some(zone) = touched {
                let hit = Hit {
                    by: Hitter::Hazard(zone.hazard),
                    dir: Vec2::Y,
                };
                if enemy.role.hit_rule.resolve(&hit) == HitOutcome::Killed {
                    enemy.condition = Condition::Dead;
                    events.push(Event::Critter(CritterEvent::Died {
                        id: enemy.id,
                        at: enemy.pos,
                    }));
                }
            }
        }
        events
    }

    /// The way up of a body a disc of `radius` at `center` rests on or
    /// presses into, if any: for asking whether Tar is standing on one.
    pub fn foothold_under(&self, center: Vec2, radius: f32) -> Option<Vec2> {
        self.enemies
            .iter()
            .filter(|e| e.condition.is_body())
            .filter_map(|e| e.contact(center, radius + e.role.foothold.reach))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(normal, _)| normal)
    }
}

/// How Tar hit, if it did: a move the rule lists made a moment ago, else
/// arriving in the air fast enough.
fn means(
    recent: &[(u64, EventName)],
    tick: u64,
    rule: &HitRule,
    tar: &TarBody,
    normal: Vec2,
) -> Option<TarHit> {
    let listed = recent
        .iter()
        .rev()
        .find(|(at, name)| (tick - at) as f32 * DT <= rule.move_window && rule.by.contains(name));
    if let Some((_, name)) = listed {
        return Some(TarHit::Move(name.clone()));
    }
    let arriving = -tar.velocity.dot(normal);
    (tar.airborne && rule.stomp_speed.is_some_and(|speed| arriving >= speed))
        .then_some(TarHit::Stomp)
}
