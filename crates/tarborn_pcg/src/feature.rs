//! Authored geometry: what a person (or a lesson file) says the level is.
//!
//! A chunk's ground is a list of [`Feature`]s: boxes, ramps, hills, curved
//! bands, spikes. They are the only geometry that is edited and saved. The
//! convex polygons the simulation collides with are *compiled* from them by
//! [`compile`], with one set of rules (`assets/pcg/chunk.ron`): how fine a
//! curve is cut, how deep spikes stand. Nothing else turns a slope or an arc
//! into polygons, so the editor, the tutorial lessons and the game can't
//! disagree about what a feature looks like.
//!
//! Chunks the generator writes have no features: their polygons are the
//! source ([`Chunk::adopt`](crate::chunk::Chunk::adopt) turns them into
//! [`Feature::Rect`], [`Feature::Poly`] and [`Feature::Hazard`] when someone
//! opens them in the editor).

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::SurfaceKind;
use tarborn_sim::level::{Edge, Solid};

use crate::chunk::{ChunkParams, Shape};

/// A property of a stretch of surface. Spikes, oil and cushions are all the
/// same thing: something laid along a surface, standing only where there is
/// ground under it. What each does is the simulation's business (spikes
/// kill, the others are [`SurfaceKind`]s); where each may go and how it
/// looks come from here and from `visuals.ron`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SurfaceProperty {
    /// Kills whatever touches it.
    Spikes,
    /// Nothing grips or pushes off it.
    Slippery,
    /// Throws back whatever lands on it.
    Bouncy,
}

impl SurfaceProperty {
    pub const ALL: [SurfaceProperty; 3] = [
        SurfaceProperty::Spikes,
        SurfaceProperty::Slippery,
        SurfaceProperty::Bouncy,
    ];

    /// The surface kind it gives the ground, if it isn't a hazard.
    pub fn kind(self) -> Option<SurfaceKind> {
        match self {
            SurfaceProperty::Spikes => None,
            SurfaceProperty::Slippery => Some(SurfaceKind::Slippery),
            SurfaceProperty::Bouncy => Some(SurfaceKind::Bouncy),
        }
    }

    /// The property a surface kind comes from, if it has one.
    pub fn of(kind: SurfaceKind) -> Option<SurfaceProperty> {
        match kind {
            SurfaceKind::Plain => None,
            SurfaceKind::Slippery => Some(SurfaceProperty::Slippery),
            SurfaceKind::Bouncy => Some(SurfaceProperty::Bouncy),
        }
    }

    /// How deep it lies on the surface, in metres.
    pub fn depth(self, p: &ChunkParams) -> f32 {
        match self {
            SurfaceProperty::Spikes => p.spike_height,
            _ => p.coat_height,
        }
    }
}

/// One authored piece of geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Feature {
    /// A box of solid ground: minimum and maximum corners.
    Rect(Vec2, Vec2),
    /// A convex polygon of solid ground.
    Poly(Vec<Vec2>),
    /// A convex piece of ground with curved edges: counter-clockwise corners
    /// and the bulge of each edge (see `tarborn_sim::level::Edge::new`).
    Curved(Vec<Vec2>, Vec<f32>),
    /// A slope: the top edge runs from `from` to `to`, and the solid goes
    /// straight down (or up, when `base` is higher) from it to the height
    /// `base`. Any angle.
    Ramp { from: Vec2, to: Vec2, base: f32 },
    /// A round hill: the arc of a circle round `center` from angle `from` to
    /// angle `to` (degrees, counter-clockwise from the right), closed by a
    /// flat bottom at height `base`. One convex solid, so the top is smooth.
    Cap {
        center: Vec2,
        radius: f32,
        from: f32,
        to: f32,
        base: f32,
    },
    /// A curved band round `center`, from angle `from` to angle `to` in
    /// degrees (counter-clockwise from the right). The band lies from
    /// `radius` out to `radius + thickness`: a positive thickness is solid
    /// outside the circle (a bowl or an arch seen from below, the surface
    /// faces the centre), a negative one solid inside it (a hill, the
    /// surface faces away). A band thicker than the radius is filled to the
    /// centre.
    Arc {
        center: Vec2,
        radius: f32,
        from: f32,
        to: f32,
        thickness: f32,
    },
    /// A pool of water: a convex polygon that resets Tar on touch.
    Water(Vec<Vec2>),
    /// A property along a surface (spikes, oil, a cushion): the path runs
    /// with open air on its right. It lies only where there is ground under
    /// it.
    Surface {
        property: SurfaceProperty,
        path: Vec<Vec2>,
        /// How each stretch of the path bows (one per stretch; see
        /// `tarborn_sim::level::Edge::new`). Empty when every stretch is
        /// straight, as in older files.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bulges: Vec<f32>,
    },
    /// A convex polygon that hurts on touch, as the generator writes them.
    Hazard(Vec<Vec2>),
    /// A convex slab of a coated surface, as the generator writes them.
    Patch(SurfaceKind, Vec<Vec2>),
}

