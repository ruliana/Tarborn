//! Static level geometry: a set of convex polygons the blob collides with.

use glam::Vec2;

/// What a solid's surface does to whatever touches it: the one concept
/// behind slippery and bouncy ground. What each kind means is data
/// (`blob.surfaces` in `sim.ron`), so a new kind is a name and a row.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum SurfaceKind {
    /// Ordinary ground: grips, rolls, rests.
    #[default]
    Plain,
    /// Oil: nothing grips it and nothing pushes off it.
    Slippery,
    /// A cushion: it throws whatever lands on it back out.
    Bouncy,
}

impl SurfaceKind {
    pub const ALL: [SurfaceKind; 3] = [
        SurfaceKind::Plain,
        SurfaceKind::Slippery,
        SurfaceKind::Bouncy,
    ];
}

/// One piece of a solid's outline, exactly: a straight segment or a true
/// circular arc. Collision, normals, rays, lengths and the dressing all ask
/// this type, so a curve is one thing everywhere and never a polygon with
/// "enough" corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// A straight segment. The solid lies on its left.
    Line { from: Vec2, to: Vec2 },
    /// A circular arc from `from` to `to`, sweeping `sweep` radians round
    /// `center` (positive = counter-clockwise, which bows away from a solid on
    /// the left: a hill or a rounded corner; negative bows into it: the
    /// surface of a bowl, the solid lies outside the circle).
    Arc {
        center: Vec2,
        radius: f32,
        /// Direction of `from` seen from `center`, in radians.
        start: f32,
        sweep: f32,
        from: Vec2,
        to: Vec2,
    },
}

impl Edge {
    /// The edge from `from` to `to` bowed by `bulge` (the tangent of a
    /// quarter of the sweep, the usual polyline convention; 0 is straight).
    pub fn new(from: Vec2, to: Vec2, bulge: f32) -> Edge {
        // math: a float epsilon (a bulge this small is a straight edge).
        if bulge.abs() < 1e-6 {
            return Edge::Line { from, to };
        }
        let chord = to - from;
        let length = chord.length();
        // math: the circle through both ends: R = L (1 + b^2) / 4|b|, and the
        // centre sits L (1 - b^2) / 4b to the left of the chord's midpoint.
        let radius = length * (1.0 + bulge * bulge) / (4.0 * bulge.abs()); // math: R = L (1 + b^2) / 4|b|
        let left = Vec2::new(-chord.y, chord.x) / length.max(f32::EPSILON); // math: a float epsilon
        let center = (from + to) * 0.5 + left * (length * (1.0 - bulge * bulge) / (4.0 * bulge)); // math: midpoint plus L (1 - b^2) / 4b
        Edge::Arc {
            center,
            radius,
            start: (from - center).to_angle(),
            sweep: 4.0 * bulge.atan(), // math: tan(sweep / 4) = bulge
            from,
            to,
        }
    }

    /// The arc of a circle round `center` from angle `from` sweeping `sweep`.
    pub fn arc(center: Vec2, radius: f32, from: f32, sweep: f32) -> Edge {
        Edge::Arc {
            center,
            radius,
            start: from,
            sweep,
            from: center + Vec2::from_angle(from) * radius,
            to: center + Vec2::from_angle(from + sweep) * radius,
        }
    }

    pub fn from(&self) -> Vec2 {
        match *self {
            Edge::Line { from, .. } | Edge::Arc { from, .. } => from,
        }
    }

    pub fn to(&self) -> Vec2 {
        match *self {
            Edge::Line { to, .. } | Edge::Arc { to, .. } => to,
        }
    }

    /// The bulge that makes [`Edge::new`] draw this edge (0 when straight).
    pub fn bulge(&self) -> f32 {
        match *self {
            Edge::Line { .. } => 0.0,
            Edge::Arc { sweep, .. } => (sweep / 4.0).tan(), // math: tan(sweep / 4)
        }
    }

