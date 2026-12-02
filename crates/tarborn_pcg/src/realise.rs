//! The realiser: turns a grammar [`Derivation`] into a [`Chunk`].
//!
//! Each cell of the derivation is one screen. The realiser starts from
//! solid rock and carves: a room per cell, openings where the derivation
//! has them, then the features its productions name (raised ledges and how
//! they are reached, pits, low ceilings, hanging columns, enemies). Every
//! size comes from the reach model, scaled by the target band, so each
//! beat is physically possible before any bot looks at it.
//!
//! Placement is a small backtracking solver: features go in one at a time,
//! each trying several placements until its keep-out box (the feature plus
//! the room the blob needs around it) clears everything already placed. A
//! feature with no clear placement falls back to a simpler production.
//!
//! The carved raster is merged back into a few large rectangles. Merged
//! solids overlap their solid neighbours slightly so the blob rolls over
//! the seams between them without catching.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::{EnemyKind, SurfaceKind};

use crate::chunk::{
    Chunk, ChunkParams, Coat, EnemySlot, Meta, RewardSlot, Shape, Side, Socket, SocketKind,
};
use crate::feature::Feature;
use crate::grammar::{Access, CellPlan, Derivation, Opening, Section};
use crate::reach::ReachModel;
use crate::{ChunkError, Rng};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/realise.ron");

/// Tunables for the realiser, from `assets/pcg/realise.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RealiseParams {
    pub module: Vec2,
    pub grid: f32,
    pub wall: f32,
    pub floor_low: f32,
    pub floor_high: f32,
    pub slot_height: f32,
    pub hole_width: f32,
    pub ledge_length: f32,
    pub ledge_thickness: f32,
    pub landing: f32,
    pub gap_share: Vec<f32>,
    pub min_gap: f32,
    pub run_up: f32,
    pub pit_depth: f32,
    pub spike_height: f32,
    pub coat_height: f32,
    pub ceiling_share: Vec<f32>,
    pub pogo_gap_share: Vec<f32>,
    pub spring_gap_share: Vec<f32>,
    pub ice_length: f32,
    pub tunnel_length: Vec<f32>,
    pub tunnel_gap: Vec<f32>,
    pub tunnel_inset: f32,
    pub pillar_margin: f32,
    pub pillar_bare: f32,
    pub ceiling_clearance: Vec<f32>,
    pub ceiling_thickness: f32,
    pub ceiling_overhang: f32,
    pub step_share: Vec<f32>,
    pub step_width: Vec<f32>,
    pub step_gap: Vec<f32>,
    pub column_width: f32,
    pub column_clearance: Vec<f32>,
    pub hill_angle: Vec<f32>,
    pub hill_height: Vec<f32>,
    pub hill_top: f32,
    pub hill_min_height: f32,
    pub bowl_width: Vec<f32>,
    pub bowl_depth: Vec<f32>,
    pub ramp_angle: Vec<f32>,
    pub fillet_radius: f32,
    pub arc_margin: f32,
    pub bumps: usize,
    pub bump_height: f32,
    pub bump_width: (f32, f32),
    pub enemy_spacing: f32,
    pub reward_height: f32,
    pub reward_inset: f32,
    pub tries: usize,
    pub headroom: f32,
    pub overlap: f32,
}

impl Default for RealiseParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/realise.ron is valid")
    }
}

impl RealiseParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    fn band(list: &[f32], band: usize) -> f32 {
        list.get(band).or(list.last()).copied().unwrap_or_default()
    }

    /// Where an opening's middle is, in a cell's own coordinates: the point
    /// a route passes through it.
    pub fn opening_point(&self, opening: Opening) -> Vec2 {
        let (w, h) = (self.module.x, self.module.y);
        let v = Vec2::new;
        let edge = |s: Side| if s == Side::Left { 1.0 } else { w - 1.0 };
        match opening {
            Opening::Low(s) => v(edge(s), self.floor_low + 0.6),
            Opening::High(s) => v(edge(s), self.floor_high + 0.6),
            Opening::Top => v(w * 0.5, h - self.wall * 0.5),
            Opening::Bottom => v(w * 0.5, self.floor_low * 0.5),
        }
    }

    /// The socket an opening on a chunk's border makes, for a cell whose
    /// lower-left corner is at `origin`.
    pub fn socket(&self, origin: Vec2, opening: Opening, access: Option<Access>) -> Socket {
        let (w, _) = (self.module.x, self.module.y);
        match opening {
            Opening::Low(side) => Socket {
                side,
                at: origin.y + self.floor_low + self.slot_height * 0.5,
                width: self.slot_height,
                kind: SocketKind::Walk,
            },
            Opening::High(side) => Socket {
                side,
                at: origin.y + self.floor_high + self.slot_height * 0.5,
                width: self.slot_height,
                kind: if access == Some(Access::Wall) {
                    SocketKind::Climb
                } else {
                    SocketKind::Walk
                },
            },
            Opening::Top | Opening::Bottom => Socket {
                side: opening.side(),
                at: origin.x + w * 0.5,
                width: self.hole_width,
                kind: SocketKind::Drop,
            },
        }
    }
}

/// A box: minimum and maximum corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    pub fn new(a: Vec2, b: Vec2) -> Self {
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }

    pub fn overlaps(&self, o: &Rect) -> bool {
        self.min.x < o.max.x && o.min.x < self.max.x && self.min.y < o.max.y && o.min.y < self.max.y
    }

    pub fn grow(&self, by: Vec2) -> Rect {
        Rect::new(self.min - by, self.max + by)
    }

    pub fn shift(&self, by: Vec2) -> Rect {
        Rect::new(self.min + by, self.max + by)
    }

    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
}

