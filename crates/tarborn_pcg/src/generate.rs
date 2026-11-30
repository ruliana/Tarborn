//! One step of the offline generator: realise a derivation, let the bots
//! verify it, tune branches toward their target bands, run the exploit
//! check, and accept or reject the chunk.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ChunkError;
use crate::beats::BeatKind;
use crate::chunk::{Chunk, ChunkParams, Route};
use crate::grammar::{Derivation, Grammar};
use crate::realise::Realiser;
use crate::verify::{Tried, Verifier};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/generate.ron");

/// Tunables for accepting chunks, from `assets/pcg/generate.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GenerateParams {
    pub branch_bands: usize,
    pub tune_steps: usize,
    pub exploit_bands: usize,
    pub combat_min_saves: f32,
    pub branch_combat: bool,
    pub candidates: usize,
    pub seed: u64,
    pub threads: usize,
}

impl Default for GenerateParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/generate.ron is valid")
    }
}

impl GenerateParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// What became of one derivation.
#[derive(Clone, Debug)]
pub enum Outcome {
    Accepted(Box<Accepted>),
    Rejected(String),
}

/// An accepted chunk and what was measured on it.
#[derive(Clone, Debug)]
pub struct Accepted {
    pub chunk: Chunk,
    /// The derivation it was realised from, after tuning.
    pub derivation: Derivation,
    /// Every route the bots passed, with its measurement.
    pub tried: Vec<Tried>,
    /// Exits whose band was relabelled to the measured one.
    pub relabelled: usize,
    pub tune_rounds: usize,
}

/// Generates chunks from derivations.
pub struct Generator {
    pub grammar: Grammar,
    pub realiser: Realiser,
    pub verifier: Verifier,
    pub params: GenerateParams,
    pub chunk_params: ChunkParams,
}

fn sticky(kinds: &[BeatKind]) -> bool {
    kinds
        .iter()
        .any(|k| matches!(k, BeatKind::StickWall | BeatKind::StickCeiling))
}

