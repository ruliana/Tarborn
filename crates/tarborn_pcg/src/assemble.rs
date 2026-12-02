//! Runtime assembly: builds a whole stage from the chunk library, fresh for
//! every run seed, in well under a second and without running any bot.
//!
//! Chunks are placed on the grid of screens. Each placement joins one of
//! the stage's open sockets to a matching socket of a library chunk; any of
//! its other sockets that lines up with another open socket joins too,
//! closing a loop, so paths branch and rejoin. Sockets left over are
//! sealed, except the exit, which is the open socket farthest along. The
//! stage is then a directed graph of the bots' routes, and is checked
//! against the stage file's rules; a stage that breaks rules is retried
//! with the next seed, keeping the best found.
//!
//! The finished stage is one piece of geometry: every chunk's solids are
//! rasterised into one grid and merged again, so nothing marks where one
//! chunk ends and the next begins, and the camera follows freely across it.

use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::chunk::{Chunk, Coat, EnemySlot, Meta, Pacifist, Route, Shape, Side, Socket};
use crate::realise::{Raster, RealiseParams, Rect};
use crate::{ChunkError, Rng};

mod embed;
pub use embed::failures as embed_failures;

/// A stage file, `assets/stages/<stage>.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageParams {
    pub name: String,
    pub grammar: String,
    pub set: String,
    pub chunks: (usize, usize),
    pub max_repeats: usize,
    pub step_budget: usize,
    pub retries: usize,
    pub max_tries: usize,
    pub branch_weight: f32,
    pub rejoin_weight: f32,
    pub hard_weight: f32,
    pub max_easy_band: usize,
    pub min_paths: usize,
    pub min_loops: usize,
    pub harder_margin: f32,
    pub rising: bool,
    pub min_sticky: usize,
    pub min_shortcuts: usize,
    pub path_limit: usize,
    pub spawn_inset: f32,
    pub exit_pocket: f32,
    pub fight_signs: FightSigns,
    pub fight_shortcut: FightShortcut,
    /// The mission grammar the mission-graph builder writes plans from; the
    /// random-growth builder ignores it.
    #[serde(default)]
    pub mission: Option<crate::mission::MissionGrammar>,
    /// How stages are built.
    #[serde(default)]
    pub builder: Builder,
}

/// How a stage is put together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Builder {
    /// Random growth from open doors, then the rules are checked.
    #[default]
    Random,
    /// A mission graph is written first, then embedded: chains of library
    /// chunks, loops closed with connectors.
    Mission,
}

/// The way through enemies is the short way, counted in chunks: the
/// pacifist's way round (never using an enemy) crosses many more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FightShortcut {
    /// The fewest chunks the fighting way must save over the pacifist's;
    /// 0 turns the rule off.
    pub min_chunks_saved: usize,
    /// The fighting way crosses at most this share of the pacifist's chunks.
    pub max_share: f32,
    /// Weight multiplier for placing a chunk whose route on is fight-only
    /// (the pacifist bot is blocked there): gates for the short way.
    pub gate_weight: f32,
    /// A chunk that walls the pacifist off at a door it reaches is placed
    /// only while it reaches at least this many other open doors.
    pub pacifist_doors: usize,
    /// Share of placements made at a door the pacifist reaches, so its
    /// (long) way out keeps growing.
    pub spine_share: f32,
}

impl FightShortcut {
    /// Whether `fight` chunks against the pacifist's `pacifist` meets it.
    pub fn met(&self, fight: usize, pacifist: usize) -> bool {
        self.min_chunks_saved == 0
            || (pacifist >= fight + self.min_chunks_saved
                && fight as f32 <= pacifist as f32 * self.max_share)
    }
}

/// Where the way through enemies is the quick one, a sign says so.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FightSigns {
    /// A route gets a sign when fighting saves at least this many ticks
    /// over the pacifist bot (or the pacifist can't get through at all).
    pub min_saves: f32,
    /// Only where the player chooses: a socket with two ways on or more.
    pub forks_only: bool,
    /// How far inside the socket the sign stands, past its reward slot (the
    /// point just inside each socket).
    pub inset: f32,
    /// How far below the reward slot the sign looks for floor to stand on.
    pub max_drop: f32,
}

/// A sign at the start of a route where fighting through is quicker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sign {
    /// Its foot, on the floor.
    pub at: Vec2,
    /// Unit vector from the sign toward where the route leaves.
    pub points: Vec2,
}

impl StageParams {
    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        Self::from_ron(&text)
    }
}

/// A chunk placed in the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Index into the library.
    pub chunk: usize,
    /// Its lower-left cell on the grid of screens.
    pub cell: (i32, i32),
}

/// What became of a placed chunk's socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    /// Leads to free space; sealed if nothing is placed there.
    Open,
    /// Joined to (placed chunk, socket).
    Joined(usize, usize),
    Sealed,
    Entrance,
    Exit,
}

/// How the stage met its rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageReport {
    pub seed: u64,
    /// The seed the kept stage came from (the run seed plus retries).
    pub built_from: u64,
    pub chunks: usize,
    pub paths: usize,
    pub loops: usize,
    pub easy_band: usize,
    pub sticky: usize,
    pub shortcuts: usize,
    /// Chunks crossed by the shortest way, and by the shortest way that
    /// never needs an enemy (`None`: there is none).
    pub fight_chunks: usize,
    pub pacifist_chunks: Option<usize>,
    /// The rules it breaks; empty for a stage that meets them all.
    pub broken: Vec<String>,
}

