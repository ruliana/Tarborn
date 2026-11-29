//! The MAP-Elites archive: the best few chunks in each cell of a grid of
//! behaviour axes (socket count, footprint size, complexity, difficulty),
//! with quality from diversity and novelty.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ChunkError;
use crate::beats::BeatKind;
use crate::chunk::Chunk;
use crate::grammar::Grammar;
use crate::metrics::novelty;

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/archive.ron");

/// Tunables for the archive, from `assets/pcg/archive.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveParams {
    pub complexity_edges: Vec<f32>,
    pub per_cell: usize,
    pub diversity_weight: f32,
    pub novelty_weight: f32,
    pub route_weight: f32,
}

impl Default for ArchiveParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/archive.ron is valid")
    }
}

impl ArchiveParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// A cell of the archive: sockets, footprint cells, complexity bin, band.
pub type Key = (usize, usize, usize, usize);

/// One chunk in the archive, with what it was judged on.
#[derive(Clone, Debug)]
pub struct Elite {
    pub chunk: Chunk,
    /// Beat n-grams of each route, for novelty.
    pub grams: Vec<BTreeSet<Vec<BeatKind>>>,
    pub quality: f32,
}

/// The archive.
#[derive(Clone, Debug, Default)]
pub struct Archive {
    pub cells: BTreeMap<Key, Vec<Elite>>,
}

/// What became of an insert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    /// Into a cell that had room.
    New,
    /// Better than the worst in a full cell, which it replaced.
    Replaced,
    /// Not good enough for its full cell.
    Dropped,
}

impl Archive {
    /// The cell a chunk belongs in.
    pub fn key(chunk: &Chunk, footprint: usize, grammar: &Grammar, params: &ArchiveParams) -> Key {
        let entry: Vec<_> = chunk
            .routes
            .iter()
            .filter(|r| r.from == 0)
            .filter_map(|r| r.scores)
            .collect();
        let complexity = if entry.is_empty() {
            0.0
        } else {
            entry.iter().map(|s| s.complexity).sum::<f32>() / entry.len() as f32
        };
        let bin = params
            .complexity_edges
            .iter()
            .position(|&e| complexity <= e)
            .unwrap_or(params.complexity_edges.len());
        let hardest = entry.iter().map(|s| s.difficulty).fold(0.0, f32::max);
        (
            chunk.sockets.len(),
            footprint,
            bin,
            grammar.band_of(hardest),
        )
    }

    /// Every route's n-grams in the archive, for novelty.
    pub fn library_grams(&self) -> Vec<BTreeSet<Vec<BeatKind>>> {
        self.cells
            .values()
            .flatten()
            .flat_map(|e| e.grams.iter().cloned())
            .collect()
    }

    /// Scores `chunk` (its routes' n-grams given) against the archive and
    /// files it. Novelty is written into each route's scores.
    pub fn insert(
        &mut self,
        mut chunk: Chunk,
        grams: Vec<BTreeSet<Vec<BeatKind>>>,
        key: Key,
        params: &ArchiveParams,
        nearest: usize,
    ) -> Placed {
        let library = self.library_grams();
        let mut diversity = 0.0;
        let mut novel = 0.0;
        let n = chunk.routes.len().max(1) as f32;
        for (route, g) in chunk.routes.iter_mut().zip(&grams) {
            let nov = novelty(g, &library, nearest);
            if let Some(s) = &mut route.scores {
                s.novelty = nov;
                diversity += s.diversity;
            }
            novel += nov;
        }
        let sockets = chunk.sockets.len();
        let pairs = (sockets * sockets.saturating_sub(1)).max(1) as f32;
        let quality = params.diversity_weight * diversity / n
            + params.novelty_weight * novel / n
            + params.route_weight * chunk.routes.len() as f32 / pairs;
        let elite = Elite {
            chunk,
            grams,
            quality,
        };
        let cell = self.cells.entry(key).or_default();
        if cell.len() < params.per_cell.max(1) {
            cell.push(elite);
            return Placed::New;
        }
        let (worst, low) = cell
            .iter()
            .enumerate()
            .map(|(i, e)| (i, e.quality))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("a full cell has elites");
        if quality > low {
            cell[worst] = elite;
            Placed::Replaced
        } else {
            Placed::Dropped
        }
    }

    pub fn len(&self) -> usize {
        self.cells.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every chunk, in cell order.
    pub fn chunks(&self) -> Vec<&Chunk> {
        self.cells.values().flatten().map(|e| &e.chunk).collect()
    }
}
