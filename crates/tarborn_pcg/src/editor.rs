//! The chunk editor's document: every edit a person can make to a chunk,
//! with snapping and undo, and no screen, mouse or engine in it.
//!
//! The editor works on a plain [`Chunk`], so what it saves is exactly what
//! the generator writes and the game loads. All tools snap to the grid.
//! Curved geometry is built from the same convex solids as everything else:
//! a slope is a right triangle, an arc is a fan of convex pieces.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::{EnemyKind, State};

use crate::chunk::{
    Chunk, ChunkError, ChunkParams, EnemySlot, Shape, Side, Socket, SocketKind, Via,
};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/editor.ron");

/// Tunables for the editor, from `assets/pcg/editor.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorParams {
    pub grid_divisions: u32,
    pub history_limit: usize,
    pub arc_segment_degrees: f32,
    pub arc_overlap: f32,
    pub min_extent: f32,
    pub pick_radius: f32,
    pub socket_width: f32,
    pub blank_wall: f32,
    pub blank_opening: f32,
    pub spike_height: f32,
    pub spike_corner_degrees: f32,
    pub surface_probe: f32,
    pub join_tolerance: f32,
    pub notice_reach: f32,
}

impl Default for EditorParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/editor.ron is valid")
    }
}

impl EditorParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// What a click landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    Solid(usize),
    Hazard(usize),
    Enemy(usize),
    Pickup(usize),
    Overheal(usize),
    Socket(usize),
    Via(usize),
    Spawn,
    Notice(usize),
}

/// The kind of solid ground a slope or arc makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hang {
    /// Solid below the line: a ramp or a hill.
    Floor,
    /// Solid above the line: an overhang or a ceiling slope.
    Ceiling,
}

/// A chunk being edited, with undo and redo.
#[derive(Clone, Debug)]
pub struct Editor {
    pub chunk: Chunk,
    pub params: EditorParams,
    pub chunk_params: ChunkParams,
    undo: Vec<Chunk>,
    redo: Vec<Chunk>,
    /// Changed since it was last saved or loaded.
    pub dirty: bool,
    /// Counts every change, undo and redo, so a screen can tell when to
    /// redraw.
    pub revision: u64,
}

impl Editor {
    pub fn new(chunk: Chunk, params: EditorParams, chunk_params: ChunkParams) -> Self {
        Self {
            chunk,
            params,
            chunk_params,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            revision: 0,
        }
    }

    /// A blank chunk `screens` screens big: a walled room open to the left
    /// and right at floor level, with the blob's spawn inside the left side.
    pub fn blank(
        id: &str,
        screens: (u32, u32),
        screen: Vec2,
        params: EditorParams,
        chunk_params: ChunkParams,
    ) -> Self {
        let size = screen * Vec2::new(screens.0.max(1) as f32, screens.1.max(1) as f32);
        let (w, o) = (params.blank_wall, params.blank_opening);
        let v = Vec2::new;
        let mut chunk = Chunk {
            id: id.to_string(),
            meta: crate::chunk::Meta {
                generator: "chunk editor".to_string(),
                ..Default::default()
            },
            bounds: (Vec2::ZERO, size),
            solids: vec![
                Shape::Rect(v(0.0, 0.0), v(size.x, w)),
                Shape::Rect(v(0.0, size.y - w), v(size.x, size.y)),
                Shape::Rect(v(0.0, w + o), v(w, size.y - w)),
                Shape::Rect(v(size.x - w, w + o), v(size.x, size.y - w)),
            ],
            hazards: vec![],
            pickups: vec![],
            overheal: vec![],
            enemies: vec![],
            sockets: vec![],
            reward_slots: vec![],
            routes: vec![],
            via: vec![],
            spawn: None,
            view: None,
            waves: vec![],
            notices: vec![],
        };
        let at = w + o * 0.5;
        for side in [Side::Left, Side::Right] {
            chunk.sockets.push(Socket {
                side,
                at,
                width: o,
                kind: SocketKind::Walk,
            });
        }
        let mut editor = Self::new(chunk, params, chunk_params);
        editor.chunk.spawn = Some(v(w + 2.0, w + 1.0));
        editor
    }

