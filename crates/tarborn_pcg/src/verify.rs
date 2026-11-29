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
use crate::chunk::{Chunk, Route, Shape, Side, Socket};
use crate::grammar::{Derivation, Opening};
use crate::metrics::{Measured, Metrics};
use crate::planner::{Goal, Plan, Planner, Solution, vary_enemies};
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
    pub waypoint_half: Vec2,
    pub all_pairs: bool,
    pub pass_target: f32,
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
}

impl Tried {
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
struct Stub {
    solids: Vec<Shape>,
    spawn: Vec2,
    exit: Goal,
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
    fn with_stubs(&self, chunk: &Chunk) -> (Chunk, Vec<Stub>) {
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
                self.route(&start, &goals, from, to)
            })
            .collect()
    }

    /// Plans leg by leg through `goals`, then scores the joined tape. A
    /// route passes on an enemy variation if the tape still works there or
    /// the bots find another way through it.
    pub fn route(&self, start: &Sim, goals: &[Goal], from: usize, to: usize) -> Tried {
        let failed = |leg| Tried {
            from,
            to,
            measured: None,
            failed_leg: Some(leg),
        };
        let (tape, _) = match self.legs(start, goals) {
            Ok(t) => t,
            Err(leg) => return failed(leg),
        };
        let exit = *goals.last().expect("a route has an exit goal");
        let ticks = tape.last_tick() + self.planner.params.replay_slack;
        // The joined tape, replayed from the start, is the solution.
        let mut replay = start.clone();
        let run = play_until(&mut replay, &tape, ticks, &self.planner.beats, |s| {
            exit.reached(s)
        });
        if !exit.reached(&replay) {
            return failed((goals.len(), exit.distance(&replay)));
        }
        let mut solution = Solution {
            tape,
            ticks: run.ticks,
            beats: run.beats,
            pass_rate: 0.0,
        };
        let p = &self.planner.params;
        let seeds = p.enemy_seeds.max(1);
        let mut passed = 0;
        for seed in 0..seeds {
            let mut varied = start.clone();
            vary_enemies(&mut varied, seed, p.enemy_jitter);
            let mut replay = varied.clone();
            let ticks = solution.ticks + p.replay_slack;
            play_until(
                &mut replay,
                &solution.tape,
                ticks,
                &self.planner.beats,
                |s| exit.reached(s),
            );
            if exit.reached(&replay) || self.legs(&varied, goals).is_ok() {
                passed += 1;
            }
        }
        solution.pass_rate = passed as f32 / seeds as f32;
        let plan = Plan {
            solutions: vec![solution],
            ..Plan::default()
        };
        Tried {
            from,
            to,
            measured: self.metrics.measure(start, exit, &plan),
            failed_leg: None,
        }
    }

    /// One tape through every goal in turn, each leg planned from exactly
    /// where the last one ended; with the tick it ends. On failure, the
    /// leg that failed and how close its search got.
    fn legs(&self, start: &Sim, goals: &[Goal]) -> Result<(Tape, u64), (usize, f32)> {
        let mut legs = self.planner.params.clone();
        legs.iterations = self.params.leg_iterations;
        legs.tick_budget = self.params.leg_budget;
        legs.solutions = 1;
        let leg_planner = Planner::new(legs, self.planner.beats.clone());
        let mut sim = start.clone();
        let mut tape = Tape::new();
        let mut offset = 0u64;
        let mut last = Buttons::NONE;
        for (i, goal) in goals.iter().enumerate() {
            if goal.reached(&sim) {
                continue;
            }
            let plan = leg_planner.search(&sim, *goal, last);
            let Some(best) = plan.quickest() else {
                return Err((i, plan.closest));
            };
            for c in &best.tape.changes {
                tape.set(offset + c.tick, c.buttons);
            }
            for t in 0..best.ticks {
                let now = best.tape.buttons_at(t);
                sim.step(crate::tape::intent(now, last));
                last = now;
            }
            offset += best.ticks;
        }
        Ok((tape, offset))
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
            })
            .collect()
    }
}
