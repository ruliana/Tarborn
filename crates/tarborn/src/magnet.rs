//! Magnetic frame: keeps solid terrain off the screen without hard stops.
//!
//! One model, no special cases. The level's real solid polygons are drawn
//! once into a coarse occupancy grid (so L and S shaped chunks, slopes and
//! arcs all count, not bounding boxes). Each frame, for each of the four
//! screen edges, a handful of rays measure how deep solid reaches into the
//! view from that edge. Every side whose depth passes `margin` pulls the
//! view away from it, through a soft knee: the pull starts `softness` metres
//! before the edge reaches the terrain and takes over completely once the
//! depth is `softness` past the margin. Opposite sides cancel, so a narrow
//! shaft keeps the camera centred. The result is an offset on the camera's
//! target that outweighs the pull toward the blob (until the blob nears the
//! edge of the view, see `blob_zone`), so the stop is firm but never a snap.
//!
//! Cost: the grid is built once per level; a frame is a few thousand cell
//! lookups.

use bevy::math::Vec2;
use serde::Deserialize;

use tarborn_sim::level::Level;

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct MagnetParams {
    /// Master switch for the magnetic frame.
    pub enabled: bool,
    /// Grid resolution, metres. Smaller follows curves better, costs memory.
    pub cell: f32,
    /// Metres of terrain still shown at a screen edge once the pull has
    /// taken over: the ground, ceiling or wall you can see.
    pub margin: f32,
    /// Knee width, metres. The pull begins this far before terrain reaches
    /// `margin` and is full once terrain is this far past it. Bigger is
    /// softer and starts earlier.
    pub softness: f32,
    /// Strength of the pull as a fraction of the excess terrain depth (1 =
    /// the stop is firm: the full excess is removed; lower lets some in).
    pub strength: f32,
    /// Rays per screen edge. More is smoother over ragged terrain.
    pub samples: usize,
    /// Spring time (seconds) for the offset to settle on a new value.
    pub smooth_time: f32,
    /// The pull may never move the blob farther than this fraction of the
    /// half-view away from the screen centre.
    pub blob_zone: f32,
}

impl Default for MagnetParams {
    fn default() -> Self {
        Self {
            enabled: true,
            cell: 0.25,
            margin: 1.5,
            softness: 2.0,
            strength: 1.0,
            samples: 9,
            smooth_time: 0.35,
            blob_zone: 0.7,
        }
    }
}

/// Which cells of the level are solid. Beyond the grid counts as solid, as
/// the world past the outermost wall is soil.
#[derive(Clone, Debug)]
pub struct SolidGrid {
    origin: Vec2,
    cell: f32,
    width: usize,
    height: usize,
    solid: Vec<bool>,
    fingerprint: u64,
}

impl SolidGrid {
    /// Draws the level's solids into a grid of `cell` metre squares.
    pub fn build(level: &Level, cell: f32) -> Option<Self> {
        let cell = cell.max(0.02);
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for v in level.solids.iter().flat_map(|s| &s.vertices) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        if lo.x > hi.x {
            return None;
        }
        let width = ((hi.x - lo.x) / cell).ceil() as usize + 1;
        let height = ((hi.y - lo.y) / cell).ceil() as usize + 1;
        let mut solid = vec![false; width * height];
        for s in &level.solids {
            let (mut a, mut b) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
            for v in &s.vertices {
                a = a.min(*v);
                b = b.max(*v);
            }
            let (x0, y0) = (cell_index(a.x - lo.x, cell), cell_index(a.y - lo.y, cell));
            let (x1, y1) = (
                cell_index(b.x - lo.x, cell).min(width - 1),
                cell_index(b.y - lo.y, cell).min(height - 1),
            );
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let centre = lo + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * cell;
                    if inside_convex(&s.vertices, centre) {
                        solid[y * width + x] = true;
                    }
                }
            }
        }
        Some(Self {
            origin: lo,
            cell,
            width,
            height,
            solid,
            fingerprint: fingerprint(level, cell),
        })
    }

    /// True when this grid was built from `level` at resolution `cell`.
    pub fn matches(&self, level: &Level, cell: f32) -> bool {
        self.fingerprint == fingerprint(level, cell.max(0.02))
    }

    pub fn is_solid(&self, p: Vec2) -> bool {
        let q = (p - self.origin) / self.cell;
        if q.x < 0.0 || q.y < 0.0 {
            return true;
        }
        let (x, y) = (q.x as usize, q.y as usize);
        x >= self.width || y >= self.height || self.solid[y * self.width + x]
    }

    /// How far solid reaches into the view from the edge point `from`, along
    /// `inward` (a unit axis), as a signed depth: positive when the edge
    /// itself is inside solid (the distance to open space), negative when it
    /// is in the open (minus the gap to the next solid, up to `reach`).
    /// Measured to exact cell boundaries so it changes continuously as the
    /// view slides.
    fn depth(&self, from: Vec2, inward: Vec2, span: f32, reach: f32) -> f32 {
        if self.is_solid(from) {
            self.run(from, inward, span)
        } else {
            -self.run(from, -inward, reach)
        }
    }

    /// Distance from `from` along the axis direction `dir` to where the
    /// cell's solid/open state first changes, capped at `limit`.
    fn run(&self, from: Vec2, dir: Vec2, limit: f32) -> f32 {
        let state = self.is_solid(from);
        let axis = if dir.x != 0.0 { 0 } else { 1 };
        let sign = dir[axis].signum();
        let c = from[axis];
        let mut boundary_cell = ((c - self.origin[axis]) / self.cell).floor();
        let mut d = 0.0;
        let mut p = from;
        while d < limit {
            let edge = self.origin[axis]
                + (boundary_cell + if sign > 0.0 { 1.0 } else { 0.0 }) * self.cell;
            d = (edge - c) * sign;
            boundary_cell += sign;
            p[axis] = edge + sign * 0.5 * self.cell;
            if self.is_solid(p) != state {
                return d.min(limit);
            }
        }
        limit
    }
}

