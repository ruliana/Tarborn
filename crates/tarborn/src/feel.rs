//! The simulation's tuning: the controls (`assets/feel.ron`) and everything
//! else it plays by (`assets/sim.ron`), re-read while the game runs. The
//! simulation gets a fresh copy every tick, so a new room or stage picks it
//! up too.

use bevy::prelude::*;
use tarborn_sim::{FeelParams, SimParams};

use crate::toggles::{AddToggle, Toggles};
use crate::tunable::{self, Tunable};

pub type FeelTuning = Tunable<FeelParams>;
pub type SimTuning = Tunable<SimParams>;

pub fn feel() -> FeelTuning {
    Tunable::load("feel.ron", include_str!("../assets/feel.ron"), tunable::ron)
}

pub fn sim() -> SimTuning {
    Tunable::load(
        "sim.ron",
        include_str!("../assets/sim.ron"),
        SimParams::from_ron,
    )
}

/// The toggle menu's "Momentum": steps the dial through `STEPS` over what
/// `feel.ron` says, and back to the file's own value after the last.
#[derive(Resource, Default)]
pub struct MomentumChoice(usize);

impl MomentumChoice {
    const STEPS: [f32; 3] = [0.0, 0.5, 1.0];

    /// The dial to play with, given the file's.
    pub fn dial(&self, from_file: f32) -> f32 {
        match self.0 {
            0 => from_file,
            n => Self::STEPS[n - 1],
        }
    }

    fn cycle(&mut self) {
        self.0 = (self.0 + 1) % (Self::STEPS.len() + 1);
    }
}

pub struct MomentumPlugin;

impl Plugin for MomentumPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MomentumChoice>()
            .add_toggle("momentum", "Momentum")
            .add_systems(Update, cycle_momentum);
    }
}

fn cycle_momentum(
    mut toggles: ResMut<Toggles>,
    feel: Res<FeelTuning>,
    mut choice: ResMut<MomentumChoice>,
) {
    if toggles.pressed("momentum") {
        choice.cycle();
    }
    let dial = choice.dial(feel.params.momentum);
    let label = match choice.0 {
        0 => format!("{dial:.1} (file)"),
        _ => format!("{dial:.1}"),
    };
    toggles.show("momentum", &label);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_on_disk_parse() {
        assert_eq!(&feel().params, FeelParams::built_in());
        assert_eq!(&sim().params, SimParams::built_in());
    }
}
