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
use tarborn_sim::level::arc_points;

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
    /// A property along a surface (spikes, oil, a cushion): the path runs
    /// with open air on its right. It lies only where there is ground under
    /// it.
    Surface {
        property: SurfaceProperty,
        path: Vec<Vec2>,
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
            Feature::Surface { property, path } => Feature::Surface {
                property: *property,
                path: all(path),
            },
            Feature::Hazard(v) => Feature::Hazard(all(v)),
            Feature::Patch(kind, v) => Feature::Patch(*kind, all(v)),
        }
    }

    /// The convex polygons of ground this feature is made of (none for
    /// hazards).
    pub fn ground(&self, p: &ChunkParams) -> Vec<Vec<Vec2>> {
        match self {
            Feature::Rect(min, max) => vec![vec![
                *min,
                Vec2::new(max.x, min.y),
                *max,
                Vec2::new(min.x, max.y),
            ]],
            Feature::Poly(vertices) => vec![vertices.clone()],
            Feature::Ramp { from, to, base } => {
                let mut polygon =
                    vec![*from, *to, Vec2::new(to.x, *base), Vec2::new(from.x, *base)];
                // A ramp that ends on its base is a triangle.
                polygon.dedup();
                if polygon.len() > 1 && polygon[0] == polygon[polygon.len() - 1] {
                    polygon.pop();
                }
                vec![polygon]
            }
            Feature::Cap {
                center,
                radius,
                from,
                to,
                base,
            } => {
                let segments = pieces((to - from).abs(), *radius, p);
                let mut polygon = arc_points(
                    *center,
                    *radius,
                    from.to_radians(),
                    to.to_radians(),
                    segments,
                );
                let (first, last) = (polygon[0], polygon[polygon.len() - 1]);
                polygon.push(Vec2::new(last.x, *base));
                polygon.push(Vec2::new(first.x, *base));
                vec![polygon]
            }
            Feature::Arc {
                center,
                radius,
                from,
                to,
                thickness,
            } => band(*center, *radius, *from, *to, *thickness, p),
            Feature::Surface { .. } | Feature::Hazard(_) | Feature::Patch(..) => Vec::new(),
        }
    }

    /// The convex polygons of hazard this feature is made of, given the
    /// ground it may stand on.
    pub fn hazards(&self, ground: &[Vec<Vec2>], p: &ChunkParams) -> Vec<Vec<Vec2>> {
        match self {
            Feature::Hazard(v) => vec![v.clone()],
            Feature::Surface {
                property: SurfaceProperty::Spikes,
                path,
            } => laid(path, SurfaceProperty::Spikes, ground, p),
            _ => Vec::new(),
        }
    }

    /// The convex slabs of coated surface this feature is made of, given
    /// the ground it may lie on.
    pub fn coats(&self, ground: &[Vec<Vec2>], p: &ChunkParams) -> Vec<(SurfaceKind, Vec<Vec2>)> {
        match self {
            Feature::Patch(kind, v) => vec![(*kind, v.clone())],
            Feature::Surface { property, path } => property
                .kind()
                .map(|kind| {
                    laid(path, *property, ground, p)
                        .into_iter()
                        .map(|slab| (kind, slab))
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }
}

/// How many convex pieces a curve of `sweep` degrees at `radius` is cut
/// into: fine enough that no piece's chord strays from the circle by more
/// than `arc_tolerance`, and no piece spans more than `arc_max_step_degrees`.
pub fn pieces(sweep: f32, radius: f32, p: &ChunkParams) -> usize {
    let radius = radius.abs().max(1e-3);
    let by_tolerance = 2.0 * (1.0 - (p.arc_tolerance / radius).min(1.0)).acos();
    let step = by_tolerance
        .to_degrees()
        .min(p.arc_max_step_degrees)
        .max(1.0);
    (sweep.abs() / step).ceil().max(1.0) as usize
}

fn band(
    center: Vec2,
    radius: f32,
    from: f32,
    to: f32,
    thickness: f32,
    p: &ChunkParams,
) -> Vec<Vec<Vec2>> {
    let (a, b) = (radius, radius + thickness);
    let (inner, outer) = (a.min(b).max(0.0), a.max(b));
    let sweep = to - from;
    if outer <= inner || sweep.abs() < 1e-3 {
        return Vec::new();
    }
    let n = pieces(sweep, outer, p);
    let overlap = (p.arc_overlap / outer).to_degrees();
    let point = |r: f32, deg: f32| center + Vec2::from_angle(deg.to_radians()) * r;
    (0..n)
        .map(|i| {
            let a0 = from + sweep * i as f32 / n as f32;
            let a1 = from + sweep * (i + 1) as f32 / n as f32;
            // Widen each piece a hair so neighbours overlap and the blob
            // rolls over the seams without catching.
            let (a0, a1) = if sweep > 0.0 {
                (a0 - overlap * (i > 0) as u8 as f32, a1)
            } else {
                (a0, a1 + overlap * (i > 0) as u8 as f32)
            };
            if inner == 0.0 {
                vec![center, point(outer, a0), point(outer, a1)]
            } else {
                vec![
                    point(inner, a0),
                    point(outer, a0),
                    point(outer, a1),
                    point(inner, a1),
                ]
            }
        })
        .collect()
}

/// The slabs of `property` lying along `path` wherever there is ground
/// under it: the one rule spikes, oil and cushions all follow.
fn laid(
    path: &[Vec2],
    property: SurfaceProperty,
    ground: &[Vec<Vec2>],
    params: &ChunkParams,
) -> Vec<Vec<Vec2>> {
    let depth = property.depth(params);
    path.windows(2)
        .flat_map(|w| standing(ground, w[0], w[1], params))
        .map(|(p, q)| {
            let dir = (q - p).normalize_or_zero();
            let n = Vec2::new(dir.y, -dir.x) * depth;
            vec![q, p, p + n, q + n]
        })
        .collect()
}

/// The stretches of the spike edge `a`..`b` that have ground under them.
/// The edge is looked at one grid cell at a time: just behind the middle of
/// the cell (the side away from the open air) must be inside a polygon.
fn standing(ground: &[Vec<Vec2>], a: Vec2, b: Vec2, p: &ChunkParams) -> Vec<(Vec2, Vec2)> {
    let dir = (b - a).normalize_or_zero();
    let back = Vec2::new(dir.y, -dir.x) * p.surface_probe;
    let n = ((a.distance(b) / p.cell).ceil() as usize).max(1);
    let at = |i: usize| a + (b - a) * (i as f32 / n as f32);
    let held = |i: usize| {
        let behind = (at(i) + at(i + 1)) * 0.5 - back;
        ground.iter().any(|g| inside(g, behind))
    };
    let mut runs = Vec::new();
    let mut start = None;
    for i in 0..=n {
        match (i < n && held(i), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                runs.push((at(s), at(i)));
                start = None;
            }
            _ => {}
        }
    }
    runs
}

/// Whether `p` is inside the convex polygon `v`, in either winding.
pub fn inside(v: &[Vec2], p: Vec2) -> bool {
    let n = v.len();
    if n < 3 {
        return false;
    }
    let side = |i: usize| (v[(i + 1) % n] - v[i]).perp_dot(p - v[i]);
    let signs: Vec<f32> = (0..n).map(side).collect();
    signs.iter().all(|&s| s >= 0.0) || signs.iter().all(|&s| s <= 0.0)
}

/// What the features compile to. Each polygon keeps the number of the
/// feature it came from, so a click on a polygon finds the feature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compiled {
    pub solids: Vec<(usize, Shape)>,
    pub hazards: Vec<(usize, Shape)>,
    pub coats: Vec<(usize, SurfaceKind, Shape)>,
}

