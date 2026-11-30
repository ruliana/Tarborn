//! Bot verification of realised chunks.
//!
//! Every ordered pair of sockets is a candidate route. The bots play it in
//! the full simulation with a stub outside each socket, built the way the
//! neighbouring chunk continues the opening (a corridor past a side
//! opening, a shaft and a room past a hole), so a route is proved from
//! where the player really comes in to where they really leave.
//!
//! A long route is planned leg by leg through waypoints the realiser knows
//! (each opening between cells, the landing past each pit), each leg
//! carrying on from the exact state the last one ended in. The legs join
//! into one tape that replays from the start, and that tape is what gets
//! scored: stripped, timed, and checked against enemy variations.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::Sim;

use crate::ChunkError;
use crate::chunk::Scores;
use crate::chunk::{Chunk, Route, Shape, Side, Socket};
use crate::grammar::{Derivation, Opening};
use crate::metrics::{Measured, Metrics, Timed, entropy};
use crate::planner::{Goal, Planner, enemy_use, vary_enemies};
use crate::realise::{RealiseParams, Realised};
use crate::tape::{Buttons, Tape, play_until};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/verify.ron");

/// Tunables for verification, from `assets/pcg/verify.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifyParams {
    pub stub_length: f32,
    pub stub_room: Vec2,
    pub stub_wall: f32,
    pub stub_floor: f32,
    pub stub_ceiling: f32,
    pub leg_iterations: usize,
    pub leg_budget: u64,
    pub leg_solutions: usize,
    pub waypoint_half: Vec2,
    pub all_pairs: bool,
    pub pass_target: f32,
    /// Extra search per metre between where a leg starts and its goal, on
    /// top of `leg_iterations` and `leg_budget`. Zero for generated chunks,
    /// whose legs are about a screen long; hand-made chunks may have legs
    /// of any length.
    #[serde(default)]
    pub leg_iterations_per_metre: f32,
    #[serde(default)]
    pub leg_ticks_per_metre: f32,
}

impl Default for VerifyParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/verify.ron is valid")
    }
}

impl VerifyParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// One route the bots tried.
#[derive(Clone, Debug)]
pub struct Tried {
    pub from: usize,
    pub to: usize,
    /// What the bots measured, if they got through.
    pub measured: Option<Measured>,
    /// The leg that failed, if any, and how close the search got.
    pub failed_leg: Option<(usize, f32)>,
    /// Ticks the pacifist bot (which never uses an enemy) takes, or `None`
    /// if it can't get through: then enemies are part of the way. Only
    /// measured on routes that passed.
    pub pacifist: Option<u64>,
}

impl Tried {
    /// The pacifist bot's result as stored on a route, once it passed.
    pub fn pacifist_measured(&self) -> Option<crate::chunk::Pacifist> {
        use crate::chunk::Pacifist;
        self.measured.as_ref()?;
        Some(match self.pacifist {
            Some(ticks) => Pacifist::Through {
                length: ticks as f32,
            },
            None => Pacifist::Blocked,
        })
    }

    pub fn passed(&self, pass_share: f32) -> bool {
        self.measured
            .as_ref()
            .is_some_and(|m| m.pass_rate >= pass_share)
    }
}

/// Plays realised chunks with the bots.
pub struct Verifier {
    pub params: VerifyParams,
    pub realise: RealiseParams,
    pub planner: Planner,
    pub metrics: Metrics,
}

/// Where a stub starts the blob, and the goal for leaving through it.
pub struct Stub {
    pub solids: Vec<Shape>,
    pub spawn: Vec2,
    pub exit: Goal,
}

impl Verifier {
    pub fn new(
        params: VerifyParams,
        realise: RealiseParams,
        planner: Planner,
        metrics: Metrics,
    ) -> Self {
        Self {
            params,
            realise,
            planner,
            metrics,
        }
    }

    fn pass_goal(&self, at: Vec2, half: Vec2) -> Goal {
        Goal {
            at,
            half,
            contact: false,
            max_speed: f32::INFINITY,
        }
    }