    /// The editing grid step.
    pub fn step(&self) -> f32 {
        self.chunk_params.cell / self.params.grid_divisions.max(1) as f32
    }

    /// `p` snapped to the editing grid.
    pub fn snap(&self, p: Vec2) -> Vec2 {
        let s = self.step();
        Vec2::new((p.x / s).round() * s, (p.y / s).round() * s)
    }

    fn snap_box(&self, a: Vec2, b: Vec2) -> (Vec2, Vec2) {
        let (a, b) = (self.snap(a), self.snap(b));
        (a.min(b), a.max(b))
    }

    // ----- history -----

    /// Records the chunk as it is now, before a change.
    fn record(&mut self) {
        self.undo.push(self.chunk.clone());
        if self.undo.len() > self.params.history_limit {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    /// Whether `edit` changed anything; only changes enter the history.
    fn edit(&mut self, edit: impl FnOnce(&mut Self)) -> bool {
        let before = self.chunk.clone();
        edit(self);
        if self.chunk == before {
            return false;
        }
        let after = std::mem::replace(&mut self.chunk, before);
        self.record();
        self.chunk = after;
        // What the bots measured, and the recipe it was generated from,
        // describe the chunk as it was.
        self.chunk.routes.clear();
        self.chunk.meta.source = None;
        self.revision += 1;
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// How many edits can be undone.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.chunk, prev));
        self.dirty = true;
        self.revision += 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.chunk, next));
        self.dirty = true;
        self.revision += 1;
        true
    }

    /// Marks the chunk as saved.
    pub fn saved(&mut self) {
        self.dirty = false;
    }

    // ----- ground -----

    /// Adds a solid box between two corners (snapped). Returns whether
    /// anything was added: a box with no area adds nothing.
    pub fn paint_box(&mut self, a: Vec2, b: Vec2) -> bool {
        let (min, max) = self.snap_box(a, b);
        if max.x <= min.x || max.y <= min.y {
            return false;
        }
        self.edit(|e| e.chunk.solids.push(Shape::Rect(min, max)))
    }

    /// Cuts a box out of the ground: boxes are trimmed (pieces thinner than
    /// `min_extent` go), and slopes and arc pieces the box touches are
    /// removed whole. Hazards the box touches go too.
    pub fn erase_box(&mut self, a: Vec2, b: Vec2) -> bool {
        let (min, max) = self.snap_box(a, b);
        let thin = self.params.min_extent;
        self.edit(|e| {
            let mut out = Vec::new();
            for shape in std::mem::take(&mut e.chunk.solids) {
                match shape {
                    Shape::Rect(lo, hi) => out.extend(subtract(lo, hi, min, max, thin)),
                    poly => {
                        if !overlaps(&poly, min, max) {
                            out.push(poly);
                        }
                    }
                }
            }
            e.chunk.solids = out;
            e.chunk.hazards.retain(|h| !overlaps(h, min, max));
        })
    }

    /// A slope between two points (snapped): the right triangle under the
    /// line (`Hang::Floor`) or over it (`Hang::Ceiling`).
    pub fn add_slope(&mut self, a: Vec2, b: Vec2, hang: Hang) -> bool {
        let (a, b) = (self.snap(a), self.snap(b));
        if a.x == b.x || a.y == b.y {
            return false;
        }
        let (lo, hi) = if a.y < b.y { (a, b) } else { (b, a) };
        let triangle = match hang {
            Hang::Floor => vec![lo, Vec2::new(hi.x, lo.y), hi],
            Hang::Ceiling => vec![hi, Vec2::new(lo.x, hi.y), lo],
        };
        self.edit(|e| e.chunk.solids.push(Shape::Poly(triangle)))
    }

