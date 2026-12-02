//! The embedder: places library chunks in space so that a mission graph is
//! realised. Where the old builder grew chunks at random and checked the
//! rules afterwards, this one is told the plan: chains of chunks with the
//! right labels (a gate on a fight way, a sticky route on a shortcut, only
//! pacifist-passable chunks on the rest), forks where the way splits, and
//! loops closed on purpose. A loop's second way grows real chunks toward the
//! join, then a best-first search tiles the remaining gap with connectors.
//!
//! Chunks are the same placements the old builder makes (`place` joins every
//! socket that lines up), and the finished stage goes through the same
//! rules, so the two builders are measured alike.

use super::*;
use crate::mission::{Edge as Link, EmbedParams, Mission, NodeKind, Way};
use crate::roles::{Role, RoleParams};

type Door2 = (usize, usize);

thread_local! {
    static FAILS: std::cell::RefCell<std::collections::BTreeMap<&'static str, usize>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

/// Notes where an embedding try gave up (for the `stage` tool's summary).
fn note<T>(what: &'static str) -> Option<T> {
    FAILS.with(|f| *f.borrow_mut().entry(what).or_default() += 1);
    None
}

/// How often each step of the embedder was where a try gave up, on this
/// thread, since the last call.
pub fn failures() -> std::collections::BTreeMap<&'static str, usize> {
    FAILS.with(|f| std::mem::take(&mut *f.borrow_mut()))
}

/// What a chunk placed at one step of a chain must offer.
#[derive(Clone, Copy, Default)]
struct Need {
    /// Its route on is fight-only: the gate of a fight way.
    gate: bool,
    /// Its route on sticks to a wall or ceiling.
    sticky: bool,
    band: Option<(usize, usize)>,
    /// A way the easy path may take: chunks in the easy bands are favoured.
    easy: bool,
}

impl Need {
    fn met(&self, r: &Route) -> bool {
        if self.gate != fight_only(r) {
            return false;
        }
        if self.sticky && !r.sticky {
            return false;
        }
        self.band
            .is_none_or(|(lo, hi)| r.band.is_some_and(|b| b >= lo && b <= hi))
    }
}

/// A chunk placement found for the next step: weight, library index, cell,
/// the socket it is entered by and the one it leaves by.
type Step = (f32, usize, (i32, i32), usize, usize);

struct Embed<'x, 'a> {
    a: &'x Assembler<'a>,
    m: &'x Mission,
    p: EmbedParams,
    rng: Rng,
    b: Build,
    /// Library chunks chains are made of, and the connectors that tile gaps.
    pool: Vec<usize>,
    tiles: Vec<usize>,
    entrance: Door2,
    exit: Option<Door2>,
}

impl<'a> Assembler<'a> {
    /// One try at a stage from one seed, by writing a mission and embedding
    /// it. `None` when the plan can't be placed from this seed.
    pub(super) fn embed(&self, seed: u64) -> Option<Stage> {
        let grammar = self.stage.mission.as_ref()?;
        let mission = grammar.generate(seed);
        let roles = RoleParams::default();
        let lib = self.library;
        let usable = |c: &Chunk| !c.routes.is_empty();
        let pool: Vec<usize> = (0..lib.len())
            .filter(|&i| usable(&lib[i]) && !roles.has(&lib[i], Role::Connector))
            .collect();
        let tiles: Vec<usize> = (0..lib.len())
            .filter(|&i| usable(&lib[i]) && roles.has(&lib[i], Role::Connector))
            .collect();
        let mut e = Embed {
            a: self,
            m: &mission,
            p: grammar.embed.clone(),
            rng: Rng::new(seed ^ 0x656d_6265_6400),
            b: Build::default(),
            pool,
            tiles,
            entrance: (0, 0),
            exit: None,
        };
        e.run()
    }
}

impl Embed<'_, '_> {
    fn lib(&self) -> &[Chunk] {
        self.a.library
    }

    fn free(&self, chunk: &Chunk, cell: (i32, i32), socket: usize) -> bool {
        !self
            .b
            .taken
            .contains_key(&self.a.outside(chunk, cell, &chunk.sockets[socket]))
    }

    fn pick<T: Copy>(&mut self, options: &[(f32, T)]) -> Option<T> {
        let total: f32 = options.iter().map(|o| o.0).sum();
        if options.is_empty() || total <= 0.0 {
            return None;
        }
        let mut r = self.rng.unit() * total;
        for o in options {
            if r < o.0 {
                return Some(o.1);
            }
            r -= o.0;
        }
        options.last().map(|o| o.1)
    }

