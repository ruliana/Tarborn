//! Hits: one rule decides every hit. W3 owns the behaviour.
//!
//! A [`Hit`] says who hit and which way; a [`HitRule`] (data, from a role
//! file) says what that does to the one hit. Shell armour, a dodge or a new
//! critter is a rule in a file, never a branch in the code that applies it.

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::hazard::Hazard;

/// What the hit rule decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HitEvent {
    /// A hit landed.
    Landed,
    /// A hit was shrugged off.
    Shrugged,
    /// Tar touched an awake critter without a hit and was knocked back.
    Bumped,
}

/// How Tar hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HitMeans {
    /// A lunge, in the moments after it.
    Lunge,
    /// A slam, in the moments after it.
    Slam,
    /// Tar arriving in the air, fast enough.
    Bounce,
}

/// Who or what hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hitter {
    Tar(HitMeans),
    /// Another critter, by index. Enemies knocking each other out comes
    /// with the rest of the roster; the rule already knows the answer.
    Enemy(usize),
    Hazard(Hazard),
}

/// One hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub by: Hitter,
    /// Unit vector from the one hit towards the one hitting.
    pub dir: Vec2,
}

/// What a hit does to a critter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitOutcome {
    KnockedOut,
    /// For good. Only hazards do this.
    Killed,
    Shrugged,
}

/// What knocks a role out, from a role file's `hit_rule`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HitRule {
    /// The ways Tar can knock it out. A way not listed is shrugged off.
    pub by: Vec<HitMeans>,
    /// Arriving in the air at this speed (m/s, along the way in) or more is
    /// a bounce.
    pub bounce_speed: f32,
    /// Seconds after a lunge or a slam that it still counts.
    pub move_window: f32,
}

impl HitRule {
    /// What `hit` does under this rule.
    pub fn resolve(&self, hit: &Hit) -> HitOutcome {
        match hit.by {
            // Nothing shrugs off a hazard: this is the one thing that kills.
            Hitter::Hazard(_) => HitOutcome::Killed,
            Hitter::Enemy(_) => HitOutcome::KnockedOut,
            Hitter::Tar(means) if self.by.contains(&means) => HitOutcome::KnockedOut,
            Hitter::Tar(_) => HitOutcome::Shrugged,
        }
    }
}
