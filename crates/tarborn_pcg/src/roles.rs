//! Chunk roles: what a chunk is good for in a stage, derived from the
//! routes the bots measured on it rather than authored. The stage builder
//! asks for a role ("a gate", "a corner", "a connector"), and the library
//! report shows which roles are thin so the generator can fill them.
//!
//! A chunk can hold several roles at once.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::chunk::{Chunk, ChunkError, Pacifist, Route, Side};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/roles.ron");

/// What a chunk is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Role {
    /// Has a route that needs enemies, or that fighting makes much quicker.
    Gate,
    /// Three or more sockets: the way splits.
    Fork,
    /// Has an easy route the pacifist bot gets through: a long way can run
    /// through it.
    Spine,
    /// A route turns the way, between a side and a top or bottom.
    Corner,
    /// A route between opposite sides that changes height or kind.
    Adapter,
    /// A route's easiest way sticks to a wall or ceiling.
    Sticky,
    /// A sticky route much easier than meant.
    Shortcut,
    /// Small, empty and easy: it only carries the way on.
    Connector,
}

impl Role {
    pub const ALL: [Role; 8] = [
        Role::Gate,
        Role::Fork,
        Role::Spine,
        Role::Corner,
        Role::Adapter,
        Role::Sticky,
        Role::Shortcut,
        Role::Connector,
    ];
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Tunables for roles, from `assets/pcg/roles.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoleParams {
    pub screen: Vec2,
    pub fork_sockets: usize,
    pub spine_max_band: usize,
    pub gate_min_saves: f32,
    pub adapter_min_offset: f32,
    pub connector_max_screens: usize,
    pub connector_max_band: usize,
    pub min_per_role: usize,
}

impl Default for RoleParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/roles.ron is valid")
    }
}

impl RoleParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    /// The chunk's size in whole screens.
    pub fn screens(&self, chunk: &Chunk) -> usize {
        let size = chunk.bounds.1 - chunk.bounds.0;
        ((size.x * size.y) / (self.screen.x * self.screen.y)).round() as usize
    }

    /// The roles a chunk holds, in `Role::ALL` order.
    pub fn roles(&self, chunk: &Chunk) -> Vec<Role> {
        Role::ALL
            .into_iter()
            .filter(|&r| self.has(chunk, r))
            .collect()
    }

    /// Whether the chunk holds `role`.
    pub fn has(&self, chunk: &Chunk, role: Role) -> bool {
        let socket = |i: usize| chunk.sockets.get(i);
        let pair = |r: &Route| Some((socket(r.from)?, socket(r.to)?));
        match role {
            Role::Gate => chunk.routes.iter().any(|r| {
                r.pacifist == Some(Pacifist::Blocked) || r.combat_wins(self.gate_min_saves)
            }),
            Role::Fork => chunk.sockets.len() >= self.fork_sockets,
            Role::Spine => chunk.routes.iter().any(|r| self.passable_easy(r)),
            Role::Corner => chunk
                .routes
                .iter()
                .filter_map(pair)
                .any(|(a, b)| horizontal(a.side) != horizontal(b.side)),
            Role::Adapter => chunk.routes.iter().filter_map(pair).any(|(a, b)| {
                opposite(a.side, b.side)
                    && ((a.at - b.at).abs() >= self.adapter_min_offset || a.kind != b.kind)
            }),
            Role::Sticky => chunk.routes.iter().any(|r| r.sticky),
            Role::Shortcut => chunk.routes.iter().any(|r| r.shortcut),
            Role::Connector => {
                self.screens(chunk) <= self.connector_max_screens
                    && chunk.enemies.is_empty()
                    && !chunk.routes.is_empty()
                    && chunk.routes.iter().all(|r| {
                        r.band.is_some_and(|b| b <= self.connector_max_band)
                            && matches!(r.pacifist, Some(Pacifist::Through { .. }))
                    })
            }
        }
    }

    fn passable_easy(&self, r: &Route) -> bool {
        matches!(r.pacifist, Some(Pacifist::Through { .. }))
            && r.band.is_some_and(|b| b <= self.spine_max_band)
    }

    /// How many chunks of a library hold each role, and the roles that fall
    /// short of `min_per_role`.
    pub fn coverage(&self, library: &[Chunk]) -> Coverage {
        let mut counts: BTreeMap<Role, Vec<String>> =
            Role::ALL.into_iter().map(|r| (r, Vec::new())).collect();
        for chunk in library {
            for role in self.roles(chunk) {
                counts.entry(role).or_default().push(chunk.id.clone());
            }
        }
        let gaps = counts
            .iter()
            .filter(|(_, ids)| ids.len() < self.min_per_role)
            .map(|(r, _)| *r)
            .collect();
        Coverage {
            chunks: library.len(),
            holders: counts,
            gaps,
        }
    }
}

fn horizontal(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

fn opposite(a: Side, b: Side) -> bool {
    matches!(
        (a, b),
        (Side::Left, Side::Right)
            | (Side::Right, Side::Left)
            | (Side::Top, Side::Bottom)
            | (Side::Bottom, Side::Top)
    )
}

/// Which chunks hold each role, and where the library is thin.
#[derive(Clone, Debug, PartialEq)]
pub struct Coverage {
    pub chunks: usize,
    pub holders: BTreeMap<Role, Vec<String>>,
    pub gaps: Vec<Role>,
}

impl Coverage {
    pub fn report(&self, params: &RoleParams) -> String {
        let mut text = format!("{} chunks.\n\n", self.chunks);
        for (role, ids) in &self.holders {
            text.push_str(&format!(
                "{:<10} {:>3}  {}\n",
                role.to_string(),
                ids.len(),
                ids.join(" ")
            ));
        }
        if self.gaps.is_empty() {
            text.push_str(&format!(
                "\nEvery role has at least {} chunks.\n",
                params.min_per_role
            ));
        } else {
            let gaps: Vec<_> = self.gaps.iter().map(Role::to_string).collect();
            text.push_str(&format!(
                "\nGaps (fewer than {} chunks): {}\n",
                params.min_per_role,
                gaps.join(", ")
            ));
        }
        text
    }
}