    /// Chunks that line up with `door` and fit, in `pool`, entered by socket
    /// t, as (chunk, cell, t) with the weight 1.
    fn aligned(
        &self,
        door: Door2,
        pool: &[usize],
        repeats: bool,
    ) -> Vec<(usize, (i32, i32), usize)> {
        let lib = self.lib();
        let other = &lib[self.b.placed[door.0].chunk];
        let at = self.b.placed[door.0].cell;
        let s = other.sockets[door.1];
        let mut out = Vec::new();
        for &ci in pool {
            let chunk = &lib[ci];
            if ci == self.b.placed[door.0].chunk
                || (repeats
                    && self.b.uses.get(&ci).copied().unwrap_or(0) >= self.a.stage.max_repeats)
            {
                continue;
            }
            for (t, ts) in chunk.sockets.iter().enumerate() {
                if let Some(cell) = self.a.line_up(other, at, &s, chunk, ts)
                    && self.a.fits(&self.b, chunk, cell)
                {
                    out.push((ci, cell, t));
                }
            }
        }
        out
    }

    /// Placements of one two-socket chunk after `door` that meet `need`,
    /// weighted toward `toward` (a cell) when given.
    fn steps(
        &self,
        door: Door2,
        pool: &[usize],
        need: Need,
        toward: Option<(i32, i32)>,
        repeats: bool,
    ) -> Vec<Step> {
        let lib = self.lib();
        let manhattan =
            |a: (i32, i32), b: (i32, i32)| ((a.0 - b.0).abs() + (a.1 - b.1).abs()) as f32;
        let mut out = Vec::new();
        for (ci, cell, t) in self.aligned(door, pool, repeats) {
            let chunk = &lib[ci];
            if chunk.sockets.len() != 2 {
                continue;
            }
            for r in chunk.routes.iter().filter(|r| r.from == t) {
                if !need.met(r) || !self.free(chunk, cell, r.to) {
                    continue;
                }
                let mut weight = 1.0;
                if need.easy && r.band.is_some_and(|b| b <= self.a.stage.max_easy_band) {
                    weight *= self.p.easy_bias;
                }
                if let Some(goal) = toward {
                    let next = self.a.outside(chunk, cell, &chunk.sockets[r.to]);
                    weight *= if manhattan(next, goal) < manhattan(cell, goal) {
                        self.p.steer
                    } else {
                        1.0 / self.p.steer
                    };
                }
                out.push((weight, ci, cell, t, r.to));
            }
        }
        out
    }

    /// Grows the chunks of one edge from `door`; the last chunk's way on is
    /// the door returned. A closing edge leaves `tile_reserve` chunks to
    /// connectors and steers toward `toward`.
    fn chain(
        &mut self,
        mut door: Door2,
        e: &Link,
        closing: bool,
        toward: Option<(i32, i32)>,
    ) -> Option<Door2> {
        let (lo, hi) = e.chunks;
        let mut n = lo + self.rng.below(hi - lo + 1);
        if closing {
            n = n.saturating_sub(self.p.tile_reserve);
        }
        if n == 0 && (e.way == Way::Fight || e.sticky) {
            return note("chain: no chunk for a gate");
        }
        let gate = (e.way == Way::Fight).then(|| self.rng.below(n));
        let sticky = e.sticky.then(|| self.rng.below(n));
        let pool = self.pool.clone();
        for i in 0..n {
            let need = Need {
                gate: gate == Some(i),
                sticky: sticky == Some(i),
                band: e.band,
                easy: e.way != Way::Fight,
            };
            let mut steps = self.steps(door, &pool, need, toward, true);
            // Nothing in the library carries on from this door: an adapter
            // does, if the chunk asked for is no gate or shortcut.
            if steps.is_empty() && !need.gate && !need.sticky {
                let tiles = self.tiles.clone();
                steps = self.steps(door, &tiles, need, toward, false);
            }
            let options: Vec<(f32, Step)> = steps.iter().map(|s| (s.0, *s)).collect();
            let (_, ci, cell, _, u) = self
                .pick(&options)
                .or_else(|| note("chain: no chunk fits"))?;
            let idx = self.b.placed.len();
            self.a.place(&mut self.b, ci, cell);
            door = (idx, u);
        }
        Some(door)
    }

    /// A chunk with three sockets entered at `door`, two ways on: the doors
    /// of those ways.
    fn split(&mut self, door: Door2) -> Option<(Door2, Door2)> {
        let pool = self.pool.clone();
        let mut options = Vec::new();
        for (ci, cell, t) in self.aligned(door, &pool, true) {
            let chunk = &self.lib()[ci];
            if chunk.sockets.len() < 3 {
                continue;
            }
            let ways: Vec<usize> = chunk
                .routes
                .iter()
                .filter(|r| r.from == t && !fight_only(r) && self.free(chunk, cell, r.to))
                .map(|r| r.to)
                .collect();
            for &u1 in &ways {
                for &u2 in &ways {
                    if u1 != u2 {
                        options.push((1.0, (ci, cell, u1, u2)));
                    }
                }
            }
        }
        let (ci, cell, u1, u2) = self
            .pick(&options)
            .or_else(|| note("split: no fork fits"))?;
        let idx = self.b.placed.len();
        self.a.place(&mut self.b, ci, cell);
        Some(((idx, u1), (idx, u2)))
    }

