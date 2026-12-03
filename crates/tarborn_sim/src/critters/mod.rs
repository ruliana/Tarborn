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

use crate::event::Event;
use crate::hazard::HazardZone;
use crate::hit::HitMeans;
use crate::level::Level;

/// What happened to a critter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CritterEvent {
    /// Hit out of action for the pass-out time.
    KnockedOut,
    /// Got back up.
    GotUp,
    /// Killed for good by a hazard.
    Died,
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
    /// The latest lunge or slam Tar made, and its tick.
    recent: Option<(u64, HitMeans)>,
}

impl Default for Critters {
    fn default() -> Self {
        Self {
            roles: RoleBook::built_in(),
            enemies: Vec::new(),
            recent: None,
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
    /// bumps, and solid bodies. `events` are this tick's events so far.
    pub fn hit_stage(&mut self, tar: &TarBody, tick: u64, events: &[Event]) -> Outcome {
        let _ = (tar, tick, events, &self.recent);
        Outcome::default()
    }

    /// The critters' own tick: walking, the pass-out clock, hazards.
    pub fn critter_stage(&mut self, level: &Level, hazards: &[HazardZone]) -> Vec<Event> {
        let _ = (level, hazards);
        Vec::new()
    }

    /// The way up of a body a disc of `radius` at `center` rests on or
    /// presses into, if any: for asking whether Tar is standing on one.
    pub fn foothold_under(&self, center: Vec2, radius: f32) -> Option<Vec2> {
        let _ = (center, radius);
        None
    }
}