    /// An arc of ground around `center` (snapped) from `from` to `to`
    /// degrees (counter-clockwise from the right), between `inner` and
    /// `outer` radii (snapped to the grid). An inner radius of 0 makes a
    /// filled hill or bowl; otherwise a curved strip. Built from convex
    /// pieces, one per `arc_segment_degrees` at most.
    pub fn add_arc(&mut self, center: Vec2, inner: f32, outer: f32, from: f32, to: f32) -> bool {
        let s = self.step();
        let (inner, outer) = ((inner / s).round() * s, (outer / s).round() * s);
        let sweep = to - from;
        if outer <= inner || inner < 0.0 || sweep.abs() < 1.0 || sweep.abs() > 360.0 {
            return false;
        }
        let center = self.snap(center);
        let pieces = (sweep.abs() / self.params.arc_segment_degrees.max(1.0)).ceil() as usize;
        let overlap = (self.params.arc_overlap / outer).to_degrees();
        let point = |r: f32, deg: f32| center + Vec2::from_angle(deg.to_radians()) * r;
        let mut shapes = Vec::new();
        for i in 0..pieces {
            let a0 = from + sweep * i as f32 / pieces as f32;
            let a1 = from + sweep * (i + 1) as f32 / pieces as f32;
            // Widen each piece a hair so neighbours overlap.
            let (a0, a1) = if sweep > 0.0 {
                (a0 - overlap * (i > 0) as u8 as f32, a1)
            } else {
                (a0, a1 + overlap * (i > 0) as u8 as f32)
            };
            shapes.push(Shape::Poly(if inner == 0.0 {
                vec![center, point(outer, a0), point(outer, a1)]
            } else {
                vec![
                    point(inner, a0),
                    point(outer, a0),
                    point(outer, a1),
                    point(inner, a1),
                ]
            }));
        }
        self.edit(|e| e.chunk.solids.extend(shapes))
    }

    /// The arc three clicked points describe: the centre, the point where
    /// the arc begins (its distance from the centre is the radius, snapped
    /// to the grid) and the point it ends towards. It takes the shorter way
    /// round, or the longer one when `flip` is set. Returns the centre, the
    /// radius and the start and end angles in degrees.
    pub fn arc_points(
        &self,
        center: Vec2,
        start: Vec2,
        end: Vec2,
        flip: bool,
    ) -> Option<(Vec2, f32, f32, f32)> {
        let s = self.step();
        let center = self.snap(center);
        let (a, b) = (start - center, end - center);
        let radius = (a.length() / s).round() * s;
        if radius < s || b.length() < s * 0.5 {
            return None;
        }
        let from = a.y.atan2(a.x).to_degrees();
        let mut sweep = (b.y.atan2(b.x).to_degrees() - from).rem_euclid(360.0);
        if sweep > 180.0 {
            sweep -= 360.0;
        }
        if flip {
            sweep -= 360.0 * if sweep < 0.0 { -1.0 } else { 1.0 };
        }
        (sweep.abs() >= 1.0).then_some((center, radius, from, from + sweep))
    }

    /// A curved strip of ground `squares` grid squares thick on the inside
    /// of the arc [`Self::arc_points`] describes; 0 squares fills it to the
    /// centre.
    pub fn add_arc_points(
        &mut self,
        center: Vec2,
        start: Vec2,
        end: Vec2,
        squares: u32,
        flip: bool,
    ) -> bool {
        let Some((center, radius, from, to)) = self.arc_points(center, start, end, flip) else {
            return false;
        };
        let inner = if squares == 0 {
            0.0
        } else {
            (radius - squares as f32 * self.step()).max(0.0)
        };
        self.add_arc(center, inner, radius, from, to)
    }