/// A finished stage.
#[derive(Clone, Debug)]
pub struct Stage {
    /// The whole stage as one chunk: solids, hazards, enemies, portals,
    /// pickups, and where the blob starts. It has no sockets: the entrance
    /// is sealed and the exit is below.
    pub chunk: Chunk,
    /// The ways out: reaching any ends the stage. The first is the far
    /// exit at the end of the easy way; a second, when there is one, is the
    /// near exit the short fighting way leads to.
    pub exits: Vec<StageExit>,
    /// Which library chunk went where (id, lower-left corner).
    pub placed: Vec<(String, Vec2)>,
    /// Signs where fighting through is the quick way.
    pub signs: Vec<Sign>,
    pub report: StageReport,
}

/// A way out of a stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageExit {
    /// The exit region (centre, half size): reaching it ends the stage.
    pub region: (Vec2, Vec2),
    /// Unit vector out of the stage through the exit.
    pub outward: Vec2,
}

/// One state of the search.
#[derive(Clone, Debug, Default)]
struct Build {
    placed: Vec<Placed>,
    doors: Vec<Vec<Door>>,
    taken: BTreeMap<(i32, i32), usize>,
    uses: BTreeMap<usize, usize>,
    joins: usize,
}

/// A route in the stage graph.
#[derive(Clone, Copy, Debug)]
struct Edge {
    to: usize,
    placed: usize,
    route: Route,
}

/// Builds stages from a library.
pub struct Assembler<'a> {
    pub library: &'a [Chunk],
    pub stage: &'a StageParams,
    pub realise: &'a RealiseParams,
}

fn opposite(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
        Side::Top => Side::Bottom,
        Side::Bottom => Side::Top,
    }
}

impl<'a> Assembler<'a> {
    fn module(&self) -> Vec2 {
        self.realise.module
    }

    /// A chunk's size in cells.
    fn cells(&self, chunk: &Chunk) -> (i32, i32) {
        let size = (chunk.bounds.1 - chunk.bounds.0) / self.module();
        (size.x.round() as i32, size.y.round() as i32)
    }

    fn origin(&self, cell: (i32, i32)) -> Vec2 {
        Vec2::new(cell.0 as f32, cell.1 as f32) * self.module()
    }

    /// The cell just outside a socket of a chunk placed at `cell`.
    fn outside(&self, chunk: &Chunk, cell: (i32, i32), s: &Socket) -> (i32, i32) {
        let m = self.module();
        let (w, h) = self.cells(chunk);
        let local = s.at
            - match s.side {
                Side::Left | Side::Right => chunk.bounds.0.y,
                _ => chunk.bounds.0.x,
            };
        match s.side {
            Side::Left => (cell.0 - 1, cell.1 + (local / m.y).floor() as i32),
            Side::Right => (cell.0 + w, cell.1 + (local / m.y).floor() as i32),
            Side::Bottom => (cell.0 + (local / m.x).floor() as i32, cell.1 - 1),
            Side::Top => (cell.0 + (local / m.x).floor() as i32, cell.1 + h),
        }
    }

    /// Where a socket sits in the world, as (side, position along its edge,
    /// position of the edge), in grid steps so equality is exact.
    fn door_key(&self, chunk: &Chunk, cell: (i32, i32), s: &Socket) -> (Side, i64, i64) {
        let g = self.realise.grid;
        let o = self.origin(cell) - chunk.bounds.0;
        let size = chunk.bounds.1 - chunk.bounds.0;
        let q = |v: f32| (v / g).round() as i64;
        let base = self.origin(cell);
        match s.side {
            Side::Left => (s.side, q(o.y + s.at), q(base.x)),
            Side::Right => (s.side, q(o.y + s.at), q(base.x + size.x)),
            Side::Bottom => (s.side, q(o.x + s.at), q(base.y)),
            Side::Top => (s.side, q(o.x + s.at), q(base.y + size.y)),
        }
    }

    /// Socket `t` of `chunk` lined up with socket `s` of `other` placed at
    /// `at`: the cell `chunk` goes in, if the positions agree.
    fn line_up(
        &self,
        other: &Chunk,
        at: (i32, i32),
        s: &Socket,
        chunk: &Chunk,
        t: &Socket,
    ) -> Option<(i32, i32)> {
        if t.side != opposite(s.side) || (t.width - s.width).abs() > 1e-3 {
            return None;
        }
        let m = self.module();
        let (ow, oh) = self.cells(other);
        let (w, h) = self.cells(chunk);
        let g = self.realise.grid;
        // Positions along the shared edge, in metres from the cell origin.
        let s_along = s.at
            - match s.side {
                Side::Left | Side::Right => other.bounds.0.y,
                _ => other.bounds.0.x,
            };
        let t_along = t.at
            - match t.side {
                Side::Left | Side::Right => chunk.bounds.0.y,
                _ => chunk.bounds.0.x,
            };
        let (span, along) = match s.side {
            Side::Left | Side::Right => (m.y, at.1),
            _ => (m.x, at.0),
        };
        let diff = s_along - t_along;
        let cells = (diff / span).round();
        if (diff - cells * span).abs() > g * 0.5 {
            return None;
        }
        let shift = along + cells as i32;
        Some(match s.side {
            Side::Right => (at.0 + ow, shift),
            Side::Left => (at.0 - w, shift),
            Side::Top => (shift, at.1 + oh),
            Side::Bottom => (shift, at.1 - h),
        })
    }

    fn routes_from(chunk: &Chunk, socket: usize) -> bool {
        chunk.routes.iter().any(|r| r.from == socket)
    }

