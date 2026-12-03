//! The slime cling that replaces sticking. W1 fills in the behaviour; this
//! is the contract.

use std::sync::OnceLock;

use glam::Vec2;
use serde::{Deserialize, Serialize};

const BUILT_IN: &str = include_str!("../../tarborn/assets/cling.ron");

/// Where a cling is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClingPhase {
    /// Holding still, with a full-strength kick on offer.
    Hold,
    /// A wall: sliding down.
    Slide,
    /// A ceiling: sagging into a drip.
    Droop,
    /// A ceiling: the drip lets go.
    Drop,
}

/// A cling to one surface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cling {
    /// Outward normal of the surface.
    pub normal: Vec2,
    /// What it is made of, by name in `materials.ron`.
    pub material: String,
    /// Seconds since contact.
    pub elapsed: f32,
    /// How far the body is deformed toward the surface, 0 to 1; also drives
    /// the body shape on screen.
    pub deform: f32,
    pub phase: ClingPhase,
}

/// Everything in `cling.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClingParams {
    /// Seconds a cling holds before a wall slides or a ceiling sags.
    pub hold_time: f32,
    /// Seconds a sliding wall cling lasts before Tar falls free.
    pub slide_time: f32,
    /// Seconds a ceiling sags before it drops.
    pub droop_time: f32,
    /// Kick strength left at the end of the hold, as a share of the first
    /// instant's.
    pub kick_floor: f32,
}

impl ClingParams {
    /// The tuning built into the binary (a copy of `cling.ron`).
    pub fn built_in() -> &'static ClingParams {
        static PARAMS: OnceLock<ClingParams> = OnceLock::new();
        PARAMS.get_or_init(|| ron::from_str(BUILT_IN).expect("built-in cling.ron is valid"))
    }
}