fn cell_index(v: f32, cell: f32) -> usize {
    (v / cell).floor().max(0.0) as usize
}

fn inside_convex(vertices: &[Vec2], p: Vec2) -> bool {
    let n = vertices.len();
    (0..n).all(|i| {
        let (a, b) = (vertices[i], vertices[(i + 1) % n]);
        (b - a).perp_dot(p - a) >= 0.0
    })
}

fn fingerprint(level: &Level, cell: f32) -> u64 {
    // FNV-1a over the vertex bits: cheap, and any edit changes it.
    let mut h: u64 = 0xcbf29ce484222325 ^ cell.to_bits() as u64;
    let mut eat = |bits: u32| {
        h ^= bits as u64;
        h = h.wrapping_mul(0x100000001b3);
    };
    eat(level.solids.len() as u32);
    for s in &level.solids {
        eat(s.vertices.len() as u32);
        for v in &s.vertices {
            eat(v.x.to_bits());
            eat(v.y.to_bits());
        }
    }
    h
}

/// Soft knee: 0 below `-w`, the identity above `w`, a smooth quadratic
/// between (continuous in value and slope).
fn knee(e: f32, w: f32) -> f32 {
    if w <= 1e-4 {
        return e.max(0.0);
    }
    if e <= -w {
        0.0
    } else if e >= w {
        e
    } else {
        (e + w) * (e + w) / (4.0 * w)
    }
}

/// How far to move a view centred on `centre` (half size `half`, metres) so
/// terrain stays at its margin. Horizontal first, then vertical from the
/// horizontally shifted view.
pub fn offset(grid: &SolidGrid, centre: Vec2, half: Vec2, p: &MagnetParams) -> Vec2 {
    let w = p.softness.max(0.0);
    let reach = (w - p.margin).max(0.0);
    let mut shift = Vec2::ZERO;
    for axis in [Vec2::X, Vec2::Y] {
        let c = centre + shift;
        let along = axis.perp(); // the edge runs along this
        let h_axis = half.dot(axis.abs());
        let h_along = half.dot(along.abs());
        // Signed pull toward +axis: terrain at the low edge pushes up the
        // axis, terrain at the high edge pushes down it.
        let mut pull = 0.0;
        for (sign, inward) in [(-1.0, axis), (1.0, -axis)] {
            let edge = c + axis * (sign * h_axis);
            let mut sum = 0.0;
            let n = p.samples.max(1);
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let from = edge + along * (t * h_along);
                sum += grid.depth(from, inward, 2.0 * h_axis, reach);
            }
            let excess = sum / n as f32 - p.margin;
            pull += -sign * knee(excess, w) * p.strength;
        }
        shift += axis * pull;
    }
    shift
}