    /// Builds the stage for `seed`: retries seeds until one meets every
    /// rule, keeping the best found.
    pub fn build(&self, seed: u64) -> Option<Stage> {
        let mission = self.stage.builder == Builder::Mission;
        let mut best: Option<(Stage, usize)> = None;
        let p = self.stage;
        for k in 0..p.max_tries.max(p.retries).max(1) as u64 {
            // Past `retries`, keep going only until any stage is found: a
            // run must always get a level.
            if k >= p.retries as u64 && best.is_some() {
                break;
            }
            let s = seed.wrapping_add(k.wrapping_mul(0x9e37_79b9));
            let attempt = if mission {
                self.embed(s)
            } else {
                self.attempt(s)
            };
            let Some(mut stage) = attempt else {
                continue;
            };
            stage.report.seed = seed;
            stage.report.built_from = s;
            let broken = stage.report.broken.len();
            let better = best.as_ref().is_none_or(|(b, n)| {
                broken < *n || (broken == *n && stage.report.paths > b.report.paths)
            });
            if better {
                best = Some((stage, broken));
            }
            if broken == 0 {
                break;
            }
        }
        best.map(|(s, _)| s)
    }

    /// One try at a stage from one seed.
    fn attempt(&self, seed: u64) -> Option<Stage> {
        let lib = self.library;
        let p = self.stage;
        let rng = &mut Rng::new(seed);
        if lib.is_empty() {
            return None;
        }
        // The first chunk, entered from a side socket.
        let starts: Vec<(usize, usize)> = lib
            .iter()
            .enumerate()
            .flat_map(|(i, c)| {
                c.sockets
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| matches!(s.side, Side::Left | Side::Right))
                    .filter(move |(j, _)| Self::routes_from(c, *j))
                    .map(move |(j, _)| (i, j))
            })
            .collect();
        if starts.is_empty() {
            return None;
        }
        // The pacifist must be able to leave the first chunk: start where
        // some way on doesn't need enemies, whenever the library has one.
        let open_start =
            |&(i, j): &(usize, usize)| lib[i].routes.iter().any(|r| r.from == j && !fight_only(r));
        let starts: Vec<(usize, usize)> = if starts.iter().any(open_start) {
            starts.into_iter().filter(open_start).collect()
        } else {
            starts
        };
        let (first, entrance) = starts[rng.below(starts.len())];
        let mut b = Build::default();
        self.place(&mut b, first, (0, 0));
        b.doors[0][entrance] = Door::Entrance;
        let target = p.chunks.0 + rng.below(p.chunks.1.saturating_sub(p.chunks.0) + 1);

        let mut steps = 0;
        while b.placed.len() < target && steps < p.step_budget {
            let open = self.open_doors(&b);
            if open.is_empty() {
                break;
            }
            // The pacifist's way out is the long way, so it must keep
            // growing: this share of the time, grow from a door it reaches.
            let (nodes, edges, node_of) = self.graph(&b);
            let from = node_of[&(0, entrance)];
            let pacifist = hops(&edges, nodes, from, |e| !fight_only(&e.route));
            let reached: Vec<(usize, usize)> = open
                .iter()
                .copied()
                .filter(|d| pacifist[node_of[d]].is_some())
                .collect();
            let (pi, si) = if !reached.is_empty() && rng.unit() < p.fight_shortcut.spine_share {
                reached[rng.below(reached.len())]
            } else {
                open[rng.below(open.len())]
            };
            let other = &lib[b.placed[pi].chunk];
            let at = b.placed[pi].cell;
            let s = other.sockets[si];
            // Whether the easy way reaches this door: then a chunk with no
            // easy way on from it would cut the easy way off here.
            // And whether walling the pacifist off at this door would leave
            // it too few open doors to get on by: then a chunk that walls it
            // off here is never placed.
            let (easy_here, pacifist_short) = {
                let easy = easiest(&edges, nodes, from)[node_of[&(pi, si)]]
                    .is_some_and(|band| band <= p.max_easy_band);
                let elsewhere = open
                    .iter()
                    .filter(|&&d| d != (pi, si) && pacifist[node_of[&d]].is_some())
                    .count();
                (
                    easy,
                    pacifist[node_of[&(pi, si)]].is_some()
                        && elsewhere < p.fight_shortcut.pacifist_doors,
                )
            };
            // Candidate placements through this door, weighted.
            let mut options: Vec<(f32, usize, (i32, i32))> = Vec::new();
            let order: Vec<usize> = {
                let mut v: Vec<usize> = (0..lib.len()).collect();
                for i in (1..v.len()).rev() {
                    v.swap(i, rng.below(i + 1));
                }
                v
            };
            for ci in order {
                steps += 1;
                let chunk = &lib[ci];
                if ci == b.placed[pi].chunk
                    || b.uses.get(&ci).copied().unwrap_or(0) >= p.max_repeats
                {
                    continue;
                }
                for (ti, t) in chunk.sockets.iter().enumerate() {
                    let Some(cell) = self.line_up(other, at, &s, chunk, t) else {
                        continue;
                    };
                    if !Self::routes_from(chunk, ti) || !self.fits(&b, chunk, cell) {
                        continue;
                    }
                    let joins = self.would_join(&b, chunk, cell);
                    let branch = if chunk.sockets.len() > 2 {
                        p.branch_weight
                    } else {
                        1.0
                    };
                    let mut weight = branch + p.rejoin_weight * joins.saturating_sub(1) as f32;
                    let easy_on = chunk
                        .routes
                        .iter()
                        .any(|r| r.from == ti && r.band.unwrap_or(0) <= p.max_easy_band);
                    if easy_here && !easy_on {
                        weight *= p.hard_weight;
                    }
                    // A fight-only route is a gate for the short way, wanted
                    // unless it walls the pacifist off: no pacifist way on
                    // through the chunk, no loop closed, and no other open
                    // door the pacifist reaches.
                    let on = || chunk.routes.iter().filter(|r| r.from == ti);
                    if on().any(fight_only) {
                        let wall = !on().any(|r| !fight_only(r)) && joins < 2;
                        if wall && pacifist_short {
                            continue;
                        }
                        weight *= p.fight_shortcut.gate_weight;
                    }
                    options.push((weight, ci, cell));
                }
                if options.len() >= 16 {
                    break;
                }
            }
            if options.is_empty() {
                // Nothing fits through this door: it stays sealed.
                let door = &mut b.doors[pi][si];
                if *door == Door::Open {
                    *door = Door::Sealed;
                }
                continue;
            }
            let total: f32 = options.iter().map(|o| o.0).sum();
            let mut r = rng.unit() * total;
            let mut pick = options[0];
            for o in &options {
                if r < o.0 {
                    pick = *o;
                    break;
                }
                r -= o.0;
            }
            let (_, ci, cell) = pick;
            self.place(&mut b, ci, cell);
        }
        if b.placed.len() < p.chunks.0 {
            return None;
        }