    /// The same edge run the other way (the solid is then on its right).
    pub fn reversed(&self) -> Edge {
        match *self {
            Edge::Line { from, to } => Edge::Line { from: to, to: from },
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
                from,
                to,
            } => Edge::Arc {
                center,
                radius,
                start: start + sweep,
                sweep: -sweep,
                from: to,
                to: from,
            },
        }
    }

    /// The direction of travel `s` metres along the edge.
    pub fn tangent_at(&self, s: f32) -> Vec2 {
        match *self {
            Edge::Line { from, to } => (to - from).normalize_or_zero(),
            Edge::Arc { start, sweep, .. } => {
                let t = (s / self.length().max(f32::EPSILON)).clamp(0.0, 1.0); // math: a float epsilon
                Vec2::from_angle(start + sweep * t).perp() * sweep.signum()
            }
        }
    }

    /// The right-hand normal of the direction of travel `s` metres along:
    /// for an edge with open air on its right, the way out.
    pub fn right_at(&self, s: f32) -> Vec2 {
        let t = self.tangent_at(s);
        Vec2::new(t.y, -t.x)
    }

    /// How far along the edge (in metres) the point nearest `p` lies.
    pub fn nearest_s(&self, p: Vec2) -> f32 {
        match *self {
            Edge::Line { from, to } => {
                let d = to - from;
                ((p - from).dot(d) / d.length().max(f32::EPSILON)).clamp(0.0, d.length()) // math: a float epsilon
            }
            Edge::Arc {
                radius,
                start,
                sweep,
                center,
                ..
            } => {
                let a = (self.closest_point(p) - center).to_angle();
                let t = if sweep > 0.0 { a - start } else { start - a };
                (t.rem_euclid(std::f32::consts::TAU) * radius).min(self.length())
            }
        }
    }

    /// The part of the edge between `s0` and `s1` metres along it.
    pub fn part(&self, s0: f32, s1: f32) -> Edge {
        let (from, to) = (self.point_at(s0), self.point_at(s1));
        match *self {
            Edge::Line { .. } => Edge::Line { from, to },
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                let len = self.length().max(f32::EPSILON); // math: a float epsilon
                let (t0, t1) = ((s0 / len).clamp(0.0, 1.0), (s1 / len).clamp(0.0, 1.0));
                Edge::Arc {
                    center,
                    radius,
                    start: start + sweep * t0,
                    sweep: sweep * (t1 - t0),
                    from,
                    to,
                }
            }
        }
    }

    /// The edge moved `distance` metres to the right of its direction of
    /// travel (concentric for an arc). `None` if an arc would shrink to
    /// nothing.
    pub fn offset(&self, distance: f32) -> Option<Edge> {
        match *self {
            Edge::Line { from, to } => {
                let d = (to - from).normalize_or_zero();
                let n = Vec2::new(d.y, -d.x) * distance;
                Some(Edge::Line {
                    from: from + n,
                    to: to + n,
                })
            }
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                // Counter-clockwise travel has its centre on the left, so the
                // right is away from it.
                let r = radius + distance * sweep.signum();
                (r > 0.0).then(|| Edge::arc(center, r, start, sweep))
            }
        }
    }

    /// Length along the edge, in metres.
    pub fn length(&self) -> f32 {
        match *self {
            Edge::Line { from, to } => from.distance(to),
            Edge::Arc { radius, sweep, .. } => radius * sweep.abs(),
        }
    }

    /// The point `s` metres along the edge (clamped to its ends).
    pub fn point_at(&self, s: f32) -> Vec2 {
        let t = (s / self.length().max(f32::EPSILON)).clamp(0.0, 1.0); // math: a float epsilon
        match *self {
            Edge::Line { from, to } => {
                // Walked from the start along the unit direction, so a
                // straight run on the grid lands exactly on grid points.
                if s >= self.length() {
                    to
                } else {
                    from + (to - from) / self.length() * s.max(0.0)
                }
            }
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => center + Vec2::from_angle(start + sweep * t) * radius,
        }
    }

    /// The outward normal (away from the solid) at the point of the edge
    /// nearest `p`.
    pub fn normal_near(&self, p: Vec2) -> Vec2 {
        match *self {
            Edge::Line { from, to } => {
                // Outward normal of a CCW edge is the edge direction rotated clockwise.
                let edge = to - from;
                Vec2::new(edge.y, -edge.x).normalize_or_zero()
            }
            Edge::Arc { center, sweep, .. } => {
                let out = (p - center).try_normalize().unwrap_or(Vec2::Y);
                if sweep > 0.0 { out } else { -out }
            }
        }
    }

    /// Whether the direction from the centre of an arc to `p` lies within
    /// the arc's sweep.
    fn spans(&self, p: Vec2) -> bool {
        match *self {
            Edge::Line { .. } => true,
            Edge::Arc {
                center,
                start,
                sweep,
                ..
            } => {
                let a = (p - center).to_angle();
                let t = if sweep > 0.0 { a - start } else { start - a };
                t.rem_euclid(std::f32::consts::TAU) <= sweep.abs()
            }
        }
    }

    /// How far `p` is outside the surface this edge bounds, and which way is
    /// out there; negative inside. `None` for an arc that `p` is not in front
    /// of: the neighbouring edges bound the solid there.
    fn clearance(&self, p: Vec2) -> Option<(Vec2, f32)> {
        match *self {
            Edge::Line { from, to } => {
                // A segment with no length bounds nothing.
                // math: a float epsilon (a sliver left by rounding is no edge).
                if from.distance_squared(to) < 1e-8 {
                    return None;
                }
                let n = self.normal_near(p);
                Some((n, (p - from).dot(n)))
            }
            Edge::Arc {
                center,
                radius,
                sweep,
                ..
            } => {
                // A concave arc of at most a half turn leaves its disc out of
                // the solid wherever `p` is, so it bounds everywhere.
                let concave = (-std::f32::consts::PI..0.0).contains(&sweep);
                if !concave && !self.spans(p) {
                    // Past the end of a convex arc of at most a half turn,
                    // the tangent at the nearer end still bounds the solid,
                    // as the line of a polygon edge would. Elsewhere the
                    // neighbouring edges bound it.
                    if sweep <= 0.0 || sweep > std::f32::consts::PI {
                        return None;
                    }
                    let (a, b) = (self.point_at(0.0), self.point_at(self.length()));
                    let end = if p.distance_squared(a) <= p.distance_squared(b) {
                        a
                    } else {
                        b
                    };
                    let n = (end - center).try_normalize()?;
                    return Some((n, (p - end).dot(n)));
                }
                let n = self.normal_near(p);
                let d = p.distance(center);
                Some((n, if sweep > 0.0 { d - radius } else { radius - d }))
            }
        }
    }

    /// The nearest point of the edge to `p`.
    pub fn closest_point(&self, p: Vec2) -> Vec2 {
        match *self {
            Edge::Line { from, to } => {
                let d = to - from;
                let t = ((p - from).dot(d) / d.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0); // math: a float epsilon
                from + d * t
            }
            Edge::Arc {
                center,
                radius,
                from,
                to,
                ..
            } => {
                if self.spans(p) {
                    center + (p - center).try_normalize().unwrap_or(Vec2::Y) * radius
                } else if p.distance_squared(from) < p.distance_squared(to) {
                    from
                } else {
                    to
                }
            }
        }
    }

    /// The smallest box holding the edge: an arc counts its bulge too.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        let (mut lo, mut hi) = (self.from().min(self.to()), self.from().max(self.to()));
        if let Edge::Arc { center, radius, .. } = *self {
            // The four extreme points of the circle, where the arc spans them.
            for turn in 0..4 {
                let dir = Vec2::from_angle(turn as f32 * std::f32::consts::FRAC_PI_2);
                let p = center + dir * radius;
                if self.spans(p) {
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            }
        }
        (lo, hi)
    }

    /// Points along the edge from its start up to (not including) its end,
    /// close enough that no chord strays from the true edge by more than
    /// `tolerance`. For drawing and for meshes; nothing that decides how
    /// things move may use it.
    pub fn flatten(&self, tolerance: f32) -> Vec<Vec2> {
        match *self {
            Edge::Line { from, .. } => vec![from],
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                // math: a chord of angle a strays r (1 - cos(a / 2)) from its arc.
                let step = 2.0 * (1.0 - (tolerance / radius).min(1.0)).acos();
                let n = (sweep.abs() / step.max(f32::EPSILON)).ceil().max(1.0) as usize; // math: a float epsilon
                (0..n)
                    .map(|i| {
                        center + Vec2::from_angle(start + sweep * i as f32 / n as f32) * radius
                    })
                    .collect()
            }
        }
    }

    /// Where a ray from `origin` along unit `dir` first meets the edge, as
    /// the distance along the ray (at most `max`).
    pub fn raycast(&self, origin: Vec2, dir: Vec2, max: f32) -> Option<f32> {
        match *self {
            Edge::Line { from, to } => {
                let e = to - from;
                let denom = dir.perp_dot(e);
                // math: a float epsilon (parallel).
                if denom.abs() < 1e-9 {
                    return None;
                }
                let w = from - origin;
                let t = w.perp_dot(e) / denom;
                let u = w.perp_dot(dir) / denom;
                ((0.0..=max).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
            }
            Edge::Arc { center, radius, .. } => {
                let m = origin - center;
                let b = m.dot(dir);
                let c = m.length_squared() - radius * radius;
                let disc = b * b - c;
                if disc < 0.0 {
                    return None;
                }
                let root = disc.sqrt();
                [-b - root, -b + root]
                    .into_iter()
                    .filter(|t| (0.0..=max).contains(t) && self.spans(origin + dir * *t))
                    .min_by(f32::total_cmp)
            }
        }
    }
}

