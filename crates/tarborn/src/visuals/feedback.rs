//! Chain feedback: each link of the chain sends a ring and a few sparks out
//! of Tar, stronger the longer the chain; a full meter sends a flash. Pure
//! state and maths; `mod.rs` draws it.

use bevy::prelude::{Resource, Vec2};
use serde::Deserialize;
use tarborn_sim::Event;
use tarborn_sim::fuel::{FuelEvent, FuelParams};

use super::tuning::Rgb;

/// `chain` in `visuals.ron`.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct ChainTuning {
    /// Seconds a ring lives.
    pub life: f32,
    /// First and last radius of a ring, px.
    pub radius: (f32, f32),
    /// Strength added per link already on the chain, on top of `base`.
    pub per_link: f32,
    pub base: f32,
    pub max_strength: f32,
    pub max_pulses: usize,
    /// A full meter's flash is this many times a ring.
    pub full_scale: f32,
    pub width: f32,
    pub color: Rgb,
    pub sparks: usize,
    pub spark_speed: f32,
    pub spark_size: f32,
}

/// One ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pulse {
    pub at: Vec2,
    /// Seconds since it was sent.
    pub age: f32,
    /// 0..1: how bright and how thick.
    pub strength: f32,
    /// Size multiplier (1 for a link, `full_scale` for a full meter).
    pub scale: f32,
}

#[derive(Resource, Clone, Debug, Default)]
pub struct ChainFeedback {
    pulses: Vec<Pulse>,
}

impl ChainFeedback {
    /// The rings alive now.
    pub fn pulses(&self) -> &[Pulse] {
        &self.pulses
    }

    /// Takes one tick's events: Tar was at `at`, with `chain_len` links on
    /// the chain before these events.
    pub fn observe(
        &mut self,
        events: &[Event],
        at: Vec2,
        chain_len: usize,
        fuel: &FuelParams,
        tuning: &ChainTuning,
    ) {
        for event in events {
            let (strength, scale) = if matches!(event, Event::Fuel(FuelEvent::Full)) {
                (tuning.max_strength, tuning.full_scale)
            } else if fuel.links.contains_key(&event.name().0) {
                let s = tuning.base + tuning.per_link * chain_len as f32;
                (s.min(tuning.max_strength), 1.0)
            } else {
                continue;
            };
            self.pulses.push(Pulse {
                at,
                age: 0.0,
                strength,
                scale,
            });
        }
        let extra = self.pulses.len().saturating_sub(tuning.max_pulses);
        self.pulses.drain(..extra);
    }

    /// Ages every ring by `dt` seconds and drops the ones that are over.
    pub fn advance(&mut self, dt: f32, tuning: &ChainTuning) {
        for pulse in &mut self.pulses {
            pulse.age += dt;
        }
        self.pulses.retain(|p| p.age < tuning.life);
    }
}

/// A ring's radius, px, at its age.
pub fn ring_radius(pulse: &Pulse, tuning: &ChainTuning) -> f32 {
    let k = if tuning.life > 0.0 {
        (pulse.age / tuning.life).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (tuning.radius.0 + (tuning.radius.1 - tuning.radius.0) * k) * pulse.scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::tuning::VisualTuning;
    use tarborn_sim::fuel::FuelEvent;
    use tarborn_sim::ladder::Rung;
    use tarborn_sim::moves::{Launch, MoveEvent, MoveKind};

    fn tuning() -> ChainTuning {
        VisualTuning::default().chain
    }

    fn move_event(kind: MoveKind) -> Event {
        let launch = Launch {
            velocity: Vec2::ZERO,
            kind,
            rung: Rung { index: 1, of: 2 },
        };
        Event::Move(MoveEvent {
            kind,
            rung: launch.rung,
            launch,
        })
    }

    /// A move that is a link in the shipped `fuel.ron`.
    fn link() -> Event {
        let fuel = FuelParams::built_in();
        let kind = [
            MoveKind::TimedBounce,
            MoveKind::PinballBounce,
            MoveKind::Jump,
        ]
        .into_iter()
        .find(|k| fuel.links.contains_key(&move_event(*k).name().0))
        .expect("a shipped chain link among the test moves");
        move_event(kind)
    }

    #[test]
    fn a_chain_link_sends_a_ring_from_tar() {
        let mut fb = ChainFeedback::default();
        fb.observe(
            &[link()],
            Vec2::new(5.0, 6.0),
            0,
            FuelParams::built_in(),
            &tuning(),
        );
        assert_eq!(fb.pulses().len(), 1);
        assert_eq!(fb.pulses()[0].at, Vec2::new(5.0, 6.0));
        assert_eq!(fb.pulses()[0].age, 0.0);
    }

    #[test]
    fn an_event_that_is_not_a_link_sends_nothing() {
        let fuel = FuelParams::built_in();
        let other = [
            MoveKind::Jump,
            MoveKind::PinballBounce,
            MoveKind::TimedBounce,
        ]
        .into_iter()
        .map(move_event)
        .find(|e| !fuel.links.contains_key(&e.name().0));
        let mut fb = ChainFeedback::default();
        if let Some(e) = other {
            fb.observe(&[e], Vec2::ZERO, 0, fuel, &tuning());
        }
        fb.observe(&[], Vec2::ZERO, 0, fuel, &tuning());
        assert!(fb.pulses().is_empty());
    }

    #[test]
    fn longer_chains_send_stronger_rings_up_to_the_cap() {
        let t = tuning();
        let strength = |len| {
            let mut fb = ChainFeedback::default();
            fb.observe(&[link()], Vec2::ZERO, len, FuelParams::built_in(), &t);
            fb.pulses()[0].strength
        };
        assert!(strength(3) > strength(0));
        assert!(strength(1000) <= t.max_strength);
        assert_eq!(strength(1000), t.max_strength);
    }

    #[test]
    fn a_full_meter_sends_a_bigger_flash() {
        let mut fb = ChainFeedback::default();
        fb.observe(
            &[Event::Fuel(FuelEvent::Full)],
            Vec2::ZERO,
            0,
            FuelParams::built_in(),
            &tuning(),
        );
        assert_eq!(fb.pulses().len(), 1);
        assert_eq!(fb.pulses()[0].scale, tuning().full_scale);
    }

    #[test]
    fn rings_fade_out_after_their_life_and_the_count_is_capped() {
        let t = tuning();
        let mut fb = ChainFeedback::default();
        for _ in 0..t.max_pulses * 3 {
            fb.observe(&[link()], Vec2::ZERO, 2, FuelParams::built_in(), &t);
        }
        assert!(fb.pulses().len() <= t.max_pulses);
        fb.advance(t.life * 0.5, &t);
        assert!(!fb.pulses().is_empty());
        fb.advance(t.life * 0.6, &t);
        assert!(fb.pulses().is_empty());
    }

    #[test]
    fn a_ring_grows_from_the_first_radius_to_the_last() {
        let t = tuning();
        let at = |age: f32| {
            ring_radius(
                &Pulse {
                    at: Vec2::ZERO,
                    age,
                    strength: 1.0,
                    scale: 1.0,
                },
                &t,
            )
        };
        assert_eq!(at(0.0), t.radius.0);
        assert_eq!(at(t.life), t.radius.1);
        assert!(at(t.life * 0.5) > at(0.0) && at(t.life * 0.5) < at(t.life));
    }
}
