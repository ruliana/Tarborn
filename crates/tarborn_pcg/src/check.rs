//! Checking a hand-made chunk with the generator's own bots and scores.
//!
//! The offline generator proves a chunk from its grammar derivation, which
//! names every opening the way passes through. A chunk made by hand has no
//! derivation, so the checker plays each route from socket to socket
//! (through the author's checkpoints, if any) with exactly the same
//! verifier, metrics and pacifist bot, and reports per route what the
//! generator would have stored. Routes are checked one at a time, so an
//! editor can spread the work over frames or threads, and a passed route
//! keeps the tape the bot played, to replay live.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::Sim;

use crate::chunk::{Chunk, ChunkError, ChunkParams, Pacifist, Route, Scores};
use crate::metrics::Measured;
use crate::planner::Goal;
use crate::tape::Tape;
use crate::verify::{Stub, Tried, Verifier};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/check.ron");

/// Tunables for checking, from `assets/pcg/check.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckParams {
    pub leg_iterations_per_metre: f32,
    pub leg_ticks_per_metre: f32,
    pub combat_min_saves: f32,
    pub band_limits: Vec<f32>,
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

    /// The difficulty band for a difficulty score.
    pub fn band_of(&self, difficulty: f32) -> usize {
        self.band_limits
            .iter()
            .position(|&limit| difficulty <= limit)
            .unwrap_or(self.band_limits.len().saturating_sub(1))
    }
}

/// A chunk ready to be played route by route: the chunk with a stub outside
/// every socket, the way its neighbours continue the openings.
pub struct Prepared {
    pub chunk: Chunk,
    /// The chunk and the stubs, as the bots play it.
    pub test: Chunk,
    stubs: Vec<Stub>,
}

impl Prepared {
    /// Where the blob starts when coming in through socket `from`.
    pub fn spawn(&self, from: usize) -> Vec2 {
        self.stubs[from].spawn
    }

    /// Every ordered pair of sockets that gets checked.
    pub fn pairs(&self, all_pairs: bool) -> Vec<(usize, usize)> {
        let n = self.chunk.sockets.len();
        (0..n)
            .flat_map(|from| (0..n).map(move |to| (from, to)))
            .filter(|&(from, to)| from != to && (all_pairs || from == 0))
            .collect()
    }
}

/// What the check found on one route.
#[derive(Clone, Debug)]
pub struct RouteCheck {
    pub from: usize,
    pub to: usize,
    pub result: RouteResult,
}

#[derive(Clone, Debug)]
pub enum RouteResult {
    /// The bots got through.
    Passed(Box<Proof>),
    /// They didn't: the leg that failed (0 is the first) and how close
    /// the search got to its goal, in metres.
    Failed { leg: usize, closest: f32 },
}

/// A route the bots proved passable, with its scores.
#[derive(Clone, Debug)]
pub struct Proof {
    pub scores: Scores,
    pub band: usize,
    /// Its easiest way sticks to a wall or ceiling.
    pub sticky: bool,
    pub pacifist: Pacifist,
    /// Whether going through enemies is at least `combat_min_saves` ticks
    /// quicker than avoiding them (or the only way).
    pub combat_wins: bool,
    /// Share of enemy variations the route held on.
    pub pass_rate: f32,
    /// The tape the bot played, from the spawn of [`Checker::start`].
    pub tape: Tape,
    pub measured: Measured,
}

impl RouteCheck {
    pub fn passed(&self) -> bool {
        matches!(self.result, RouteResult::Passed(_))
    }
}

/// The result of checking a whole chunk.
#[derive(Clone, Debug)]
pub struct Check {
    /// Everything wrong with the chunk's own data (empty when it is valid).
    pub problems: Vec<String>,
    pub routes: Vec<RouteCheck>,
}

impl Check {
    /// A chunk is proven when its data is valid and every route the author
    /// declared (or, with none declared, every route from the first
    /// socket) got through.
    pub fn proven(&self) -> bool {
        self.problems.is_empty()
            && !self.routes.is_empty()
            && self.routes.iter().all(|r| r.passed())
    }
}

/// Checks hand-made chunks.
pub struct Checker {
    pub params: CheckParams,
    pub chunk_params: ChunkParams,
    pub verifier: Verifier,
    /// Beat n-grams of routes elsewhere (the library), for novelty. Empty
    /// compares a chunk's routes only with each other.
    pub corpus: Vec<std::collections::BTreeSet<Vec<crate::beats::BeatKind>>>,
}

impl Checker {
    /// `verifier` keeps the generator's parameters; the leg growth the
    /// check needs is added to them.
    pub fn new(params: CheckParams, chunk_params: ChunkParams, mut verifier: Verifier) -> Self {
        verifier.params.leg_iterations_per_metre = params.leg_iterations_per_metre;
        verifier.params.leg_ticks_per_metre = params.leg_ticks_per_metre;
        Self {
            params,
            chunk_params,
            verifier,
            corpus: Vec::new(),
        }
    }