/// A solid: a closed outline, counter-clockwise (the solid on the left of
/// every edge), made of line segments and circular arcs. Collision treats it
/// as the region every edge bounds at once, which is exact for convex
/// shapes (polygons, caps, rounded corners) and for a curved band narrower
/// than half a turn (a bowl, an arch, a concave fillet).
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    /// The corners, counter-clockwise. Edge `i` runs from `vertices[i]` to
    /// the next one.
    pub vertices: Vec<Vec2>,
    /// Per edge, how far it bows (see [`Edge::new`]); empty when every edge is
    /// straight.
    pub bulges: Vec<f32>,
    /// What touching it does.
    pub surface: SurfaceKind,
    /// The smallest box holding the outline, arcs included. Worked out once
    /// when the solid is built (the corners are fixed from then on), so that
    /// a query can skip every solid it is nowhere near without walking edges.
    bounds: (Vec2, Vec2),
}

impl Solid {
    /// A solid from its corners and bulges with no checks, for callers that
    /// validate it themselves.
    pub fn unchecked(vertices: Vec<Vec2>, bulges: Vec<f32>) -> Self {
        let mut solid = Self {
            vertices,
            bulges,
            surface: SurfaceKind::Plain,
            bounds: (Vec2::ZERO, Vec2::ZERO),
        };
        solid.bounds = solid.edges().map(|e| e.bounds()).fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), (a, b)| (lo.min(a), hi.max(b)),
        );
        solid
    }

    /// Builds a solid from counter-clockwise vertices.
    ///
    /// # Panics
    /// If there are fewer than three vertices or the winding is not counter-clockwise.
    pub fn new(vertices: Vec<Vec2>) -> Self {
        Self::with_bulges(vertices, Vec::new())
    }

    /// Builds a solid whose edges bow by `bulges` (one per edge, or none).
    ///
    /// # Panics
    /// On too few vertices, a mismatched `bulges`, or clockwise winding.
    pub fn with_bulges(vertices: Vec<Vec2>, bulges: Vec<f32>) -> Self {
        assert!(vertices.len() >= 2, "a solid needs at least two vertices");
        assert!(
            bulges.is_empty() || bulges.len() == vertices.len(),
            "one bulge per edge"
        );
        let solid = Self::unchecked(vertices, bulges);
        assert!(
            solid.edges().count() >= 3 || !solid.bulges.is_empty(),
            "a solid needs at least three vertices"
        );
        assert!(
            solid.signed_area() > 0.0,
            "solid vertices must be counter-clockwise"
        );
        solid
    }

    /// Axis-aligned box from its minimum and maximum corners.
    pub fn rect(min: Vec2, max: Vec2) -> Self {
        Self::new(vec![
            min,
            Vec2::new(max.x, min.y),
            max,
            Vec2::new(min.x, max.y),
        ])
    }

    /// A convex solid from vertices in either winding.
    pub fn convex(mut vertices: Vec<Vec2>) -> Self {
        let area: f32 = (0..vertices.len())
            .map(|i| vertices[i].perp_dot(vertices[(i + 1) % vertices.len()]))
            .sum();
        if area < 0.0 {
            vertices.reverse();
        }
        Self::new(vertices)
    }

    /// A solid from outline edges that join end to start, counter-clockwise.
    pub fn from_edges(edges: &[Edge]) -> Self {
        // Segments with no length (a cap whose rim ends on its base, or the
        // sliver rounding leaves between an arc's end and the next edge) are
        // no edges at all.
        let edges: Vec<Edge> = edges
            .iter()
            .copied()
            .filter(|e| !matches!(e, Edge::Line { from, to } if from.distance_squared(*to) < 1e-8)) // math: a float epsilon
            .collect();
        let edges = &edges[..];
        let vertices = edges.iter().map(Edge::from).collect();
        let bulges: Vec<f32> = edges.iter().map(Edge::bulge).collect();
        let bulges = if bulges.iter().all(|b| *b == 0.0) {
            Vec::new()
        } else {
            bulges
        };
        Self::with_bulges(vertices, bulges)
    }

    /// A round hill: the circle round `center`, between angles `from` and
    /// `to` (radians), closed by a flat bottom at height `base`.
    pub fn cap(center: Vec2, radius: f32, from: f32, to: f32, base: f32) -> Self {
        let rim = Edge::arc(center, radius, from, to - from);
        let (a, b) = (rim.from(), rim.to());
        // The chord closes the arc straight across; the base slides it to `base`.
        Self::from_edges(&[
            rim,
            Edge::Line {
                from: b,
                to: Vec2::new(b.x, base),
            },
            Edge::Line {
                from: Vec2::new(b.x, base),
                to: Vec2::new(a.x, base),
            },
            Edge::Line {
                from: Vec2::new(a.x, base),
                to: a,
            },
        ])
    }

    /// A curved band round `center` from `inner` to `outer` radius over the
    /// angles `from`..`to` (radians, at most half a turn).
    pub fn band(center: Vec2, inner: f32, outer: f32, from: f32, to: f32) -> Self {
        let sweep = to - from;
        let at = |r: f32, a: f32| center + Vec2::from_angle(a) * r;
        Self::from_edges(&[
            Edge::arc(center, outer, from, sweep),
            Edge::Line {
                from: at(outer, to),
                to: at(inner, to),
            },
            Edge::arc(center, inner, to, -sweep),
            Edge::Line {
                from: at(inner, from),
                to: at(outer, from),
            },
        ])
    }

    /// A pie slice: the circle round `center` between angles `from` and `to`
    /// (radians, at most half a turn).
    pub fn wedge(center: Vec2, radius: f32, from: f32, to: f32) -> Self {
        let rim = Edge::arc(center, radius, from, to - from);
        Self::from_edges(&[
            rim,
            Edge::Line {
                from: rim.to(),
                to: center,
            },
            Edge::Line {
                from: center,
                to: rim.from(),
            },
        ])
    }

    /// The same solid with another kind of surface.
    pub fn with_surface(mut self, surface: SurfaceKind) -> Self {
        self.surface = surface;
        self
    }

    /// The outline, edge by edge.
    pub fn edges(&self) -> impl Iterator<Item = Edge> + '_ {
        let n = self.vertices.len();
        (0..n).map(move |i| {
            Edge::new(
                self.vertices[i],
                self.vertices[(i + 1) % n],
                self.bulges.get(i).copied().unwrap_or(0.0),
            )
        })
    }

    /// The smallest radius of any arc in the outline, if it has one.
    pub fn min_arc_radius(&self) -> Option<f32> {
        self.edges()
            .filter_map(|e| match e {
                Edge::Arc { radius, .. } => Some(radius),
                Edge::Line { .. } => None,
            })
            .min_by(f32::total_cmp)
    }

    /// The area the outline encloses, negative when it runs clockwise.
    pub fn signed_area(&self) -> f32 {
        let n = self.vertices.len();
        let polygon: f32 = (0..n)
            .map(|i| self.vertices[i].perp_dot(self.vertices[(i + 1) % n]))
            .sum::<f32>()
            // math: the shoelace formula halves the sum.
            * 0.5;
        // Each bowed edge adds (or, bowing inward, removes) a circular segment.
        let segments: f32 = self
            .edges()
            .map(|e| match e {
                Edge::Arc { radius, sweep, .. } => radius * radius * (sweep - sweep.sin()) * 0.5, // math: segment area
                Edge::Line { .. } => 0.0,
            })
            .sum();
        polygon + segments
    }

    /// If `point` (a disc of `radius`) overlaps this solid, returns the outward
    /// surface normal and the penetration depth along it.
    ///
    /// Uses the separating axis of least penetration, which is exact for points
    /// that are inside the solid or near a face (and an arc is a face whose
    /// normal turns with the point). Near a convex corner it slightly
    /// over-pushes, which is harmless for a soft body.
    pub fn penetration(&self, point: Vec2, radius: f32) -> Option<(Vec2, f32)> {
        // Too far from the box to touch: no edge need be looked at.
        let (lo, hi) = self.bounds;
        if point.x + radius < lo.x
            || point.y + radius < lo.y
            || point.x - radius > hi.x
            || point.y - radius > hi.y
        {
            return None;
        }
        let mut best: Option<(Vec2, f32)> = None;
        let n = self.vertices.len();
        for i in 0..n {
            let from = self.vertices[i];
            let to = self.vertices[(i + 1) % n];
            let bulge = self.bulges.get(i).copied().unwrap_or(0.0);
            let edge = Edge::new(from, to, bulge);
            let Some((normal, distance)) = edge.clearance(point) else {
                continue;
            };
            if distance >= radius {
                return None; // Separating axis found: no overlap.
            }
            let depth = radius - distance;
            if best.is_none_or(|(_, d)| depth < d) {
                best = Some((normal, depth));
            }
        }
        best
    }

    /// The smallest box holding the solid, arcs included.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        self.bounds
    }

    /// The outline as a polygon whose edges stray from the true outline by at
    /// most `tolerance`: for drawing only.
    pub fn outline(&self, tolerance: f32) -> Vec<Vec2> {
        self.edges().flat_map(|e| e.flatten(tolerance)).collect()
    }

    /// The outline cut into convex polygons, for drawing: a solid with a
    /// concave arc edge (the inside of a bowl's band) is not convex, and
    /// the fills and clips that assume convex shapes would spill out of it.
    /// The parts tile the outline exactly; a convex solid is one part.
    pub fn convex_parts(&self, tolerance: f32) -> Vec<Vec<Vec2>> {
        convex_parts(&self.outline(tolerance))
    }

    /// The nearest point of the outline to `p`.
    pub fn closest_point(&self, p: Vec2) -> Vec2 {
        self.edges()
            .map(|e| e.closest_point(p))
            .min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
            .unwrap_or(p)
    }

    /// Where a ray first meets the outline, as a distance along `dir`.
    pub fn raycast(&self, origin: Vec2, dir: Vec2, max: f32) -> Option<f32> {
        self.edges()
            .filter_map(|e| e.raycast(origin, dir, max))
            .min_by(f32::total_cmp)
    }
}

