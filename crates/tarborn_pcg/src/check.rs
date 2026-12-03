//! Checking a hand-made chunk with the generator's own bots and scores.
//!
//! The same verifier, metrics and bots as the offline generator, so the
//! editor and the generator agree. The search grows with the length of the
//! chunk, since a hand-made one can be any size. A passed check keeps the
//! tapes the bots played, to replay live in the editor.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::chunk::{Chunk, ChunkError, ChunkParams};
use crate::flow::{FlowReport, Grade, GradeTable};
use crate::verify::{Verdict, Verifier, VerifyParams};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/check.ron");

/// Tunables for checking, from `assets/pcg/check.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckParams {
    pub iterations_per_metre: f32,
    pub ticks_per_metre: f32,
}

impl Default for CheckParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/check.ron is valid")
    }
}

impl CheckParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// The result of checking a chunk.
#[derive(Clone, Debug)]
pub struct Check {
    /// Everything wrong with the chunk's own data (empty when it is valid).
    pub problems: Vec<String>,
    /// What the bots did, when the data was valid.
    pub verdict: Option<Verdict>,
    /// The verifier's pass target, to say whether the verdict proves it.
    pass_target: f32,
}

impl Check {
    /// A chunk is proven when its data is valid and the no-chain bot got
    /// through.
    pub fn proven(&self) -> bool {
        self.problems.is_empty()
            && self.verdict.as_ref().is_some_and(|v| {
                v.safe
                    .measured
                    .as_ref()
                    .is_some_and(|m| m.pass_rate >= self.pass_target)
            })
    }

    /// The flow of the fast line, if the chain bot got through; else of the
    /// safe line.
    pub fn flow(&self) -> Option<&FlowReport> {
        let v = self.verdict.as_ref()?;
        v.fast
            .measured
            .as_ref()
            .or(v.safe.measured.as_ref())
            .map(|m| &m.flow)
    }

    /// The grade of the flow, by `grades`.
    pub fn grade(&self, grades: &GradeTable) -> Option<Grade> {
        self.flow().map(|f| grades.grade(f))
    }
}

/// Checks hand-made chunks.
#[derive(Clone)]
pub struct Checker {
    pub params: CheckParams,
    pub chunk_params: ChunkParams,
    pub verifier: Verifier,
}

impl Checker {
    /// A checker with the built-in parameters.
    pub fn standard() -> Self {
        Self {
            params: CheckParams::default(),
            chunk_params: ChunkParams::default(),
            verifier: Verifier::standard(),
        }
    }

    /// Validates the chunk's data, then plays it with both bots. W5.
    pub fn check(&self, chunk: &Chunk) -> Check {
        let _ = chunk;
        Check {
            problems: Vec::new(),
            verdict: None,
            pass_target: self.verifier.params.pass_target,
        }
    }

    /// How much longer the search runs for this chunk: extra iterations
    /// and extra ticks, in proportion to the distance from its start to
    /// its exit. W5.
    pub fn extra_search(&self, chunk: &Chunk) -> (usize, u64) {
        let _ = chunk;
        (0, 0) // W5
    }
}

/// The verifier parameters a check uses, for callers that build their own.
pub fn default_verify() -> VerifyParams {
    VerifyParams::default()
}
