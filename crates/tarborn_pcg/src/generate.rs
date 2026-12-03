//! The offline chunk generator: propose derivations from the grammar,
//! realise them, let the bots play them, and keep what is good in the
//! archive.
//!
//! A candidate is **proven** when the no-chain bot finishes it (anyone can
//! get through). It has **two lines** when the chain bot's fast line beats
//! the safe one by at least `min_gap_ticks`. Candidates are independent, so
//! they run on worker threads; results are filed in candidate order, so a
//! run is repeatable.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

use crate::archive::{Archive, ArchiveParams, Elite, Scores};
use crate::check::Checker;
use crate::chunk::{Chunk, ChunkParams};
use crate::grammar::{Derivation, Grammar, Mood};
use crate::realise::{RealiseParams, realise};
use crate::{ChunkError, Rng};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/generate.ron");

/// Tunables for a generator run, from `assets/pcg/generate.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GenerateParams {
    pub candidates: usize,
    pub seed: u64,
    pub threads: usize,
    pub min_gap_ticks: u64,
    pub min_two_line_share: f32,
    pub library_size: usize,
    pub per_situation_min: usize,
    pub sweep_per_situation: usize,
    pub breather_share: f32,
    pub set: String,
    pub id_prefix: String,
    pub gram: usize,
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

/// What the bots made of one candidate.
#[derive(Clone, Debug)]
pub struct Evaluation {
    /// The no-chain bot got through.
    pub proven: bool,
    /// Ticks the safe and the fast line take, when they finish.
    pub safe_ticks: Option<u64>,
    pub fast_ticks: Option<u64>,
    /// Present when proven.
    pub scores: Option<Scores>,
}

/// The generator.
#[derive(Clone)]
pub struct Generator {
    pub params: GenerateParams,
    pub grammar: Grammar,
    pub realise: RealiseParams,
    pub chunk: ChunkParams,
    pub archive: ArchiveParams,
    /// Validates a chunk and plays it with both bots, searching longer for
    /// longer chunks.
    pub checker: Checker,
}

impl Generator {
    /// A generator with the built-in parameters and situations.
    pub fn standard() -> Self {
        Self {
            params: GenerateParams::default(),
            grammar: Grammar::standard(),
            realise: RealiseParams::default(),
            chunk: ChunkParams::default(),
            archive: ArchiveParams::default(),
            checker: Checker::standard(),
        }
    }

    /// The derivation and chunk for candidate `index`: its seed comes from
    /// the run's seed and the index alone, so each is repeatable on its own.
    pub fn propose(&self, index: u64) -> Result<(Derivation, Chunk), String> {
        let mixed = self.params.seed ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        // 32 bits keep the id short.
        let seed = Rng::new(mixed).next_u64() & 0xffff_ffff;
        let d = self.grammar.derive(seed);
        let chunk = realise(&d, &self.grammar.set, &self.realise, &self.chunk)?;
        Ok((d, chunk))
    }

    /// Plays `chunk` with both bots.
    pub fn evaluate(&self, chunk: &Chunk) -> Evaluation {
        let check = self.checker.check(chunk);
        let (safe_ticks, fast_ticks) = check
            .verdict
            .as_ref()
            .map_or((None, None), |v| (v.safe.ticks(), v.fast.ticks()));
        let proven = check.proven();
        let scores = if proven {
            check.flow().map(|flow| {
                let gap_ticks = match (safe_ticks, fast_ticks) {
                    (Some(s), Some(f)) => s.saturating_sub(f),
                    _ => 0,
                };
                Scores {
                    flow: flow.clone(),
                    gap_ticks,
                    two_lines: gap_ticks >= self.params.min_gap_ticks,
                }
            })
        } else {
            None
        };
        Evaluation {
            proven,
            safe_ticks,
            fast_ticks,
            scores,
        }
    }

    /// Proposes, plays and files every candidate.
    pub fn run(&self) -> Archive {
        self.run_with(|_, _, _| {})
    }

