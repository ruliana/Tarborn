//! The connector library: small, empty, easy chunks whose only job is to
//! carry the way on. Closing a loop means joining two open sockets the
//! stage has already placed, and a regular chunk rarely fits the gap, so the
//! embedder routes a path of free cells between them and tiles it with
//! connectors. That works only if every pair of openings (the side the way
//! comes in at, the side it leaves by) has a connector.
//!
//! This module holds that socket-pair coverage table, and proposes
//! connectors for the pairs the library lacks. The offline `connectors`
//! binary realises and verifies them with the same bots as every other
//! chunk, the way MAP-Elites fills its empty cells.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::chunk::Chunk;
use crate::grammar::{Access, CellPlan, Derivation, Grammar, Opening, Section};
use crate::roles::{Role, RoleParams};
use crate::{ChunkError, Rng};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/connect.ron");

/// Tunables for the connector library, from `assets/pcg/connect.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectParams {
    pub per_pair: usize,
    pub attempts: usize,
    pub seed: u64,
    pub threads: usize,
    pub sections: Vec<Section>,
    pub skip: Vec<Pair>,
}

impl Default for ConnectParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/connect.ron is valid")
    }
}

impl ConnectParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// Which opening the way comes in by and which it leaves by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Pair {
    pub entry: Opening,
    pub exit: Opening,
}

impl Pair {
    /// Every ordered pair of different openings a screen can have.
    pub fn all() -> Vec<Pair> {
        Opening::ALL
            .into_iter()
            .flat_map(|entry| {
                Opening::ALL
                    .into_iter()
                    .filter(move |&exit| exit != entry)
                    .map(move |exit| Pair { entry, exit })
            })
            .collect()
    }

    /// The pair a route of a generated chunk joins: its derivation says
    /// which opening each socket is. `None` for chunks without one.
    pub fn of_route(chunk: &Chunk, from: usize, to: usize) -> Option<Pair> {
        let source = chunk.meta.source.as_ref()?;
        let entry = source.sockets.get(from)?.1;
        let exit = source.sockets.get(to)?.1;
        (entry != exit).then_some(Pair { entry, exit })
    }
}

/// Which connectors cover which pairs.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Chunk ids per pair, for every pair of `Pair::all`.
    pub covered: BTreeMap<Pair, Vec<String>>,
    /// Pairs the generator was given up on.
    pub skipped: BTreeSet<Pair>,
    pub wanted: usize,
}

impl Table {
    /// Pairs short of `per_pair` connectors that aren't skipped.
    pub fn missing(&self) -> Vec<Pair> {
        self.covered
            .iter()
            .filter(|(p, ids)| ids.len() < self.wanted && !self.skipped.contains(p))
            .map(|(p, _)| *p)
            .collect()
    }

    /// Whether every pair is covered or skipped.
    pub fn complete(&self) -> bool {
        self.missing().is_empty()
    }

    pub fn report(&self) -> String {
        let mut text = String::new();
        let covered = self
            .covered
            .values()
            .filter(|v| v.len() >= self.wanted)
            .count();
        text.push_str(&format!(
            "{covered} of {} opening pairs covered, {} skipped.\n\n",
            self.covered.len(),
            self.skipped.len()
        ));
        for (pair, ids) in &self.covered {
            let state = if ids.len() >= self.wanted {
                ids.join(" ")
            } else if self.skipped.contains(pair) {
                "skipped".to_string()
            } else {
                "MISSING".to_string()
            };
            text.push_str(&format!("{:?} -> {:?}: {state}\n", pair.entry, pair.exit));
        }
        text
    }
}

/// The coverage table for `library`: a chunk covers a pair when it holds
/// the connector role and a route joins that pair's openings.
pub fn table(library: &[Chunk], roles: &RoleParams, params: &ConnectParams) -> Table {
    let mut covered: BTreeMap<Pair, Vec<String>> =
        Pair::all().into_iter().map(|p| (p, Vec::new())).collect();
    for chunk in library.iter().filter(|c| roles.has(c, Role::Connector)) {
        for route in &chunk.routes {
            if let Some(pair) = Pair::of_route(chunk, route.from, route.to) {
                let ids = covered.entry(pair).or_default();
                if !ids.contains(&chunk.id) {
                    ids.push(chunk.id.clone());
                }
            }
        }
    }
    Table {
        covered,
        skipped: params.skip.iter().copied().collect(),
        wanted: params.per_pair,
    }
}

/// A one-screen derivation that carries the way from `pair.entry` to
/// `pair.exit` over empty floor: no enemies, easy band, raised openings
/// reached by steps. `attempt` varies the section and the seeds. `None` if
/// the grammar doesn't allow it.
pub fn propose(
    pair: Pair,
    attempt: usize,
    sections: &[Section],
    grammar: &Grammar,
    seed: u64,
) -> Option<Derivation> {
    let mut rng = Rng::new(seed ^ ((attempt as u64) << 32) ^ hash(pair));
    let section = *sections.get(attempt % sections.len().max(1))?;
    let access = [pair.entry, pair.exit]
        .into_iter()
        .filter(|p| matches!(p, Opening::High(_) | Opening::Top))
        .map(|p| (p, Access::Steps, 0))
        .collect();
    let cell = CellPlan {
        at: (0, 0),
        portals: vec![pair.entry, pair.exit],
        section,
        band: 0,
        access,
        enemies: Vec::new(),
        round: false,
        seed: rng.next_u64(),
    };
    let derivation = Derivation {
        grammar: grammar.name.clone(),
        shape: "1x1".to_string(),
        cells: vec![cell],
        sockets: vec![(0, pair.entry), (0, pair.exit)],
        bands: vec![0, 0],
        links: Vec::new(),
        seed: rng.next_u64(),
    };
    derivation.check(grammar).ok()?;
    Some(derivation)
}

fn hash(pair: Pair) -> u64 {
    let index = |o: Opening| Opening::ALL.iter().position(|&x| x == o).unwrap_or(0) as u64;
    index(pair.entry) * 7 + index(pair.exit) * 131
}
