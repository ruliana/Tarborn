//! How a critter looks: its eyes follow its [`Behaviour`] and [`Condition`].
//! Pure maths; `mod.rs` draws the body and the eyes.

use std::collections::BTreeMap;

use serde::Deserialize;
use tarborn_sim::critters::{Behaviour, Condition};

use super::tuning::Rgb;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct EyesLook {
    /// Width and height of one eye, in body widths.
    pub size: (f32, f32),
    /// Distance between the two eyes, in body widths.
    pub spacing: f32,
    /// How far above the middle of the body they sit, in body heights.
    pub up: f32,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct RoleLook {
    pub fill: Rgb,
}

/// `critters` in `visuals.ron`.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct CritterTuning {
    pub eyes: EyesLook,
    pub white: Rgb,
    pub pupil: Rgb,
    /// Seconds before it gets up that its eyes open again.
    pub wake_time: f32,
    pub scorched: Rgb,
    pub charred: Rgb,
    /// How much of the body colour scorch takes when out, at most.
    pub scorch_share: f32,
    pub wisps: usize,
    pub wisp_height: f32,
    pub wisp_hz: f32,
    pub smoke: Rgb,
    pub ember: Rgb,
    pub roles: BTreeMap<String, RoleLook>,
    pub fallback: RoleLook,
}

impl CritterTuning {
    /// A role's look; roles without a row take the fallback.
    pub fn role(&self, name: &str) -> RoleLook {
        self.roles.get(name).copied().unwrap_or(self.fallback)
    }
}

/// What a critter's face and body show right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CritterLook {
    /// Lid openness, 0 shut to 1 open.
    pub open: f32,
    /// X eyes: knocked out or dead.
    pub crossed: bool,
    /// How strongly it smoulders, 0 to 1.
    pub smoulder: f32,
    /// How scorched its body is, 0 to 1 (1 is charred for good).
    pub scorch: f32,
}

/// The look of a critter doing `behaviour` in `condition`, whose role passes
/// out for `pass_out` seconds.
pub fn critter_look(
    behaviour: Behaviour,
    condition: Condition,
    pass_out: f32,
    tuning: &CritterTuning,
) -> CritterLook {
    // Only walking for now; a new behaviour adds a row here.
    match behaviour {
        Behaviour::Walking => {}
    }
    match condition {
        Condition::Awake => CritterLook {
            open: 1.0,
            crossed: false,
            smoulder: 0.0,
            scorch: 0.0,
        },
        Condition::Dead => CritterLook {
            open: 1.0,
            crossed: true,
            smoulder: 0.0,
            scorch: 1.0,
        },
        Condition::Out { left } => {
            let share = if pass_out > 0.0 {
                (left / pass_out).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let waking = tuning.wake_time > 0.0 && left < tuning.wake_time;
            let open = if waking {
                1.0 - (left / tuning.wake_time).clamp(0.0, 1.0)
            } else {
                1.0
            };
            CritterLook {
                open,
                crossed: !waking,
                smoulder: share,
                scorch: share,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::tuning::VisualTuning;

    fn tuning() -> CritterTuning {
        VisualTuning::default().critters
    }

    #[test]
    fn an_awake_walker_has_open_clean_eyes() {
        let look = critter_look(Behaviour::Walking, Condition::Awake, 5.0, &tuning());
        assert_eq!(
            look,
            CritterLook {
                open: 1.0,
                crossed: false,
                smoulder: 0.0,
                scorch: 0.0
            }
        );
    }

    #[test]
    fn a_critter_that_just_passed_out_has_x_eyes_and_smoulders_most() {
        let t = tuning();
        let look = critter_look(Behaviour::Walking, Condition::Out { left: 5.0 }, 5.0, &t);
        assert!(look.crossed);
        assert_eq!(look.smoulder, 1.0);
        assert!(look.scorch > 0.0);
    }

    #[test]
    fn smoulder_fades_as_it_gets_up_and_never_rises() {
        let t = tuning();
        let mut last = f32::MAX;
        for k in 0..=100 {
            let left = 5.0 * (1.0 - k as f32 / 100.0);
            let look = critter_look(Behaviour::Walking, Condition::Out { left }, 5.0, &t);
            assert!(look.smoulder <= last, "{left}: {look:?}");
            last = look.smoulder;
        }
        assert!(last < 0.2, "almost up and still smouldering: {last}");
    }

    #[test]
    fn eyes_open_again_in_the_wake_time_before_it_gets_up() {
        let t = tuning();
        let asleep = critter_look(
            Behaviour::Walking,
            Condition::Out {
                left: t.wake_time + 0.5,
            },
            5.0,
            &t,
        );
        let waking = critter_look(
            Behaviour::Walking,
            Condition::Out {
                left: t.wake_time * 0.5,
            },
            5.0,
            &t,
        );
        let almost = critter_look(Behaviour::Walking, Condition::Out { left: 0.0 }, 5.0, &t);
        assert!(asleep.crossed && !almost.crossed);
        assert!(waking.open > asleep.open || !waking.crossed);
        assert_eq!(almost.open, 1.0);
    }

    #[test]
    fn the_dead_are_charred_with_x_eyes_and_no_smoke() {
        let look = critter_look(Behaviour::Walking, Condition::Dead, 5.0, &tuning());
        assert!(look.crossed);
        assert_eq!(look.smoulder, 0.0);
        assert_eq!(look.scorch, 1.0);
    }

    #[test]
    fn the_dummy_role_has_its_own_look() {
        let t = tuning();
        assert!(t.roles.contains_key("dummy"));
        assert_eq!(t.role("dummy"), t.roles["dummy"]);
        assert_eq!(t.role("no-such-role"), t.fallback);
    }

    #[test]
    fn every_shipped_role_file_has_a_look() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/roles");
        let mut found = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let role = tarborn_sim::critters::Role::from_ron(&text).unwrap();
            assert!(
                tuning().roles.contains_key(&role.name),
                "{} has no look",
                role.name
            );
            found += 1;
        }
        assert!(found > 0);
    }
}
