//! A tuning file read from `assets/` and re-read while the game runs.
//!
//! One concept for every hot-reloaded `.ron`: the copy built into the binary
//! is the starting value, so the game always starts; the file on disk wins
//! when it parses; a broken file mid-edit keeps the last good value.

use std::path::PathBuf;
use std::time::SystemTime;

use bevy::prelude::*;

/// Seconds between checks for an edited file.
const POLL: f32 = 0.5;

#[derive(Resource)]
pub struct Tunable<T> {
    pub params: T,
    /// Path relative to `assets/`, for messages and loading.
    name: &'static str,
    parse: fn(&str) -> Result<T, String>,
    modified: Option<SystemTime>,
    check_in: f32,
}

impl<T: Send + Sync + 'static> Tunable<T> {
    /// Starts from `built_in` (the file's copy in the binary) and the file
    /// on disk, if it reads.
    pub fn load(name: &'static str, built_in: &str, parse: fn(&str) -> Result<T, String>) -> Self {
        let params = parse(built_in).unwrap_or_else(|e| panic!("built-in {name}: {e}"));
        let mut tunable = Self {
            params,
            name,
            parse,
            modified: None,
            check_in: 0.0,
        };
        tunable.refresh();
        tunable
    }

    fn path(&self) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(self.name)
    }

    /// Re-reads the file if it changed.
    fn refresh(&mut self) {
        let path = self.path();
        let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
            return;
        };
        if self.modified == Some(modified) {
            return;
        }
        self.modified = Some(modified);
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| (self.parse)(&text))
        {
            Ok(params) => {
                self.params = params;
                info!("{} loaded", self.name);
            }
            Err(e) => warn!("{}: {e}; keeping the last good tuning", self.name),
        }
    }

    /// The system that keeps it fresh.
    pub fn reload(time: Res<Time>, mut tunable: ResMut<Self>) {
        tunable.check_in -= time.delta_secs();
        if tunable.check_in <= 0.0 {
            tunable.check_in = POLL;
            tunable.refresh();
        }
    }
}

/// Parses any RON file into `T`.
pub fn ron<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    ::ron::from_str(text).map_err(|e| e.to_string())
}
