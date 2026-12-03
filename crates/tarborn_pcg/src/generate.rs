//! The offline chunk generator: propose derivations from the grammar,
//! realise them, let the bots play them, and keep what is good in the
//! archive.
//!
//! A candidate is **proven** when the no-chain bot finishes it (anyone can
//! get through). It has **two lines** when the chain bot's fast line beats
//! the safe one by at least `min_gap_ticks`. Candidates are independent, so
//! they run on worker threads; results are filed in candidate order, so a
//! run is repeatable.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ChunkError;
use crate::archive::{Archive, ArchiveParams, Elite, Scores};
use crate::chunk::{Chunk, ChunkParams};
use crate::grammar::{Derivation, Grammar};
use crate::realise::RealiseParams;
use crate::verify::Verifier;

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/generate.ron");

/// Tunables for a generator run, from `assets/pcg/generate.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GenerateParams {
    pub candidates: usize,
    pub seed: u64,
    pub threads: usize,
    pub min_gap_ticks: u64,
    pub min_two_line_share: f32,
    pub library_size: usize,
    pub per_situation_min: usize,
    pub sweep_per_situation: usize,
    pub breather_share: f32,
    pub set: String,
    pub id_prefix: String,
    pub gram: usize,
}

impl Default for GenerateParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/generate.ron is valid")
    }
}

impl GenerateParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// What the bots made of one candidate.
#[derive(Clone, Debug)]
pub struct Evaluation {
    /// The no-chain bot got through.
    pub proven: bool,
    /// Ticks the safe and the fast line take, when they finish.
    pub safe_ticks: Option<u64>,
    pub fast_ticks: Option<u64>,
    /// Present when proven.
    pub scores: Option<Scores>,
}

/// The generator.
#[derive(Clone)]
pub struct Generator {
    pub params: GenerateParams,
    pub grammar: Grammar,
    pub realise: RealiseParams,
    pub chunk: ChunkParams,
    pub archive: ArchiveParams,
    pub verifier: Verifier,
}

impl Generator {
    /// A generator with the built-in parameters and situations.
    pub fn standard() -> Self {
        Self {
            params: GenerateParams::default(),
            grammar: Grammar::standard(),
            realise: RealiseParams::default(),
            chunk: ChunkParams::default(),
            archive: ArchiveParams::default(),
            verifier: Verifier::standard(),
        }
    }

    /// The derivation and chunk for candidate `index`: its seed is the
    /// run's seed and the index, so each is repeatable on its own.
    pub fn propose(&self, index: u64) -> Result<(Derivation, Chunk), String> {
        let _ = index;
        unimplemented!("W10.2")
    }

    /// Plays `chunk` with both bots.
    pub fn evaluate(&self, chunk: &Chunk) -> Evaluation {
        let _ = chunk;
        unimplemented!("W10.3")
    }

    /// Proposes, plays and files every candidate.
    pub fn run(&self) -> Archive {
        unimplemented!("W10.3")
    }
}

/// The chunks of a library out of `archive`: first each situation's best
/// chunk until every situation has `per_situation_min` of them, then the
/// best of the rest, keeping the share of breathers near
/// `breather_share`; at most `library_size`.
pub fn select<'a>(archive: &'a Archive, params: &GenerateParams) -> Vec<&'a Elite> {
    let _ = (archive, params);
    unimplemented!("W10.3")
}
