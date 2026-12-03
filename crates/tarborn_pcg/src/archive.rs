//! The MAP-Elites archive: the best few chunks in each cell of a grid of
//! behaviour axes, all of them read off what the bots measured (the
//! [`FlowReport`] of the fast line, how much quicker it is than the safe
//! one, and the chunk's size). A library filled from it is broad rather than
//! a pile of near-copies of one "best".

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ChunkError;
use crate::chunk::Chunk;
use crate::flow::FlowReport;
use crate::grammar::Derivation;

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

/// The n-grams of `order`: every run of `gram` situations in a row (the
/// whole order if it is shorter).
fn grams(order: &[String], gram: usize) -> BTreeSet<Vec<String>> {
    let k = gram.max(1).min(order.len());
    if k == 0 {
        return BTreeSet::new();
    }
    order.windows(k).map(<[String]>::to_vec).collect()
}

/// How different the situation order of `a` is from every order in
/// `others`, from 0 (it is in there) to 1 (nothing shared): one minus the
/// largest overlap (shared n-grams over all n-grams, of length `gram`).
pub fn novelty(a: &[String], others: &[Vec<String>], gram: usize) -> f32 {
    let mine = grams(a, gram);
    let most = others
        .iter()
        .map(|o| {
            let theirs = grams(o, gram);
            let union = mine.union(&theirs).count();
            if union == 0 {
                0.0
            } else {
                mine.intersection(&theirs).count() as f32 / union as f32
            }
        })
        .fold(0.0, f32::max);
    1.0 - most
}

/// The bin of `value`: the first edge it does not pass, or the open last bin.
fn bin(value: f32, edges: &[f32]) -> usize {
    edges
        .iter()
        .position(|&e| value <= e)
        .unwrap_or(edges.len())
}

/// The order of situations a chunk practises: its derivation's if it has
/// one (repeats and all), else its tags.
fn order_of(chunk: &Chunk) -> Vec<String> {
    Derivation::of_chunk(chunk)
        .map(|d| d.situations)
        .unwrap_or_else(|| chunk.situations.clone())
}

impl Archive {
    /// The cell for a chunk `width` metres wide that scored `scores`.
    pub fn key(width: f32, scores: &Scores, params: &ArchiveParams) -> Key {
        (
            bin(width, &params.size_edges),
            bin(scores.flow.chain_potential, &params.chain_edges),
            bin(scores.flow.stops_per_min, &params.stops_edges),
            bin(scores.gap_ticks as f32, &params.gap_edges),
        )
    }

    /// The situation orders of every chunk in the archive, for novelty.
    pub fn orders(&self) -> Vec<Vec<String>> {
        self.cells
            .values()
            .flatten()
            .map(|e| order_of(&e.chunk))
            .collect()
    }

    /// Scores `chunk` against the archive and files it.
    pub fn insert(
        &mut self,
        chunk: Chunk,
        scores: Scores,
        params: &ArchiveParams,
        gram: usize,
    ) -> Placed {
        let nov = novelty(&order_of(&chunk), &self.orders(), gram);
        let gap = (scores.gap_ticks as f32 / params.gap_ref.max(f32::EPSILON)).min(1.0);
        let quality = params.variety_weight * scores.flow.variety
            + params.leniency_weight * scores.flow.leniency
            + params.gap_weight * gap
            + params.novelty_weight * nov;
        let key = Self::key(chunk.bounds.1.x - chunk.bounds.0.x, &scores, params);
        let elite = Elite {
            chunk,
            scores,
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

    /// Every elite, in cell order.
    pub fn elites(&self) -> Vec<&Elite> {
        self.cells.values().flatten().collect()
    }
}
