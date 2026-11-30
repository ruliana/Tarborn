//! Every number the simulation plays by, read from RON.
//!
//! `crates/tarborn/assets/sim.ron` holds the world, combat, blob, contact,
//! portal and enemy numbers; `feel.ron` holds the controls. The copies built
//! into the binary are the defaults, so the code itself carries no tuning
//! numbers: change the file, not the code. The game re-reads both while it
//! runs (see the game crate).

use std::sync::OnceLock;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::blob::BlobParams;
use crate::combat::CombatParams;
use crate::contact::ContactParams;
use crate::controller::FeelParams;
use crate::enemy::{EnemyKind, EnemyParams};
use crate::portal::PortalParams;

const BUILT_IN_SIM: &str = include_str!("../../tarborn/assets/sim.ron");
const BUILT_IN_FEEL: &str = include_str!("../../tarborn/assets/feel.ron");

/// Everything in `sim.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimParams {
    pub world: WorldParams,
    pub combat: CombatParams,
    pub blob: BlobParams,
    pub contact: ContactParams,
    pub portal: PortalParams,
    pub arena: ArenaParams,
    pub enemies: EnemyParams,
}

/// Numbers about the world as a whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldParams {
    /// Seconds a chain of hits stays alive without another hit.
    pub combo_window: f32,
    /// Half the screen around the player, in metres, for rooms that don't
    /// set their own. Enemies see what is on screen.
    pub default_view: Vec2,
}

/// The arena's waves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArenaParams {
    /// Seconds before the first wave drops in.
    pub first_break: f32,
    /// Seconds between one wave dying and the next dropping in.
    pub wave_break: f32,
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
        for kind in EnemyKind::ALL {
            let body = self.enemies.body(kind);
            if body.radius <= 0.0 || body.health <= 0.0 {
                return Err(format!(
                    "enemies: {kind:?} needs a positive radius and health"
                ));
            }
        }
        Ok(())
    }
}

impl Default for SimParams {
    fn default() -> Self {
        Self::built_in().clone()
    }
}

impl FeelParams {
    /// The controls built into the binary (a copy of `feel.ron`).
    pub fn built_in() -> &'static FeelParams {
        static PARAMS: OnceLock<FeelParams> = OnceLock::new();
        PARAMS.get_or_init(|| {
            ron::from_str(BUILT_IN_FEEL).expect("built-in assets/feel.ron is valid")
        })
    }
}
