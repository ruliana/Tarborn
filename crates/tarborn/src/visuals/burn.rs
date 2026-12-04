//! The trail of fire Tar leaves in flammable things. Pure maths: a prop's
//! [`Burn`] state, its material and the numbers in `burn` of `visuals.ron`
//! give the look; `mod.rs` draws it.

use std::collections::BTreeMap;

use serde::Deserialize;
use tarborn_sim::props::Burn;

use super::tuning::Rgb;

/// How one material looks unburnt.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct MaterialLook {
    pub fill: Rgb,
    pub edge: Rgb,
}

/// `burn` in `visuals.ron`.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct BurnTuning {
    /// Shares of the burn time over which the flame rises and dies back.
    pub ramp_in: f32,
    pub ramp_out: f32,
    /// The flame never drops below this while it burns.
    pub floor: f32,
    pub tongues: usize,
    /// Flame height as a share of the prop's height, at full.
    pub tongue_height: f32,
    pub flicker_hz: f32,
    pub flicker: f32,
    pub scorch: Rgb,
    pub ash: Rgb,
    pub flame: Rgb,
    pub flame_hot: Rgb,
    pub materials: BTreeMap<String, MaterialLook>,
    pub fallback: MaterialLook,
}

impl BurnTuning {
    /// How a material looks unburnt (the fallback for an unknown name).
    pub fn material(&self, name: &str) -> MaterialLook {
        self.materials.get(name).copied().unwrap_or(self.fallback)
    }
}

/// What one prop looks like now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropLook {
    /// Flame strength, 0 (none) to 1 (full).
    pub fire: f32,
    /// How scorched, 0 (clean) to 1 (ash).
    pub scorch: f32,
}

/// The look of a prop in `burn`, which burns for `burn_time` seconds.
pub fn prop_look(burn: Burn, burn_time: f32, tuning: &BurnTuning) -> PropLook {
    match burn {
        Burn::Unlit => PropLook {
            fire: 0.0,
            scorch: 0.0,
        },
        Burn::Ash => PropLook {
            fire: 0.0,
            scorch: 1.0,
        },
        Burn::Burning { left } => {
            let progress = if burn_time > 0.0 {
                (1.0 - left / burn_time).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let rising = if tuning.ramp_in > 0.0 {
                progress / tuning.ramp_in
            } else {
                1.0
            };
            let dying = if tuning.ramp_out > 0.0 {
                (1.0 - progress) / tuning.ramp_out
            } else {
                1.0
            };
            PropLook {
                fire: rising.min(dying).clamp(tuning.floor, 1.0),
                scorch: progress,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::tuning::VisualTuning;
    use bevy::prelude::Vec2;
    use tarborn_sim::level::{Level, Solid};
    use tarborn_sim::props::{MaterialSet, Prop, WorldEvent, step};

    fn tuning() -> BurnTuning {
        VisualTuning::default().burn
    }

    #[test]
    fn unlit_is_clean_and_ash_is_fully_scorched_without_fire() {
        let t = tuning();
        assert_eq!(
            prop_look(Burn::Unlit, 1.0, &t),
            PropLook {
                fire: 0.0,
                scorch: 0.0
            }
        );
        assert_eq!(
            prop_look(Burn::Ash, 1.0, &t),
            PropLook {
                fire: 0.0,
                scorch: 1.0
            }
        );
    }

    #[test]
    fn a_burning_prop_always_shows_fire() {
        let t = tuning();
        for k in 0..=100 {
            let left = 2.0 * (1.0 - k as f32 / 100.0);
            let look = prop_look(Burn::Burning { left }, 2.0, &t);
            assert!(look.fire > 0.0 && look.fire <= 1.0, "{left}: {look:?}");
            assert!(look.fire >= t.floor, "{left}: {look:?}");
        }
    }

    #[test]
    fn scorch_only_grows_while_it_burns() {
        let t = tuning();
        let mut last = 0.0;
        for k in 0..=100 {
            let left = 2.0 * (1.0 - k as f32 / 100.0);
            let scorch = prop_look(Burn::Burning { left }, 2.0, &t).scorch;
            assert!(scorch >= last, "{left}: {scorch} after {last}");
            assert!((0.0..=1.0).contains(&scorch));
            last = scorch;
        }
        assert!(last < 1.0 + f32::EPSILON);
    }

    #[test]
    fn the_flame_peaks_in_the_middle_of_the_burn() {
        let t = tuning();
        let at = |share: f32| {
            prop_look(
                Burn::Burning {
                    left: 2.0 * (1.0 - share),
                },
                2.0,
                &t,
            )
            .fire
        };
        assert!(at(0.5) > at(0.0));
        assert!(at(0.5) > at(1.0));
    }

    #[test]
    fn a_zero_burn_time_does_not_break_the_look() {
        let t = tuning();
        let look = prop_look(Burn::Burning { left: 0.0 }, 0.0, &t);
        assert!(look.fire.is_finite() && look.scorch.is_finite(), "{look:?}");
    }

    #[test]
    fn every_flammable_material_has_a_look_of_its_own() {
        let t = tuning();
        for (name, m) in &MaterialSet::built_in().materials {
            if m.flammable {
                assert!(
                    t.materials.contains_key(name),
                    "{name} is flammable but has no look in visuals.ron"
                );
                assert_ne!(t.material(name), t.fallback, "{name} shows the fallback");
            }
        }
    }

    #[test]
    fn the_look_follows_a_real_prop_from_unlit_to_ash() {
        let t = tuning();
        let mut level = Level::default();
        let shape = Solid::rect(Vec2::new(-0.5, 0.0), Vec2::new(0.5, 1.0));
        level.props.push(Prop::new(0, shape, "paper"));
        let burn_time = MaterialSet::built_in().materials["paper"].burn_time;
        let far = Vec2::new(20.0, 20.0);
        let look = |level: &Level| prop_look(level.props[0].burn, burn_time, &t);
        assert_eq!(look(&level).fire, 0.0);
        let lit = step(
            MaterialSet::built_in(),
            &mut level,
            Vec2::new(0.0, 0.5),
            0.5,
        );
        assert!(matches!(lit.events[0], WorldEvent::Ignited { .. }));
        assert!(look(&level).fire > 0.0);
        let mut ended = false;
        for _ in 0..1000 {
            let out = step(MaterialSet::built_in(), &mut level, far, 0.5);
            ended |= out
                .events
                .iter()
                .any(|e| matches!(e, WorldEvent::BurnedOut { .. }));
            if ended {
                break;
            }
        }
        assert!(ended);
        assert_eq!(
            look(&level),
            PropLook {
                fire: 0.0,
                scorch: 1.0
            }
        );
    }
}