// math: a float epsilon, under which a turn or an area counts as flat.
const FLAT: f32 = 1e-6;

fn signed_area(poly: &[Vec2]) -> f32 {
    (0..poly.len())
        .map(|i| poly[i].perp_dot(poly[(i + 1) % poly.len()]))
        .sum::<f32>()
        // math: the shoelace formula halves the sum.
        * 0.5
}

fn is_convex(poly: &[Vec2]) -> bool {
    let n = poly.len();
    (0..n).all(|i| {
        let (a, b, c) = (poly[i], poly[(i + 1) % n], poly[(i + 2) % n]);
        (b - a).perp_dot(c - b) >= -FLAT
    })
}

/// A simple polygon (counter-clockwise, or clockwise: it is turned round)
/// cut into convex polygons that tile it: ears are clipped off, then
/// neighbours that stay convex together are merged back.
pub fn convex_parts(outline: &[Vec2]) -> Vec<Vec<Vec2>> {
    let mut poly: Vec<Vec2> = outline.to_vec();
    if poly.len() < 3 {
        return Vec::new();
    }
    if signed_area(&poly) < 0.0 {
        poly.reverse();
    }
    if is_convex(&poly) {
        return vec![poly];
    }
    // Ear clipping.
    let mut ring: Vec<usize> = (0..poly.len()).collect();
    let mut parts: Vec<Vec<Vec2>> = Vec::new();
    let inside = |a: Vec2, b: Vec2, c: Vec2, p: Vec2| {
        (b - a).perp_dot(p - a) > FLAT
            && (c - b).perp_dot(p - b) > FLAT
            && (a - c).perp_dot(p - c) > FLAT
    };
    while ring.len() > 3 {
        let n = ring.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (
                poly[ring[(i + n - 1) % n]],
                poly[ring[i]],
                poly[ring[(i + 1) % n]],
            );
            (b - a).perp_dot(c - b) > FLAT
                && ring
                    .iter()
                    .all(|&k| !inside(a, b, c, poly[k]) || poly[k] == a || poly[k] == c)
        });
        // A degenerate ring with no ear: drop its flattest corner.
        let i = ear.unwrap_or(0);
        let (a, b, c) = (
            poly[ring[(i + n - 1) % n]],
            poly[ring[i]],
            poly[ring[(i + 1) % n]],
        );
        if (b - a).perp_dot(c - b) > FLAT {
            parts.push(vec![a, b, c]);
        }
        ring.remove(i);
    }
    let last: Vec<Vec2> = ring.iter().map(|&k| poly[k]).collect();
    if signed_area(&last) > FLAT {
        parts.push(last);
    }
    // Merge neighbours across a shared edge while the result is convex.
    loop {
        let mut merged = None;
        'search: for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                if let Some(m) = join(&parts[i], &parts[j])
                    && is_convex(&m)
                {
                    merged = Some((i, j, m));
                    break 'search;
                }
            }
        }
        let Some((i, j, m)) = merged else { break };
        parts.swap_remove(j);
        parts[i] = m;
    }
    parts
}

