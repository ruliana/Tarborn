//! Every number the simulation plays by, read from RON.
//!
//! `crates/tarborn/assets/sim.ron` holds the world and blob numbers; the
//! move files (`moves.ron`, `skill_ladders.ron`, `cling.ron`) and `fuel.ron`
//! hold the rest. The copies built into the binary are the defaults, so the
//! code itself carries no tuning numbers: change the file, not the code. The
//! game re-reads them while it runs (see the game crate).

use std::sync::OnceLock;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::blob::BlobParams;

const BUILT_IN_SIM: &str = include_str!("../../tarborn/assets/sim.ron");

/// Everything in `sim.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimParams {
    pub world: WorldParams,
    pub blob: BlobParams,
}

/// Numbers about the world as a whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldParams {
    /// Half the screen around the player, in metres, for rooms that don't
    /// set their own.
    pub default_view: Vec2,
}

impl SimParams {
    /// The tuning built into the binary (a copy of `sim.ron`).
    pub fn built_in() -> &'static SimParams {
        static PARAMS: OnceLock<SimParams> = OnceLock::new();
        PARAMS.get_or_init(|| {
            let params: SimParams =
                ron::from_str(BUILT_IN_SIM).expect("built-in assets/sim.ron is valid");
            if let Err(problem) = params.validate() {
                panic!("built-in assets/sim.ron: {problem}");
            }
            params
        })
    }

    /// Parses a `sim.ron`, checking it is complete and sane.
    pub fn from_ron(text: &str) -> Result<Self, String> {
        let params: SimParams = ron::from_str(text).map_err(|e| e.to_string())?;
        params.validate()?;
        Ok(params)
    }

    /// Problems a parsed file can have that its shape doesn't rule out.
    pub fn validate(&self) -> Result<(), String> {
        if self.blob.point_count < 3 {
            return Err("blob.point_count must be at least 3".into());
        }
        Ok(())
    }
}

impl Default for SimParams {
    fn default() -> Self {
        Self::built_in().clone()
    }
}
