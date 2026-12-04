//! Hits: one rule decides every hit. W3 owns the behaviour.
//!
//! A [`Hit`] says who hit and which way; a [`HitRule`] (data, from a role
//! file) says what that does to the one hit. Shell armour, a dodge or a new
//! critter is a rule in a file, never a branch in the code that applies it.

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::event::EventName;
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

/// How Tar hit: with a move (by its event name, `Move.Lunge`), or by
/// arriving on the critter fast enough from the air.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TarHit {
    /// A move, in the moments after it, by `Event::name()`.
    Move(EventName),
    /// Tar arriving in the air, fast enough.
    Stomp,
}

/// Who or what hit.
#[derive(Clone, Debug, PartialEq)]
pub enum Hitter {
    Tar(TarHit),
    /// Another critter, by index. Enemies knocking each other out comes
    /// with the rest of the roster; the rule already knows the answer.
    Enemy(usize),
    Hazard(Hazard),
}

/// One hit.
#[derive(Clone, Debug, PartialEq)]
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
    /// The moves that knock it out, by event name (`Move.Lunge`). A move not
    /// listed is shrugged off. Any move can be listed: no code per move.
    pub by: Vec<EventName>,
    /// Arriving in the air at this speed (m/s, along the way in) or more
    /// knocks it out; none means it shrugs stomps off (armour from above).
    pub stomp_speed: Option<f32>,
    /// Seconds after a listed move that it still counts.
    pub move_window: f32,
}

impl HitRule {
    /// What `hit` does under this rule.
    pub fn resolve(&self, hit: &Hit) -> HitOutcome {
        match &hit.by {
            // Nothing shrugs off a hazard: this is the one thing that kills.
            Hitter::Hazard(_) => HitOutcome::Killed,
            Hitter::Enemy(_) => HitOutcome::KnockedOut,
            Hitter::Tar(TarHit::Move(name)) if self.by.contains(name) => HitOutcome::KnockedOut,
            Hitter::Tar(TarHit::Stomp) if self.stomp_speed.is_some() => HitOutcome::KnockedOut,
            Hitter::Tar(_) => HitOutcome::Shrugged,
        }
    }
}
