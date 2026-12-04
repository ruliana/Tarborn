//! The chunk editor's document: every edit a person can make to a chunk,
//! with snapping and undo, and no screen, mouse or engine in it.
//!
//! The editor works on a plain [`Chunk`], so what it saves is exactly what
//! the generator writes and the game loads. All tools snap to the grid.
//! What it edits is the chunk's [`Feature`]s (boxes, ramps, arcs, spikes);
//! the polygons the simulation uses are compiled from them after every edit,
//! so nothing is ever edited twice. One grid rule serves every tool: every
//! point you click snaps to the grid intersection nearest it, and the
//! things you make run between such points. A thing you make is one
//! feature, and picking or deleting it takes the whole feature.

use std::path::Path;

use crate::chunk::{EnemyKind, State};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::level::Edge;

use crate::chunk::{
    Chunk, ChunkError, ChunkParams, EnemySlot, Gate, PaintSlot, PropSlot, Shape, Side, Socket,
    SocketKind,
};
use crate::feature::{self, Compiled, Feature, SurfaceProperty};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/editor.ron");

/// Tunables for the editor, from `assets/pcg/editor.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorParams {
    pub history_limit: usize,
    pub pick_radius: f32,
    pub socket_width: f32,
    pub blank_wall: f32,
    pub blank_opening: f32,
    pub surface_corner_degrees: f32,
    pub arc_angle_snap: f32,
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
    /// A feature of the chunk (ground or spikes), whole.
    Feature(usize),
    Enemy(usize),
    Socket(usize),
    Spawn,
    Notice(usize),
    /// A flammable prop, by its place in the chunk's list.
    Prop(usize),
    /// A flat patch of colour, by its place in the chunk's list.
    Paint(usize),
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
    /// What the chunk's features compile to, with the feature each polygon
    /// came from. Kept in step by every change.
    pub built: Compiled,
    undo: Vec<Chunk>,
    redo: Vec<Chunk>,
    /// Changed since it was last saved or loaded.
    pub dirty: bool,
    /// Counts every change, undo and redo, so a screen can tell when to
    /// redraw.
    pub revision: u64,
}