    /// Validates the chunk's data and adds the stubs. `Err` lists what is
    /// wrong with the data; nothing can be played until that is fixed.
    pub fn prepare(&self, chunk: &Chunk) -> Result<Prepared, Vec<String>> {
        if let Err(e) = chunk.validate(&self.chunk_params) {
            return Err(match e {
                ChunkError::Invalid(problems) => problems,
                other => vec![other.to_string()],
            });
        }
        if chunk.sockets.len() < 2 {
            return Err(vec![
                "a chunk needs at least two sockets to have a route".to_string(),
            ]);
        }
        let (test, stubs) = self.verifier.with_stubs(chunk);
        Ok(Prepared {
            chunk: chunk.clone(),
            test,
            stubs,
        })
    }

    /// The simulation a route starts from: the blob settled at the stub.
    pub fn start(&self, prepared: &Prepared, from: usize) -> Sim {
        self.verifier
            .planner
            .settle(&prepared.test.sim_at(prepared.spawn(from)))
    }

    /// The goals along a route: the author's checkpoints, then the exit.
    fn goals(&self, prepared: &Prepared, from: usize, to: usize) -> Vec<Goal> {
        let half = self.verifier.params.waypoint_half;
        let mut goals: Vec<Goal> = prepared
            .chunk
            .via
            .iter()
            .filter(|v| v.from == from && v.to == to)
            .map(|v| Goal {
                at: v.at,
                half,
                contact: false,
                max_speed: f32::INFINITY,
            })
            .collect();
        goals.push(prepared.stubs[to].exit);
        goals
    }

    /// Plays one route. Slow (seconds): run it off the main thread.
    pub fn check_route(&self, prepared: &Prepared, from: usize, to: usize) -> RouteCheck {
        let start = self.start(prepared, from);
        let goals = self.goals(prepared, from, to);
        let mut tried = self.verifier.route(&start, &goals, from, to);
        let pass = self.verifier.planner.params.pass_share;
        if tried.passed(pass) {
            tried.pacifist = self.verifier.pacifist(&start, &goals);
        }
        self.result(tried)
    }

    fn result(&self, tried: Tried) -> RouteCheck {
        let pass = self.verifier.planner.params.pass_share;
        let (from, to) = (tried.from, tried.to);
        let result = match (&tried.measured, tried.passed(pass)) {
            (Some(m), true) => {
                let pacifist = tried.pacifist_measured().unwrap_or(Pacifist::Blocked);
                let route = Route {
                    from,
                    to,
                    scores: Some(m.scores),
                    band: None,
                    shortcut: false,
                    sticky: false,
                    pacifist: Some(pacifist),
                };
                RouteResult::Passed(Box::new(Proof {
                    scores: m.scores,
                    band: self.params.band_of(m.scores.difficulty),
                    sticky: m.easiest.beats.iter().any(|k| {
                        matches!(
                            k,
                            crate::beats::BeatKind::StickWall
                                | crate::beats::BeatKind::StickCeiling
                        )
                    }),
                    pacifist,
                    combat_wins: route.combat_wins(self.params.combat_min_saves),
                    pass_rate: m.pass_rate,
                    tape: m.easiest.tape.clone(),
                    measured: m.clone(),
                }))
            }
            _ => {
                let (leg, closest) = tried.failed_leg.unwrap_or((0, f32::INFINITY));
                RouteResult::Failed { leg, closest }
            }
        };
        RouteCheck { from, to, result }
    }

    /// Fills each passed route's novelty: against the corpus and the chunk's
    /// other routes.
    pub fn fill_novelty(&self, routes: &mut [RouteCheck]) {
        let mp = &self.verifier.metrics.params;
        let mut measured: Vec<&mut Measured> = routes
            .iter_mut()
            .filter_map(|r| match &mut r.result {
                RouteResult::Passed(p) => Some(&mut p.measured),
                _ => None,
            })
            .collect();
        let own: Vec<_> = measured.iter().map(|m| m.ngrams(mp.ngram)).collect();
        for (i, m) in measured.iter_mut().enumerate() {
            let mut others: Vec<_> = self.corpus.clone();
            others.extend(
                own.iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, g)| g.clone()),
            );
            m.scores.novelty = crate::metrics::novelty(&own[i], &others, mp.nearest);
        }
        for r in routes.iter_mut() {
            if let RouteResult::Passed(p) = &mut r.result {
                p.scores = p.measured.scores;
            }
        }
    }

    /// Checks every route, one after another.
    pub fn check(&self, chunk: &Chunk, all_pairs: bool) -> Check {
        let prepared = match self.prepare(chunk) {
            Ok(p) => p,
            Err(problems) => {
                return Check {
                    problems,
                    routes: Vec::new(),
                };
            }
        };
        let mut routes: Vec<RouteCheck> = prepared
            .pairs(all_pairs)
            .into_iter()
            .map(|(from, to)| self.check_route(&prepared, from, to))
            .collect();
        self.fill_novelty(&mut routes);
        Check {
            problems: Vec::new(),
            routes,
        }
    }

    /// `chunk` with the routes the bots passed stored on it, as the
    /// generator stores them.
    pub fn with_routes(&self, chunk: &Chunk, check: &Check) -> Chunk {
        let mut out = chunk.clone();
        out.routes = check
            .routes
            .iter()
            .filter_map(|r| match &r.result {
                RouteResult::Passed(p) => Some(Route {
                    from: r.from,
                    to: r.to,
                    scores: Some(p.scores),
                    band: Some(p.band),
                    shortcut: false,
                    sticky: p.sticky,
                    pacifist: Some(p.pacifist),
                }),
                _ => None,
            })
            .collect();
        out
    }
}