        // The exit: of the open side sockets the easy way reaches (its
        // hardest route at most `max_easy_band`), the farthest from the
        // entrance. With none, this try fails and the next seed is tried.
        let (nodes, edges, node_of) = self.graph(&b);
        let entrance_node = node_of[&(0, entrance)];
        let dist = shortest(&edges, nodes, entrance_node);
        let band = easiest(&edges, nodes, entrance_node);
        let fight = hops(&edges, nodes, entrance_node, |_| true);
        let pacifist = hops(&edges, nodes, entrance_node, |e| !fight_only(&e.route));
        let doors: Vec<(usize, usize)> = self
            .open_doors(&b)
            .into_iter()
            .filter(|&(pi, si)| {
                let side = lib[b.placed[pi].chunk].sockets[si].side;
                matches!(side, Side::Left | Side::Right)
            })
            .collect();
        // The far exit: the farthest door the easy way reaches, one the
        // pacifist reaches too if any is.
        let exit = doors
            .iter()
            .filter_map(|&d| {
                let n = node_of[&d];
                band[n].filter(|&b| b <= p.max_easy_band)?;
                Some(((pacifist[n].is_some(), dist[n]?), d))
            })
            .max_by(|a, b| {
                (a.0.0.cmp(&b.0.0))
                    .then(a.0.1.total_cmp(&b.0.1))
                    .then(b.1.cmp(&a.1))
            })?
            .1;
        // The near exit, for the short way through enemies: the door that
        // saves the most chunks over the pacifist's best way out, if one
        // meets the rule and the far exit doesn't already.
        let rule = &p.fight_shortcut;
        let far = node_of[&exit];
        let met_far = matches!((fight[far], pacifist[far]), (Some(f), Some(q)) if rule.met(f, q));
        let near = (rule.min_chunks_saved > 0 && !met_far)
            .then(|| {
                doors
                    .iter()
                    .filter(|&&d| d != exit)
                    .filter_map(|&d| {
                        let n = node_of[&d];
                        let f = fight[n]?;
                        let q = match pacifist[n] {
                            Some(q) => q.min(pacifist[far]?),
                            None => pacifist[far]?,
                        };
                        rule.met(f, q).then(|| (q - f, std::cmp::Reverse(f), d))
                    })
                    .max()
                    .map(|(_, _, d)| d)
            })
            .flatten();
        let mut exits = vec![exit];
        exits.extend(near);
        for &(pi, si) in &exits {
            b.doors[pi][si] = Door::Exit;
        }
        for doors in &mut b.doors {
            for d in doors.iter_mut() {
                if *d == Door::Open {
                    *d = Door::Sealed;
                }
            }
        }
        Some(self.finish(
            &b,
            &edges,
            nodes,
            entrance_node,
            &node_of,
            (0, entrance),
            &exits,
        ))
    }

    fn place(&self, b: &mut Build, ci: usize, cell: (i32, i32)) {
        let chunk = &self.library[ci];
        let idx = b.placed.len();
        let (w, h) = self.cells(chunk);
        for x in 0..w {
            for y in 0..h {
                b.taken.insert((cell.0 + x, cell.1 + y), idx);
            }
        }
        b.placed.push(Placed { chunk: ci, cell });
        b.doors.push(vec![Door::Open; chunk.sockets.len()]);
        *b.uses.entry(ci).or_default() += 1;
        // Join every socket that lines up with an open one; seal those
        // that face a chunk without a match, on both sides.
        for (ti, t) in chunk.sockets.iter().enumerate() {
            let out = self.outside(chunk, cell, t);
            let Some(&other) = b.taken.get(&out) else {
                continue;
            };
            if other == idx {
                continue;
            }
            let key = self.door_key(chunk, cell, t);
            let oc = &self.library[b.placed[other].chunk];
            let found = oc.sockets.iter().enumerate().find(|(si, s)| {
                b.doors[other][*si] == Door::Open
                    && s.side == opposite(t.side)
                    && self.door_key(oc, b.placed[other].cell, s).1 == key.1
                    && self.door_key(oc, b.placed[other].cell, s).2 == key.2
            });
            match found {
                Some((si, _)) => {
                    b.doors[idx][ti] = Door::Joined(other, si);
                    b.doors[other][si] = Door::Joined(idx, ti);
                    b.joins += 1;
                }
                None => b.doors[idx][ti] = Door::Sealed,
            }
        }
        // Open sockets of other chunks that now face this one, unmatched.
        for pi in 0..idx {
            let oc = &self.library[b.placed[pi].chunk];
            for (si, s) in oc.sockets.iter().enumerate() {
                if b.doors[pi][si] == Door::Open
                    && b.taken.get(&self.outside(oc, b.placed[pi].cell, s)) == Some(&idx)
                {
                    b.doors[pi][si] = Door::Sealed;
                }
            }
        }
    }

    fn fits(&self, b: &Build, chunk: &Chunk, cell: (i32, i32)) -> bool {
        let (w, h) = self.cells(chunk);
        (0..w).all(|x| (0..h).all(|y| !b.taken.contains_key(&(cell.0 + x, cell.1 + y))))
    }

    /// How many of `chunk`'s sockets would join open ones if placed.
    fn would_join(&self, b: &Build, chunk: &Chunk, cell: (i32, i32)) -> usize {
        chunk
            .sockets
            .iter()
            .filter(|t| {
                let out = self.outside(chunk, cell, t);
                let Some(&other) = b.taken.get(&out) else {
                    return false;
                };
                let key = self.door_key(chunk, cell, t);
                let oc = &self.library[b.placed[other].chunk];
                oc.sockets.iter().enumerate().any(|(si, s)| {
                    b.doors[other][si] == Door::Open
                        && s.side == opposite(t.side)
                        && self.door_key(oc, b.placed[other].cell, s).1 == key.1
                        && self.door_key(oc, b.placed[other].cell, s).2 == key.2
                })
            })
            .count()
    }

    /// Open sockets that lead into free cells.
    fn open_doors(&self, b: &Build) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (pi, placed) in b.placed.iter().enumerate() {
            let chunk = &self.library[placed.chunk];
            for (si, s) in chunk.sockets.iter().enumerate() {
                if b.doors[pi][si] == Door::Open
                    && !b.taken.contains_key(&self.outside(chunk, placed.cell, s))
                {
                    out.push((pi, si));
                }
            }
        }
        out
    }

    /// The stage graph: a node per socket (joined sockets share one), an
    /// edge per route.
    #[allow(clippy::type_complexity)]
    fn graph(&self, b: &Build) -> (usize, Vec<Vec<Edge>>, BTreeMap<(usize, usize), usize>) {
        let mut node_of: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut n = 0;
        for (pi, doors) in b.doors.iter().enumerate() {
            for (si, d) in doors.iter().enumerate() {
                if node_of.contains_key(&(pi, si)) {
                    continue;
                }
                node_of.insert((pi, si), n);
                if let Door::Joined(o, os) = d {
                    node_of.insert((*o, *os), n);
                }
                n += 1;
            }
        }
        let mut edges = vec![Vec::new(); n];
        for (pi, placed) in b.placed.iter().enumerate() {
            for r in &self.library[placed.chunk].routes {
                edges[node_of[&(pi, r.from)]].push(Edge {
                    to: node_of[&(pi, r.to)],
                    placed: pi,
                    route: *r,
                });
            }
        }
        // Easier routes first, so a capped path search finds the easy ways.
        for out in &mut edges {
            out.sort_by_key(|e| e.route.band.unwrap_or(0));
        }
        (n, edges, node_of)
    }

    /// Checks the rules and builds the geometry.
    #[allow(clippy::too_many_arguments)]
    fn finish(
        &self,
        b: &Build,
        edges: &[Vec<Edge>],
        nodes: usize,
        entrance: usize,
        node_of: &BTreeMap<(usize, usize), usize>,
        entrance_door: (usize, usize),
        exit_doors: &[(usize, usize)],
    ) -> Stage {
        let p = self.stage;
        // Ways and difficulty are judged to the far exit; the fight rule to
        // whichever exit is nearest.
        let exit = node_of[&exit_doors[0]];
        let exit_nodes: Vec<usize> = exit_doors.iter().map(|d| node_of[d]).collect();
        let paths = simple_paths(edges, nodes, entrance, exit, p.path_limit);
        let band_of = |e: &Edge| e.route.band.unwrap_or(0);
        let length = |path: &[Edge]| {
            path.iter()
                .map(|e| e.route.scores.map_or(0.0, |s| s.length))
                .sum::<f32>()
        };
        let max_band = |path: &[Edge]| path.iter().map(band_of).max().unwrap_or(0);
        let mut broken = Vec::new();
        let easy_way = easy_way(edges, nodes, entrance, exit);
        let easy = easy_way.as_ref();
        let mut report = StageReport {
            chunks: b.placed.len(),
            paths: paths.len(),
            loops: b.joins.saturating_sub(b.placed.len().saturating_sub(1)),
            ..StageReport::default()
        };
        match easy {
            None => broken.push("the exit can't be reached".to_string()),
            Some(easy) => {
                report.easy_band = max_band(easy);
                if report.easy_band > p.max_easy_band {
                    broken.push(format!("the easiest way is band {}", report.easy_band));
                }
                let easy_len = length(easy);
                for path in &paths {
                    if max_band(path) <= report.easy_band {
                        continue;
                    }
                    let shorter = length(path) <= easy_len * (1.0 - p.harder_margin);
                    if !shorter {
                        broken.push("a harder way is not shorter".to_string());
                        break;
                    }
                }
                if p.rising && easy.len() >= 3 {
                    let third = (easy.len() / 3).max(1);
                    let mean = |es: &[Edge]| {
                        es.iter().map(band_of).sum::<usize>() as f32 / es.len() as f32
                    };
                    if mean(&easy[easy.len() - third..]) < mean(&easy[..third]) {
                        broken.push("difficulty falls along the way".to_string());
                    }
                }
            }
        }
        if report.paths < p.min_paths {
            broken.push(format!("{} ways through", report.paths));
        }
        if report.loops < p.min_loops {
            broken.push(format!("{} loops", report.loops));
        }
        let on_paths: BTreeSet<(usize, usize, usize)> = paths
            .iter()
            .flatten()
            .map(|e| (e.placed, e.route.from, e.route.to))
            .collect();
        let used: Vec<&Edge> = edges
            .iter()
            .flatten()
            .filter(|e| on_paths.contains(&(e.placed, e.route.from, e.route.to)))
            .collect();
        report.sticky = used.iter().filter(|e| e.route.sticky).count();
        report.shortcuts = used.iter().filter(|e| e.route.shortcut).count();
        if report.sticky < p.min_sticky {
            broken.push(format!("{} sticky routes", report.sticky));
        }
        if report.shortcuts < p.min_shortcuts {
            broken.push(format!("{} shortcuts", report.shortcuts));
        }
        let nearest = |h: Vec<Option<usize>>| exit_nodes.iter().filter_map(|&n| h[n]).min();
        report.fight_chunks = nearest(hops(edges, nodes, entrance, |_| true)).unwrap_or(0);
        report.pacifist_chunks = nearest(hops(edges, nodes, entrance, |e| !fight_only(&e.route)));
        let f = &p.fight_shortcut;
        if f.min_chunks_saved > 0 {
            match report.pacifist_chunks {
                None => broken.push("no way through without fighting".to_string()),
                // With a mission the plan fixes the share (the chunks both
                // ways cross dilute it), so only the saving is judged.
                Some(q)
                    if !(if p.builder == Builder::Mission {
                        q >= report.fight_chunks + f.min_chunks_saved
                    } else {
                        f.met(report.fight_chunks, q)
                    }) =>
                {
                    broken.push(format!(
                        "fight shortcut: {} chunks against {q}",
                        report.fight_chunks
                    ))
                }
                Some(_) => {}
            }
        }
        report.broken = broken;
        self.geometry(b, entrance_door, exit_doors, report)
    }

    /// A sign just inside every socket the player can come in through, for
    /// each route from it where fighting wins, pointing toward where that
    /// route leaves. `raster` holds the stage's solids, to stand signs on.
    fn signs(&self, b: &Build, raster: &Raster) -> Vec<Sign> {
        let p = &self.stage.fight_signs;
        let step = self.realise.grid * 0.5;
        let mut signs = Vec::new();
        for (pi, placed) in b.placed.iter().enumerate() {
            let chunk = &self.library[placed.chunk];
            let shift = self.origin(placed.cell) - chunk.bounds.0;
            let doors = &b.doors[pi];
            let leads_on = |s: usize| matches!(doors[s], Door::Joined(..) | Door::Exit);
            let comes_in = |s: usize| matches!(doors[s], Door::Joined(..) | Door::Entrance);
            for (si, socket) in chunk.sockets.iter().enumerate() {
                if !comes_in(si) {
                    continue;
                }
                let ways: Vec<&Route> = chunk
                    .routes
                    .iter()
                    .filter(|r| r.from == si && leads_on(r.to))
                    .collect();
                if p.forks_only && ways.len() < 2 {
                    continue;
                }
                let Some(slot) = chunk.reward_slots.iter().find(|r| r.socket == si) else {
                    continue;
                };
                // Further in than the reward slot, then down to the floor.
                let along = match socket.side {
                    Side::Left | Side::Right => socket.inward(),
                    Side::Top | Side::Bottom => Vec2::X,
                };
                // In the middle of a raster column, so the floor it finds
                // is the floor under it, never the one beside a seam.
                let grid = self.realise.grid;
                let top = slot.at + shift + along * p.inset;
                let column = ((top.x - raster.origin.x) / grid).floor();
                let top = Vec2::new(raster.origin.x + (column + 0.5) * grid, top.y);
                let Some(open) = (0..=(p.max_drop / step) as usize)
                    .map(|k| top - Vec2::Y * (k as f32 * step))
                    .take_while(|q| !raster.solid_at(*q))
                    .last()
                    .filter(|q| raster.solid_at(*q - Vec2::Y * step))
                else {
                    continue;
                };
                // The foot rests on the floor's top face.
                let below = ((open.y - step - raster.origin.y) / grid).floor();
                let at = Vec2::new(open.x, raster.origin.y + (below + 1.0) * grid);
                for way in ways.iter().filter(|r| r.combat_wins(p.min_saves)) {
                    let (a, bb) = chunk.sockets[way.to].ends(chunk.bounds);
                    let target = (a + bb) * 0.5 + shift;
                    signs.push(Sign {
                        at,
                        points: (target - at).normalize_or_zero(),
                    });
                }
            }
        }
        signs
    }

    /// One merged piece of geometry for the whole stage.
    fn geometry(
        &self,
        b: &Build,
        entrance: (usize, usize),
        exit_doors: &[(usize, usize)],
        report: StageReport,
    ) -> Stage {
        let r = self.realise;
        let m = self.module();
        let lib = self.library;
        // The stage's cells, with a cell of rock all round for the exit
        // pocket.
        let (mut lo, mut hi) = ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
        for &(x, y) in b.taken.keys() {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        let lo = (lo.0 - 1, lo.1 - 1);
        let hi = (hi.0 + 1, hi.1 + 1);
        let origin = self.origin(lo);
        let size = Vec2::new((hi.0 - lo.0 + 1) as f32, (hi.1 - lo.1 + 1) as f32) * m;
        let mut raster = Raster::filled(origin, size, r.grid);
        let mut stage = Chunk {
            id: format!("{}-{}", self.stage.name, report.built_from),
            meta: Meta {
                seed: report.built_from,
                derivation: String::new(),
                generator: "tarborn_pcg assemble".to_string(),
                set: Some(self.stage.set.clone()),
                source: None,
            },
            bounds: (origin, origin + size),
            features: Vec::new(),
            solids: Vec::new(),
            hazards: Vec::new(),
            coats: Vec::new(),
            enemies: Vec::new(),
            sockets: Vec::new(),
            reward_slots: Vec::new(),
            routes: Vec::new(),
            via: Vec::new(),
            spawn: None,
            view: None,
            waves: Vec::new(),
            notices: Vec::new(),
        };
        let mut placed_list = Vec::new();
        let mut slanted: Vec<Shape> = Vec::new();
        for (pi, placed) in b.placed.iter().enumerate() {
            let chunk = &lib[placed.chunk];
            let shift = self.origin(placed.cell) - chunk.bounds.0;
            placed_list.push((chunk.id.clone(), self.origin(placed.cell)));
            // The chunk's own solids, by grid cell centre.
            let mut own = Raster::filled(
                self.origin(placed.cell),
                chunk.bounds.1 - chunk.bounds.0,
                r.grid,
            );
            // Only boxes go through the grid. Inclined and curved solids
            // stay as they are: a grid would turn them back into steps.
            let rects: Vec<Rect> = chunk
                .solids
                .iter()
                .filter_map(|s| match s {
                    Shape::Rect(a, b) => Some(Rect::new(*a + shift, *b + shift)),
                    Shape::Poly(_) | Shape::Curved(..) => None,
                })
                .collect();
            slanted.extend(chunk.solids.iter().filter_map(|s| match s {
                Shape::Poly(v) => Some(Shape::Poly(v.iter().map(|q| *q + shift).collect())),
                Shape::Curved(v, b) => Some(Shape::Curved(
                    v.iter().map(|q| *q + shift).collect(),
                    b.clone(),
                )),
                Shape::Rect(..) => None,
            }));
            for y in 0..own.height {
                for x in 0..own.width {
                    let c = own.origin + (Vec2::new(x as f32, y as f32) + 0.5) * r.grid;
                    let solid = rects
                        .iter()
                        .any(|q| c.x > q.min.x && c.x < q.max.x && c.y > q.min.y && c.y < q.max.y);
                    own.solid[y * own.width + x] = solid;
                }
            }
            raster.stamp(&own);
            let mv = |v: Vec2| v + shift;
            stage.hazards.extend(chunk.hazards.iter().map(|h| match h {
                Shape::Rect(a, b) => Shape::Rect(mv(*a), mv(*b)),
                Shape::Poly(v) => Shape::Poly(v.iter().map(|p| mv(*p)).collect()),
                Shape::Curved(v, b) => Shape::Curved(v.iter().map(|p| mv(*p)).collect(), b.clone()),
            }));
            stage.coats.extend(chunk.coats.iter().map(|c| Coat {
                kind: c.kind,
                shape: match &c.shape {
                    Shape::Rect(a, b) => Shape::Rect(mv(*a), mv(*b)),
                    Shape::Poly(v) => Shape::Poly(v.iter().map(|p| mv(*p)).collect()),
                    Shape::Curved(v, b) => {
                        Shape::Curved(v.iter().map(|p| mv(*p)).collect(), b.clone())
                    }
                },
            }));
            stage.enemies.extend(
                chunk
                    .enemies
                    .iter()
                    .map(|e| EnemySlot { at: mv(e.at), ..*e }),
            );
            // Close every socket that leads nowhere.
            for (si, s) in chunk.sockets.iter().enumerate() {
                if matches!(b.doors[pi][si], Door::Sealed | Door::Entrance) {
                    raster.fill(self.seal(chunk, s).shift(shift), true);
                }
            }
        }
        // An exit pocket past each exit opening.
        let mut exits = Vec::new();
        for exit in exit_doors {
            let (ec, es) = (
                &lib[b.placed[exit.0].chunk],
                lib[b.placed[exit.0].chunk].sockets[exit.1],
            );
            let eshift = self.origin(b.placed[exit.0].cell) - ec.bounds.0;
            let (a, bb) = es.ends(ec.bounds);
            let (a, bb) = (a + eshift, bb + eshift);
            let outward = -es.inward();
            let far = outward * self.stage.exit_pocket;
            let pocket = Rect::new(a.min(bb), (a + far).max(bb + far).max(a.max(bb)));
            let pocket = Rect::new(pocket.min.min(a + far), pocket.max.max(bb + far));
            raster.fill(pocket, false);
            let half = (pocket.max - pocket.min) * 0.5;
            exits.push(StageExit {
                region: ((pocket.min + pocket.max) * 0.5, half),
                outward,
            });
        }
        // The spawn, just inside the entrance.
        let (sc, ss) = (
            &lib[b.placed[entrance.0].chunk],
            lib[b.placed[entrance.0].chunk].sockets[entrance.1],
        );
        let sshift = self.origin(b.placed[entrance.0].cell) - sc.bounds.0;
        let (a, bb) = ss.ends(sc.bounds);
        let mid = (a + bb) * 0.5 + sshift;
        let floor = mid.y - ss.width * 0.5;
        stage.spawn = Some(Vec2::new(mid.x, floor + 0.6) + ss.inward() * self.stage.spawn_inset);
        // Signs stand on the finished solids: after every seal and the
        // exit pocket are carved.
        let signs = self.signs(b, &raster);
        stage.solids = raster
            .rects(r.overlap)
            .into_iter()
            .map(|q| Shape::Rect(q.min, q.max))
            .chain(slanted)
            .collect();
        Stage {
            chunk: stage,
            exits,
            placed: placed_list,
            signs,
            report,
        }
    }

    /// The box that fills a socket's opening through the chunk's wall, in
    /// the chunk's coordinates.
    fn seal(&self, chunk: &Chunk, s: &Socket) -> Rect {
        let r = self.realise;
        let depth = match s.side {
            Side::Bottom => r.floor_low,
            _ => r.wall,
        };
        let (a, b) = s.ends(chunk.bounds);
        let inward = s.inward() * depth;
        Rect::new(a.min(b).min(a + inward), a.max(b).max(b + inward))
    }
}

