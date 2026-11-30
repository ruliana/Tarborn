//! The simulation's tuning: the controls (`assets/feel.ron`) and everything
//! else it plays by (`assets/sim.ron`), re-read while the game runs. The
//! simulation gets a fresh copy every tick, so a new room or stage picks it
//! up too.

use tarborn_sim::{FeelParams, SimParams};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_on_disk_parse() {
        assert_eq!(&feel().params, FeelParams::built_in());
        assert_eq!(&sim().params, SimParams::built_in());
    }
}