fn shape(vertices: Vec<Vec2>) -> Shape {
    Shape::Poly(vertices)
}

/// The one place features become polygons.
pub fn compile(features: &[Feature], p: &ChunkParams) -> Compiled {
    let mut out = Compiled::default();
    let mut ground: Vec<Vec<Vec2>> = Vec::new();
    for (i, f) in features.iter().enumerate() {
        for poly in f.ground(p) {
            ground.push(poly.clone());
            out.solids.push((i, as_shape(f, poly)));
        }
    }
    for (i, f) in features.iter().enumerate() {
        for poly in f.hazards(&ground, p) {
            out.hazards.push((i, shape(poly)));
        }
        for (kind, poly) in f.coats(&ground, p) {
            out.coats.push((i, kind, shape(poly)));
        }
    }
    out
}

/// A box stays a box, so files and the checker see what was drawn.
fn as_shape(f: &Feature, poly: Vec<Vec2>) -> Shape {
    match f {
        Feature::Rect(a, b) => Shape::Rect(*a, *b),
        _ => shape(poly),
    }
}

/// Takes surface properties off ground that is gone: each run of edges with
/// ground under it stays as its own feature, the rest goes. Returns whether
/// anything changed.
pub fn prune(features: &mut Vec<Feature>, p: &ChunkParams) -> bool {
    let ground: Vec<Vec<Vec2>> = features.iter().flat_map(|f| f.ground(p)).collect();
    let mut out = Vec::with_capacity(features.len());
    let mut changed = false;
    for f in features.drain(..) {
        let Feature::Surface { property, path } = &f else {
            out.push(f);
            continue;
        };
        let runs: Vec<(Vec2, Vec2)> = path
            .windows(2)
            .flat_map(|w| standing(&ground, w[0], w[1], p))
            .collect();
        // Whole as it was: every edge stands from end to end.
        if runs.len() + 1 == path.len()
            && runs
                .iter()
                .zip(path.windows(2))
                .all(|(r, w)| r.0 == w[0] && r.1 == w[1])
        {
            out.push(f);
            continue;
        }
        changed = true;
        let mut run: Vec<Vec2> = Vec::new();
        for (a, b) in runs {
            if run.last().is_none_or(|l| l.distance(a) > 1e-4) {
                if run.len() > 1 {
                    out.push(Feature::Surface {
                        property: *property,
                        path: std::mem::take(&mut run),
                    });
                }
                run = vec![a];
            }
            run.push(b);
        }
        if run.len() > 1 {
            out.push(Feature::Surface {
                property: *property,
                path: run,
            });
        }
    }
    *features = out;
    changed
}