/// Two counter-clockwise polygons glued along an edge they share (one runs
/// it a to b, the other b to a), if they share one.
fn join(p: &[Vec2], q: &[Vec2]) -> Option<Vec<Vec2>> {
    let (n, m) = (p.len(), q.len());
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        for j in 0..m {
            if q[j] == b && q[(j + 1) % m] == a {
                let mut out: Vec<Vec2> = Vec::new();
                // p from b round to a, then q from a round to b.
                for k in 0..n {
                    out.push(p[(i + 1 + k) % n]);
                }
                for k in 2..m {
                    out.push(q[(j + k) % m]);
                }
                // Drop a vertex the join leaves in a straight line.
                let mut k = 0;
                while k < out.len() && out.len() > 3 {
                    let len = out.len();
                    let (a, b, c) = (out[(k + len - 1) % len], out[k], out[(k + 1) % len]);
                    if (b - a).perp_dot(c - b).abs() < FLAT {
                        out.remove(k);
                    } else {
                        k += 1;
                    }
                }
                return Some(out);
            }
        }
    }
    None
}

/// Points on a circle from angle `from` to `to` (radians), both included.
pub fn arc_points(center: Vec2, radius: f32, from: f32, to: f32, segments: usize) -> Vec<Vec2> {
    let segments = segments.max(1);
    (0..=segments)
        .map(|i| {
            let a = from + (to - from) * i as f32 / segments as f32;
            center + Vec2::from_angle(a) * radius
        })
        .collect()
}