impl Generator {
    /// Runs one derivation through realise, verify, tune and check.
    pub fn generate(&self, derivation: &Derivation, id: &str) -> Outcome {
        let pass = self.verifier.planner.params.pass_share;
        let mut d = derivation.clone();
        let mut rounds = 0;
        let (mut realised, mut tried) = self.measure(&d, id);
        if let Err(e) = realised.validate(&self.chunk_params) {
            return Outcome::Rejected(format!("invalid: {e}"));
        }
        let n = d.sockets.len();
        let exits = |tried: &[Tried]| -> Option<Vec<usize>> {
            (1..n)
                .map(|to| {
                    tried
                        .iter()
                        .find(|t| t.from == 0 && t.to == to && t.passed(pass))
                        .and_then(|t| t.measured.as_ref())
                        .map(|m| self.grammar.band_of(m.scores.difficulty))
                })
                .collect()
        };
        let Some(mut bands) = exits(&tried) else {
            return Outcome::Rejected("an exit the bots can't reach".to_string());
        };

        // Tune: move an off-band exit's own features one band toward its
        // target, and measure again. Keep the closest result.
        let error = |bands: &[usize], d: &Derivation| -> usize {
            bands
                .iter()
                .enumerate()
                .map(|(i, &b)| b.abs_diff(d.bands[i + 1]))
                .sum()
        };
        while rounds < self.params.tune_steps && error(&bands, &d) > 0 {
            rounds += 1;
            let mut next = d.clone();
            for (i, &measured) in bands.iter().enumerate() {
                let exit = i + 1;
                let target = d.bands[exit];
                if measured == target {
                    continue;
                }
                let toward = |b: usize| {
                    if measured < target {
                        (b + 1).min(self.grammar.bands.len() - 1)
                    } else {
                        b.saturating_sub(1)
                    }
                };
                for (cell, _) in exclusive_cells(&d, exit) {
                    let plan = &mut next.cells[cell];
                    plan.band = toward(plan.band);
                    for access in &mut plan.access {
                        access.2 = toward(access.2);
                    }
                }
            }
            if next == d {
                break;
            }
            let (r, t) = self.measure(&next, id);
            if r.validate(&self.chunk_params).is_err() {
                break;
            }
            let Some(b) = exits(&t) else { break };
            // The targets stay the same; keep the version that is closer.
            if error(&b, &next) <= error(&bands, &d) {
                d = Derivation {
                    bands: d.bands.clone(),
                    ..next
                };
                realised = r;
                tried = t;
                bands = b;
            } else {
                break;
            }
        }

        // The exploit check: an exit far easier than meant is flagged, and
        // kept as an intended shortcut if its easiest way is sticky. Then
        // every exit is labelled with the band the bots measured: that is
        // the band assembly trusts.
        let mut relabelled = 0;
        let mut shortcuts = vec![false; n];
        for (i, &measured) in bands.iter().enumerate() {
            let exit = i + 1;
            if measured + self.params.exploit_bands <= d.bands[exit] {
                let route = tried.iter().find(|t| t.from == 0 && t.to == exit);
                if let Some(m) = route.and_then(|t| t.measured.as_ref())
                    && sticky(&m.easiest.beats)
                {
                    shortcuts[exit] = true;
                }
            }
            if measured != d.bands[exit] {
                relabelled += 1;
                d.bands[exit] = measured;
            }
        }
        if n > 2 {
            let mut seen = bands.clone();
            seen.sort();
            seen.dedup();
            if seen.len() < self.params.branch_bands.min(bands.len()) {
                return Outcome::Rejected(format!("branch exits share a band: {bands:?}"));
            }
        }

        realised.routes = tried
            .iter()
            .filter(|t| t.passed(pass))
            .map(|t| {
                let scores = t.measured.as_ref().map(|m| m.scores);
                Route {
                    from: t.from,
                    to: t.to,
                    scores,
                    band: scores.map(|s| self.grammar.band_of(s.difficulty)),
                    shortcut: t.from == 0 && shortcuts[t.to],
                    pacifist: t.pacifist_measured(),
                    sticky: t
                        .measured
                        .as_ref()
                        .is_some_and(|m| sticky(&m.easiest.beats)),
                }
            })
            .collect();
        // Fight or avoid: a branch offers one exit where going through
        // enemies is the quicker way (or the only one) and one where it
        // isn't, so fighting is the fast choice, not a chore.
        if n > 2 && self.params.branch_combat {
            let wins: Vec<bool> = realised
                .routes
                .iter()
                .filter(|r| r.from == 0)
                .map(|r| r.combat_wins(self.params.combat_min_saves))
                .collect();
            if !wins.contains(&true) || !wins.contains(&false) {
                return Outcome::Rejected(format!("branch has no fight-or-avoid choice: {wins:?}"));
            }
        }
        realised.meta.derivation = d.to_string();
        realised.meta.source = Some(d.clone());
        Outcome::Accepted(Box::new(Accepted {
            chunk: realised,
            derivation: d,
            tried: tried.into_iter().filter(|t| t.passed(pass)).collect(),
            relabelled,
            tune_rounds: rounds,
        }))
    }

    /// Realises and verifies one derivation.
    fn measure(&self, d: &Derivation, id: &str) -> (Chunk, Vec<Tried>) {
        let out = self.realiser.realise(d, id);
        let tried = self
            .verifier
            .verify(d, &out, &|c| self.realiser.origin(d, c));
        (out.chunk, tried)
    }
}

/// The cells on the way to `exit` that no other exit's way passes through:
/// tuning them moves only that exit.
fn exclusive_cells(d: &Derivation, exit: usize) -> Vec<(usize, ())> {
    let mine: Vec<usize> = d.path(0, exit).into_iter().map(|(c, _)| c).collect();
    let others: Vec<usize> = (1..d.sockets.len())
        .filter(|&e| e != exit)
        .flat_map(|e| d.path(0, e).into_iter().map(|(c, _)| c))
        .collect();
    mine.into_iter()
        .filter(|c| !others.contains(c))
        .map(|c| (c, ()))
        .collect()
}
