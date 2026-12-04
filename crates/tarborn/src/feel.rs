//! The simulation's tuning, re-read while the game runs: `sim.ron` (the
//! blob and the world) and the rules files `moves.ron`, `skill_ladders.ron`,
//! `cling.ron`, `fuel.ron` and `materials.ron`. The simulation gets a fresh copy every tick,
//! so a new room or stage picks it up too.

use bevy::prelude::*;
use tarborn_sim::cling::ClingParams;
use tarborn_sim::fuel::FuelParams;
use tarborn_sim::ladder::SkillLadderSet;
use tarborn_sim::moves::MoveParams;
use tarborn_sim::props::MaterialSet;
use tarborn_sim::{Params, SimParams};

use crate::tunable::{self, Tunable};

pub type SimTuning = Tunable<SimParams>;
pub type MovesTuning = Tunable<MoveParams>;
pub type LaddersTuning = Tunable<SkillLadderSet>;
pub type ClingTuning = Tunable<ClingParams>;
pub type FuelTuning = Tunable<FuelParams>;
pub type MaterialsTuning = Tunable<MaterialSet>;

pub fn sim() -> SimTuning {
    Tunable::load(
        "sim.ron",
        include_str!("../assets/sim.ron"),
        SimParams::from_ron,
    )
}

pub fn moves() -> MovesTuning {
    Tunable::load(
        "moves.ron",
        include_str!("../assets/moves.ron"),
        tunable::ron,
    )
}

pub fn ladders() -> LaddersTuning {
    Tunable::load(
        "skill_ladders.ron",
        include_str!("../assets/skill_ladders.ron"),
        tunable::ron,
    )
}

pub fn cling() -> ClingTuning {
    Tunable::load(
        "cling.ron",
        include_str!("../assets/cling.ron"),
        tunable::ron,
    )
}

pub fn fuel() -> FuelTuning {
    Tunable::load("fuel.ron", include_str!("../assets/fuel.ron"), tunable::ron)
}

pub fn materials() -> MaterialsTuning {
    Tunable::load(
        "materials.ron",
        include_str!("../assets/materials.ron"),
        MaterialSet::parse,
    )
}

/// Every rules file as the simulation's [`Params`].
pub fn rules(
    moves: &MovesTuning,
    ladders: &LaddersTuning,
    cling: &ClingTuning,
    fuel: &FuelTuning,
    materials: &MaterialsTuning,
) -> Params {
    Params {
        moves: moves.params.clone(),
        ladders: ladders.params.clone(),
        cling: cling.params.clone(),
        fuel: fuel.params.clone(),
        materials: materials.params.clone(),
        roles: Params::built_in().roles,
    }
}

/// Keeps every tuning file fresh.
pub struct TuningPlugin;

impl Plugin for TuningPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(sim())
            .insert_resource(moves())
            .insert_resource(ladders())
            .insert_resource(cling())
            .insert_resource(fuel())
            .insert_resource(materials())
            .add_systems(
                Update,
                (
                    SimTuning::reload,
                    MovesTuning::reload,
                    LaddersTuning::reload,
                    ClingTuning::reload,
                    FuelTuning::reload,
                    MaterialsTuning::reload,
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_on_disk_parse() {
        assert_eq!(&sim().params, SimParams::built_in());
        assert_eq!(
            rules(&moves(), &ladders(), &cling(), &fuel(), &materials()).moves,
            Params::built_in().moves
        );
    }
}