    /// As [`Generator::run`], calling `progress(index, chunk, evaluation)`
    /// as each candidate finishes (in whatever order the workers get to
    /// them). The archive is filled in candidate order, so a run is the
    /// same however many threads it had.
    pub fn run_with(&self, progress: impl Fn(usize, &Chunk, &Evaluation) + Sync) -> Archive {
        let threads = if self.params.threads == 0 {
            std::thread::available_parallelism().map_or(1, usize::from)
        } else {
            self.params.threads
        };
        let next = AtomicUsize::new(0);
        let done: Mutex<Vec<(usize, Chunk, Evaluation)>> = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..threads.min(self.params.candidates).max(1) {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::SeqCst);
                        if index >= self.params.candidates {
                            break;
                        }
                        let Ok((_, chunk)) = self.propose(index as u64) else {
                            continue;
                        };
                        let evaluation = self.evaluate(&chunk);
                        progress(index, &chunk, &evaluation);
                        done.lock()
                            .expect("a worker panicked")
                            .push((index, chunk, evaluation));
                    }
                });
            }
        });
        let mut done = done.into_inner().expect("a worker panicked");
        done.sort_by_key(|(index, _, _)| *index);
        let mut archive = Archive::default();
        for (_, chunk, evaluation) in done {
            if let Some(scores) = evaluation.scores {
                archive.insert(chunk, scores, &self.archive, self.params.gram);
            }
        }
        archive
    }
}

/// The mood a generated chunk was derived with (a Run if it has no
/// derivation).
fn mood_of(chunk: &Chunk) -> Mood {
    Derivation::of_chunk(chunk).map_or(Mood::Run, |d| d.mood)
}

/// The chunks of a library out of `archive`: first the situations with the
/// fewest chunks to choose from, each given its best chunk until every
/// situation has `per_situation_min` of them, then the best of the rest,
/// keeping the share of breathers near `breather_share`; at most
/// `library_size`. Same archive, same library.
pub fn select<'a>(archive: &'a Archive, params: &GenerateParams) -> Vec<&'a Elite> {
    let all = archive.elites();
    let size = params.library_size;
    let mut chosen: Vec<&Elite> = Vec::new();
    let taken = |chosen: &[&Elite], e: &Elite| chosen.iter().any(|c| c.chunk.id == e.chunk.id);
    let best = |pool: Vec<&'a Elite>| -> Option<&'a Elite> {
        pool.into_iter().max_by(|a, b| {
            a.quality
                .total_cmp(&b.quality)
                .then_with(|| b.chunk.id.cmp(&a.chunk.id))
        })
    };
    let names: BTreeSet<&String> = all.iter().flat_map(|e| e.chunk.situations.iter()).collect();
    let count = |chosen: &[&Elite], name: &String| {
        chosen
            .iter()
            .filter(|e| e.chunk.situations.contains(name))
            .count()
    };
    while chosen.len() < size {
        // The situation still short of chunks that has the fewest to pick.
        let wanted = names
            .iter()
            .filter(|n| count(&chosen, n) < params.per_situation_min)
            .filter_map(|n| {
                let pool: Vec<&Elite> = all
                    .iter()
                    .copied()
                    .filter(|e| e.chunk.situations.contains(n) && !taken(&chosen, e))
                    .collect();
                (!pool.is_empty()).then_some((pool.len(), *n, pool))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        let Some((_, _, pool)) = wanted else { break };
        chosen.extend(best(pool));
    }
    let target = (size as f32 * params.breather_share).round() as usize;
    while chosen.len() < size {
        let breathers = chosen
            .iter()
            .filter(|e| mood_of(&e.chunk) == Mood::Breather)
            .count();
        let want = if breathers < target {
            Mood::Breather
        } else {
            Mood::Run
        };
        let rest = |mood: Option<Mood>| -> Vec<&'a Elite> {
            all.iter()
                .copied()
                .filter(|e| !taken(&chosen, e) && mood.is_none_or(|m| mood_of(&e.chunk) == m))
                .collect()
        };
        let Some(pick) = best(rest(Some(want))).or_else(|| best(rest(None))) else {
            break;
        };
        chosen.push(pick);
    }
    chosen
}
