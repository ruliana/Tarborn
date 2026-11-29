//! The generated chunk library: one RON file per chunk in
//! `assets/chunks/library/`, and an index in `assets/pcg/library.ron`
//! naming each chunk with its archive cell and quality.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::archive::Key;
use crate::chunk::{Chunk, ChunkError, ChunkParams};

/// One chunk in the index.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub id: String,
    /// Its archive cell: sockets, screens, complexity bin, band.
    pub cell: Key,
    pub quality: f32,
    pub size: Vec2,
}

impl LibraryEntry {
    pub fn new(chunk: &Chunk, cell: Key, quality: f32) -> Self {
        Self {
            id: chunk.id.clone(),
            cell,
            quality,
            size: chunk.bounds.1 - chunk.bounds.0,
        }
    }
}

/// The index of a generated library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Library {
    /// The grammar the chunks came from.
    pub grammar: String,
    /// The difficulty bands' upper edges when it was generated.
    pub bands: Vec<f32>,
    pub chunks: Vec<LibraryEntry>,
}

impl Library {
    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        Self::from_ron(&text)
    }

    pub fn to_ron(&self) -> String {
        let config = ron::ser::PrettyConfig::new()
            .depth_limit(2)
            .separate_tuple_members(false)
            .struct_names(false);
        let mut text = ron::ser::to_string_pretty(self, config).expect("the index serialises");
        text.push('\n');
        text
    }

    /// Reads and validates every chunk the index names from `dir`.
    pub fn load_chunks(&self, dir: &Path, params: &ChunkParams) -> Result<Vec<Chunk>, ChunkError> {
        self.chunks
            .iter()
            .map(|e| Chunk::load(&dir.join(format!("{}.ron", e.id)), params))
            .collect()
    }
}
