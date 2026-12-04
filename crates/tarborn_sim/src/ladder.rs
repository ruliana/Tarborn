//! Skill is timing mapped to a rung.
//!
//! A [`SkillLadder`] turns how far from the ideal moment a press landed
//! (in seconds; negative is early, positive is late, measured from contact)
//! into a [`Rung`]. The landing ladder and the wall ladder are data in
//! `skill_ladders.ron`; the code is this one function.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const BUILT_IN: &str = include_str!("../../tarborn/assets/skill_ladders.ron");

/// One step of a ladder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RungSpec {
    /// The largest timing offset, in seconds either side of contact, that
    /// still reaches this rung.
    pub max_offset: f32,
    /// How much this rung multiplies the launch speed of its move.
    pub gain: f32,
}

/// A ladder: rung 0 is a miss (never worse than no input); later entries
/// are better. Listed best first, with the smallest `max_offset` first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillLadder {
    /// The rungs above a miss, tightest window first.
    pub rungs: Vec<RungSpec>,
}

/// Where a press landed on a ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rung {
    /// 0 is a miss; `of` is the best.
    pub index: usize,
    /// The index of the best rung.
    pub of: usize,
}

/// Every ladder in the game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillLadderSet {
    /// Timing of an expand against the floor.
    pub landing: SkillLadder,
    /// Timing of a kick against a wall or ceiling.
    pub wall: SkillLadder,
}

impl SkillLadder {
    /// Where a move with no timing lands: the miss rung (0) of this ladder.
    pub fn miss(&self) -> Rung {
        Rung {
            index: 0,
            of: self.rungs.len(),
        }
    }

    /// The rung a press `offset` seconds from contact reaches. Early and
    /// late count the same; the tightest window that holds it is the best
    /// rung, and outside every window is a miss (rung 0).
    pub fn rung_for(&self, offset: f32) -> Rung {
        let of = self.rungs.len();
        let distance = offset.abs();
        let index = self
            .rungs
            .iter()
            .position(|spec| distance <= spec.max_offset)
            .map_or(0, |i| of - i);
        Rung { index, of }
    }

    /// The launch gain at `rung`. A miss gains nothing and loses nothing:
    /// it is never worse than no input.
    pub fn gain(&self, rung: Rung) -> f32 {
        match rung.index {
            0 => 1.0,
            k => self.rungs[self.rungs.len() - k].gain,
        }
    }
}

impl SkillLadderSet {
    /// The ladders built into the binary (a copy of `skill_ladders.ron`).
    pub fn built_in() -> &'static SkillLadderSet {
        static SET: OnceLock<SkillLadderSet> = OnceLock::new();
        SET.get_or_init(|| ron::from_str(BUILT_IN).expect("built-in skill_ladders.ron is valid"))
    }
}
