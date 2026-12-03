//! Flammable props and the world's events. W4 owns it.
//!
//! A prop is a level object made of a [`Material`] that Tar can set alight.
//! Contact moves it `Unlit` to `Burning` to `Ash`, once, and announces
//! [`WorldEvent::Ignited`]. Only Tar ignites props. Ash is inert. What a
//! material does is data in `materials.ron`; a new material needs no code.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::DT;
use crate::hazard::Hazard;
use crate::level::{Level, Solid, SurfaceKind};

const BUILT_IN: &str = include_str!("../../tarborn/assets/materials.ron");

/// What a thing is made of, from `materials.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    /// Whether fire takes it.
    pub flammable: bool,
    /// Seconds it burns before it is ash.
    pub burn_time: f32,
    /// What igniting it is worth to the fuel, before the chain's weight.
    pub fuel_gain: f32,
    /// How well Tar's slime holds and kicks off it: 1 is a plain wall, 0 is
    /// oil.
    pub cling_gain: f32,
}

/// The names of the materials the three surface kinds are made of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceMaterials {
    pub plain: String,
    pub slippery: String,
    pub bouncy: String,
}

/// Everything in `materials.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialSet {
    pub materials: BTreeMap<String, Material>,
    pub surfaces: SurfaceMaterials,
}

impl MaterialSet {
    /// The set built into the binary (a copy of `materials.ron`).
    pub fn built_in() -> &'static MaterialSet {
        static SET: OnceLock<MaterialSet> = OnceLock::new();
        SET.get_or_init(|| Self::parse(BUILT_IN).expect("built-in materials.ron is valid"))
    }

    /// Reads a material file; unknown keys are refused.
    pub fn parse(text: &str) -> Result<Self, String> {
        let set: MaterialSet = ron::from_str(text).map_err(|e| e.to_string())?;
        for name in [
            &set.surfaces.plain,
            &set.surfaces.slippery,
            &set.surfaces.bouncy,
        ] {
            if !set.materials.contains_key(name) {
                return Err(format!("surface material {name} is not defined"));
            }
        }
        Ok(set)
    }

    pub fn get(&self, name: &str) -> Option<&Material> {
        self.materials.get(name)
    }

    /// What a kind of surface is made of.
    pub fn surface(&self, kind: SurfaceKind) -> &Material {
        let name = match kind {
            SurfaceKind::Plain => &self.surfaces.plain,
            SurfaceKind::Slippery => &self.surfaces.slippery,
            SurfaceKind::Bouncy => &self.surfaces.bouncy,
        };
        &self.materials[name]
    }
}

/// Where a prop is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Burn {
    Unlit,
    /// Seconds of burning left.
    Burning {
        left: f32,
    },
    Ash,
}

/// A flammable level object.
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub id: u32,
    pub shape: Solid,
    /// By name in `materials.ron`.
    pub material: String,
    pub burn: Burn,
}

impl Prop {
    pub fn new(id: u32, shape: Solid, material: &str) -> Self {
        Self {
            id,
            shape,
            material: material.to_owned(),
            burn: Burn::Unlit,
        }
    }
}

/// What happened in the world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorldEvent {
    /// A prop caught fire.
    Ignited {
        /// Index of the prop in the level.
        prop: usize,
        /// Its material, by name in `materials.ron`.
        material: String,
    },
    /// A prop burned down to ash.
    BurnedOut {
        /// Index of the prop in the level.
        prop: usize,
    },
    /// Tar touched a hazard and went back to the start of the chunk.
    Reset { hazard: Hazard },
}

/// What one world tick decided.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldStep {
    pub events: Vec<WorldEvent>,
    /// Where to put Tar, when a hazard reset it.
    pub reset: Option<Vec2>,
}

/// The world stage: Tar at `center` with `radius` touches props and
/// hazards; fires burn down.
///
/// A hazard sends Tar back to `level.start` and puts every fire out, so an
/// attempt starts clean. Otherwise an unlit flammable prop Tar touches
/// catches fire (once) and burning props count down to ash.
pub fn step(level: &mut Level, center: Vec2, radius: f32) -> WorldStep {
    let mut out = WorldStep::default();
    let touched = level
        .hazards
        .iter()
        .find(|z| z.shape.penetration(center, radius).is_some())
        .map(|z| z.hazard);
    if let Some(hazard) = touched {
        for prop in &mut level.props {
            prop.burn = Burn::Unlit;
        }
        out.events.push(WorldEvent::Reset { hazard });
        out.reset = Some(level.start);
        return out;
    }
    let materials = MaterialSet::built_in();
    for (index, prop) in level.props.iter_mut().enumerate() {
        match prop.burn {
            Burn::Unlit => {
                let flammable = materials.get(&prop.material).is_some_and(|m| m.flammable);
                if flammable && prop.shape.penetration(center, radius).is_some() {
                    let burn_time = materials.materials[&prop.material].burn_time;
                    prop.burn = Burn::Burning { left: burn_time };
                    out.events.push(WorldEvent::Ignited {
                        prop: index,
                        material: prop.material.clone(),
                    });
                }
            }
            Burn::Burning { left } => {
                let left = left - DT;
                if left <= 0.0 {
                    prop.burn = Burn::Ash;
                    out.events.push(WorldEvent::BurnedOut { prop: index });
                } else {
                    prop.burn = Burn::Burning { left };
                }
            }
            Burn::Ash => {}
        }
    }
    out
}