    /// The ground surface under `at` as a chain of edges, each running with
    /// open air on its right. It follows the surface round slight bends
    /// (arc pieces, ground made of several boxes) and stops at the first
    /// angle sharper than `spike_corner_degrees`.
    pub fn surface_at(&self, at: Vec2) -> Option<Vec<(Vec2, Vec2)>> {
        let p = &self.params;
        let mut edges: Vec<(Vec2, Vec2)> = Vec::new();
        for solid in &self.chunk.solids {
            let mut v = corners(solid);
            let area: f32 = (0..v.len())
                .map(|i| v[i].perp_dot(v[(i + 1) % v.len()]))
                .sum();
            if area < 0.0 {
                v.reverse();
            }
            for i in 0..v.len() {
                let (a, b) = (v[i], v[(i + 1) % v.len()]);
                if (b - a).length() < 1e-4 {
                    continue;
                }
                // The stretch of the edge with open air in front of it:
                // what is left once every solid's share of the edge, seen
                // from just outside it, is taken away.
                let n = Vec2::new(b.y - a.y, a.x - b.x).normalize() * p.surface_probe;
                let mut buried: Vec<(f32, f32)> = self
                    .chunk
                    .solids
                    .iter()
                    .filter_map(|s| clip(s, a + n, b + n))
                    .collect();
                buried.sort_by(|x, y| x.0.total_cmp(&y.0));
                let mut seen = 0.0;
                for (lo, hi) in buried.into_iter().chain([(1.0, 1.0)]) {
                    if lo > seen && (lo - seen) * (b - a).length() > p.join_tolerance {
                        edges.push((a + (b - a) * seen, a + (b - a) * lo));
                    }
                    seen = seen.max(hi);
                }
            }
        }
        let start = edges
            .iter()
            .map(|&e| (e, distance_to_segment(at, e.0, e.1)))
            .filter(|(_, d)| *d <= p.pick_radius)
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        let corner = p.spike_corner_degrees.to_radians().cos();
        let (tol, mut chain) = (p.join_tolerance, vec![start]);
        // Forward from the end of the chain, then backward from its start.
        for forward in [true, false] {
            for _ in 0..edges.len() {
                let (a, b) = if forward {
                    chain[chain.len() - 1]
                } else {
                    chain[0]
                };
                let (joint, dir) = if forward { (b, b - a) } else { (a, b - a) };
                let next = edges
                    .iter()
                    .filter_map(|&(c, d)| {
                        if distance_to_segment(joint, c, d) > tol {
                            return None;
                        }
                        // The piece of that edge past the joint.
                        let piece = if forward { (joint, d) } else { (c, joint) };
                        let along = piece.1 - piece.0;
                        if along.length() <= tol {
                            return None;
                        }
                        let cos = dir.normalize().dot(along.normalize());
                        (cos >= corner && (c, d) != (a, b)).then_some((piece, cos))
                    })
                    .max_by(|x, y| x.1.total_cmp(&y.1))
                    .map(|(piece, _)| piece);
                let Some(piece) = next else { break };
                // Round a closed outline, stop where it began.
                let closes = if forward { piece.1 } else { piece.0 }.distance(if forward {
                    chain[0].0
                } else {
                    chain[chain.len() - 1].1
                }) <= tol;
                if forward {
                    chain.push(piece);
                } else {
                    chain.insert(0, piece);
                }
                if closes {
                    break;
                }
            }
        }
        Some(chain)
    }

    /// Spikes along the surface under `at` up to the next angle, or, when
    /// `until` is given, only between the two points along it. Each edge
    /// gets a thin hazard `spike_height` deep standing on it.
    pub fn add_spikes(&mut self, at: Vec2, until: Option<Vec2>) -> bool {
        let Some(chain) = self.surface_at(at) else {
            return false;
        };
        let lengths: Vec<f32> = chain.iter().map(|(a, b)| a.distance(*b)).collect();
        let along = |q: Vec2| {
            let mut best = (f32::INFINITY, 0.0);
            let mut done = 0.0;
            for (&(a, b), &len) in chain.iter().zip(&lengths) {
                let t = ((q - a).dot(b - a) / (len * len)).clamp(0.0, 1.0);
                let d = q.distance(a + (b - a) * t);
                if d < best.0 {
                    best = (d, done + t * len);
                }
                done += len;
            }
            best.1
        };
        let total: f32 = lengths.iter().sum();
        let (lo, hi) = match until {
            Some(q) => {
                let (s, t) = (along(at), along(q));
                (s.min(t), s.max(t))
            }
            None => (0.0, total),
        };
        let height = self.params.spike_height;
        let mut shapes = Vec::new();
        let mut done = 0.0;
        for (&(a, b), &len) in chain.iter().zip(&lengths) {
            let (from, to) = ((lo - done).max(0.0), (hi - done).min(len));
            done += len;
            if to - from < self.params.min_extent.min(len) * 0.5 || to <= from {
                continue;
            }
            let dir = (b - a) / len;
            let (p, q) = (a + dir * from, a + dir * to);
            let n = Vec2::new(dir.y, -dir.x) * height;
            shapes.push(Shape::Poly(vec![q, p, p + n, q + n]));
        }
        if shapes.is_empty() {
            return false;
        }
        self.edit(|e| e.chunk.hazards.extend(shapes))
    }