    /// The stub outside `socket`.
    fn stub(&self, socket: &Socket, bounds: (Vec2, Vec2)) -> Stub {
        let p = &self.params;
        let v = Vec2::new;
        let (min, max) = bounds;
        let half = socket.width * 0.5;
        let wall = p.stub_wall;
        let r = |a: Vec2, b: Vec2| Shape::Rect(a.min(b), a.max(b));
        match socket.side {
            Side::Left | Side::Right => {
                let (edge, out) = if socket.side == Side::Left {
                    (min.x, -1.0)
                } else {
                    (max.x, 1.0)
                };
                let far = edge + out * p.stub_length;
                let (lo, hi) = (socket.at - half, socket.at + half);
                Stub {
                    solids: vec![
                        r(v(edge, lo - wall), v(far + out * wall, lo)),
                        r(v(edge, hi), v(far + out * wall, hi + wall)),
                        r(v(far, lo - wall), v(far + out * wall, hi + wall)),
                    ],
                    spawn: v((edge + far) * 0.5, lo + 0.6),
                    exit: self.pass_goal(
                        v((edge + far) * 0.5 + out * 0.25, socket.at),
                        v(p.stub_length * 0.5 - 0.25, half),
                    ),
                }
            }
            Side::Bottom => {
                // The neighbour's ceiling, then its room below.
                let (a, b) = (socket.at - half, socket.at + half);
                let top = min.y - p.stub_ceiling;
                let floor = top - p.stub_room.y;
                let (ra, rb) = (
                    socket.at - p.stub_room.x * 0.5,
                    socket.at + p.stub_room.x * 0.5,
                );
                Stub {
                    solids: vec![
                        r(v(ra - wall, top), v(a, min.y)),
                        r(v(b, top), v(rb + wall, min.y)),
                        r(v(ra - wall, floor - wall), v(rb + wall, floor)),
                        r(v(ra - wall, floor), v(ra, top)),
                        r(v(rb, floor), v(rb + wall, top)),
                    ],
                    spawn: v(socket.at, floor + 0.6),
                    exit: self.pass_goal(
                        v(socket.at, (floor + top) * 0.5),
                        v(p.stub_room.x * 0.5 - 0.5, (top - floor) * 0.5),
                    ),
                }
            }
            Side::Top => {
                // The neighbour's floor with the hole through it, then its room.
                let (a, b) = (socket.at - half, socket.at + half);
                let floor = max.y + p.stub_floor;
                let ceiling = floor + p.stub_room.y;
                let (ra, rb) = (
                    socket.at - p.stub_room.x * 0.5,
                    socket.at + p.stub_room.x * 0.5,
                );
                Stub {
                    solids: vec![
                        r(v(ra - wall, max.y), v(a, floor)),
                        r(v(b, max.y), v(rb + wall, floor)),
                        r(v(ra - wall, ceiling), v(rb + wall, ceiling + wall)),
                        r(v(ra - wall, floor), v(ra, ceiling)),
                        r(v(rb, floor), v(rb + wall, ceiling)),
                    ],
                    spawn: v(b + 1.5, floor + 0.6),
                    exit: self.pass_goal(
                        v(socket.at, (floor + ceiling) * 0.5 + 0.25),
                        v(p.stub_room.x * 0.5 - 0.5, (ceiling - floor) * 0.5 - 0.25),
                    ),
                }
            }
        }
    }

    /// The chunk with every stub added, and each stub's spawn and exit goal.
    pub fn with_stubs(&self, chunk: &Chunk) -> (Chunk, Vec<Stub>) {
        let stubs: Vec<Stub> = chunk
            .sockets
            .iter()
            .map(|s| self.stub(s, chunk.bounds))
            .collect();
        let mut test = chunk.clone();
        for stub in &stubs {
            test.solids.extend(stub.solids.iter().cloned());
        }
        (test, stubs)
    }

    /// Waypoints from socket `from` to socket `to`: each opening between
    /// cells and the landing past each pit crossed, ending in the exit stub.
    fn waypoints(
        &self,
        d: &Derivation,
        r: &Realised,
        origin: &dyn Fn(usize) -> Vec2,
        from: usize,
        to: usize,
        exit: Goal,
    ) -> Vec<Goal> {
        let p = &self.realise;
        let half = self.params.waypoint_half;
        let path = d.path(from, to);
        let mut goals = Vec::new();
        let mut came_in = d.sockets[from].1;
        for (cell, out) in &path {
            let leave = out.unwrap_or(d.sockets[to].1);
            // A pit crossed from one side to the other at floor height.
            if let (Some((a, b)), Opening::Low(si), Opening::Low(so)) =
                (r.pits[*cell], came_in, leave)
                && si != so
            {
                let o = origin(*cell);
                let y = o.y + p.floor_low + 1.0;
                let x = if so == Side::Right {
                    b + p.landing * 0.5
                } else {
                    a - p.landing * 0.5
                };
                goals.push(self.pass_goal(Vec2::new(x, y), Vec2::new(p.landing * 0.5, 1.0)));
            }
            if let Some(op) = out {
                let point = origin(*cell) + p.opening_point(*op);
                goals.push(self.pass_goal(point, half));
                came_in = op.opposite();
            }
        }
        goals.push(exit);
        goals
    }

