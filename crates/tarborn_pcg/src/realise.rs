//! The realiser: turns a [`Derivation`] into a chunk.
//!
//! Every chunk is a line. A flat lead-in, the derivation's situations in
//! order, a flat lead-out; the entry on the left and the exit on the right,
//! both at floor level, so any chunk can follow any other. Each situation's
//! [`Template`] builds one stretch of geometry from its numbers at the
//! chunk's difficulty. What the numbers are is data; what shape they make is
//! here, and the bots (not this code) decide whether it can be played.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::chunk::{Chunk, ChunkError, ChunkParams};
use crate::grammar::{Derivation, SituationSet};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/realise.ron");

/// Tunables for realising, from `assets/pcg/realise.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RealiseParams {
    pub lead: f32,
    pub room_height: f32,
    pub ceiling: f32,
    pub floor_depth: f32,
    pub wall: f32,
    pub socket_at: f32,
    pub socket_width: f32,
    pub spawn_x: f32,
    pub spawn_y: f32,
    pub spread: f32,
    pub set: String,
    pub generator: String,
    pub prop_w: f32,
    pub prop_h: f32,
    pub hazard_inset: f32,
    pub dummy_lift: f32,
}

impl Default for RealiseParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/realise.ron is valid")
    }
}

impl RealiseParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// The chunk a derivation describes, compiled and ready to validate. Its id
/// is `gen-<seed>`; the generator renames it when it keeps it. The same
/// derivation always gives the same chunk. Refuses a derivation that names
/// an unknown situation.
pub fn realise(
    d: &Derivation,
    set: &SituationSet,
    params: &RealiseParams,
    chunk: &ChunkParams,
) -> Result<Chunk, String> {
    let _ = (d, set, params, chunk);
    unimplemented!("W10.1")
}
