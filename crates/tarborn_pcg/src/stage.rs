//! A stage: a line of chunks with a pace. No graph, no forks, no loops.
//!
//! Long runs of chaining chunks alternate with breathers. A stage is a
//! plain list of chunk paths (relative to `assets/chunks/`, as
//! `RunParams::stages` names them), played one after the other, so every
//! chunk has one way in and one way out and no chunk comes twice.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::grammar::weighted;
use crate::library::{Library, LibraryEntry};
use crate::{ChunkError, Rng};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/stage.ron");

/// Tunables for stages, from `assets/pcg/stage.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageParams {
    pub length: usize,
    pub run_min_intensity: f32,
    pub run_len: (usize, usize),
    pub breather_len: (usize, usize),
    pub folder: String,
    /// How much less likely a chunk is whose first situation is the one of
    /// the chunk before it.
    pub repeat_weight: f32,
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

/// The pace a library entry gives a chunk.
fn beat_of(intensity: f32, params: &StageParams) -> Beat {
    if intensity >= params.run_min_intensity {
        Beat::Run
    } else {
        Beat::Breather
    }
}

/// The turns of a pace: each stretch of one beat, with its length.
fn turns(pace: &[Beat]) -> Vec<(Beat, usize)> {
    let mut out: Vec<(Beat, usize)> = Vec::new();
    for b in pace {
        match out.last_mut() {
            Some((last, n)) if last == b => *n += 1,
            _ => out.push((*b, 1)),
        }
    }
    out
}

impl Stage {
    /// A stage built from `library`: runs and breathers alternate in the
    /// lengths the parameters give, no chunk twice, and a chunk whose first
    /// situation is the one before it is less likely. The same seed gives the
    /// same stage. `Err` says why the library cannot make one.
    pub fn build(
        id: &str,
        library: &Library,
        params: &StageParams,
        library_folder: &str,
        seed: u64,
    ) -> Result<Stage, String> {
        let mut rng = Rng::new(seed);
        // The pace first: a turn of runs, a turn of breathers, and so on.
        let draw = |range: (usize, usize), rng: &mut Rng| {
            range.0 + rng.below(range.1.saturating_sub(range.0) + 1)
        };
        let mut pace = Vec::new();
        while pace.len() < params.length {
            for _ in 0..draw(params.run_len, &mut rng) {
                pace.push(Beat::Run);
            }
            for _ in 0..draw(params.breather_len, &mut rng) {
                pace.push(Beat::Breather);
            }
        }
        pace.truncate(params.length);
        let need = |beat| pace.iter().filter(|b| **b == beat).count();
        let have = |beat| {
            library
                .chunks
                .iter()
                .filter(|e| beat_of(e.intensity, params) == beat)
                .count()
        };
        for (beat, name) in [(Beat::Run, "runs"), (Beat::Breather, "breathers")] {
            if have(beat) < need(beat) {
                return Err(format!(
                    "the library has {} {name}, the stage needs {}",
                    have(beat),
                    need(beat)
                ));
            }
        }
        let mut used: Vec<&LibraryEntry> = Vec::new();
        for beat in &pace {
            let pool: Vec<&LibraryEntry> = library
                .chunks
                .iter()
                .filter(|e| beat_of(e.intensity, params) == *beat)
                .filter(|e| !used.iter().any(|u| u.id == e.id))
                .collect();
            let previous = used.last().and_then(|u| u.situations.first());
            let weights: Vec<f32> = pool
                .iter()
                .map(|e| {
                    let again = previous.is_some() && e.situations.first() == previous;
                    e.quality.max(f32::EPSILON) * if again { params.repeat_weight } else { 1.0 }
                })
                .collect();
            used.push(pool[weighted(&weights, &mut rng)]);
        }
        Ok(Stage {
            id: id.to_string(),
            seed,
            chunks: used
                .iter()
                .map(|e| format!("{library_folder}/{}", e.id))
                .collect(),
            pace,
        })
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
        let mut out = Vec::new();
        if self.chunks.len() != self.pace.len() {
            out.push(format!(
                "{} chunks but a pace of {}",
                self.chunks.len(),
                self.pace.len()
            ));
        }
        for (i, path) in self.chunks.iter().enumerate() {
            if self.chunks[..i].contains(path) {
                out.push(format!("{path} comes twice: the stage is not a line"));
            }
            let entry = path
                .strip_prefix(&format!("{library_folder}/"))
                .and_then(|id| library.chunks.iter().find(|e| e.id == id));
            match (entry, self.pace.get(i)) {
                (None, _) => out.push(format!("{path} is not in the library")),
                (Some(e), Some(beat)) if beat_of(e.intensity, params) != *beat => {
                    out.push(format!("{path} is not a {beat:?}"));
                }
                _ => {}
            }
        }
        let all = turns(&self.pace);
        for (i, (beat, n)) in all.iter().enumerate() {
            let (min, max) = match beat {
                Beat::Run => params.run_len,
                Beat::Breather => params.breather_len,
            };
            let last = i + 1 == all.len();
            if *n > max || (*n < min && !last) {
                out.push(format!("a turn of {n} {beat:?} is not {min} to {max}"));
            }
        }
        if out.is_empty() { Ok(()) } else { Err(out) }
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