/// A concave rounded corner: the solid between `corner` and a quarter arc
/// around `center`, built as a fan of triangles (solids must be convex).
pub fn fillet(
    corner: Vec2,
    center: Vec2,
    radius: f32,
    from: f32,
    to: f32,
    segments: usize,
) -> Vec<Solid> {
    let arc = arc_points(center, radius, from, to, segments);
    arc.windows(2)
        .map(|w| Solid::convex(vec![corner, w[0], w[1]]))
        .collect()
}

/// A bridge from `left` to `right` whose top is flat at `top` and whose
/// underside is an arch: `end_depth` thick at the ends, `crown_depth` in the
/// middle. The top is one slab so rolling across it meets no seams; the arch
/// below it is cut into convex slices.
pub fn arch(
    left: f32,
    right: f32,
    top: f32,
    end_depth: f32,
    crown_depth: f32,
    segments: usize,
) -> Vec<Solid> {
    let v = Vec2::new;
    let slab = crown_depth.min(end_depth);
    let mut solids = vec![Solid::rect(v(left, top - slab), v(right, top))];
    // Circle through both lower ends and the crown.
    // math: the half-width.
    let half = (right - left) * 0.5;
    let mid = left + half;
    let (end_y, crown_y) = (top - end_depth, top - crown_depth);
    let rise = crown_y - end_y;
    // math: a float epsilon (flat enough to be no arch).
    if rise <= 1e-4 {
        return solids;
    }
    // math: the circle through both ends and the crown.
    let radius = (half * half + rise * rise) / (2.0 * rise);
    let center = v(mid, crown_y - radius);
    let half_angle = (half / radius).asin();
    let arc = arc_points(
        center,
        radius,
        std::f32::consts::FRAC_PI_2 + half_angle,
        std::f32::consts::FRAC_PI_2 - half_angle,
        segments,
    );
    let base = top - slab;
    for w in arc.windows(2) {
        let (a, b) = (w[0], w[1]);
        // math: a float epsilon (skip slices with no height).
        if base - a.y.max(b.y) > 1e-4 || base - a.y.min(b.y) > 1e-4 {
            solids.push(Solid::convex(vec![a, b, v(b.x, base), v(a.x, base)]));
        }
    }
    solids
}

/// A flat patch of colour drawn on the level: it looks like something but
/// does not collide. The colour is a name in the dressing set's palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub color: String,
    pub shape: Solid,
}

/// Everything static the blob can touch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Level {
    pub solids: Vec<Solid>,
    /// Flat colour on top of the ground, for looks only.
    pub paints: Vec<Paint>,
    /// Things Tar can set alight: they don't block, they burn.
    pub props: Vec<crate::props::Prop>,
    /// Regions that reset Tar (spikes, water) or put a critter out for good.
    pub hazards: Vec<crate::hazard::HazardRegion>,
    /// Where Tar starts again after a hazard: the start of the chunk.
    pub start: Vec2,
}

impl Level {
    /// How thick the ground is at its thinnest: from samples along every
    /// plain solid's edges, how far a ray straight in from the face travels
    /// before it comes out into the air, through however many solids touch
    /// along the way (a ramp on a floor is as thick as both). Tar's terminal
    /// speed is only safe if this is at least the blob's
    /// `min_solid_thickness`. Surface coats (looks and springs on top of
    /// ground) are not sources: they have the ground under them.
    pub fn thinnest(&self) -> f32 {
        // math: samples a quarter, half and three quarters along each edge.
        const ALONG: [f32; 3] = [0.25, 0.5, 0.75];
        // math: a tenth of a millimetre, to cross a face.
        const NUDGE: f32 = 1e-4;
        const HOPS: usize = 16;
        let mut thinnest = f32::MAX;
        for solid in self
            .solids
            .iter()
            .filter(|s| s.surface == SurfaceKind::Plain)
        {
            // Outlines run with the air on the right when clockwise.
            let out_sign = if solid.signed_area() < 0.0 { -1.0 } else { 1.0 };
            for edge in solid.edges() {
                for share in ALONG {
                    let s = edge.length() * share;
                    let out = edge.right_at(s) * out_sign;
                    let dir = -out;
                    // A face against another solid is not a surface.
                    let outside = edge.point_at(s) + out * NUDGE;
                    if self
                        .solids
                        .iter()
                        .any(|c| c.penetration(outside, 0.0).is_some())
                    {
                        continue;
                    }
                    let mut at = edge.point_at(s) + dir * NUDGE;
                    let mut total = NUDGE;
                    for _ in 0..HOPS {
                        // Out of the thickest solid holding this point.
                        let exit = self
                            .solids
                            .iter()
                            .filter(|c| c.penetration(at, 0.0).is_some())
                            .filter_map(|c| c.raycast(at, dir, f32::MAX))
                            .max_by(f32::total_cmp);
                        let Some(t) = exit else { break };
                        at += dir * (t + NUDGE);
                        total += t + NUDGE;
                        if !self.solids.iter().any(|c| c.penetration(at, 0.0).is_some()) {
                            break;
                        }
                    }
                    thinnest = thinnest.min(total);
                }
            }
        }
        thinnest
    }

