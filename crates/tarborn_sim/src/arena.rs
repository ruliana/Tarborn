//! The arena: one room, waves of enemies that mix every kind, and grubs
//! always around to throw or to feed the brutes. It is the place to judge
//! whether the moves chain into fun fights.

use glam::Vec2;

use crate::controller::Event;
use crate::enemy::{Enemy, EnemyKind, EnemyParams};
use crate::params::ArenaParams;

/// One enemy of a wave: what, and where it drops in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    pub kind: EnemyKind,
    pub at: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// A wave is in the room.
    Fighting,
    /// Cleared a wave; the next one comes after this many seconds.
    Break(f32),
    /// Every wave is done.
    Cleared,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arena {
    pub waves: Vec<Vec<Drop>>,
    /// The wave in play (or coming next during a break), from 0.
    pub wave: usize,
    pub phase: Phase,
    /// Indices into `Sim::enemies` of the current wave.
    members: Vec<usize>,
}

impl Arena {
    /// Waves that start after the built-in `sim.ron`'s first break.
    pub fn new(waves: Vec<Vec<Drop>>) -> Self {
        Self::with_params(waves, &crate::SimParams::built_in().arena)
    }

    pub fn with_params(waves: Vec<Vec<Drop>>, p: &ArenaParams) -> Self {
        Self {
            waves,
            wave: 0,
            // The first wave drops in after a short pause too.
            phase: Phase::Break(p.first_break),
            members: Vec::new(),
        }
    }

    /// Seconds left in a break, if in one.
    pub fn break_left(&self) -> Option<f32> {
        match self.phase {
            Phase::Break(left) => Some(left),
            _ => None,
        }
    }

    /// Advances waves: starts the next one after a break, and starts a break
    /// once every enemy of the current wave is down (out or dead).
    pub(crate) fn step(
        &mut self,
        enemies: &mut Vec<Enemy>,
        dt: f32,
        p: &ArenaParams,
        kinds: &EnemyParams,
        events: &mut Vec<Event>,
    ) {
        match self.phase {
            Phase::Fighting => {
                // A wave is down when nobody in it is left on their feet.
                let up = self.members.iter().any(|&i| enemies[i].awake());
                if !up {
                    // Whoever is still out is cleared away with the wave.
                    for &i in &self.members {
                        if enemies[i].alive() {
                            enemies[i].die();
                        }
                    }
                    self.members.clear();
                    self.wave += 1;
                    if self.wave >= self.waves.len() {
                        self.phase = Phase::Cleared;
                        events.push(Event::ArenaCleared);
                    } else {
                        self.phase = Phase::Break(p.wave_break);
                    }
                }
            }
            Phase::Break(left) => {
                let left = left - dt;
                if left > 0.0 {
                    self.phase = Phase::Break(left);
                    return;
                }
                for drop in &self.waves[self.wave] {
                    let mut enemy = Enemy::with_params(drop.kind, drop.at, kinds);
                    // Face the middle of the room.
                    enemy.facing = if drop.at.x > 0.0 { -1.0 } else { 1.0 };
                    self.members.push(enemies.len());
                    enemies.push(enemy);
                }
                self.phase = Phase::Fighting;
                events.push(Event::WaveStarted { wave: self.wave });
            }
            Phase::Cleared => {}
        }
    }
}