impl Feature {
    /// Whether this feature lies on ground rather than being ground:
    /// spikes, oil, cushions.
    pub fn is_coating(&self) -> bool {
        matches!(
            self,
            Feature::Surface { .. } | Feature::Hazard(_) | Feature::Patch(..)
        )
    }

    /// The feature moved by `by`.
    pub fn shifted(&self, by: Vec2) -> Feature {
        let all = |v: &[Vec2]| v.iter().map(|p| *p + by).collect::<Vec<_>>();
        match self {
            Feature::Rect(a, b) => Feature::Rect(*a + by, *b + by),
            Feature::Poly(v) => Feature::Poly(all(v)),
            Feature::Curved(v, bulges) => Feature::Curved(all(v), bulges.clone()),
            Feature::Ramp { from, to, base } => Feature::Ramp {
                from: *from + by,
                to: *to + by,
                base: *base + by.y,
            },
            Feature::Cap {
                center,
                radius,
                from,
                to,
                base,
            } => Feature::Cap {
                center: *center + by,
                radius: *radius,
                from: *from,
                to: *to,
                base: *base + by.y,
            },
            Feature::Arc {
                center,
                radius,
                from,
                to,
                thickness,
            } => Feature::Arc {
                center: *center + by,
                radius: *radius,
                from: *from,
                to: *to,
                thickness: *thickness,
            },
            Feature::Surface {
                property,
                path,
                bulges,
            } => Feature::Surface {
                property: *property,
                path: all(path),
                bulges: bulges.clone(),
            },
            Feature::Hazard(v) => Feature::Hazard(all(v)),
            Feature::Patch(kind, v) => Feature::Patch(*kind, all(v)),
            Feature::Water(v) => Feature::Water(all(v)),
        }
    }

    /// The convex pieces of ground this feature is made of (none for
    /// hazards). Curves are exact arcs, never cut into straight pieces.
    pub fn ground(&self, p: &ChunkParams) -> Vec<Solid> {
        match self {
            Feature::Rect(min, max) => vec![Solid::rect(*min, *max)],
            Feature::Poly(vertices) => vec![Solid::convex(vertices.clone())],
            Feature::Curved(vertices, bulges) => {
                vec![Solid::with_bulges(vertices.clone(), bulges.clone())]
            }
            Feature::Ramp { from, to, base } => {
                let mut polygon =
                    vec![*from, *to, Vec2::new(to.x, *base), Vec2::new(from.x, *base)];
                // A ramp that ends on its base is a triangle.
                polygon.dedup();
                if polygon.len() > 1 && polygon[0] == polygon[polygon.len() - 1] {
                    polygon.pop();
                }
                vec![Solid::convex(polygon)]
            }
            Feature::Cap {
                center,
                radius,
                from,
                to,
                base,
            } => vec![Solid::cap(
                *center,
                *radius,
                from.to_radians(),
                to.to_radians(),
                *base,
            )],
            Feature::Arc {
                center,
                radius,
                from,
                to,
                thickness,
            } => band(*center, *radius, *from, *to, *thickness, p),
            Feature::Surface { .. }
            | Feature::Hazard(_)
            | Feature::Patch(..)
            | Feature::Water(_) => Vec::new(),
        }
    }

    /// The convex pieces of hazard this feature is made of, given the
    /// ground it may stand on.
    pub fn hazards(&self, ground: &[Solid], p: &ChunkParams) -> Vec<Shape> {
        match self {
            Feature::Hazard(v) => vec![Shape::Poly(v.clone())],
            Feature::Surface {
                property: SurfaceProperty::Spikes,
                path,
                bulges,
            } => laid(
                &path_edges(path, bulges),
                SurfaceProperty::Spikes,
                ground,
                p,
            ),
            _ => Vec::new(),
        }
    }

    /// The pool of water this feature is, if it is one.
    pub fn water(&self) -> Vec<Shape> {
        match self {
            Feature::Water(v) => vec![Shape::Poly(v.clone())],
            _ => Vec::new(),
        }
    }

