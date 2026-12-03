//! A stage: a line of chunks with a pace. No graph, no forks, no loops.
//!
//! Long runs of chaining chunks alternate with breathers. A stage is a
//! plain list of chunk paths (relative to `assets/chunks/`, as
//! `RunParams::stages` names them), played one after the other, so every
//! chunk has one way in and one way out and no chunk comes twice.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ChunkError;
use crate::library::Library;

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/stage.ron");

/// Tunables for stages, from `assets/pcg/stage.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageParams {
    pub length: usize,
    pub run_min_intensity: f32,
    pub run_len: (usize, usize),
    pub breather_len: (usize, usize),
    pub folder: String,
}

impl Default for StageParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/stage.ron is valid")
    }
}

impl StageParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// How a chunk paces a stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Beat {
    Run,
    Breather,
}

/// A stage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub id: String,
    pub seed: u64,
    /// Chunk paths under `assets/chunks/`, such as `library/desk-03`.
    pub chunks: Vec<String>,
    /// The pace of each chunk.
    pub pace: Vec<Beat>,
}

impl Stage {
    /// A stage built from `library`: runs and breathers alternate in the
    /// lengths the parameters give, no chunk twice, no situation twice in a
    /// row at the same pace. The same seed gives the same stage. `Err` says
    /// why the library cannot make one.
    pub fn build(
        id: &str,
        library: &Library,
        params: &StageParams,
        library_folder: &str,
        seed: u64,
    ) -> Result<Stage, String> {
        let _ = (id, library, params, library_folder, seed);
        unimplemented!("W10.4")
    }

    /// What is wrong with the stage as a line, if anything: a chunk twice
    /// (a cycle), a path the library does not know, a pace that doesn't match
    /// the chunks, runs or breathers longer than the parameters allow.
    pub fn validate(
        &self,
        library: &Library,
        params: &StageParams,
        library_folder: &str,
    ) -> Result<(), Vec<String>> {
        let _ = (library, params, library_folder);
        unimplemented!("W10.4")
    }

    pub fn to_ron(&self) -> String {
        let mut text =
            ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::new().depth_limit(2))
                .expect("a stage serialises");
        text.push('\n');
        text
    }

    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        Self::from_ron(&text)
    }
}