    /// Every solid a disc of `radius` at `point` overlaps, with the outward
    /// normal and depth of each overlap. The one way to ask what is touching.
    pub fn contacts(&self, point: Vec2, radius: f32) -> impl Iterator<Item = Contact<'_>> {
        self.solids.iter().filter_map(move |solid| {
            solid
                .penetration(point, radius)
                .map(|(normal, depth)| Contact {
                    solid,
                    normal,
                    depth,
                })
        })
    }

    /// The solids whose bounding box meets the box `lo`..`hi`, in level order,
    /// so a caller that asks many questions in one small area can look at
    /// these instead of the whole level.
    pub fn near(&self, lo: Vec2, hi: Vec2) -> Vec<&Solid> {
        self.solids
            .iter()
            .filter(|s| {
                let (a, b) = s.bounds();
                a.x <= hi.x && a.y <= hi.y && b.x >= lo.x && b.y >= lo.y
            })
            .collect()
    }

    /// Whether a disc of `radius` at `point` touches any solid.
    pub fn overlaps(&self, point: Vec2, radius: f32) -> bool {
        self.contacts(point, radius).next().is_some()
    }

    /// The deepest contact of a disc of `radius` at `point`, if any.
    pub fn deepest(&self, point: Vec2, radius: f32) -> Option<Contact<'_>> {
        self.contacts(point, radius)
            .max_by(|a, b| a.depth.total_cmp(&b.depth))
    }

    /// Where a ray from `origin` along unit `dir` first meets a solid's
    /// outline, as a distance (at most `max`).
    pub fn raycast(&self, origin: Vec2, dir: Vec2, max: f32) -> Option<f32> {
        self.solids
            .iter()
            .filter_map(|s| s.raycast(origin, dir, max))
            .min_by(f32::total_cmp)
    }

    /// True if nothing solid blocks the straight line from `a` to `b`.
    pub fn line_clear(&self, a: Vec2, b: Vec2) -> bool {
        let Some(dir) = (b - a).try_normalize() else {
            return true;
        };
        self.raycast(a, dir, a.distance(b)).is_none()
    }
}