#[cfg(test)]
mod tests {
    use super::*;
    use tarborn_sim::level::Solid;

    /// A hall 40 m wide, floor at y = 0, ceiling at y = 20, walls 4 m thick.
    fn hall() -> Level {
        Level {
            solids: vec![
                Solid::rect(Vec2::new(-44.0, -4.0), Vec2::new(44.0, 0.0)),
                Solid::rect(Vec2::new(-44.0, 20.0), Vec2::new(44.0, 24.0)),
                Solid::rect(Vec2::new(-44.0, -4.0), Vec2::new(-40.0, 24.0)),
                Solid::rect(Vec2::new(40.0, -4.0), Vec2::new(44.0, 24.0)),
            ],
        }
    }

    const HALF: Vec2 = Vec2::new(8.0, 4.5);

    fn params() -> MagnetParams {
        MagnetParams::default()
    }

    #[test]
    fn open_air_pulls_nothing() {
        let g = SolidGrid::build(&hall(), 0.25).unwrap();
        let s = offset(&g, Vec2::new(0.0, 10.0), HALF, &params());
        assert!(s.length() < 1e-4, "{s:?}");
    }

    #[test]
    fn wall_in_view_pulls_to_margin_firmly() {
        let g = SolidGrid::build(&hall(), 0.25).unwrap();
        let p = params();
        // Camera centred 3 m from the left wall face (x = -40): the view's
        // left edge is 5 m inside the wall.
        let centre = Vec2::new(-37.0, 10.0);
        let s = offset(&g, centre, HALF, &p);
        let left_depth = (-40.0 - (centre.x + s.x - HALF.x)).abs();
        assert!((left_depth - p.margin).abs() < 0.3, "{left_depth}");
        assert!(s.y.abs() < 1e-3);
    }

    #[test]
    fn pull_is_smooth_with_no_jump_over_a_sweep() {
        let g = SolidGrid::build(&hall(), 0.25).unwrap();
        let p = params();
        let mut last = offset(&g, Vec2::new(-20.0, 10.0), HALF, &p).x;
        let mut worst: f32 = 0.0;
        let mut x = -20.0;
        while x > -39.0 {
            x -= 0.01;
            let s = offset(&g, Vec2::new(x, 10.0), HALF, &p).x;
            worst = worst.max((s - last).abs());
            last = s;
        }
        // Per 1 cm of travel the pull changes at most a few cm.
        assert!(worst < 0.08, "{worst}");
    }

    #[test]
    fn corner_pulls_both_ways_and_shaft_cancels() {
        let g = SolidGrid::build(&hall(), 0.25).unwrap();
        let p = params();
        let s = offset(&g, Vec2::new(-37.0, 2.0), HALF, &p);
        assert!(s.x > 0.5 && s.y > 0.5, "{s:?}");
        // A shaft exactly as wide as the view: both walls in view equally.
        let shaft = Level {
            solids: vec![
                Solid::rect(Vec2::new(-30.0, -10.0), Vec2::new(-6.0, 30.0)),
                Solid::rect(Vec2::new(6.0, -10.0), Vec2::new(30.0, 30.0)),
            ],
        };
        let g = SolidGrid::build(&shaft, 0.25).unwrap();
        let s = offset(&g, Vec2::new(0.0, 10.0), HALF, &p);
        assert!(s.x.abs() < 1e-3, "{s:?}");
    }

    #[test]
    fn slopes_count_by_their_real_shape() {
        // A 45 degree wedge: filled lower-left half of a 20 m box.
        let wedge = Level {
            solids: vec![Solid::convex(vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(20.0, 0.0),
                Vec2::new(0.0, 20.0),
            ])],
        };
        let g = SolidGrid::build(&wedge, 0.25).unwrap();
        assert!(g.is_solid(Vec2::new(2.0, 2.0)));
        assert!(!g.is_solid(Vec2::new(15.0, 15.0)));
    }

    #[test]
    fn fingerprint_notices_edits() {
        let l = hall();
        let g = SolidGrid::build(&l, 0.25).unwrap();
        assert!(g.matches(&l, 0.25));
        let mut m = l.clone();
        m.solids[0].vertices[0].x -= 0.5;
        assert!(!g.matches(&m, 0.25));
        assert!(!g.matches(&l, 0.5));
    }

    #[test]
    fn empty_level_has_no_grid() {
        assert!(SolidGrid::build(&Level::default(), 0.25).is_none());
    }
}
