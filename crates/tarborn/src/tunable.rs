//! Files read from disk and re-read while the game runs.
//!
//! One concept for every hot-reloaded file: a [`Watched`] path hands over
//! its text whenever the file changes, and each owner decides what a change
//! means (re-parse, re-render sounds, restart the band). [`Tunable`] is the
//! common case: a value parsed from a `.ron` whose copy built into the
//! binary is the starting value, so the game always starts; the file on disk
//! wins when it parses; a broken file mid-edit keeps the last good value.

use std::path::PathBuf;
use std::time::SystemTime;

use bevy::prelude::*;

/// Seconds between checks for an edited file.
pub const POLL: f32 = 0.5;

/// A file on disk, watched for edits.
pub struct Watched {
    pub path: PathBuf,
    modified: Option<SystemTime>,
    since: f32,
}

impl Watched {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            modified: None,
            since: 0.0,
        }
    }

    /// A file under this crate's `assets/`.
    pub fn asset(name: &str) -> Self {
        Self::new(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(name),
        )
    }

    /// The path in `$var` if set, otherwise `default`.
    pub fn env_or(var: &str, default: Self) -> Self {
        std::env::var_os(var).map_or(default, |p| Self::new(PathBuf::from(p)))
    }

    /// The file's text if it changed since the last read (the first call
    /// reads it if it is there at all).
    pub fn changed(&mut self) -> Option<String> {
        let Ok(modified) = std::fs::metadata(&self.path).and_then(|m| m.modified()) else {
            if self.modified.take().is_some() {
                warn!("{} is gone; keeping what it last held", self.path.display());
            }
            return None;
        };
        if self.modified == Some(modified) {
            return None;
        }
        self.modified = Some(modified);
        std::fs::read_to_string(&self.path)
            .inspect_err(|e| warn!("{}: {e}", self.path.display()))
            .ok()
    }

    /// [`Self::changed`], checked at most every `every` seconds.
    pub fn poll(&mut self, dt: f32, every: f32) -> Option<String> {
        self.since += dt;
        if self.since < every {
            return None;
        }
        self.since = 0.0;
        self.changed()
    }
}

#[derive(Resource)]
pub struct Tunable<T> {
    pub params: T,
    /// The text `params` was last read from: the file, or the built-in copy.
    text: String,
    /// Counts the times a file's text replaced `params`, so anything that
    /// edits `params` (the calibration panel) knows to start over from it.
    generation: u32,
    file: Watched,
    parse: fn(&str) -> Result<T, String>,
}

impl<T: Send + Sync + 'static> Tunable<T> {
    /// Starts from `built_in` (the file's copy in the binary) and the file
    /// `assets/name` on disk, if it reads.
    pub fn load(name: &'static str, built_in: &str, parse: fn(&str) -> Result<T, String>) -> Self {
        let params = parse(built_in).unwrap_or_else(|e| panic!("built-in {name}: {e}"));
        let mut tunable = Self {
            params,
            text: built_in.to_string(),
            generation: 0,
            file: Watched::asset(name),
            parse,
        };
        tunable.refresh();
        tunable
    }

    /// Takes the file's new value, if it changed and parses.
    fn refresh(&mut self) {
        if let Some(text) = self.file.changed() {
            self.take(&text);
        }
    }

    fn take(&mut self, text: &str) {
        match (self.parse)(text) {
            Ok(params) => {
                self.params = params;
                self.text = text.to_string();
                self.generation += 1;
                info!("{} loaded", self.file.path.display());
            }
            Err(e) => warn!(
                "{}: {e}; keeping the last good tuning",
                self.file.path.display()
            ),
        }
    }

    /// The text the parameters were last read from.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// How many times a file's text has replaced the parameters.
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Writes `text` to the file on disk; the next poll reads it back.
    pub fn save(&self, text: &str) -> Result<(), String> {
        std::fs::write(&self.file.path, text)
            .map_err(|e| format!("{}: {e}", self.file.path.display()))
    }

    /// Reads `text` as if the file had changed (tests, and loading a file
    /// from somewhere else).
    #[cfg(test)]
    pub fn reread(&mut self, text: &str) {
        self.take(text);
    }

    /// The system that keeps it fresh.
    pub fn reload(time: Res<Time>, mut tunable: ResMut<Self>) {
        if let Some(text) = tunable.file.poll(time.delta_secs(), POLL) {
            tunable.take(&text);
        }
    }
}

/// Parses any RON file into `T`.
pub fn ron<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    ::ron::from_str(text).map_err(|e| e.to_string())
}