/// One solid a disc touches: see [`Level::contacts`].
#[derive(Clone, Copy, Debug)]
pub struct Contact<'a> {
    pub solid: &'a Solid,
    /// Outward normal of the surface touched.
    pub normal: Vec2,
    /// How far the disc is into it, in metres.
    pub depth: f32,
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_bowls_band_is_cut_into_convex_parts_that_tile_it() {
        let v = Vec2::new;
        // The ground under a bowl: an arc from (-4, 0) down to (0, -1) and up
        // to (4, 0), its underside two metres lower.
        let radius = 8.5;
        let center = v(0.0, -1.0 + radius);
        let rim = (4.0f32 / radius).asin();
        let (from, to) = (
            -std::f32::consts::FRAC_PI_2 - rim,
            -std::f32::consts::FRAC_PI_2 + rim,
        );
        let mut outline = arc_points(center, radius, from, to, 12);
        outline.extend(arc_points(center, radius + 2.0, to, from, 12));
        let parts = convex_parts(&outline);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| is_convex(p)));
        let whole = signed_area(&outline).abs();
        let sum: f32 = parts.iter().map(|p| signed_area(p)).sum();
        assert!((sum - whole).abs() < 1e-3 * whole, "{sum} vs {whole}");
        // A point under the arc is in a part, one above it (in the air) is not.
        let inside = |q: Vec2| {
            parts.iter().any(|p| {
                (0..p.len()).all(|i| (p[(i + 1) % p.len()] - p[i]).perp_dot(q - p[i]) >= 0.0)
            })
        };
        assert!(inside(v(0.0, -1.5)));
        assert!(!inside(v(0.0, -0.5)));
    }

    #[test]
    fn a_convex_outline_is_one_part() {
        let r = Solid::rect(Vec2::ZERO, Vec2::new(2.0, 1.0));
        assert_eq!(r.convex_parts(0.01).len(), 1);
    }

    use super::*;

    #[test]
    fn point_above_box_does_not_penetrate() {
        let s = Solid::rect(Vec2::ZERO, Vec2::ONE);
        assert!(s.penetration(Vec2::new(0.5, 1.5), 0.1).is_none());
    }

    #[test]
    fn point_resting_into_top_face_is_pushed_up() {
        let s = Solid::rect(Vec2::ZERO, Vec2::ONE);
        let (n, d) = s.penetration(Vec2::new(0.5, 1.05), 0.1).unwrap();
        assert!((n - Vec2::Y).length() < 1e-6);
        assert!((d - 0.05).abs() < 1e-6);
    }

    #[test]
    fn arch_top_is_one_flat_slab() {
        let solids = arch(-4.0, 4.0, 7.5, 1.6, 0.5, 12);
        let top = solids
            .iter()
            .filter(|s| s.vertices.iter().any(|v| (v.y - 7.5).abs() < 1e-5))
            .count();
        assert_eq!(top, 1);
    }

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn bulge_edge_is_the_exact_circle() {
        // A half circle over the chord (-1,0)..(1,0): bulge 1, centre at the origin.
        let Edge::Arc { center, radius, .. } = Edge::new(v(1.0, 0.0), v(-1.0, 0.0), 1.0) else {
            panic!("an arc")
        };
        assert!(center.length() < 1e-5 && (radius - 1.0).abs() < 1e-5);
    }

    #[test]
    fn cap_pushes_out_along_the_radius() {
        let hill = Solid::cap(v(0.0, 0.0), 3.0, 0.2, 2.9, -2.0);
        // Just inside the top of the hill: pushed straight up by the overlap.
        let (n, d) = hill.penetration(v(0.0, 2.95), 0.1).unwrap();
        assert!((n - Vec2::Y).length() < 1e-5 && (d - 0.15).abs() < 1e-4);
        // At 45 degrees the normal turns with the surface.
        let p = Vec2::from_angle(0.785) * 2.95;
        let (n, _) = hill.penetration(p, 0.1).unwrap();
        assert!((n.to_angle() - 0.785).abs() < 1e-3);
        assert!(hill.penetration(v(0.0, 3.2), 0.1).is_none());
    }

    #[test]
    fn bowl_surface_faces_the_centre() {
        // The bottom half of a ring: air in the middle, solid outside radius 3.
        let bowl = Solid::band(
            v(0.0, 0.0),
            3.0,
            4.0,
            std::f32::consts::PI,
            std::f32::consts::TAU,
        );
        let (n, d) = bowl.penetration(v(0.0, -3.05), 0.1).unwrap();
        assert!((n - Vec2::Y).length() < 1e-5 && (d - 0.15).abs() < 1e-4);
        assert!(
            bowl.penetration(v(0.0, -2.0), 0.1).is_none(),
            "air in the bowl"
        );
        assert!(bowl.penetration(v(0.0, 2.0), 0.1).is_none(), "air above it");
        assert!(
            bowl.penetration(v(0.0, -3.5), 0.0).is_some(),
            "inside the band"
        );
        assert!(
            bowl.penetration(v(0.0, -4.5), 0.1).is_none(),
            "below the band"
        );
    }

    #[test]
    fn rays_hit_arcs_exactly() {
        let hill = Solid::cap(v(0.0, 0.0), 3.0, 0.2, 2.9, -2.0);
        let t = hill.raycast(v(0.0, 6.0), -Vec2::Y, 20.0).unwrap();
        assert!((t - 3.0).abs() < 1e-4);
        let level = Level {
            solids: vec![hill],
            ..Level::default()
        };
        assert!(level.line_clear(v(-6.0, 5.0), v(6.0, 5.0)));
        assert!(!level.line_clear(v(-6.0, 2.5), v(6.0, 2.5)));
    }

    #[test]
    fn edges_reverse_offset_and_split_exactly() {
        // A hill's top runs counter-clockwise with the air on its right.
        let top = Edge::arc(v(0.0, 0.0), 3.0, 0.0, 1.0);
        let up = top.offset(0.5).unwrap();
        let Edge::Arc { radius, .. } = up else {
            panic!()
        };
        assert!((radius - 3.5).abs() < 1e-5);
        let Edge::Arc { radius, sweep, .. } = top.reversed() else {
            panic!()
        };
        assert!((radius - 3.0).abs() < 1e-5 && (sweep + 1.0).abs() < 1e-6);
        // A bowl's surface runs the other way round; the air is on its right
        // too, and an offset into the air shrinks the circle.
        let bowl = Edge::arc(v(0.0, 0.0), 3.0, 0.0, -1.0);
        let Edge::Arc { radius, .. } = bowl.offset(0.5).unwrap() else {
            panic!()
        };
        assert!((radius - 2.5).abs() < 1e-5);
        // The right-hand normal points out of a hill and into a bowl's air.
        assert!((top.right_at(0.0) - Vec2::X).length() < 1e-5);
        assert!((bowl.right_at(0.0) + Vec2::X).length() < 1e-5);
        // Halves join up, and the nearest point finds its length back.
        let (a, b) = (top.part(0.0, 1.5), top.part(1.5, top.length()));
        assert!(a.to().distance(b.from()) < 1e-5);
        assert!((top.nearest_s(top.point_at(1.2)) - 1.2).abs() < 1e-4);
        assert!((a.length() + b.length() - top.length()).abs() < 1e-5);
    }

    #[test]
    fn bounds_include_the_bulge_of_an_arc() {
        let hill = Solid::cap(v(0.0, 0.0), 3.0, 0.2, 2.9, -2.0);
        let (lo, hi) = hill.bounds();
        assert!((hi.y - 3.0).abs() < 1e-4 && (lo.y + 2.0).abs() < 1e-4);
        assert!(hi.x < 3.0 && lo.x > -3.0);
    }

    #[test]
    fn closest_point_lies_on_the_arc() {
        let hill = Solid::cap(v(0.0, 0.0), 3.0, 0.2, 2.9, -2.0);
        let c = hill.closest_point(v(0.0, 7.0));
        assert!((c - v(0.0, 3.0)).length() < 1e-4);
    }

    #[test]
    #[should_panic]
    fn clockwise_solid_is_rejected() {
        Solid::new(vec![Vec2::ZERO, Vec2::Y, Vec2::X]);
    }
}