    /// Spikes and the like: a hazard box between two corners.
    pub fn paint_hazard(&mut self, a: Vec2, b: Vec2) -> bool {
        let (min, max) = self.snap_box(a, b);
        if max.x <= min.x || max.y <= min.y {
            return false;
        }
        self.edit(|e| e.chunk.hazards.push(Shape::Rect(min, max)))
    }

    // ----- things in the chunk -----

    /// A sign standing at `at` (snapped), pointing right, with its title and
    /// words. Returns its place in the chunk's list.
    pub fn add_notice(&mut self, at: Vec2, title: &str, text: &str) -> Option<usize> {
        let at = self.snap(at);
        let notice = crate::tutorial::Notice {
            at,
            title: title.to_string(),
            text: text.to_string(),
            points: Vec2::X,
            reach: self.params.notice_reach,
        };
        self.edit(|e| e.chunk.notices.push(notice))
            .then(|| self.chunk.notices.len() - 1)
    }

    /// Rewrites a sign's title and words (one undo step).
    pub fn set_notice(&mut self, i: usize, title: &str, text: &str) -> bool {
        if i >= self.chunk.notices.len() {
            return false;
        }
        self.edit(|e| {
            e.chunk.notices[i].title = title.to_string();
            e.chunk.notices[i].text = text.to_string();
        })
    }

    /// Turns a sign to point the other way.
    pub fn flip_notice(&mut self, i: usize) -> bool {
        if i >= self.chunk.notices.len() {
            return false;
        }
        self.edit(|e| e.chunk.notices[i].points = -e.chunk.notices[i].points)
    }

    pub fn add_enemy(&mut self, kind: EnemyKind, at: Vec2, facing: f32) -> bool {
        let at = self.snap(at);
        self.edit(|e| {
            e.chunk.enemies.push(EnemySlot {
                kind,
                at,
                facing: if facing < 0.0 { -1.0 } else { 1.0 },
                state: State::Unaware,
            })
        })
    }

    pub fn add_pickup(&mut self, at: Vec2, overheal: bool) -> bool {
        let at = self.snap(at);
        self.edit(|e| {
            if overheal {
                e.chunk.overheal.push(at)
            } else {
                e.chunk.pickups.push(at)
            }
        })
    }

    pub fn set_spawn(&mut self, at: Vec2) -> bool {
        let at = self.snap(at);
        self.edit(|e| e.chunk.spawn = Some(at))
    }

    /// A checkpoint for the bots on the route `from` to `to`.
    pub fn add_via(&mut self, from: usize, to: usize, at: Vec2) -> bool {
        let at = self.snap(at);
        self.edit(|e| e.chunk.via.push(Via { from, to, at }))
    }