    /// The convex slabs of coated surface this feature is made of, given
    /// the ground it may lie on.
    pub fn coats(&self, ground: &[Solid], p: &ChunkParams) -> Vec<(SurfaceKind, Shape)> {
        match self {
            Feature::Patch(kind, v) => vec![(*kind, Shape::Poly(v.clone()))],
            Feature::Surface {
                property,
                path,
                bulges,
            } => property
                .kind()
                .map(|kind| {
                    laid(&path_edges(path, bulges), *property, ground, p)
                        .into_iter()
                        .map(|slab| (kind, slab))
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }
}

/// A curved band round `center`, from angle `from` to angle `to` (degrees)
/// as exact arcs, in pieces of at most `arc_piece_degrees` each. A band
/// that reaches the centre is a pie.
fn band(
    center: Vec2,
    radius: f32,
    from: f32,
    to: f32,
    thickness: f32,
    p: &ChunkParams,
) -> Vec<Solid> {
    let (a, b) = (radius, radius + thickness);
    let (inner, outer) = (a.min(b).max(0.0), a.max(b));
    let (lo, hi) = (from.min(to), from.max(to));
    // math: a float epsilon (nothing to build).
    if outer <= inner || hi - lo < 1e-3 {
        return Vec::new();
    }
    let n = ((hi - lo) / p.arc_piece_degrees.clamp(1.0, 180.0))
        .ceil()
        .max(1.0) as usize;
    (0..n)
        .map(|i| {
            let a0 = (lo + (hi - lo) * i as f32 / n as f32).to_radians();
            let a1 = (lo + (hi - lo) * (i + 1) as f32 / n as f32).to_radians();
            if inner == 0.0 {
                Solid::wedge(center, outer, a0, a1)
            } else {
                Solid::band(center, inner, outer, a0, a1)
            }
        })
        .collect()
}

/// The edges a surface path is made of: its points, each stretch bowed by
/// its bulge.
pub fn path_edges(path: &[Vec2], bulges: &[f32]) -> Vec<Edge> {
    path.windows(2)
        .enumerate()
        .map(|(i, w)| Edge::new(w[0], w[1], bulges.get(i).copied().unwrap_or(0.0)))
        .collect()
}

/// A chain of edges, each starting where the last ended, as a path: its
/// points and the bulge of each stretch (none when all are straight).
pub fn edges_path(edges: &[Edge]) -> (Vec<Vec2>, Vec<f32>) {
    let mut path: Vec<Vec2> = edges.iter().map(Edge::from).collect();
    path.extend(edges.last().map(Edge::to));
    let bulges: Vec<f32> = edges.iter().map(Edge::bulge).collect();
    let bulges = if bulges.iter().all(|b| *b == 0.0) {
        Vec::new()
    } else {
        bulges
    };
    (path, bulges)
}

/// The slabs of `property` lying along `edges` wherever there is ground
/// under them: the one rule spikes, oil and cushions all follow. A slab
/// follows an arc exactly, in pieces of at most `arc_piece_degrees`.
fn laid(
    edges: &[Edge],
    property: SurfaceProperty,
    ground: &[Solid],
    params: &ChunkParams,
) -> Vec<Shape> {
    let depth = property.depth(params);
    edges
        .iter()
        .flat_map(|e| standing(ground, e, params))
        .flat_map(|e| pieces(&e, params))
        .filter_map(|e| slab(&e, depth))
        .collect()
}

/// An edge cut into parts spanning at most `arc_piece_degrees` each.
fn pieces(edge: &Edge, p: &ChunkParams) -> Vec<Edge> {
    let Edge::Arc { sweep, .. } = *edge else {
        return vec![*edge];
    };
    let n = (sweep.abs().to_degrees() / p.arc_piece_degrees.clamp(1.0, 180.0))
        .ceil()
        .max(1.0) as usize;
    let len = edge.length();
    (0..n)
        .map(|i| edge.part(len * i as f32 / n as f32, len * (i + 1) as f32 / n as f32))
        .collect()
}

/// The slab `depth` metres thick standing on `edge` (air on its right).
fn slab(edge: &Edge, depth: f32) -> Option<Shape> {
    let top = edge.offset(depth)?;
    let solid = Solid::from_edges(&[
        edge.reversed(),
        Edge::Line {
            from: edge.from(),
            to: top.from(),
        },
        top,
        Edge::Line {
            from: top.to(),
            to: edge.to(),
        },
    ]);
    Some(if solid.bulges.is_empty() {
        Shape::Poly(solid.vertices)
    } else {
        Shape::Curved(solid.vertices, solid.bulges)
    })
}

/// The stretches of the surface edge that have ground under them. The edge
/// is looked at one grid cell at a time: just behind the middle of the cell
/// (the side away from the open air) must be inside a solid.
fn standing(ground: &[Solid], edge: &Edge, p: &ChunkParams) -> Vec<Edge> {
    let n = ((edge.length() / p.cell).ceil() as usize).max(1);
    // Where along the edge cell boundary `i` falls, and the edge between two.
    let at = |i: usize| match *edge {
        Edge::Line { from, to } => from + (to - from) * (i as f32 / n as f32),
        _ => edge.point_at(edge.length() * i as f32 / n as f32),
    };
    let cut = |i: usize, j: usize| match *edge {
        _ if i == 0 && j == n => *edge,
        Edge::Line { .. } => Edge::Line {
            from: at(i),
            to: at(j),
        },
        _ => edge.part(
            edge.length() * i as f32 / n as f32,
            edge.length() * j as f32 / n as f32,
        ),
    };
    let held = |i: usize| {
        let mid = edge.length() * (i as f32 + 0.5) / n as f32;
        let behind = edge.point_at(mid) - edge.right_at(mid) * p.surface_probe;
        ground.iter().any(|g| g.penetration(behind, 0.0).is_some())
    };
    let mut runs = Vec::new();
    let mut start = None;
    for i in 0..=n {
        match (i < n && held(i), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                runs.push(cut(s, i));
                start = None;
            }
            _ => {}
        }
    }
    runs
}

/// What the features compile to. Each polygon keeps the number of the
/// feature it came from, so a click on a polygon finds the feature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compiled {
    pub solids: Vec<(usize, Shape)>,
    pub hazards: Vec<(usize, Shape)>,
    pub water: Vec<(usize, Shape)>,
    pub coats: Vec<(usize, SurfaceKind, Shape)>,
}

/// The one place features become polygons.
pub fn compile(features: &[Feature], p: &ChunkParams) -> Compiled {
    let mut out = Compiled::default();
    let mut ground: Vec<Solid> = Vec::new();
    for (i, f) in features.iter().enumerate() {
        for solid in f.ground(p) {
            out.solids.push((i, as_shape(f, &solid)));
            ground.push(solid);
        }
    }
    for (i, f) in features.iter().enumerate() {
        for shape in f.hazards(&ground, p) {
            out.hazards.push((i, shape));
        }
        for shape in f.water() {
            out.water.push((i, shape));
        }
        for (kind, shape) in f.coats(&ground, p) {
            out.coats.push((i, kind, shape));
        }
    }
    out
}

/// A box stays a box, so files and the checker see what was drawn.
fn as_shape(f: &Feature, solid: &Solid) -> Shape {
    match f {
        Feature::Rect(a, b) => Shape::Rect(*a, *b),
        _ => Shape::from_solid(solid),
    }
}

/// Takes surface properties off ground that is gone: each run of edges with
/// ground under it stays as its own feature, the rest goes. Returns whether
/// anything changed.
pub fn prune(features: &mut Vec<Feature>, p: &ChunkParams) -> bool {
    let ground: Vec<Solid> = features.iter().flat_map(|f| f.ground(p)).collect();
    let mut out = Vec::with_capacity(features.len());
    let mut changed = false;
    for f in features.drain(..) {
        let Feature::Surface {
            property,
            path,
            bulges,
        } = &f
        else {
            out.push(f);
            continue;
        };
        let edges = path_edges(path, bulges);
        let runs: Vec<Edge> = edges.iter().flat_map(|e| standing(&ground, e, p)).collect();
        // Whole as it was: every edge stands from end to end.
        if runs == edges {
            out.push(f);
            continue;
        }
        changed = true;
        let mut chain: Vec<Edge> = Vec::new();
        let mut push = |chain: &mut Vec<Edge>| {
            if !chain.is_empty() {
                let (path, bulges) = edges_path(chain);
                out.push(Feature::Surface {
                    property: *property,
                    path,
                    bulges,
                });
                chain.clear();
            }
        };
        for run in runs {
            if chain
                .last()
                .is_some_and(|l| l.to().distance(run.from()) > 1e-4)
            {
                push(&mut chain);
            }
            chain.push(run);
        }
        push(&mut chain);
    }
    *features = out;
    changed
}