    /// A chunk with three sockets entered at `door` that two ways meet at:
    /// the door the second way must reach, and the door on.
    fn join(&mut self, door: Door2) -> Option<(Door2, Door2)> {
        let pool = self.pool.clone();
        let mut options = Vec::new();
        for (ci, cell, t) in self.aligned(door, &pool, true) {
            let chunk = &self.lib()[ci];
            if chunk.sockets.len() < 3 {
                continue;
            }
            let ok = |from: usize, to: usize| {
                chunk
                    .routes
                    .iter()
                    .any(|r| r.from == from && r.to == to && !fight_only(r))
            };
            for second in (0..chunk.sockets.len()).filter(|&s| s != t) {
                for out in (0..chunk.sockets.len()).filter(|&s| s != t && s != second) {
                    if ok(t, out)
                        && ok(second, out)
                        && self.free(chunk, cell, out)
                        && self.free(chunk, cell, second)
                    {
                        options.push((1.0, (ci, cell, second, out)));
                    }
                }
            }
        }
        let (ci, cell, second, out) = self.pick(&options).or_else(|| note("join: no fork fits"))?;
        let idx = self.b.placed.len();
        self.a.place(&mut self.b, ci, cell);
        Some(((idx, second), (idx, out)))
    }

    /// The exit chunk at `door`: a side socket the way leaves by.
    fn exit_chunk(&mut self, door: Door2) -> Option<Door2> {
        let pool = self.pool.clone();
        let mut options = Vec::new();
        for (ci, cell, t) in self.aligned(door, &pool, true) {
            let chunk = &self.lib()[ci];
            for r in chunk
                .routes
                .iter()
                .filter(|r| r.from == t && !fight_only(r))
            {
                if matches!(chunk.sockets[r.to].side, Side::Left | Side::Right)
                    && self.free(chunk, cell, r.to)
                {
                    options.push((1.0, (ci, cell, r.to)));
                }
            }
        }
        let (ci, cell, u) = self
            .pick(&options)
            .or_else(|| note("exit: no chunk fits"))?;
        let idx = self.b.placed.len();
        self.a.place(&mut self.b, ci, cell);
        Some((idx, u))
    }

    /// Walks the mission from `at`, whose way on leaves by `out`, placing
    /// every edge. `first` names the edge to take when `at` is a split.
    /// With a `stop` node, returns the door that leads into it (a closing
    /// walk is steered toward `toward`); without, runs on to the exit.
    fn walk(
        &mut self,
        mut at: String,
        mut out: Door2,
        mut first: Option<usize>,
        stop: Option<(&str, bool)>,
        toward: Option<(i32, i32)>,
    ) -> Option<Door2> {
        loop {
            let edge = match first.take() {
                Some(e) => e,
                None => *self.m.out_edges(&at).first()?,
            };
            let e = self.m.edges[edge].clone();
            let arrives = stop.is_some_and(|(s, _)| s == e.to);
            let closing = arrives && stop.is_some_and(|(_, c)| c);
            out = self.chain(out, &e, closing, toward.filter(|_| closing))?;
            if arrives {
                return Some(out);
            }
            at = e.to.clone();
            match self.m.kind(&at)? {
                NodeKind::Exit => {
                    let door = self.exit_chunk(out)?;
                    self.exit = Some(door);
                    return Some(door);
                }
                NodeKind::Start => return None,
                NodeKind::Fork => {
                    let outs = self.m.out_edges(&at);
                    if outs.len() != 2 {
                        return None;
                    }
                    let join = self.m.join_of(&at)?;
                    // The shorter way goes first and fixes the join; the
                    // longer one is steered back to it and tiled shut.
                    let (near, far) =
                        if self.m.edges[outs[0]].chunks.1 <= self.m.edges[outs[1]].chunks.1 {
                            (outs[0], outs[1])
                        } else {
                            (outs[1], outs[0])
                        };
                    let (d1, d2) = self.split(out)?;
                    let (d1, d2) = if self.rng.unit() < 0.5 {
                        (d1, d2)
                    } else {
                        (d2, d1)
                    };
                    let end_near =
                        self.walk(at.clone(), d1, Some(near), Some((&join, false)), None)?;
                    let (second, onward) = self.join(end_near)?;
                    let jchunk = &self.lib()[self.b.placed[second.0].chunk];
                    let goal = self.a.outside(
                        jchunk,
                        self.b.placed[second.0].cell,
                        &jchunk.sockets[second.1],
                    );
                    let end_far =
                        self.walk(at.clone(), d2, Some(far), Some((&join, true)), Some(goal))?;
                    self.close(end_far, second)?;
                    at = join;
                    out = onward;
                    // Carry on from the join along its one way out.
                }
            }
        }
    }