/// Whether only the way through enemies gets along `route`: the pacifist
/// bot was measured and blocked there.
fn fight_only(route: &Route) -> bool {
    route.pacifist == Some(Pacifist::Blocked)
}

/// Chunks crossed from `from` to every node, if reachable, over the edges
/// `keep` allows: each route is one chunk.
fn hops(
    edges: &[Vec<Edge>],
    nodes: usize,
    from: usize,
    keep: impl Fn(&Edge) -> bool,
) -> Vec<Option<usize>> {
    let mut hops: Vec<Option<usize>> = vec![None; nodes];
    hops[from] = Some(0);
    let mut queue = std::collections::VecDeque::from([from]);
    while let Some(n) = queue.pop_front() {
        let h = hops[n].unwrap_or(0) + 1;
        for e in edges[n].iter().filter(|e| keep(e)) {
            if hops[e.to].is_none() {
                hops[e.to] = Some(h);
                queue.push_back(e.to);
            }
        }
    }
    hops
}

/// Route length from `from` to every node, if reachable.
fn shortest(edges: &[Vec<Edge>], nodes: usize, from: usize) -> Vec<Option<f32>> {
    #[derive(PartialEq)]
    struct Q(f32, usize);
    impl Eq for Q {}
    impl PartialOrd for Q {
        fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(o))
        }
    }
    impl Ord for Q {
        fn cmp(&self, o: &Self) -> std::cmp::Ordering {
            o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
        }
    }
    let mut dist: Vec<Option<f32>> = vec![None; nodes];
    dist[from] = Some(0.0);
    let mut heap = BinaryHeap::from([Q(0.0, from)]);
    while let Some(Q(d, n)) = heap.pop() {
        if dist[n].is_some_and(|best| d > best) {
            continue;
        }
        for e in &edges[n] {
            let nd = d + e.route.scores.map_or(1.0, |s| s.length);
            if dist[e.to].is_none_or(|old| nd < old) {
                dist[e.to] = Some(nd);
                heap.push(Q(nd, e.to));
            }
        }
    }
    dist
}

