//! The generated chunk library: one RON file per chunk in
//! `assets/chunks/library/`, and an index in `assets/pcg/library.ron`
//! naming each chunk with its archive cell, its situations and what the bots
//! measured. [`Library::report`] counts what the library covers.

use std::collections::BTreeMap;
use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::archive::{Key, Scores};
use crate::chunk::{Chunk, ChunkError, ChunkParams};
use crate::grammar::{Mood, SituationSet};

/// One chunk in the index.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub id: String,
    /// Its archive cell.
    pub cell: Key,
    pub quality: f32,
    pub size: Vec2,
    /// What it practises, in order along the chunk.
    pub situations: Vec<String>,
    pub mood: Mood,
    /// The mean intensity of its situations.
    pub intensity: f32,
    /// The fast line beats the safe one by `gap_ticks`, enough to count.
    pub two_lines: bool,
    pub gap_ticks: u64,
}

impl LibraryEntry {
    pub fn new(
        chunk: &Chunk,
        cell: Key,
        quality: f32,
        scores: &Scores,
        mood: Mood,
        intensity: f32,
    ) -> Self {
        Self {
            id: chunk.id.clone(),
            cell,
            quality,
            size: chunk.bounds.1 - chunk.bounds.0,
            situations: chunk.situations.clone(),
            mood,
            intensity,
            two_lines: scores.two_lines,
            gap_ticks: scores.gap_ticks,
        }
    }
}

/// What a library covers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub chunks: usize,
    pub two_lines: usize,
    pub breathers: usize,
    /// For each situation: chunks that carry it, and how many of those
    /// have two lines.
    pub per_situation: BTreeMap<String, (usize, usize)>,
}

impl Report {
    /// The report as a Markdown table.
    pub fn to_markdown(&self) -> String {
        let share = |n: usize, of: usize| 100.0 * n as f32 / of.max(1) as f32;
        let mut out = String::from("# Library report\n\n");
        out.push_str(&format!(
            "{} chunks; {} with two lines ({:.0}%); {} breathers.\n\n",
            self.chunks,
            self.two_lines,
            share(self.two_lines, self.chunks),
            self.breathers,
        ));
        out.push_str("| Situation | Chunks | With two lines |\n|---|---|---|\n");
        for (name, (n, two)) in &self.per_situation {
            out.push_str(&format!("| {name} | {n} | {two} |\n"));
        }
        out
    }
}

/// The index of a generated library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Library {
    /// Which generator wrote it.
    pub generator: String,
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

    /// What the library covers, with every situation of `set` listed even if
    /// no chunk carries it.
    pub fn report(&self, set: &SituationSet) -> Report {
        let mut report = Report {
            chunks: self.chunks.len(),
            ..Report::default()
        };
        for name in set.names() {
            report.per_situation.insert(name.to_string(), (0, 0));
        }
        for e in &self.chunks {
            report.two_lines += usize::from(e.two_lines);
            report.breathers += usize::from(e.mood == Mood::Breather);
            let tags: std::collections::BTreeSet<&String> = e.situations.iter().collect();
            for name in tags {
                let row = report.per_situation.entry(name.clone()).or_default();
                row.0 += 1;
                row.1 += usize::from(e.two_lines);
            }
        }
        report
    }
}