    /// Plays every candidate route of a realised chunk.
    pub fn verify(
        &self,
        d: &Derivation,
        r: &Realised,
        origin: &dyn Fn(usize) -> Vec2,
    ) -> Vec<Tried> {
        let chunk = &r.chunk;
        let (test, stubs) = self.with_stubs(chunk);
        let n = chunk.sockets.len();
        let mut pairs = Vec::new();
        for from in 0..n {
            for to in 0..n {
                if from != to && (self.params.all_pairs || from == 0) {
                    pairs.push((from, to));
                }
            }
        }
        pairs
            .into_iter()
            .map(|(from, to)| {
                let start = self.planner.settle(&test.sim_at(stubs[from].spawn));
                let goals = self.waypoints(d, r, origin, from, to, stubs[to].exit);
                let mut tried = self.route(&start, &goals, from, to);
                if tried.passed(self.planner.params.pass_share) {
                    tried.pacifist = self.pacifist(&start, &goals);
                }
                tried
            })
            .collect()
    }

    /// Plans leg by leg through `goals`, then scores the joined tape. Each
    /// leg keeps the easiest of the solutions found for it, stripped to the
    /// inputs it needs and timed against reaching its own waypoint, so one
    /// bot quirk far down the route doesn't count as strict timing here. A
    /// route passes on an enemy variation if the tape still works there or
    /// the bots find another way through it.
    pub fn route(&self, start: &Sim, goals: &[Goal], from: usize, to: usize) -> Tried {
        let failed = |leg| Tried {
            from,
            to,
            measured: None,
            failed_leg: Some(leg),
            pacifist: None,
        };
        let (tape, end, windows) = match self.legs(start, goals, true, false) {
            Ok(t) => t,
            Err(leg) => return failed(leg),
        };
        let exit = *goals.last().expect("a route has an exit goal");
        // The joined tape, replayed from the start, is the solution.
        let mut replay = start.clone();
        let run = play_until(&mut replay, &tape, end + 1, &self.planner.beats, |s| {
            exit.reached(s)
        });
        if !exit.reached(&replay) {
            return failed((goals.len(), exit.distance(&replay)));
        }
        let p = &self.planner.params;
        let seeds = p.enemy_seeds.max(1);
        let mut passed = 0;
        for seed in 0..seeds {
            let mut varied = start.clone();
            vary_enemies(&mut varied, seed, p.enemy_jitter);
            let mut again = varied.clone();
            let ticks = run.ticks + p.replay_slack;
            play_until(&mut again, &tape, ticks, &self.planner.beats, |s| {
                exit.reached(s)
            });
            if exit.reached(&again) || self.legs(&varied, goals, false, false).is_ok() {
                passed += 1;
            }
        }
        let beats: Vec<_> = run.beats.iter().map(|b| b.kind).collect();
        let difficulty = self.metrics.difficulty(&windows);
        let timed = Timed {
            tape,
            ticks: run.ticks,
            beats: beats.clone(),
            windows,
            difficulty,
        };
        let measured = Measured {
            goal: exit.at,
            scores: Scores {
                diversity: entropy(beats.iter().copied()),
                complexity: beats.len() as f32,
                difficulty,
                novelty: 0.0,
                length: run.ticks as f32,
            },
            easiest: timed.clone(),
            timed: vec![timed],
            pass_rate: passed as f32 / seeds as f32,
        };
        Tried {
            from,
            to,
            measured: Some(measured),
            failed_leg: None,
            pacifist: None,
        }
    }