/// The easiest way from `from` to every node, if reachable: the lowest
/// band its hardest route can have.
fn easiest(edges: &[Vec<Edge>], nodes: usize, from: usize) -> Vec<Option<usize>> {
    let mut band: Vec<Option<usize>> = vec![None; nodes];
    band[from] = Some(0);
    let mut heap = BinaryHeap::from([std::cmp::Reverse((0usize, from))]);
    while let Some(std::cmp::Reverse((b, n))) = heap.pop() {
        if band[n].is_some_and(|best| b > best) {
            continue;
        }
        for e in &edges[n] {
            let nb = b.max(e.route.band.unwrap_or(0));
            if band[e.to].is_none_or(|old| nb < old) {
                band[e.to] = Some(nb);
                heap.push(std::cmp::Reverse((nb, e.to)));
            }
        }
    }
    band
}

/// The easy way from `from` to `to`: the lowest band its hardest route can
/// have, then the shortest of those.
fn easy_way(edges: &[Vec<Edge>], nodes: usize, from: usize, to: usize) -> Option<Vec<Edge>> {
    type Cost = (usize, f32);
    let better = |a: Cost, b: Cost| a.0 < b.0 || (a.0 == b.0 && a.1 < b.1);
    let mut cost: Vec<Option<Cost>> = vec![None; nodes];
    let mut via: Vec<Option<(usize, Edge)>> = vec![None; nodes];
    let mut done = vec![false; nodes];
    cost[from] = Some((0, 0.0));
    // Few nodes: a linear scan for the next one is fast enough.
    while let Some(n) = (0..nodes)
        .filter(|&n| !done[n] && cost[n].is_some())
        .min_by(|&a, &b| {
            let (a, b) = (cost[a].unwrap(), cost[b].unwrap());
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
    {
        done[n] = true;
        if n == to {
            break;
        }
        let (band, len) = cost[n].unwrap();
        for e in &edges[n] {
            let c = (
                band.max(e.route.band.unwrap_or(0)),
                len + e.route.scores.map_or(1.0, |s| s.length),
            );
            if !done[e.to] && cost[e.to].is_none_or(|old| better(c, old)) {
                cost[e.to] = Some(c);
                via[e.to] = Some((n, *e));
            }
        }
    }
    cost[to]?;
    let mut path = Vec::new();
    let mut at = to;
    while at != from {
        let (prev, e) = via[at]?;
        path.push(e);
        at = prev;
    }
    path.reverse();
    Some(path)
}

/// Simple paths from `from` to `to` (no node twice), up to `limit`.
fn simple_paths(
    edges: &[Vec<Edge>],
    nodes: usize,
    from: usize,
    to: usize,
    limit: usize,
) -> Vec<Vec<Edge>> {
    let mut out = Vec::new();
    let mut seen = vec![false; nodes];
    let mut path = Vec::new();
    fn walk(
        edges: &[Vec<Edge>],
        at: usize,
        to: usize,
        limit: usize,
        seen: &mut [bool],
        path: &mut Vec<Edge>,
        out: &mut Vec<Vec<Edge>>,
    ) {
        if out.len() >= limit {
            return;
        }
        if at == to {
            out.push(path.clone());
            return;
        }
        seen[at] = true;
        for e in &edges[at] {
            if !seen[e.to] {
                path.push(*e);
                walk(edges, e.to, to, limit, seen, path, out);
                path.pop();
            }
        }
        seen[at] = false;
    }
    walk(edges, from, to, limit, &mut seen, &mut path, &mut out);
    out
}
