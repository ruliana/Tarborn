//! The one meter, shown on screen as the flame.
//!
//! Chain gains feed it, [`Motion`](crate::motion::Motion) drains it, and
//! [`FuelBonus`] is a pure function of the level that equals 1.0 at empty:
//! an empty meter never punishes below normal Tar. Fuel never changes
//! Tar's size. W2 owns the behaviour.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::motion::Motion;

const BUILT_IN: &str = include_str!("../../tarborn/assets/fuel.ron");

/// How full the meter is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fuel {
    /// 0 is empty, 1 is full.
    pub level: f32,
}

/// What the meter gives the moves: multipliers, 1.0 meaning no effect.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FuelBonus {
    /// Multiplies hang time (gravity is divided by it).
    pub hang: f32,
    /// Multiplies jump speed.
    pub jump: f32,
}

impl FuelBonus {
    /// No effect: what an empty meter gives.
    pub const NONE: FuelBonus = FuelBonus {
        hang: 1.0,
        jump: 1.0,
    };
}

/// Drain per second of each [`Motion`](crate::motion::Motion).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drain {
    pub air: f32,
    pub roll: f32,
    pub stopped: f32,
    /// Held to a wall or ceiling by the slime.
    pub cling: f32,
}

/// Everything in `fuel.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FuelParams {
    /// Fuel gained per link, by `Event::name()`, for example
    /// `"Move.TimedBounce"`. Only listed names are chain links.
    pub links: BTreeMap<String, f32>,
    /// Seconds a link stays on the chain.
    pub window: f32,
    /// Each link already on the chain adds this share of a link's worth to
    /// the next one: longer chains feed more per link.
    pub length_gain: f32,
    /// Each different name already on the chain adds this share of a link's
    /// worth to the next one: alternating moves pay more than repeating one.
    pub variety_gain: f32,
    /// The most links the chain keeps.
    pub max_len: usize,
    pub drain: Drain,
    /// Extra drain per unit of level: the leak grows as the meter fills.
    pub leak: f32,
    /// Hang bonus at a full meter.
    pub hang_at_full: f32,
    /// Jump bonus at a full meter.
    pub jump_at_full: f32,
}

impl FuelParams {
    /// The tuning built into the binary (a copy of `fuel.ron`).
    pub fn built_in() -> &'static FuelParams {
        static PARAMS: OnceLock<FuelParams> = OnceLock::new();
        PARAMS.get_or_init(|| ron::from_str(BUILT_IN).expect("built-in fuel.ron is valid"))
    }

    /// The bonus at `level`: exactly [`FuelBonus::NONE`] at 0.
    pub fn bonus(&self, level: f32) -> FuelBonus {
        let level = level.clamp(0.0, 1.0);
        FuelBonus {
            hang: 1.0 + (self.hang_at_full - 1.0) * level,
            jump: 1.0 + (self.jump_at_full - 1.0) * level,
        }
    }
}

impl Fuel {
    /// Advances the meter one step of `dt` seconds: adds `gain` (what the
    /// chain fed this tick), then drains by `motion`. Returns
    /// [`FuelEvent::Full`] on the tick the meter reaches full.
    pub fn step(
        &mut self,
        motion: Motion,
        gain: f32,
        params: &FuelParams,
        dt: f32,
    ) -> Option<FuelEvent> {
        let before = self.level;
        self.level = (self.level + gain).clamp(0.0, 1.0);
        let filled = before < 1.0 && self.level >= 1.0;
        let rate = match motion {
            Motion::Airborne => params.drain.air,
            Motion::Rolling => params.drain.roll,
            Motion::Stopped => params.drain.stopped,
            Motion::Clinging => params.drain.cling,
        };
        let drain = rate * (1.0 + params.leak * self.level) * dt;
        self.level = (self.level - drain).clamp(0.0, 1.0);
        filled.then_some(FuelEvent::Full)
    }
}

/// Things the meter announces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FuelEvent {
    /// The meter just reached full.
    Full,
}