impl Editor {
    /// Edits `chunk`. A chunk of plain polygons (the generator's) is given
    /// features first.
    pub fn new(mut chunk: Chunk, params: EditorParams, chunk_params: ChunkParams) -> Self {
        chunk.adopt();
        chunk.compile(&chunk_params);
        let built = feature::compile(&chunk.features, &chunk_params);
        Self {
            chunk,
            params,
            chunk_params,
            built,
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
            format: crate::chunk::CHUNK_FORMAT,
            id: id.to_string(),
            meta: crate::chunk::Meta {
                generator: "chunk editor".to_string(),
                ..Default::default()
            },
            bounds: (Vec2::ZERO, size),
            features: vec![
                Feature::Rect(v(0.0, 0.0), v(size.x, w)),
                Feature::Rect(v(0.0, size.y - w), v(size.x, size.y)),
                Feature::Rect(v(0.0, w + o), v(w, size.y - w)),
                Feature::Rect(v(size.x - w, w + o), v(size.x, size.y - w)),
            ],
            solids: vec![],
            hazards: vec![],
            water: vec![],
            props: vec![],
            paints: vec![],
            situations: vec![],
            coats: Vec::new(),
            enemies: vec![],
            sockets: vec![],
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
                gate: if side == Side::Left {
                    crate::chunk::Gate::Entry
                } else {
                    crate::chunk::Gate::Exit
                },
            });
        }
        let mut editor = Self::new(chunk, params, chunk_params);
        editor.chunk.spawn = Some(v(w + 2.0, w + 1.0));
        editor
    }

    /// The editing grid step: the chunk grid, the one grid sockets and
    /// bounds already have to sit on.
    pub fn step(&self) -> f32 {
        self.chunk_params.cell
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

    /// Compiles the features again, after any change to them.
    fn rebuild(&mut self) {
        self.chunk.compile(&self.chunk_params);
        self.built = feature::compile(&self.chunk.features, &self.chunk_params);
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
        feature::prune(&mut self.chunk.features, &self.chunk_params);
        self.chunk.compile(&self.chunk_params);
        if self.chunk == before {
            return false;
        }
        let after = std::mem::replace(&mut self.chunk, before);
        self.record();
        self.chunk = after;
        // The recipe it was generated from describes the chunk as it was.
        self.chunk.meta.source = None;
        self.rebuild();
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
        self.rebuild();
        self.dirty = true;
        self.revision += 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.chunk, next));
        self.rebuild();
        self.dirty = true;
        self.revision += 1;
        true
    }

    /// Marks the chunk as saved.
    pub fn saved(&mut self) {
        self.dirty = false;
    }

    // ----- ground -----

    /// Adds a box of ground between two corners (snapped). Returns whether
    /// anything was added: a box with no area adds nothing.
    pub fn paint_box(&mut self, a: Vec2, b: Vec2) -> bool {
        let (min, max) = self.snap_box(a, b);
        if max.x <= min.x || max.y <= min.y {
            return false;
        }
        self.edit(|e| e.chunk.features.push(Feature::Rect(min, max)))
    }

    /// Cuts a box (snapped) out of the ground. It is exact: every box of
    /// ground it touches is trimmed to what is left. Ramps, hills and arcs
    /// are never cut in part; delete them whole.
    pub fn erase_box(&mut self, a: Vec2, b: Vec2) -> bool {
        let (min, max) = self.snap_box(a, b);
        self.edit(|e| {
            let mut out = Vec::new();
            for f in std::mem::take(&mut e.chunk.features) {
                match f {
                    Feature::Rect(lo, hi) => out.extend(subtract(lo, hi, min, max)),
                    other => out.push(other),
                }
            }
            e.chunk.features = out;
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
        let base = match hang {
            Hang::Floor => lo.y,
            Hang::Ceiling => hi.y,
        };
        self.edit(|e| {
            e.chunk.features.push(Feature::Ramp {
                from: lo,
                to: hi,
                base,
            })
        })
    }

    /// The arc three clicked points describe: the centre, the point where
    /// the arc begins (its distance from the centre is the radius, snapped
    /// to the grid) and the point it ends towards. It takes the shorter way
    /// round, or the longer one when `flip` is set. Angles snap to
    /// `arc_angle_snap`. Returns the centre, the radius and the start and
    /// end angles in degrees.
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
        if radius < s.max(self.chunk_params.min_arc_radius) || b.length() < s * 0.5 {
            return None;
        }
        let snap = self.params.arc_angle_snap.max(0.0);
        let round = |deg: f32| {
            if snap > 0.0 {
                (deg / snap).round() * snap
            } else {
                deg
            }
        };
        let from = round(a.y.atan2(a.x).to_degrees());
        let to = round(b.y.atan2(b.x).to_degrees());
        let mut sweep = (to - from).rem_euclid(360.0);
        if sweep > 180.0 {
            sweep -= 360.0;
        }
        if flip {
            sweep -= 360.0 * if sweep < 0.0 { -1.0 } else { 1.0 };
        }
        (sweep.abs() >= 1.0).then_some((center, radius, from, from + sweep))
    }

    /// The arc feature the three points and a thickness in grid squares
    /// make; 0 squares fills it to the centre.
    pub fn arc_feature(
        &self,
        center: Vec2,
        start: Vec2,
        end: Vec2,
        squares: u32,
        flip: bool,
    ) -> Option<Feature> {
        let (center, radius, from, to) = self.arc_points(center, start, end, flip)?;
        // A strip too thick to leave an arc of the minimum radius on its
        // inside is filled to the centre instead.
        let wanted = squares as f32 * self.step();
        let thickness = if squares == 0 || radius - wanted < self.chunk_params.min_arc_radius {
            -radius
        } else {
            -wanted
        };
        Some(Feature::Arc {
            center,
            radius,
            from,
            to,
            thickness,
        })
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
        let Some(arc) = self.arc_feature(center, start, end, squares, flip) else {
            return false;
        };
        self.edit(|e| e.chunk.features.push(arc))
    }

    /// Every stretch of ground edge with open air in front of it, with the
    /// air on the right. Arcs stay arcs.
    fn open_edges(&self) -> Vec<Edge> {
        let (p, cp) = (&self.params, &self.chunk_params);
        let mut edges: Vec<Edge> = Vec::new();
        for shape in &self.chunk.solids {
            for edge in shape.solid().edges() {
                let len = edge.length();
                if len < 1e-4 {
                    continue;
                }
                // The stretch of the edge with open air in front of it:
                // what is left once every solid's share of the edge, seen
                // from just outside it, is taken away. As fractions of it.
                let buried = match edge {
                    Edge::Line { from, to } => {
                        let n = edge.right_at(0.0) * cp.surface_probe;
                        let mut spans: Vec<(f32, f32)> = self
                            .chunk
                            .solids
                            .iter()
                            .filter_map(|s| clip(s, from + n, to + n, cp.arc_tolerance))
                            .collect();
                        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
                        spans
                    }
                    Edge::Arc { .. } => self.buried_spans(&edge),
                };
                let mut seen = 0.0;
                for (lo, hi) in buried.into_iter().chain([(1.0, 1.0)]) {
                    if lo > seen && (lo - seen) * len > p.join_tolerance {
                        edges.push(match edge {
                            Edge::Line { from, to } => Edge::Line {
                                from: from + (to - from) * seen,
                                to: from + (to - from) * lo,
                            },
                            _ => edge.part(seen * len, lo * len),
                        });
                    }
                    seen = seen.max(hi);
                }
            }
        }
        edges
    }

    /// The stretches of a curved edge (as fractions of it) with solid ground
    /// just in front of them, found by looking along it one eighth of a grid
    /// cell at a time and closing in on each change.
    fn buried_spans(&self, edge: &Edge) -> Vec<(f32, f32)> {
        let cp = &self.chunk_params;
        let len = edge.length();
        let solids: Vec<tarborn_sim::Solid> = self.chunk.solids.iter().map(Shape::solid).collect();
        let covered = |t: f32| {
            let s = t * len;
            let at = edge.point_at(s) + edge.right_at(s) * cp.surface_probe;
            solids.iter().any(|g| g.penetration(at, 0.0).is_some())
        };
        // math: an eighth of a cell, and a bisection deep enough to settle.
        let steps = ((len / (cp.cell / 8.0)).ceil() as usize).max(1);
        let mut spans = Vec::new();
        let mut state = covered(0.0);
        let mut start = 0.0;
        for i in 1..=steps {
            let (t0, t1) = ((i - 1) as f32 / steps as f32, i as f32 / steps as f32);
            let now = covered(t1);
            if now != state {
                let (mut lo, mut hi) = (t0, t1);
                for _ in 0..24 {
                    let mid = (lo + hi) * 0.5; // math: bisection
                    if covered(mid) == state {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let change = (lo + hi) * 0.5; // math: bisection
                if now {
                    start = change;
                } else {
                    spans.push((start, change));
                }
                state = now;
            }
        }
        if state {
            spans.push((start, 1.0));
        }
        spans
    }

    /// The ground surface under `at` as a chain of edges, each running with
    /// open air on its right. It follows the surface round slight bends
    /// (arcs, ground made of several boxes) and stops at the first angle
    /// sharper than `surface_corner_degrees`.
    pub fn surface_at(&self, at: Vec2) -> Option<Vec<Edge>> {
        let p = &self.params;
        let edges = self.open_edges();
        let start = *edges
            .iter()
            .map(|e| (e, e.closest_point(at).distance(at)))
            .filter(|(_, d)| *d <= p.pick_radius)
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        let corner = p.surface_corner_degrees.to_radians().cos();
        let (tol, mut chain) = (p.join_tolerance, vec![start]);
        // Forward from the end of the chain, then backward from its start.
        for forward in [true, false] {
            for _ in 0..edges.len() {
                let last = if forward {
                    chain[chain.len() - 1]
                } else {
                    chain[0]
                };
                let (joint, dir) = if forward {
                    (last.to(), last.tangent_at(last.length()))
                } else {
                    (last.from(), last.tangent_at(0.0))
                };
                let next = edges
                    .iter()
                    .filter_map(|c| {
                        if c.closest_point(joint).distance(joint) > tol {
                            return None;
                        }
                        // The piece of that edge past the joint.
                        let s = c.nearest_s(joint);
                        let piece = if forward {
                            c.part(s, c.length())
                        } else {
                            c.part(0.0, s)
                        };
                        if piece.length() <= tol {
                            return None;
                        }
                        let heading = if forward {
                            piece.tangent_at(0.0)
                        } else {
                            piece.tangent_at(piece.length())
                        };
                        let cos = dir.dot(heading);
                        (cos >= corner && *c != last).then_some((piece, cos))
                    })
                    .max_by(|x, y| x.1.total_cmp(&y.1))
                    .map(|(piece, _)| piece);
                let Some(piece) = next else { break };
                // Round a closed outline, stop where it began.
                let closes = if forward {
                    piece.to().distance(chain[0].from())
                } else {
                    piece.from().distance(chain[chain.len() - 1].to())
                } <= tol;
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

    /// A property (spikes, oil, a cushion) along the surface under `at` up
    /// to the next angle, or, when `until` is given, only between the two
    /// points along it. It is one feature that lies on the ground beneath
    /// it: take the ground away and it goes with it.
    pub fn add_surface(
        &mut self,
        property: SurfaceProperty,
        at: Vec2,
        until: Option<Vec2>,
    ) -> bool {
        let Some(chain) = self.surface_at(at) else {
            return false;
        };
        let lengths: Vec<f32> = chain.iter().map(Edge::length).collect();
        let along = |q: Vec2| {
            let mut best = (f32::INFINITY, 0.0);
            let mut done = 0.0;
            for (edge, &len) in chain.iter().zip(&lengths) {
                let d = edge.closest_point(q).distance(q);
                if d < best.0 {
                    best = (d, done + edge.nearest_s(q));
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
        let mut parts: Vec<Edge> = Vec::new();
        let mut done = 0.0;
        for (edge, &len) in chain.iter().zip(&lengths) {
            let (from, to) = ((lo - done).max(0.0), (hi - done).min(len));
            done += len;
            if to <= from {
                continue;
            }
            parts.push(edge.part(from, to));
        }
        if parts.is_empty() {
            return false;
        }
        let (path, bulges) = feature::edges_path(&parts);
        self.edit(|e| {
            e.chunk.features.push(Feature::Surface {
                property,
                path,
                bulges,
            })
        })
    }

    // ----- props, water, gates and tags -----

    /// The materials a prop can be made of: the flammable ones in
    /// `materials.ron`, by name.
    pub fn prop_materials() -> Vec<String> {
        tarborn_sim::props::MaterialSet::built_in()
            .materials
            .iter()
            .filter(|(_, m)| m.flammable)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// A prop of `material`: a box between two corners (snapped), inside
    /// the chunk. Refused for a material that is not flammable, one that is
    /// not in `materials.ron`, a box with no area or one outside the bounds.
    pub fn add_prop(&mut self, material: &str, a: Vec2, b: Vec2) -> bool {
        let flammable = tarborn_sim::props::MaterialSet::built_in()
            .get(material)
            .is_some_and(|m| m.flammable);
        let (min, max) = self.snap_box(a, b);
        if !flammable || !self.box_fits(min, max) {
            return false;
        }
        let slot = PropSlot {
            shape: Shape::Rect(min, max),
            material: material.to_string(),
        };
        self.edit(|e| e.chunk.props.push(slot))
    }

    /// Colours the ground under `at` with `color` (a name in the dressing
    /// set's palette): a paint the shape of that solid, whatever it is (box,
    /// triangle, arc). Painting a painted solid again changes its colour.
    /// Refused where there is no ground, and for a blank colour name.
    pub fn paint_solid(&mut self, at: Vec2, color: &str) -> bool {
        let color = color.trim();
        let slack = self.chunk_params.snap_epsilon;
        let Some(shape) = self
            .chunk
            .solids
            .iter()
            .rev()
            .find(|s| contains(s, at, slack))
            .cloned()
        else {
            return false;
        };
        if color.is_empty() {
            return false;
        }
        self.edit(|e| {
            let paints = &mut e.chunk.paints;
            match paints.iter_mut().find(|p| p.shape == shape) {
                Some(p) => p.color = color.to_string(),
                None => paints.push(PaintSlot {
                    shape,
                    color: color.to_string(),
                }),
            }
        })
    }

    /// Moves the solid under `at` `by` steps in depth among the ground:
    /// positive is forward (in front of what it overlaps), negative back.
    /// The order the ground is placed in is its depth order, so this moves
    /// the feature in the list, passing over spikes, water and the like.
    /// Refused where there is no ground under `at` or when it can go no
    /// further. One undo step.
    pub fn move_solid(&mut self, at: Vec2, by: i32) -> bool {
        let Some(Picked::Feature(from)) = self.pick(at) else {
            return false;
        };
        let ground = |e: &Self, i: usize| {
            !e.chunk.features[i].is_coating() && !matches!(e.chunk.features[i], Feature::Water(_))
        };
        if !ground(self, from) {
            return false;
        }
        // The next ground feature in the direction, past anything else.
        let mut to = from;
        let mut steps = by;
        while steps != 0 {
            let next = if steps > 0 {
                to.checked_add(1)
            } else {
                to.checked_sub(1)
            };
            let Some(n) = next.filter(|n| *n < self.chunk.features.len()) else {
                break;
            };
            to = n;
            if ground(self, to) {
                steps -= steps.signum();
            }
        }
        if to == from || steps != 0 {
            return false;
        }
        self.edit(|e| {
            let f = e.chunk.features.remove(from);
            e.chunk.features.insert(to, f);
        })
    }

    /// Takes the paint off the ground under `at`, so it is dressed again: every
    /// paint of exactly that solid's shape goes. Refused where there is no
    /// ground or nothing painted on it.
    pub fn unpaint_solid(&mut self, at: Vec2) -> bool {
        let slack = self.chunk_params.snap_epsilon;
        let Some(shape) = self
            .chunk
            .solids
            .iter()
            .rev()
            .find(|s| contains(s, at, slack))
            .cloned()
        else {
            return false;
        };
        self.edit(|e| e.chunk.paints.retain(|p| p.shape != shape))
    }

    /// A free patch of `color`: a box between two corners (snapped), inside
    /// the chunk, drawn over the ground and not part of it (keys on a
    /// keyboard, a label on a book).
    pub fn add_paint_box(&mut self, color: &str, a: Vec2, b: Vec2) -> bool {
        let (min, max) = self.snap_box(a, b);
        if color.trim().is_empty() || !self.box_fits(min, max) {
            return false;
        }
        let slot = PaintSlot {
            shape: Shape::Rect(min, max),
            color: color.trim().to_string(),
        };
        self.edit(|e| e.chunk.paints.push(slot))
    }

    /// A pool of water: a box between two corners (snapped), inside the
    /// chunk, that sends Tar back to the start on touch.
    pub fn add_water(&mut self, a: Vec2, b: Vec2) -> bool {
        let (min, max) = self.snap_box(a, b);
        if !self.box_fits(min, max) {
            return false;
        }
        let v = Vec2::new;
        let pool = vec![min, v(max.x, min.y), max, v(min.x, max.y)];
        self.edit(|e| e.chunk.features.push(Feature::Water(pool)))
    }

    /// Whether a snapped box has area and lies inside the chunk.
    fn box_fits(&self, min: Vec2, max: Vec2) -> bool {
        let (lo, hi) = self.chunk.bounds;
        max.x > min.x && max.y > min.y && min.cmpge(lo).all() && max.cmple(hi).all()
    }

    /// Adds the situation tag `name` to the chunk, or takes it off if it is
    /// there. Blank names are refused. One undo step.
    pub fn toggle_situation(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        self.edit(|e| {
            let tags = &mut e.chunk.situations;
            match tags.iter().position(|t| t == name) {
                Some(at) => {
                    tags.remove(at);
                }
                None => tags.push(name.to_string()),
            }
        })
    }

    // ----- checking with the bots -----

    /// Plays the chunk as it stands with the generator's own bots and
    /// scores: the data problems if it is invalid, else the verdict, whose
    /// tapes replay from [`Chunk::sim`]. Takes a while on a big chunk.
    pub fn check(&self) -> crate::check::Check {
        crate::check::Checker::standard().check(&self.chunk)
    }

    /// Makes the opening where a drag along the border lands the chunk's
    /// `gate` (entry or exit), in place of the one it had: the nearest
    /// border to `a`, centred on `a` and `b`'s midpoint along it (or
    /// `socket_width` wide when they are the same point), snapped to the
    /// grid. A chunk has only these two openings.
    pub fn place_gate(&mut self, gate: Gate, a: Vec2, b: Vec2, kind: SocketKind) -> bool {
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
            gate,
        };
        self.edit(|e| {
            let sockets = &mut e.chunk.sockets;
            match sockets.iter_mut().find(|k| k.gate == gate) {
                Some(old) => *old = socket,
                None => sockets.push(socket),
            }
        })
    }

    // ----- things in the chunk -----

    /// A sign standing at `at` (snapped), pointing right, with its title and
    /// words. Returns its place in the chunk's list.
    pub fn add_notice(&mut self, at: Vec2, title: &str, text: &str) -> Option<usize> {
        let at = self.snap(at);
        let notice = crate::chunk::Notice {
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

    pub fn set_spawn(&mut self, at: Vec2) -> bool {
        let at = self.snap(at);
        self.edit(|e| e.chunk.spawn = Some(at))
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
    /// then sockets, then spikes and ground (the topmost, i.e. last made).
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
            c.notices
                .iter()
                .enumerate()
                .map(|(i, n)| (Picked::Notice(i), n.at)),
        );
        if let Some(k) = nearest(points) {
            return Some(k);
        }
        // Props are passable and sit on the ground, so they come first.
        if let Some(i) = c
            .props
            .iter()
            .rposition(|prop| contains(&prop.shape, p, self.chunk_params.snap_epsilon))
        {
            return Some(Picked::Prop(i));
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
        let hit = |list: &[(usize, Shape)]| {
            list.iter()
                .rev()
                .find(|(_, s)| contains(s, p, self.chunk_params.snap_epsilon))
                .map(|(f, _)| *f)
        };
        let coats: Vec<(usize, Shape)> = self
            .built
            .coats
            .iter()
            .map(|(f, _, s)| (*f, s.clone()))
            .collect();
        // What lies on the ground is picked before the ground itself.
        let top = |a: Option<usize>, b: Option<usize>| match (a, b) {
            (Some(x), Some(y)) => Some(x.max(y)),
            (a, b) => a.or(b),
        };
        let water = hit(&self.built.water);
        if let Some(i) = top(top(hit(&self.built.hazards), hit(&coats)), water) {
            return Some(Picked::Feature(i));
        }
        // Paint lies over the ground, so it is picked first.
        if let Some(i) = c
            .paints
            .iter()
            .rposition(|paint| contains(&paint.shape, p, self.chunk_params.snap_epsilon))
        {
            return Some(Picked::Paint(i));
        }
        hit(&self.built.solids).map(Picked::Feature)
    }

    /// Removes what is under `p`. The entry and the exit can't be removed, only moved.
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
                Picked::Feature(i) => {
                    c.features.remove(i);
                }
                Picked::Enemy(i) => {
                    c.enemies.remove(i);
                }
                Picked::Notice(i) => {
                    c.notices.remove(i);
                }
                Picked::Prop(i) => {
                    c.props.remove(i);
                }
                Picked::Paint(i) => {
                    c.paints.remove(i);
                }
                Picked::Spawn => c.spawn = None,
                // The entry and the exit are moved, never deleted.
                Picked::Socket(_) => {}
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

/// The corners of the shape, with its arcs drawn as chords within
/// `tolerance` (for finding edges to lay surfaces along).
fn corners(shape: &Shape, tolerance: f32) -> Vec<Vec2> {
    match shape {
        Shape::Rect(min, max) => vec![*min, Vec2::new(max.x, min.y), *max, Vec2::new(min.x, max.y)],
        Shape::Poly(v) => v.clone(),
        Shape::Curved(..) => shape.solid().outline(tolerance),
    }
}

/// The part of the segment `a`..`b` inside the convex shape, as the range
/// of positions along it (0 at `a`, 1 at `b`).
fn clip(shape: &Shape, a: Vec2, b: Vec2, tolerance: f32) -> Option<(f32, f32)> {
    let mut v = corners(shape, tolerance);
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

/// Whether `p` is inside the convex shape.
/// (A point on the shape's edge, within `slack`, counts: a click on the seam
/// between two pieces of one curve still finds it.)
fn contains(shape: &Shape, p: Vec2, slack: f32) -> bool {
    shape.solid().penetration(p, slack).is_some()
}

/// The box `lo`..`hi` with the box `cut_lo`..`cut_hi` taken out, as up to
/// four boxes.
fn subtract(lo: Vec2, hi: Vec2, cut_lo: Vec2, cut_hi: Vec2) -> Vec<Feature> {
    if !(lo.x < cut_hi.x && hi.x > cut_lo.x && lo.y < cut_hi.y && hi.y > cut_lo.y) {
        return vec![Feature::Rect(lo, hi)];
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
    .filter(|(a, b)| b.x > a.x && b.y > a.y)
    .map(|(a, b)| Feature::Rect(a, b))
    .collect()
}