/// A solid-or-air grid over a region. True is solid.
#[derive(Clone, Debug, PartialEq)]
pub struct Raster {
    pub origin: Vec2,
    pub cell: f32,
    pub width: usize,
    pub height: usize,
    pub solid: Vec<bool>,
}

impl Raster {
    /// A raster of `size` metres, all solid.
    pub fn filled(origin: Vec2, size: Vec2, cell: f32) -> Self {
        let width = (size.x / cell).round() as usize;
        let height = (size.y / cell).round() as usize;
        Self {
            origin,
            cell,
            width,
            height,
            solid: vec![true; width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> bool {
        self.solid[y * self.width + x]
    }

    /// Solid at a world point; outside the raster counts as solid.
    pub fn solid_at(&self, p: Vec2) -> bool {
        let q = (p - self.origin) / self.cell;
        if q.x < 0.0 || q.y < 0.0 {
            return true;
        }
        let (x, y) = (q.x as usize, q.y as usize);
        x >= self.width || y >= self.height || self.get(x, y)
    }

    /// Sets every grid cell whose centre is inside `rect`.
    pub fn fill(&mut self, rect: Rect, solid: bool) {
        let to = |v: f32, o: f32| ((v - o) / self.cell).round() as i64;
        let (x0, x1) = (to(rect.min.x, self.origin.x), to(rect.max.x, self.origin.x));
        let (y0, y1) = (to(rect.min.y, self.origin.y), to(rect.max.y, self.origin.y));
        for y in y0.max(0)..y1.min(self.height as i64) {
            for x in x0.max(0)..x1.min(self.width as i64) {
                self.solid[y as usize * self.width + x as usize] = solid;
            }
        }
    }

    /// Copies another raster on the same grid in, where it says solid or
    /// air (every cell it covers).
    pub fn stamp(&mut self, other: &Raster) {
        let off = ((other.origin - self.origin) / self.cell).round();
        for y in 0..other.height {
            for x in 0..other.width {
                let (tx, ty) = (x as i64 + off.x as i64, y as i64 + off.y as i64);
                if tx >= 0 && ty >= 0 && (tx as usize) < self.width && (ty as usize) < self.height {
                    self.solid[ty as usize * self.width + tx as usize] = other.get(x, y);
                }
            }
        }
    }

    /// The solid cells as few large rectangles: horizontal runs grown down
    /// while the row below has the same run, then each grown by `overlap`
    /// into solid neighbours (never into air).
    pub fn rects(&self, overlap: f32) -> Vec<Rect> {
        let (w, h) = (self.width, self.height);
        let mut used = vec![false; w * h];
        let mut out = Vec::new();
        for y in (0..h).rev() {
            let mut x = 0;
            while x < w {
                if !self.get(x, y) || used[y * w + x] {
                    x += 1;
                    continue;
                }
                let x0 = x;
                while x < w && self.get(x, y) && !used[y * w + x] {
                    x += 1;
                }
                let x1 = x;
                // Grow down while the row below is the same run exactly.
                let mut y0 = y;
                while y0 > 0 {
                    let row = y0 - 1;
                    let same = (x0..x1).all(|i| self.get(i, row) && !used[row * w + i])
                        && (x0 == 0 || !self.get(x0 - 1, row) || used[row * w + x0 - 1])
                        && (x1 == w || !self.get(x1, row) || used[row * w + x1]);
                    if !same {
                        break;
                    }
                    y0 = row;
                }
                for yy in y0..=y {
                    for i in x0..x1 {
                        used[yy * w + i] = true;
                    }
                }
                let min = self.origin + Vec2::new(x0 as f32, y0 as f32) * self.cell;
                let max = self.origin + Vec2::new(x1 as f32, (y + 1) as f32) * self.cell;
                out.push(Rect::new(min, max));
            }
        }
        if overlap > 0.0 {
            for r in &mut out {
                *r = self.grow_into_solid(*r, overlap);
            }
        }
        out
    }

    /// `r` grown by `by` on every side whose strip just outside is solid
    /// all along (outside the raster doesn't count).
    fn grow_into_solid(&self, r: Rect, by: f32) -> Rect {
        let inside = |p: Vec2| {
            let q = (p - self.origin) / self.cell;
            q.x >= 0.0 && q.y >= 0.0 && (q.x as usize) < self.width && (q.y as usize) < self.height
        };
        let strip_solid = |a: Vec2, b: Vec2| {
            let n = (((b - a).length() / self.cell).ceil() as usize).max(1);
            (0..n).all(|i| {
                let p = a.lerp(b, (i as f32 + 0.5) / n as f32);
                inside(p) && self.solid_at(p)
            })
        };
        let half = self.cell * 0.5;
        let mut g = r;
        let v = Vec2::new;
        if strip_solid(v(r.min.x - half, r.min.y), v(r.min.x - half, r.max.y)) {
            g.min.x -= by;
        }
        if strip_solid(v(r.max.x + half, r.min.y), v(r.max.x + half, r.max.y)) {
            g.max.x += by;
        }
        if strip_solid(v(r.min.x, r.min.y - half), v(r.max.x, r.min.y - half)) {
            g.min.y -= by;
        }
        if strip_solid(v(r.min.x, r.max.y + half), v(r.max.x, r.max.y + half)) {
            g.max.y += by;
        }
        g
    }
}

/// What the realiser adds to a chunk besides its solids, kept for the bots.
#[derive(Clone, Debug, PartialEq)]
pub struct Realised {
    pub chunk: Chunk,
    /// The carved raster the solids came from.
    pub raster: Option<Raster>,
    /// Per cell: the pit's span across x (chunk coordinates), if any.
    pub pits: Vec<Option<(f32, f32)>>,
    /// Problems the solver met and worked around, for reports.
    pub fallbacks: Vec<String>,
}

/// Realises derivations.
pub struct Realiser {
    pub params: RealiseParams,
    pub reach: ReachModel,
}

/// Everything placed in one cell so far.
struct Placed {
    keep_out: Vec<Rect>,
}

impl Placed {
    fn clear(&self, r: &Rect) -> bool {
        !self.keep_out.iter().any(|k| k.overlaps(r))
    }
}

impl Realiser {
    pub fn new(params: RealiseParams, reach: ReachModel) -> Self {
        Self { params, reach }
    }

    /// Lower-left corner of a cell, in chunk coordinates.
    pub fn origin(&self, d: &Derivation, cell: usize) -> Vec2 {
        let min = cell_min(d);
        let at = d.cells[cell].at;
        Vec2::new(
            (at.0 - min.0) as f32 * self.params.module.x,
            (at.1 - min.1) as f32 * self.params.module.y,
        )
    }

    /// The chunk's size: its cells' bounding box.
    pub fn size(&self, d: &Derivation) -> Vec2 {
        let (min, max) = (cell_min(d), cell_max(d));
        Vec2::new(
            (max.0 - min.0 + 1) as f32 * self.params.module.x,
            (max.1 - min.1 + 1) as f32 * self.params.module.y,
        )
    }

    /// Builds the chunk for `d`, with `id`.
    pub fn realise(&self, d: &Derivation, id: &str) -> Realised {
        let p = &self.params;
        let size = self.size(d);
        let mut raster = Raster::filled(Vec2::ZERO, size, p.grid);
        let mut chunk = Chunk {
            id: id.to_string(),
            meta: Meta {
                seed: d.seed,
                derivation: d.to_string(),
                generator: generator_tag(),
                set: Some(d.grammar.clone()),
                source: Some(d.clone()),
            },
            bounds: (Vec2::ZERO, size),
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
        let mut out = Realised {
            chunk: chunk.clone(),
            raster: None,
            pits: Vec::new(),
            fallbacks: Vec::new(),
        };
        let mut hazards = Vec::new();
        for i in 0..d.cells.len() {
            let landing = self.cell(
                d,
                i,
                &mut raster,
                &mut hazards,
                &mut chunk,
                &mut out.fallbacks,
            );
            out.pits.push(landing);
        }
        for &(cell, opening) in &d.sockets {
            let access = d.cells[cell]
                .access
                .iter()
                .find(|(o, _, _)| *o == opening)
                .map(|(_, a, _)| *a);
            chunk
                .sockets
                .push(p.socket(self.origin(d, cell), opening, access));
        }
        // Reward slots: just inside every socket. Assembly fills the ones a
        // harder way comes in through.
        let chunk_params = ChunkParams::default();
        let extra_ground: Vec<tarborn_sim::Solid> = chunk
            .features
            .iter()
            .flat_map(|f| f.ground(&chunk_params))
            .collect();
        for (i, &(cell, opening)) in d.sockets.iter().enumerate() {
            let o = self.origin(d, cell);
            let point = p.opening_point(opening);
            let inward = match opening {
                Opening::Low(Side::Left) | Opening::High(Side::Left) => Vec2::X,
                Opening::Low(_) | Opening::High(_) => Vec2::NEG_X,
                Opening::Top | Opening::Bottom => Vec2::X,
            };
            let floor = match opening {
                Opening::High(_) => p.floor_high,
                _ => p.floor_low,
            };
            let at = o + Vec2::new(point.x, floor + p.reward_height) + inward * p.reward_inset;
            let in_extra = extra_ground
                .iter()
                .any(|g| g.penetration(at, 0.0).is_some());
            if !raster.solid_at(at) && !in_extra {
                chunk.reward_slots.push(RewardSlot { at, socket: i });
            }
        }
        // The chunk is its features: the carved boxes, the hazards, and the
        // inclined and curved ground the cells added to sit on them, each
        // one thing for the editor to show and erase.
        let extras = std::mem::take(&mut chunk.features);
        chunk.features = raster
            .rects(p.overlap)
            .into_iter()
            .map(|r| Feature::Rect(r.min, r.max))
            .chain(hazards.into_iter().map(|r: Rect| {
                Feature::Hazard(vec![
                    r.min,
                    Vec2::new(r.max.x, r.min.y),
                    r.max,
                    Vec2::new(r.min.x, r.max.y),
                ])
            }))
            .chain(
                std::mem::take(&mut chunk.coats)
                    .into_iter()
                    .map(|c| Feature::Patch(c.kind, c.shape.vertices())),
            )
            .chain(extras)
            .collect();
        chunk.compile(&chunk_params);
        out.chunk = chunk;
        out.raster = Some(raster);
        out
    }

    /// Carves one cell. Returns its pit's span across x, if it has one.
    fn cell(
        &self,
        d: &Derivation,
        i: usize,
        raster: &mut Raster,
        hazards: &mut Vec<Rect>,
        chunk: &mut Chunk,
        fallbacks: &mut Vec<String>,
    ) -> Option<(f32, f32)> {
        let p = &self.params;
        let plan = &d.cells[i];
        let o = self.origin(d, i);
        let (w, h) = (p.module.x, p.module.y);
        let v = Vec2::new;
        let r = |a: Vec2, b: Vec2| Rect::new(a + o, b + o);
        let mut rng = Rng::new(plan.seed);
        let has = |op: Opening| plan.portals.contains(&op);
        // A side is open into the next cell when a link crosses it.
        let linked_side = |side: Side| {
            d.links.iter().any(|&(a, op, b)| {
                (a == i && op.side() == side) || (b == i && op.opposite().side() == side)
            })
        };
        let open_l = linked_side(Side::Left);
        let open_r = linked_side(Side::Right);
        let x0 = if open_l { 0.0 } else { p.wall };
        let x1 = if open_r { w } else { w - p.wall };

        // The room, then the openings through its walls, floor and ceiling.
        raster.fill(r(v(x0, p.floor_low), v(x1, h - p.wall)), false);
        let hw = p.hole_width * 0.5;
        for &op in &plan.portals {
            match op {
                Opening::Low(s) if !(linked_side(s)) => {
                    let (a, b) = side_span(s, w, p.wall);
                    raster.fill(
                        r(v(a, p.floor_low), v(b, p.floor_low + p.slot_height)),
                        false,
                    );
                }
                Opening::High(s) if !(linked_side(s)) => {
                    let (a, b) = side_span(s, w, p.wall);
                    raster.fill(
                        r(v(a, p.floor_high), v(b, p.floor_high + p.slot_height)),
                        false,
                    );
                }
                Opening::Top => {
                    raster.fill(r(v(w * 0.5 - hw, h - p.wall), v(w * 0.5 + hw, h)), false)
                }
                Opening::Bottom => {
                    raster.fill(r(v(w * 0.5 - hw, 0.0), v(w * 0.5 + hw, p.floor_low)), false)
                }
                _ => {}
            }
        }

        // Keep-outs: room in front of every opening.
        let mut placed = Placed {
            keep_out: Vec::new(),
        };
        for &op in &plan.portals {
            let k = match op {
                Opening::Low(s) => {
                    let (a, b) = landing_span(s, w, p.landing);
                    Rect::new(v(a, p.floor_low), v(b, p.floor_low + p.slot_height))
                }
                Opening::High(s) => {
                    let (a, b) = landing_span(s, w, p.ledge_length);
                    Rect::new(
                        v(a, p.floor_high),
                        v(
                            b,
                            p.floor_high + p.slot_height.min(h - p.wall - p.floor_high),
                        ),
                    )
                }
                Opening::Top => Rect::new(
                    v(w * 0.5 - hw + 0.1, h - p.wall - 1.5),
                    v(w * 0.5 + hw - 0.1, h),
                ),
                Opening::Bottom => Rect::new(
                    v(w * 0.5 - hw - 0.5, 0.0),
                    v(w * 0.5 + hw + 0.5, p.floor_low + 1.5),
                ),
            };
            placed.keep_out.push(k);
        }

        // Rounded corners: a quarter-circle arc where the floor meets a
        // closed wall with nothing cut through it.
        if plan.round && p.fillet_radius > 0.0 {
            let r_ = p.fillet_radius;
            for side in [Side::Left, Side::Right] {
                let closed = if side == Side::Left { !open_l } else { !open_r };
                if !closed || has(Opening::Low(side)) || has(Opening::High(side)) {
                    continue;
                }
                let corner = v(if side == Side::Left { x0 } else { x1 }, p.floor_low);
                let dx = if side == Side::Left { 1.0 } else { -1.0 };
                let center = corner + v(dx * r_, r_);
                // The quarter-circle the wall curves along into the floor.
                let (from, to) = if side == Side::Left {
                    (180.0, 270.0)
                } else {
                    (270.0, 360.0)
                };
                let zone = Rect::new(corner.min(center), corner.max(center));
                if !placed.clear(&zone) {
                    continue;
                }
                // Thick enough to fill the corner square, which reaches
                // r * sqrt(2) from the centre.
                chunk.features.push(Feature::Arc {
                    center: center + o,
                    radius: r_,
                    from,
                    to,
                    thickness: r_ * (std::f32::consts::SQRT_2 - 1.0) + p.arc_margin,
                });
                placed.keep_out.push(zone);
            }
        }

        // Raised ledges at the sides, and how each is reached.
        let mut floor_l = x0;
        let mut floor_r = x1;
        for side in [Side::Left, Side::Right] {
            if !has(Opening::High(side)) {
                continue;
            }
            let access = access_of(plan, Opening::High(side));
            let (band, mut kind) = access.unwrap_or((plan.band, Access::Steps));
            if matches!(kind, Access::Wall | Access::Ramp) && has(Opening::Low(side)) {
                kind = Access::Steps;
            }
            let (a, b) = landing_span(side, w, p.ledge_length);
            let (a, b) = (a.max(x0), b.min(x1));
            // A ramp needs room along the floor; without it, steps.
            if kind == Access::Ramp {
                let face = if side == Side::Left { b } else { a };
                let dir = if side == Side::Left { 1.0 } else { -1.0 };
                let angle = RealiseParams::band(&p.ramp_angle, band).to_radians();
                let run = (p.floor_high - p.floor_low) / angle.tan();
                let foot = face + dir * run;
                let zone = Rect::new(
                    v(face.min(foot), p.floor_low),
                    v(face.max(foot), p.floor_high + p.headroom),
                );
                if zone.min.x < p.wall || zone.max.x > w - p.wall || !placed.clear(&zone) {
                    fallbacks.push(format!("cell {i}: ramp to {side:?} ledge didn't fit"));
                    kind = Access::Steps;
                } else {
                    raster.fill(r(v(a, p.floor_low), v(b, p.floor_high)), true);
                    placed.keep_out.push(zone);
                    // The slope's face from the ledge's lip down to the floor,
                    // sunk below the floor so it overlaps what it stands on.
                    chunk.features.push(Feature::Ramp {
                        from: v(foot, p.floor_low) + o,
                        to: v(face, p.floor_high) + o,
                        base: p.floor_low - p.overlap + o.y,
                    });
                    if side == Side::Left {
                        floor_l = foot;
                    } else {
                        floor_r = foot;
                    }
                    continue;
                }
            }
            match kind {
                Access::Wall | Access::Ramp => {
                    raster.fill(r(v(a, p.floor_low), v(b, p.floor_high)), true);
                    if side == Side::Left {
                        floor_l = b;
                    } else {
                        floor_r = a;
                    }
                    // Room to climb the face.
                    let face = if side == Side::Left { b } else { a };
                    placed.keep_out.push(Rect::new(
                        v(face - 1.5, p.floor_low),
                        v(face + 1.5, p.floor_high + 1.0),
                    ));
                }
                Access::Steps | Access::Burst => {
                    raster.fill(
                        r(v(a, p.floor_high - p.ledge_thickness), v(b, p.floor_high)),
                        true,
                    );
                    let dir = if side == Side::Left { 1.0 } else { -1.0 };
                    let start = if side == Side::Left { b } else { a };
                    let ok = self.steps(
                        raster,
                        &mut placed,
                        o,
                        start,
                        dir,
                        p.floor_low,
                        p.floor_high,
                        band,
                        kind,
                        &mut rng,
                    );
                    if !ok {
                        fallbacks.push(format!("cell {i}: steps to {side:?} ledge didn't fit"));
                    }
                }
            }
        }

        // The ceiling hole, reached from below.
        if has(Opening::Top) {
            let (band, kind) = access_of(plan, Opening::Top).unwrap_or((plan.band, Access::Wall));
            let side = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
            let edge = w * 0.5 + side * hw;
            let mut done = false;
            if kind == Access::Wall {
                let foot = p.floor_low + RealiseParams::band(&p.column_clearance, band);
                let (a, b) = (edge, edge + side * p.column_width);
                let column = Rect::new(v(a, foot), v(b, h - p.wall));
                if placed.clear(&column.grow(v(0.2, 0.0))) {
                    raster.fill(column.shift(o), true);
                    placed.keep_out.push(column.grow(v(1.5, 0.0)));
                    done = true;
                } else {
                    fallbacks.push(format!("cell {i}: column under the hole didn't fit"));
                }
            }
            if !done {
                let kind = if kind == Access::Wall {
                    Access::Steps
                } else {
                    kind
                };
                // A platform beside the hole, and steps up to it from the
                // side away from the hole.
                let top = h - p.wall - 2.5;
                let width = RealiseParams::band(&p.step_width, band);
                let (a, b) = (edge, edge + side * width);
                let slab = Rect::new(v(a.min(b), top - p.ledge_thickness), v(a.max(b), top));
                raster.fill(slab.shift(o), true);
                placed
                    .keep_out
                    .push(Rect::new(slab.min, v(slab.max.x, slab.max.y + p.headroom)));
                if !self.steps(
                    raster,
                    &mut placed,
                    o,
                    b,
                    side,
                    p.floor_low,
                    top,
                    band,
                    kind,
                    &mut rng,
                ) {
                    fallbacks.push(format!("cell {i}: steps to the hole didn't fit"));
                }
            }
        }

        // The floor between the sides.
        let mut section = plan.section;
        let mut landing = None;
        // The enemy standing on a Pogo pit's pillar.
        let mut pillar_enemy = None;
        match section {
            Section::Gap | Section::Ceiling | Section::Pogo | Section::Ice | Section::Spring => {
                if let Some(l) = self.pit(
                    raster,
                    hazards,
                    &mut chunk.coats,
                    &mut placed,
                    o,
                    floor_l,
                    floor_r,
                    plan,
                    &mut rng,
                ) {
                    landing = Some(l);
                    if section == Section::Ice {
                        self.oil(&mut chunk.coats, o, (floor_l, floor_r), l);
                    }
                    if section == Section::Pogo
                        && let Some(&kind) = plan.enemies.first()
                    {
                        let at = self.pillar(raster, hazards, o, l, kind);
                        chunk.enemies.push(EnemySlot {
                            kind,
                            at: o + at,
                            facing: if rng.unit() < 0.5 { -1.0 } else { 1.0 },
                            state: tarborn_sim::State::Unaware,
                        });
                        pillar_enemy = Some(kind);
                    }
                } else {
                    fallbacks.push(format!(
                        "cell {i}: {section:?} didn't fit, traverse instead"
                    ));
                    section = Section::Traverse;
                }
            }
            _ => {}
        }
        // Where enemies stand: the floor apart from openings, or a tunnel.
        let mut stand = (floor_l + p.landing, floor_r - p.landing);
        if section == Section::Tunnel {
            let tallest = plan
                .enemies
                .iter()
                .map(|&k| enemy_radius(k))
                .fold(0.0, f32::max);
            match self.tunnel(
                raster,
                &mut placed,
                o,
                (floor_l, floor_r),
                tallest,
                plan.band,
                &mut rng,
            ) {
                Some(span) => stand = span,
                None => {
                    fallbacks.push(format!("cell {i}: tunnel didn't fit, traverse instead"));
                    section = Section::Traverse;
                }
            }
        }
        if section == Section::Hill
            && !self.hill(
                chunk,
                &mut placed,
                o,
                (floor_l, floor_r),
                plan.band,
                &mut rng,
            )
        {
            fallbacks.push(format!("cell {i}: hill didn't fit, traverse instead"));
            section = Section::Traverse;
        }
        if section == Section::Bowl
            && !self.bowl(
                raster,
                chunk,
                &mut placed,
                o,
                (floor_l, floor_r),
                plan.band,
                &mut rng,
            )
        {
            fallbacks.push(format!("cell {i}: bowl didn't fit, traverse instead"));
            section = Section::Traverse;
        }
        if section == Section::Traverse {
            self.bumps(raster, &mut placed, o, floor_l, floor_r, &mut rng);
        }

        // Enemies on the floor, apart from openings and each other.
        let mut taken: Vec<f32> = Vec::new();
        let floor_enemies = &plan.enemies[pillar_enemy.is_some() as usize..];
        for &kind in floor_enemies {
            let radius = enemy_radius(kind);
            for _ in 0..p.tries {
                let x = stand.0 + rng.unit() * (stand.1 - stand.0).max(0.0);
                let foot = v(x, p.floor_low + radius + 0.05);
                let spot = Rect::new(foot - v(radius, radius), foot + v(radius, radius));
                let on_floor = raster.solid_at(o + v(x, p.floor_low - 0.25));
                let apart = taken.iter().all(|t| (t - x).abs() >= p.enemy_spacing);
                if on_floor && apart && !raster.solid_at(o + foot) && placed.clear(&spot) {
                    taken.push(x);
                    chunk.enemies.push(EnemySlot {
                        kind,
                        at: o + foot,
                        facing: if rng.unit() < 0.5 { -1.0 } else { 1.0 },
                        state: tarborn_sim::State::Unaware,
                    });
                    break;
                }
            }
        }
        landing.map(|(a, b): (f32, f32)| (a + o.x, b + o.x))
    }

    /// Platforms rising from `from_y` to `to_y`, starting next to x =
    /// `start` and stepping away from it in `dir`. True if all fit.
    #[allow(clippy::too_many_arguments)]
    fn steps(
        &self,
        raster: &mut Raster,
        placed: &mut Placed,
        o: Vec2,
        start: f32,
        dir: f32,
        from_y: f32,
        to_y: f32,
        band: usize,
        kind: Access,
        rng: &mut Rng,
    ) -> bool {
        let p = &self.params;
        let peak = match kind {
            Access::Burst => self.reach.peak("burst_up"),
            _ => self.reach.peak("jump"),
        };
        let rise = (RealiseParams::band(&p.step_share, band) * peak).max(0.5);
        let total = to_y - from_y;
        let n = ((total / rise).ceil() as usize).saturating_sub(1);
        let width = RealiseParams::band(&p.step_width, band);
        let gap = RealiseParams::band(&p.step_gap, band);
        let v = Vec2::new;
        let mut ok = true;
        // Highest platform first, next to the target; each lower one further out.
        let mut x = start;
        for k in (1..=n).rev() {
            let top = from_y + total * k as f32 / (n + 1) as f32;
            let top = (top / p.grid).round() * p.grid;
            let mut fit = None;
            for t in 0..p.tries.max(1) {
                let jitter = if t == 0 {
                    0.0
                } else {
                    (rng.unit() - 0.5) * gap
                };
                let a = x + dir * (gap + jitter).max(0.0);
                let b = a + dir * width;
                let slab = Rect::new(v(a.min(b), top - p.ledge_thickness), v(a.max(b), top));
                let room = Rect::new(slab.min, v(slab.max.x, top + p.headroom));
                if room.min.x >= p.wall && room.max.x <= p.module.x - p.wall && placed.clear(&room)
                {
                    fit = Some((slab, b));
                    break;
                }
            }
            match fit {
                Some((slab, b)) => {
                    raster.fill(slab.shift(o), true);
                    placed
                        .keep_out
                        .push(Rect::new(slab.min, v(slab.max.x, slab.max.y + p.headroom)));
                    x = b;
                }
                None => ok = false,
            }
        }
        ok
    }

    /// Oil on the floor of an Ice section: along the approach before the run
    /// up to the pit, and after the pit. The run up itself stays plain, so
    /// there is somewhere to build speed.
    fn oil(&self, coats: &mut Vec<Coat>, o: Vec2, floor: (f32, f32), pit: (f32, f32)) {
        let p = &self.params;
        let v = Vec2::new;
        let strip = |from: f32, to: f32| {
            (to - from >= p.grid).then(|| {
                let slab = Rect::new(v(from, p.floor_low), v(to, p.floor_low + p.coat_height));
                coat(SurfaceKind::Slippery, slab.shift(o))
            })
        };
        let approach_end = pit.0 - p.run_up;
        let before = strip(floor.0.max(approach_end - p.ice_length), approach_end);
        let after = strip(pit.1, floor.1.min(pit.1 + p.ice_length));
        coats.extend(before.into_iter().chain(after));
    }

    /// A spiked pit (and for a ceiling crawl, a low ceiling over it) between
    /// `left` and `right`. Returns its span across x.
    #[allow(clippy::too_many_arguments)]
    fn pit(
        &self,
        raster: &mut Raster,
        hazards: &mut Vec<Rect>,
        coats: &mut Vec<Coat>,
        placed: &mut Placed,
        o: Vec2,
        left: f32,
        right: f32,
        plan: &CellPlan,
        rng: &mut Rng,
    ) -> Option<(f32, f32)> {
        let p = &self.params;
        let v = Vec2::new;
        let band = plan.band;
        let room = right - left - 2.0 * p.landing.max(p.run_up);
        let ceiling = plan.section == Section::Ceiling;
        let jump = self.reach.reach("run_jump", 0.0);
        let width = match plan.section {
            Section::Ceiling => RealiseParams::band(&p.ceiling_share, band) * room,
            // Wider than any move crosses, or it isn't a Pogo pit at all.
            Section::Pogo => {
                let width = RealiseParams::band(&p.pogo_gap_share, band) * self.reach.furthest(0.0);
                if width > room {
                    return None;
                }
                width
            }
            // Wider than a jump too: the cushion is the way over.
            Section::Spring => {
                let width = RealiseParams::band(&p.spring_gap_share, band) * jump;
                if width > room {
                    return None;
                }
                width
            }
            _ => (RealiseParams::band(&p.gap_share, band) * jump).min(room),
        };
        let width = (width / p.grid).round() * p.grid;
        if width < p.min_gap {
            return None;
        }
        let pit_floor = p.floor_low - p.pit_depth;
        for _ in 0..p.tries.max(1) {
            let slack = (room - width).max(0.0);
            let a = left + p.landing.max(p.run_up) + (rng.unit() * slack / p.grid).round() * p.grid;
            let b = a + width;
            let clearance = RealiseParams::band(&p.ceiling_clearance, band);
            let space = Rect::new(v(a, pit_floor), v(b, p.floor_low + clearance));
            if !placed.clear(&space) {
                continue;
            }
            raster.fill(
                Rect::new(v(a, pit_floor), v(b, p.floor_low)).shift(o),
                false,
            );
            // Spikes on the pit's floor, or a cushion for a Spring.
            if plan.section == Section::Spring {
                let pad = Rect::new(v(a, pit_floor), v(b, pit_floor + p.coat_height));
                coats.push(coat(SurfaceKind::Bouncy, pad.shift(o)));
            } else {
                hazards.push(Rect::new(v(a, pit_floor), v(b, pit_floor + p.spike_height)).shift(o));
            }
            placed.keep_out.push(space);
            if ceiling {
                let c0 = a - p.ceiling_overhang;
                let c1 = b + p.ceiling_overhang;
                let y0 = p.floor_low + clearance;
                let slab = Rect::new(v(c0, y0), v(c1, y0 + p.ceiling_thickness));
                raster.fill(slab.shift(o), true);
                placed.keep_out.push(slab.grow(v(0.0, 1.0)));
            }
            return Some((a, b));
        }
        None
    }

    /// A low tunnel through a wall up to the ceiling, over a stretch of the
    /// floor span `(left, right)`, for enemies to hold: fight through, or crawl the ceiling over them. Its
    /// clearance over the tallest enemy (of radius `tallest`) is too little
    /// to jump over one. Returns the span inside, where its enemies stand.
    #[allow(clippy::too_many_arguments)]
    fn tunnel(
        &self,
        raster: &mut Raster,
        placed: &mut Placed,
        o: Vec2,
        (left, right): (f32, f32),
        tallest: f32,
        band: usize,
        rng: &mut Rng,
    ) -> Option<(f32, f32)> {
        let p = &self.params;
        let v = Vec2::new;
        let room = right - left - 2.0 * p.landing;
        let length =
            (RealiseParams::band(&p.tunnel_length, band).min(room) / p.grid).floor() * p.grid;
        if length < p.min_gap {
            return None;
        }
        let clearance = 2.0 * tallest + RealiseParams::band(&p.tunnel_gap, band);
        let clearance = (clearance / p.grid).ceil() * p.grid;
        for _ in 0..p.tries.max(1) {
            let slack = (room - length).max(0.0);
            let a = left + p.landing + (rng.unit() * slack / p.grid).round() * p.grid;
            let b = a + length;
            // The wall above it reaches the cell's ceiling: no way over.
            let y0 = p.floor_low + clearance;
            let wall = Rect::new(v(a, y0), v(b, p.module.y - p.wall));
            let inside = Rect::new(v(a, p.floor_low), v(b, y0));
            if !placed.clear(&wall) || !placed.clear(&inside) {
                continue;
            }
            raster.fill(wall.shift(o), true);
            placed.keep_out.push(wall);
            let inset = p.tunnel_inset;
            return Some((a + inset, b - inset));
        }
        None
    }

    /// A pillar in the middle of the pit `span` (across x, in the cell),
    /// rising to floor height,
    /// just wide enough for an enemy of `kind` to stand on, with spikes down
    /// both sides so nothing stands or clings to it but the enemy. Returns
    /// where that enemy stands, relative to the cell.
    fn pillar(
        &self,
        raster: &mut Raster,
        hazards: &mut Vec<Rect>,
        o: Vec2,
        span: (f32, f32),
        kind: EnemyKind,
    ) -> Vec2 {
        let p = &self.params;
        let v = Vec2::new;
        let radius = enemy_radius(kind);
        let middle = ((span.0 + span.1) * 0.5 / p.grid).round() * p.grid;
        let half = ((radius + p.pillar_margin) / p.grid).ceil() * p.grid;
        let bottom = p.floor_low - p.pit_depth;
        let top = p.floor_low;
        raster.fill(
            Rect::new(v(middle - half, bottom), v(middle + half, top)).shift(o),
            true,
        );
        let spikes = top - p.pillar_bare;
        for (a, b) in [
            (middle - half - p.spike_height, middle - half),
            (middle + half, middle + half + p.spike_height),
        ] {
            hazards.push(Rect::new(v(a, bottom), v(b, spikes)).shift(o));
        }
        v(middle, top + radius + 0.05)
    }

    /// A hill on the floor between `left` and `right`: an inclined face up
    /// to a flat top and an inclined face down, at the band's angle. Too
    /// little room shortens the hill; too short to count, it doesn't fit.
    fn hill(
        &self,
        chunk: &mut Chunk,
        placed: &mut Placed,
        o: Vec2,
        (left, right): (f32, f32),
        band: usize,
        rng: &mut Rng,
    ) -> bool {
        let p = &self.params;
        let v = Vec2::new;
        let angle = RealiseParams::band(&p.hill_angle, band).to_radians();
        let room = right - left - 2.0 * p.landing;
        // The hill's height at most what the room allows for this angle.
        let fits = (room - p.hill_top) * 0.5 * angle.tan();
        let height = RealiseParams::band(&p.hill_height, band).min(fits);
        let height = (height / p.grid).floor() * p.grid;
        if height < p.hill_min_height {
            return false;
        }
        let run = height / angle.tan();
        let total = 2.0 * run + p.hill_top;
        let slack = (room - total).max(0.0);
        for _ in 0..p.tries.max(1) {
            let a = left + p.landing + (rng.unit() * slack / p.grid).round() * p.grid;
            let space = Rect::new(
                v(a, p.floor_low),
                v(a + total, p.floor_low + height + p.headroom),
            );
            if !placed.clear(&space) {
                continue;
            }
            // Sunk below the floor, along the slope's own line, so it
            // overlaps the floor it stands on.
            let (sink, lean) = (p.overlap, p.overlap / angle.tan());
            let base = p.floor_low - sink;
            let top = p.floor_low + height;
            chunk.features.push(Feature::Poly(
                [
                    v(a - lean, base),
                    v(a + total + lean, base),
                    v(a + total - run, top),
                    v(a + run, top),
                ]
                .iter()
                .map(|q| *q + o)
                .collect(),
            ));
            placed.keep_out.push(space);
            return true;
        }
        false
    }

    /// A bowl in the floor between `left` and `right`: a circular arc
    /// from the floor level down to the band's depth and back up. The
    /// rectangle cut for it is lined with fans of triangles so the surface
    /// is the arc.
    #[allow(clippy::too_many_arguments)]
    fn bowl(
        &self,
        raster: &mut Raster,
        chunk: &mut Chunk,
        placed: &mut Placed,
        o: Vec2,
        (left, right): (f32, f32),
        band: usize,
        rng: &mut Rng,
    ) -> bool {
        let p = &self.params;
        let v = Vec2::new;
        let room = right - left - 2.0 * p.landing;
        let width = (RealiseParams::band(&p.bowl_width, band).min(room) / p.grid).floor() * p.grid;
        let depth = RealiseParams::band(&p.bowl_depth, band).min(p.pit_depth);
        if width < p.min_gap || depth < p.grid {
            return false;
        }
        let slack = (room - width).max(0.0);
        // The circle through both rims and the bottom.
        let radius = (width * width * 0.25 + depth * depth) / (2.0 * depth);
        // The cut's lower corners lie this much further from the circle's
        // centre than the arc; the band must reach them, and may sink no
        // deeper than the floor and the slab under it.
        let corner = (width * width * 0.25 + radius * radius).sqrt();
        let thickness = corner - radius + p.arc_margin;
        if thickness > p.floor_low - depth + p.wall {
            return false;
        }
        for _ in 0..p.tries.max(1) {
            let a = left + p.landing + (rng.unit() * slack / p.grid).round() * p.grid;
            let b = a + width;
            let space = Rect::new(
                v(a, p.floor_low - depth),
                v(b, p.floor_low + p.headroom + depth),
            );
            if !placed.clear(&space) {
                continue;
            }
            raster.fill(
                Rect::new(v(a, p.floor_low - depth), v(b, p.floor_low)).shift(o),
                false,
            );
            let mid = (a + b) * 0.5;
            let center = v(mid, p.floor_low - depth + radius);
            // The arc runs from rim to rim under the bowl's lowest point;
            // the band under it is thick enough to fill the cut's corners.
            let half = (width * 0.5 / radius).asin().to_degrees();
            chunk.features.push(Feature::Arc {
                center: center + o,
                radius,
                from: -90.0 - half,
                to: -90.0 + half,
                thickness,
            });
            placed.keep_out.push(space);
            return true;
        }
        false
    }

    /// Low bumps on a plain floor.
    fn bumps(
        &self,
        raster: &mut Raster,
        placed: &mut Placed,
        o: Vec2,
        left: f32,
        right: f32,
        rng: &mut Rng,
    ) {
        let p = &self.params;
        let v = Vec2::new;
        let count = rng.below(p.bumps + 1);
        for _ in 0..count {
            let wdt = p.bump_width.0 + rng.unit() * (p.bump_width.1 - p.bump_width.0);
            let hgt = (0.5 + rng.unit() * (p.bump_height - 0.5)).max(p.grid);
            let wdt = (wdt / p.grid).round() * p.grid;
            let hgt = (hgt / p.grid).round() * p.grid;
            let span = right - left - 2.0 * p.landing - wdt;
            if span <= 0.0 {
                return;
            }
            let a = left + p.landing + (rng.unit() * span / p.grid).round() * p.grid;
            let bump = Rect::new(v(a, p.floor_low), v(a + wdt, p.floor_low + hgt));
            if placed.clear(&bump.grow(v(0.5, p.headroom))) {
                raster.fill(bump.shift(o), true);
                placed.keep_out.push(bump.grow(v(0.0, p.headroom)));
            }
        }
    }
}

/// Bumped whenever realised geometry changes for the same derivation.
pub const GENERATOR_VERSION: u32 = 2;

/// What a chunk's `meta.generator` says when the current realiser made it.
pub fn generator_tag() -> String {
    format!("tarborn_pcg realise v{GENERATOR_VERSION}")
}

fn cell_min(d: &Derivation) -> (i32, i32) {
    d.cells.iter().fold((i32::MAX, i32::MAX), |m, c| {
        (m.0.min(c.at.0), m.1.min(c.at.1))
    })
}

fn cell_max(d: &Derivation) -> (i32, i32) {
    d.cells.iter().fold((i32::MIN, i32::MIN), |m, c| {
        (m.0.max(c.at.0), m.1.max(c.at.1))
    })
}

fn access_of(plan: &CellPlan, opening: Opening) -> Option<(usize, Access)> {
    plan.access
        .iter()
        .find(|(o, _, _)| *o == opening)
        .map(|(_, a, b)| (*b, *a))
}

/// The wall's span across x on one side.
fn side_span(side: Side, w: f32, wall: f32) -> (f32, f32) {
    if side == Side::Left {
        (0.0, wall)
    } else {
        (w - wall, w)
    }
}

/// `len` metres in from one side.
fn landing_span(side: Side, w: f32, len: f32) -> (f32, f32) {
    if side == Side::Left {
        (0.0, len)
    } else {
        (w - len, w)
    }
}

fn enemy_radius(kind: EnemyKind) -> f32 {
    tarborn_sim::Enemy::new(kind, Vec2::ZERO).radius
}

/// A box of coated surface.
fn coat(kind: SurfaceKind, r: Rect) -> Coat {
    Coat {
        kind,
        shape: Shape::Rect(r.min, r.max),
    }
}