    /// The pacifist bot on the same route: the ticks it takes, if it gets
    /// through on enough enemy variations (the planner's `pass_share`)
    /// without ever using an enemy.
    pub fn pacifist(&self, start: &Sim, goals: &[Goal]) -> Option<u64> {
        let exit = *goals.last()?;
        // Picked like the route's own tape (the easiest way, timed), so
        // the two lengths compare like with like.
        let (tape, end, _) = self.legs(start, goals, true, true).ok()?;
        let beats = &self.planner.beats;
        // A replay counts only if it reaches the exit without using an enemy.
        let clean = |sim: &mut Sim, ticks: u64| -> Option<u64> {
            let mut stood = false;
            let run = play_until(sim, &tape, ticks, beats, |s| {
                stood |= s.on_enemy();
                exit.reached(s)
            });
            let used = stood || run.events.iter().any(|(_, e)| enemy_use(e));
            (!used && exit.reached(sim)).then_some(run.ticks)
        };
        let ticks = clean(&mut start.clone(), end + 1)?;
        let p = &self.planner.params;
        let seeds = p.enemy_seeds.max(1);
        let passed = (0..seeds)
            .filter(|&seed| {
                let mut varied = start.clone();
                vary_enemies(&mut varied, seed, p.enemy_jitter);
                clean(&mut varied.clone(), ticks + p.replay_slack).is_some()
                    || self.legs(&varied, goals, false, true).is_ok()
            })
            .count();
        (passed as f32 / seeds as f32 >= p.pass_share).then_some(ticks)
    }

    /// One tape through every goal in turn, each leg planned from exactly
    /// where the last one ended: the tape, the tick it ends, and (when
    /// `time` is set) the window of every input it needs. A `pacifist`
    /// never uses an enemy. On failure, the leg that failed and how close
    /// its search got.
    #[allow(clippy::type_complexity)]
    fn legs(
        &self,
        start: &Sim,
        goals: &[Goal],
        time: bool,
        pacifist: bool,
    ) -> Result<(Tape, u64, Vec<f32>), (usize, f32)> {
        let solutions = if time {
            self.params.leg_solutions.max(1)
        } else {
            1
        };
        let mut sim = start.clone();
        let mut tape = Tape::new();
        let mut windows = Vec::new();
        let mut offset = 0u64;
        let mut last = Buttons::NONE;
        for (i, goal) in goals.iter().enumerate() {
            if goal.reached(&sim) {
                continue;
            }
            let mut legs = self.planner.params.clone();
            let metres = (goal.at - sim.blob.center()).length();
            legs.iterations = self.params.leg_iterations
                + (metres * self.params.leg_iterations_per_metre) as usize;
            legs.tick_budget =
                self.params.leg_budget + (metres * self.params.leg_ticks_per_metre) as u64;
            legs.solutions = solutions;
            let leg_planner =
                Planner::new(legs, self.planner.beats.clone()).with_pacifist(pacifist);
            let plan = leg_planner.search(&sim, *goal, last);
            if plan.solutions.is_empty() {
                return Err((i, plan.closest));
            }
            // The easiest solution, stripped; untimed, the quickest.
            let (leg, ticks) = if time {
                let best = plan
                    .solutions
                    .iter()
                    .filter_map(|s| self.metrics.time_after(&sim, *goal, s, last))
                    .min_by(|a, b| {
                        a.difficulty
                            .total_cmp(&b.difficulty)
                            .then(a.ticks.cmp(&b.ticks))
                    });
                let Some(best) = best else {
                    return Err((i, 0.0));
                };
                windows.extend_from_slice(&best.windows);
                (best.tape, best.ticks)
            } else {
                let best = &plan.solutions[0];
                (best.tape.clone(), best.ticks)
            };
            // Before its first change a leg holds nothing, whatever the
            // last leg held: the joined tape has to say so.
            tape.set(offset, leg.buttons_at(0));
            for c in &leg.changes {
                tape.set(offset + c.tick, c.buttons);
            }
            for t in 0..ticks {
                let now = leg.buttons_at(t);
                sim.step(crate::tape::intent(now, last));
                last = now;
            }
            offset += ticks;
        }
        Ok((tape, offset, windows))
    }

    /// The routes that passed, as stored in a chunk.
    pub fn routes(&self, tried: &[Tried]) -> Vec<Route> {
        tried
            .iter()
            .filter(|t| t.passed(self.planner.params.pass_share))
            .map(|t| Route {
                from: t.from,
                to: t.to,
                scores: t.measured.as_ref().map(|m| m.scores),
                band: None,
                shortcut: false,
                pacifist: t.pacifist_measured(),
                sticky: t.measured.as_ref().is_some_and(|m| {
                    m.easiest.beats.iter().any(|k| {
                        matches!(
                            k,
                            crate::beats::BeatKind::StickWall
                                | crate::beats::BeatKind::StickCeiling
                        )
                    })
                }),
            })
            .collect()
    }
}
