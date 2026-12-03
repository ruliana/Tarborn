//! The MAP-Elites archive: the best few chunks in each cell of a grid of
//! behaviour axes, all of them read off what the bots measured (the
//! [`FlowReport`] of the fast line, how much quicker it is than the safe
//! one, and the chunk's size). A library filled from it is broad rather than
//! a pile of near-copies of one "best".

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ChunkError;
use crate::chunk::Chunk;
use crate::flow::FlowReport;

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/archive.ron");

/// Tunables for the archive, from `assets/pcg/archive.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveParams {
    pub size_edges: Vec<f32>,
    pub chain_edges: Vec<f32>,
    pub stops_edges: Vec<f32>,
    pub gap_edges: Vec<f32>,
    pub per_cell: usize,
    pub variety_weight: f32,
    pub leniency_weight: f32,
    pub gap_weight: f32,
    pub gap_ref: f32,
    pub novelty_weight: f32,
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

/// An archive cell: size bin, chain bin, stops bin, gap bin.
pub type Key = (usize, usize, usize, usize);

/// What the bots measured on a chunk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scores {
    /// Flow of the fast line (of the safe one if the chain bot failed).
    pub flow: FlowReport,
    /// Ticks the fast line saves over the safe one; 0 if it saves none.
    pub gap_ticks: u64,
    /// Whether the gap is at least the generator's minimum: two lines.
    pub two_lines: bool,
}

/// One chunk in the archive, with what it was judged on.
#[derive(Clone, Debug)]
pub struct Elite {
    pub chunk: Chunk,
    pub scores: Scores,
    pub quality: f32,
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

/// The archive.
#[derive(Clone, Debug, Default)]
pub struct Archive {
    pub cells: BTreeMap<Key, Vec<Elite>>,
}

/// How different the situation order of `a` is from every order in
/// `others`, from 0 (it is in there) to 1 (nothing shared): one minus the
/// largest overlap of their n-grams of length `gram`.
pub fn novelty(a: &[String], others: &[Vec<String>], gram: usize) -> f32 {
    let _ = (a, others, gram);
    unimplemented!("W10.3")
}

impl Archive {
    /// The cell for a chunk `width` metres wide that scored `scores`.
    pub fn key(width: f32, scores: &Scores, params: &ArchiveParams) -> Key {
        let _ = (width, scores, params);
        unimplemented!("W10.3")
    }

    /// The situation orders of every chunk in the archive, for novelty.
    pub fn orders(&self) -> Vec<Vec<String>> {
        unimplemented!("W10.3")
    }

    /// Scores `chunk` against the archive and files it.
    pub fn insert(
        &mut self,
        chunk: Chunk,
        scores: Scores,
        params: &ArchiveParams,
        gram: usize,
    ) -> Placed {
        let _ = (chunk, scores, params, gram);
        unimplemented!("W10.3")
    }

    pub fn len(&self) -> usize {
        self.cells.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every elite, in cell order.
    pub fn elites(&self) -> Vec<&Elite> {
        self.cells.values().flatten().collect()
    }
}