    /// Opens a socket where a drag along the chunk's border lands: the
    /// nearest border to `a`, centred on `a` and `b`'s midpoint along it
    /// (or `socket_width` wide when `a == b`), snapped to the grid.
    pub fn add_socket(&mut self, a: Vec2, b: Vec2, kind: SocketKind) -> bool {
        let (min, max) = self.chunk.bounds;
        let dists = [
            (Side::Left, (a.x - min.x).abs()),
            (Side::Right, (a.x - max.x).abs()),
            (Side::Bottom, (a.y - min.y).abs()),
            (Side::Top, (a.y - max.y).abs()),
        ];
        let side = dists
            .into_iter()
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(s, _)| s)
            .expect("four sides");
        let along = |p: Vec2| match side {
            Side::Left | Side::Right => p.y,
            Side::Top | Side::Bottom => p.x,
        };
        let (lo, hi) = (along(a).min(along(b)), along(a).max(along(b)));
        let s = self.chunk_params.cell;
        let width = if hi - lo < s {
            self.params.socket_width
        } else {
            hi - lo
        };
        let width = (width / s).round().max(1.0) * s;
        let at = ((lo + hi) * 0.5 / s).round() * s;
        let socket = Socket {
            side,
            at,
            width,
            kind,
        };
        self.edit(|e| e.chunk.sockets.push(socket))
    }

    /// Resizes the chunk to whole cells, keeping its lower-left corner.
    pub fn resize(&mut self, size: Vec2) -> bool {
        let s = self.chunk_params.cell;
        let size = (size / s).round().max(Vec2::ONE) * s;
        let min = self.chunk.bounds.0;
        self.edit(|e| e.chunk.bounds.1 = min + size)
    }

    // ----- picking and deleting -----

    /// What is under `p`: point objects first (nearest within `pick_radius`),
    /// then sockets, hazards and solids (the topmost, i.e. last drawn).
    pub fn pick(&self, p: Vec2) -> Option<Picked> {
        let r = self.params.pick_radius;
        let c = &self.chunk;
        let nearest = |points: Vec<(Picked, Vec2)>| {
            points
                .into_iter()
                .map(|(k, q)| (k, q.distance(p)))
                .filter(|(_, d)| *d <= r)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| k)
        };
        let mut points: Vec<(Picked, Vec2)> = Vec::new();
        points.extend(c.spawn.map(|q| (Picked::Spawn, q)));
        points.extend(
            c.enemies
                .iter()
                .enumerate()
                .map(|(i, e)| (Picked::Enemy(i), e.at)),
        );
        points.extend(
            c.pickups
                .iter()
                .enumerate()
                .map(|(i, &q)| (Picked::Pickup(i), q)),
        );
        points.extend(
            c.overheal
                .iter()
                .enumerate()
                .map(|(i, &q)| (Picked::Overheal(i), q)),
        );
        points.extend(
            c.notices
                .iter()
                .enumerate()
                .map(|(i, n)| (Picked::Notice(i), n.at)),
        );
        points.extend(
            c.via
                .iter()
                .enumerate()
                .map(|(i, v)| (Picked::Via(i), v.at)),
        );
        if let Some(k) = nearest(points) {
            return Some(k);
        }
        for (i, s) in c.sockets.iter().enumerate() {
            let (a, b) = s.ends(c.bounds);
            let mid = (a + b) * 0.5;
            if (p - mid)
                .abs()
                .cmpge((b - a).abs() * 0.5 + Vec2::splat(r))
                .any()
            {
                continue;
            }
            return Some(Picked::Socket(i));
        }
        let inside = |shape: &Shape| contains(shape, p);
        if let Some(i) = c.hazards.iter().rposition(inside) {
            return Some(Picked::Hazard(i));
        }
        c.solids.iter().rposition(inside).map(Picked::Solid)
    }

    /// Removes what is under `p`. Removing a socket also drops the routes
    /// and checkpoints that name it and renumbers the rest.
    pub fn delete_at(&mut self, p: Vec2) -> bool {
        let Some(picked) = self.pick(p) else {
            return false;
        };
        self.delete(picked)
    }

    pub fn delete(&mut self, picked: Picked) -> bool {
        self.edit(|e| {
            let c = &mut e.chunk;
            match picked {
                Picked::Solid(i) => {
                    c.solids.remove(i);
                }
                Picked::Hazard(i) => {
                    c.hazards.remove(i);
                }
                Picked::Enemy(i) => {
                    c.enemies.remove(i);
                }
                Picked::Pickup(i) => {
                    c.pickups.remove(i);
                }
                Picked::Overheal(i) => {
                    c.overheal.remove(i);
                }
                Picked::Via(i) => {
                    c.via.remove(i);
                }
                Picked::Notice(i) => {
                    c.notices.remove(i);
                }
                Picked::Spawn => c.spawn = None,
                Picked::Socket(i) => {
                    c.sockets.remove(i);
                    let keep = |n: usize| n != i;
                    let shift = |n: usize| if n > i { n - 1 } else { n };
                    c.routes.retain(|r| keep(r.from) && keep(r.to));
                    c.via.retain(|v| keep(v.from) && keep(v.to));
                    for r in &mut c.routes {
                        r.from = shift(r.from);
                        r.to = shift(r.to);
                    }
                    for v in &mut c.via {
                        v.from = shift(v.from);
                        v.to = shift(v.to);
                    }
                    c.reward_slots.retain(|s| keep(s.socket));
                    for s in &mut c.reward_slots {
                        s.socket = shift(s.socket);
                    }
                }
            }
            // Measured routes belong to the geometry they were measured on.
            if !matches!(picked, Picked::Spawn) {
                e.chunk.routes.clear();
            }
        })
    }

    /// Everything wrong with the chunk's data, as the checker would list it.
    pub fn problems(&self) -> Vec<String> {
        match self.chunk.validate(&self.chunk_params) {
            Ok(()) => Vec::new(),
            Err(ChunkError::Invalid(p)) => p,
            Err(e) => vec![e.to_string()],
        }
    }
}