    /// Tiles the gap between the open door `from` and the open door `target`
    /// with connectors: best-first over placements, fewest tiles first.
    fn close(&mut self, from: Door2, target: Door2) -> Option<()> {
        let joined = |b: &Build| matches!(b.doors[target.0][target.1], Door::Joined(..));
        if joined(&self.b) {
            return Some(());
        }
        let lib = self.a.library;
        let tchunk = &lib[self.b.placed[target.0].chunk];
        let goal = self.a.outside(
            tchunk,
            self.b.placed[target.0].cell,
            &tchunk.sockets[target.1],
        );
        let manhattan = |a: (i32, i32)| ((a.0 - goal.0).abs() + (a.1 - goal.1).abs()) as usize;
        struct State {
            b: Build,
            door: Door2,
            tiles: usize,
            rank: usize,
        }
        let mut frontier = vec![State {
            b: self.b.clone(),
            door: from,
            tiles: 0,
            rank: 0,
        }];
        let mut seen = std::collections::BTreeSet::new();
        let tiles = self.tiles.clone();
        for _ in 0..self.p.expansions {
            let best = (0..frontier.len()).min_by_key(|&i| frontier[i].rank)?;
            let state = frontier.swap_remove(best);
            if state.tiles >= self.p.max_tiles {
                continue;
            }
            let saved = std::mem::replace(&mut self.b, state.b.clone());
            let options = self.aligned(state.door, &tiles, false);
            self.b = saved;
            for (ci, cell, t) in options {
                let chunk = &lib[ci];
                let mut b2 = state.b.clone();
                self.a.place(&mut b2, ci, cell);
                if joined(&b2) {
                    self.b = b2;
                    return Some(());
                }
                if matches!(b2.doors[target.0][target.1], Door::Sealed) {
                    continue;
                }
                let idx = b2.placed.len() - 1;
                for r in chunk
                    .routes
                    .iter()
                    .filter(|r| r.from == t && !fight_only(r))
                {
                    let s = &chunk.sockets[r.to];
                    let next = self.a.outside(chunk, cell, s);
                    if b2.taken.contains_key(&next)
                        || b2.doors[idx][r.to] != Door::Open
                        || !seen.insert(self.a.door_key(chunk, cell, s))
                    {
                        continue;
                    }
                    frontier.push(State {
                        b: b2.clone(),
                        door: (idx, r.to),
                        tiles: state.tiles + 1,
                        rank: state.tiles + 1 + manhattan(next),
                    });
                }
            }
            if frontier.is_empty() {
                break;
            }
        }
        note("close: no tiling")
    }

    fn run(&mut self) -> Option<Stage> {
        let lib = self.a.library;
        // The first chunk, entered from a side socket, with a way on that
        // doesn't need enemies.
        let mut starts = Vec::new();
        for &ci in &self.pool {
            let chunk = &lib[ci];
            for (t, s) in chunk.sockets.iter().enumerate() {
                if !matches!(s.side, Side::Left | Side::Right) {
                    continue;
                }
                for r in chunk
                    .routes
                    .iter()
                    .filter(|r| r.from == t && !fight_only(r))
                {
                    if chunk.sockets.len() == 2 {
                        starts.push((1.0, (ci, t, r.to)));
                    }
                }
            }
        }
        let (ci, t, u) = self.pick(&starts).or_else(|| note("start"))?;
        self.a.place(&mut self.b, ci, (0, 0));
        self.b.doors[0][t] = Door::Entrance;
        self.entrance = (0, t);
        if !self.free(&lib[ci], (0, 0), u) {
            return None;
        }
        let first = self
            .m
            .nodes
            .iter()
            .find(|n| n.1 == NodeKind::Start)?
            .0
            .clone();
        self.walk(first, (0, u), None, None, None)?;
        let exit = self.exit?;
        let a = self.a;
        self.b.doors[exit.0][exit.1] = Door::Exit;
        for doors in &mut self.b.doors {
            for d in doors.iter_mut() {
                if *d == Door::Open {
                    *d = Door::Sealed;
                }
            }
        }
        let (nodes, edges, node_of) = a.graph(&self.b);
        let entrance_node = node_of[&self.entrance];
        Some(a.finish(
            &self.b,
            &edges,
            nodes,
            entrance_node,
            &node_of,
            self.entrance,
            &[exit],
        ))
    }
}
