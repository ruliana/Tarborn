//! Roles: what a kind of critter is, as data from `roles/*.ron`.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::hit::HitRule;

const BUILT_IN: [(&str, &str); 1] = [(
    "dummy",
    include_str!("../../../tarborn/assets/roles/dummy.ron"),
)];

/// How a critter gets about. One for now; the rest of the roster (hover,
/// dash, hang, charge) arrives as more variants and more files.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Locomotion {
    /// Back and forth along its platform, turning at walls and ledges.
    Walk {
        speed: f32,
        wall_probe: f32,
        ledge_probe: f32,
    },
}

/// What standing on an out critter is like.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Foothold {
    /// Share of the landing speed Tar comes back up with.
    pub bounce_gain: f32,
    /// A landing slower than this just rests.
    pub rest_speed: f32,
    /// How far above the body Tar still counts as standing on it, metres.
    pub reach: f32,
}

/// What touching an awake critter costs Tar.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Touch {
    /// Speed Tar is knocked away at, m/s.
    pub knockback: f32,
    /// Share of the fuel meter lost (0..1).
    pub fuel_drain: f32,
    /// Seconds before the same critter bumps Tar again.
    pub cooldown: f32,
}

/// A kind of critter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Role {
    pub name: String,
    /// Width and height of the body; feet at the bottom centre.
    pub size: Vec2,
    pub locomotion: Locomotion,
    /// Seconds out of action after a hit.
    pub pass_out: f32,
    pub foothold: Foothold,
    pub hit_rule: HitRule,
    pub touch: Touch,
}

/// Why a role file did not load.
#[derive(Debug)]
pub struct RoleError(pub String);

impl std::fmt::Display for RoleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Role {
    /// Reads one role file. Keys the model does not know are an error.
    pub fn from_ron(text: &str) -> Result<Role, RoleError> {
        ron::from_str(text).map_err(|e| RoleError(e.to_string()))
    }
}

/// Every role, by name.
#[derive(Clone, Debug, Default)]
pub struct RoleBook {
    roles: BTreeMap<String, Arc<Role>>,
}

impl RoleBook {
    /// The role files built into the binary.
    pub fn built_in() -> RoleBook {
        static BOOK: OnceLock<RoleBook> = OnceLock::new();
        BOOK.get_or_init(|| {
            let mut book = RoleBook::default();
            for (name, text) in BUILT_IN {
                let role = Role::from_ron(text)
                    .unwrap_or_else(|e| panic!("built-in role {name} is valid: {e}"));
                book.roles.insert(role.name.clone(), Arc::new(role));
            }
            book
        })
        .clone()
    }

    /// Adds a role, replacing one of the same name.
    pub fn insert(&mut self, role: Role) {
        self.roles.insert(role.name.clone(), Arc::new(role));
    }

    /// Every role's name, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.roles.keys().map(String::as_str)
    }

    /// The role called `name`.
    pub fn get(&self, name: &str) -> Option<&Arc<Role>> {
        self.roles.get(name)
    }
}