fn corners(shape: &Shape) -> Vec<Vec2> {
    match shape {
        Shape::Rect(min, max) => vec![*min, Vec2::new(max.x, min.y), *max, Vec2::new(min.x, max.y)],
        Shape::Poly(v) => v.clone(),
    }
}

/// The part of the segment `a`..`b` inside the convex shape, as the range
/// of positions along it (0 at `a`, 1 at `b`).
fn clip(shape: &Shape, a: Vec2, b: Vec2) -> Option<(f32, f32)> {
    let mut v = corners(shape);
    let area: f32 = (0..v.len())
        .map(|i| v[i].perp_dot(v[(i + 1) % v.len()]))
        .sum();
    if area < 0.0 {
        v.reverse();
    }
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    let d = b - a;
    for i in 0..v.len() {
        let (p, q) = (v[i], v[(i + 1) % v.len()]);
        // Inside is on the left of every edge of a counter-clockwise shape.
        let (side, rate) = ((q - p).perp_dot(a - p), (q - p).perp_dot(d));
        if rate.abs() < 1e-9 {
            if side < 0.0 {
                return None;
            }
        } else if rate > 0.0 {
            lo = lo.max(-side / rate);
        } else {
            hi = hi.min(-side / rate);
        }
    }
    (lo < hi).then_some((lo, hi))
}

/// How far `p` is from the segment `a`..`b`.
fn distance_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Whether `p` is inside the convex shape.
fn contains(shape: &Shape, p: Vec2) -> bool {
    let v = corners(shape);
    let n = v.len();
    let side = |i: usize| (v[(i + 1) % n] - v[i]).perp_dot(p - v[i]);
    let signs: Vec<f32> = (0..n).map(side).collect();
    signs.iter().all(|&s| s >= 0.0) || signs.iter().all(|&s| s <= 0.0)
}

/// Whether the shape's bounding box meets the box `min`..`max`.
fn overlaps(shape: &Shape, min: Vec2, max: Vec2) -> bool {
    let v = corners(shape);
    let lo = v.iter().fold(Vec2::splat(f32::INFINITY), |a, &b| a.min(b));
    let hi = v
        .iter()
        .fold(Vec2::splat(f32::NEG_INFINITY), |a, &b| a.max(b));
    lo.x < max.x && hi.x > min.x && lo.y < max.y && hi.y > min.y
}

/// The box `lo`..`hi` with the box `cut_lo`..`cut_hi` taken out, as up to
/// four boxes; pieces under `thin` wide or tall are dropped.
fn subtract(lo: Vec2, hi: Vec2, cut_lo: Vec2, cut_hi: Vec2, thin: f32) -> Vec<Shape> {
    if !(lo.x < cut_hi.x && hi.x > cut_lo.x && lo.y < cut_hi.y && hi.y > cut_lo.y) {
        return vec![Shape::Rect(lo, hi)];
    }
    let (x0, x1) = (cut_lo.x.max(lo.x), cut_hi.x.min(hi.x));
    let v = Vec2::new;
    [
        (lo, v(x0, hi.y)),
        (v(x1, lo.y), hi),
        (v(x0, lo.y), v(x1, cut_lo.y.max(lo.y))),
        (v(x0, cut_hi.y.min(hi.y)), v(x1, hi.y)),
    ]
    .into_iter()
    .filter(|(a, b)| b.x - a.x >= thin && b.y - a.y >= thin)
    .map(|(a, b)| Shape::Rect(a, b))
    .collect()
}
