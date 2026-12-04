//! The tar blob: a ring of point masses held together by position-based
//! constraints (edge lengths, enclosed area and a weak pull toward its rest
//! shape), colliding with the level.
//!
//! The step is fully deterministic for a given fixed `dt`: no randomness, no
//! wall-clock time, no hash-map iteration order.

use glam::Vec2;

use crate::level::{Level, Solid, SurfaceKind};
use crate::props::MaterialSet;

/// What one kind of surface does to the blob, from `blob.surfaces` in
/// `sim.ron`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SurfaceTraits {
    /// 0..1 share of the push the blob gets off the surface: what its
    /// rolling, its steering and its sliding friction can do. Zero is a
    /// surface with nothing to push against and nothing to slow it.
    pub traction: f32,
    /// A surface that throws the blob back: the slowest it leaves at, along
    /// the normal, however gently it landed. Zero for a surface that doesn't.
    pub spring_speed: f32,
    /// How much of the landing speed a spring surface gives back, when that
    /// is more than `spring_speed`.
    pub spring_restitution: f32,
}

/// Every kind of surface's traits.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SurfaceTable {
    pub plain: SurfaceTraits,
    pub slippery: SurfaceTraits,
    pub bouncy: SurfaceTraits,
}

impl SurfaceTable {
    pub fn of(&self, kind: SurfaceKind) -> &SurfaceTraits {
        match kind {
            SurfaceKind::Plain => &self.plain,
            SurfaceKind::Slippery => &self.slippery,
            SurfaceKind::Bouncy => &self.bouncy,
        }
    }
}

/// A rebound this step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rebound {
    /// Tar's velocity just before it hit.
    pub incoming: Vec2,
    /// The way the surface faces.
    pub normal: Vec2,
    /// Thrown by a spring surface, not by the player holding Jump.
    pub sprung: bool,
}

/// Tuning knobs, from `sim.ron`. Units are metres, seconds and "per second
/// squared".
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BlobParams {
    pub point_count: usize,
    pub radius: f32,
    /// Collision radius of each perimeter point.
    pub point_radius: f32,
    /// Extra distance within which a point still counts as touching a surface.
    pub contact_slop: f32,
    pub gravity: Vec2,
    pub solver_iterations: usize,
    /// How far past the points' own box, in metres, the solver looks for
    /// solids once per step instead of for every point on every iteration.
    /// Must exceed how far one step's corrections can move a point.
    pub broadphase_margin: f32,
    /// 0..1 stiffness of the perimeter edges, per solver iteration.
    pub edge_stiffness: f32,
    /// 0..1 stiffness of the enclosed-area (pressure) constraint, per iteration.
    pub area_stiffness: f32,
    /// 0..1 pull toward the rest shape, per iteration. Low values feel gooey.
    pub shape_stiffness: f32,
    /// Tangential acceleration that spins the blob, which rolls it on contact.
    pub roll_accel: f32,
    /// Direct horizontal acceleration while airborne.
    pub air_accel: f32,
    /// Fraction of a touching point's sliding removed per solver iteration.
    pub friction: f32,
    pub bounce_friction: f32,
    /// 0..1 fraction of the impact speed a bouncy blob keeps when it rebounds.
    pub restitution: f32,
    /// A bouncy blob only rebounds from impacts faster than this, so it can rest.
    pub min_bounce_speed: f32,
    /// Fraction of velocity removed per second, everywhere.
    pub linear_damping: f32,
    /// The thinnest solid the level may contain, in metres. With the step
    /// and `point_radius` it sets the fastest a point can move without a
    /// whole step carrying it through the solid (see `max_safe_speed`).
    pub min_solid_thickness: f32,
    /// Terminal speed is this share below the fastest safe speed, so a step's
    /// own corrections cannot add up to a tunnel.
    pub terminal_margin: f32,
    /// Surfaces whose normal points up more than this are floors: the blob
    /// can stand and jump off them.
    pub floor_normal_y: f32,
    /// A surface whose normal points down more than this is a ceiling; any
    /// other surface that is not a floor is a wall.
    pub ceiling_normal_y: f32,
    /// What each kind of surface does.
    pub surfaces: SurfaceTable,
}

impl Default for BlobParams {
    fn default() -> Self {
        crate::SimParams::built_in().blob.clone()
    }
}

#[derive(Clone, Debug)]
pub struct Blob {
    pub params: BlobParams,
    pub positions: Vec<Vec2>,
    pub velocities: Vec<Vec2>,
    /// Surface normal under each point from the last step, if it was touching.
    pub contacts: Vec<Option<Vec2>>,
    /// The kind of surface under each touching point, from the last step.
    pub kinds: Vec<SurfaceKind>,
    /// Multiplies gravity. Fuel's hang bonus lowers it; a cling turns it off.
    pub gravity_scale: f32,
    /// Multiplies the rolling and air pushes (`roll_accel`, `air_accel`). Steer
    /// lowers it when speed comes from steering instead.
    pub drive_scale: f32,
    /// Multiplies the air drag (`linear_damping`). Pinball mode has none:
    /// its speed is lost only to the bounce, and each bounce gives it back.
    pub drag_scale: f32,
    /// Multiplies the friction against surfaces. A cling lets go of it so
    /// the slime can crawl and slide.
    pub friction_scale: f32,
    /// Size of the rest shape, 1 is normal. Below 1 the blob shrinks (coils).
    pub scale: f32,
    rest_offsets: Vec<Vec2>,
    rest_edge: f32,
    rest_area: f32,
    scratch: Vec<Vec2>,
    inv_mass: Vec<f32>,
}

impl Blob {
    pub fn new(center: Vec2, params: BlobParams) -> Self {
        let n = params.point_count;
        assert!(n >= 6, "a blob needs at least six points");
        let rest_offsets: Vec<Vec2> = (0..n)
            .map(|i| {
                let angle = i as f32 / n as f32 * std::f32::consts::TAU;
                Vec2::from_angle(angle) * params.radius
            })
            .collect();
        let rest_edge = rest_offsets[0].distance(rest_offsets[1]);
        let rest_area = polygon_area(&rest_offsets);
        Self {
            positions: rest_offsets.iter().map(|&o| center + o).collect(),
            velocities: vec![Vec2::ZERO; n],
            contacts: vec![None; n],
            kinds: vec![SurfaceKind::Plain; n],
            gravity_scale: 1.0,
            drive_scale: 1.0,
            friction_scale: 1.0,
            drag_scale: 1.0,
            scale: 1.0,
            rest_offsets,
            rest_edge,
            rest_area,
            scratch: vec![Vec2::ZERO; n],
            inv_mass: vec![1.0; n],
            params,
        }
    }

    /// The fastest a point may move and still be pushed back out of the
    /// thinnest solid: a point that starts a step touching a face (its
    /// centre `point_radius` outside) and ends it past the middle of the
    /// solid is pushed out of the far side. That takes a step of more than
    /// half the thickness plus the radius.
    pub fn max_safe_speed(&self) -> f32 {
        // math: the centre may go half the thickness past the face.
        (self.params.min_solid_thickness * 0.5 + self.params.point_radius) / crate::DT
    }

    /// The fastest Tar ever moves, in any situation: the safe speed less the
    /// margin. Every way velocity changes ends in `clamp_speed`.
    pub fn terminal_speed(&self) -> f32 {
        self.max_safe_speed() * (1.0 - self.params.terminal_margin)
    }

    /// Holds every point to the terminal speed: the one place the limit is
    /// enforced.
    fn clamp_speed(&mut self) {
        let terminal = self.terminal_speed();
        for v in &mut self.velocities {
            *v = v.clamp_length_max(terminal);
        }
    }

    pub fn center(&self) -> Vec2 {
        self.positions.iter().copied().sum::<Vec2>() / self.positions.len() as f32
    }

    pub fn velocity(&self) -> Vec2 {
        self.velocities.iter().copied().sum::<Vec2>() / self.velocities.len() as f32
    }

    pub fn area(&self) -> f32 {
        polygon_area(&self.positions)
    }

    pub fn rest_area(&self) -> f32 {
        self.rest_area
    }

    pub fn touching_count(&self) -> usize {
        self.contacts.iter().flatten().count()
    }

    /// The averaged normal of the floors the blob stands on right now.
    pub fn support_normal(&self) -> Option<Vec2> {
        self.touching()
            .filter(|&(n, _)| n.y > self.params.floor_normal_y)
            .map(|(n, _)| n)
            .sum::<Vec2>()
            .try_normalize()
    }

    /// The averaged normal of the walls and ceilings the blob touches, with
    /// the kind of the surface that clings best, if any cling at all.
    pub fn wall_contact(&self, materials: &MaterialSet) -> Option<(Vec2, SurfaceKind)> {
        let walls: Vec<(Vec2, SurfaceKind)> = self
            .touching()
            .filter(|&(n, _)| n.y <= self.params.floor_normal_y)
            .collect();
        let normal = walls.iter().map(|w| w.0).sum::<Vec2>().try_normalize()?;
        let kind = walls.iter().map(|w| w.1).max_by(|a, b| {
            let gain = |k: &SurfaceKind| materials.surface(*k).cling_gain;
            gain(a).total_cmp(&gain(b))
        })?;
        Some((normal, kind))
    }

    /// Each touching point's surface normal and kind.
    fn touching(&self) -> impl Iterator<Item = (Vec2, SurfaceKind)> + '_ {
        self.contacts
            .iter()
            .zip(&self.kinds)
            .filter_map(|(n, &kind)| n.map(|n| (n, kind)))
    }

    /// How much the ground gives the blob to push off: the least of what it
    /// touches, 1 in the air.
    pub fn traction(&self) -> f32 {
        self.touching()
            .map(|(_, kind)| self.params.surfaces.of(kind).traction)
            .fold(1.0, f32::min)
    }

    /// Whether any part of the blob rests on a surface that throws it back.
    pub fn on_spring(&self) -> bool {
        self.touching()
            .any(|(_, kind)| self.params.surfaces.of(kind).spring_speed > 0.0)
    }

    /// True when a solid lies within `distance` below the body.
    pub fn floor_within(&self, level: &Level, distance: f32) -> bool {
        let radius = self.params.point_radius;
        self.positions.iter().any(|&p| {
            let below = p - Vec2::new(0.0, radius);
            level
                .near(below - Vec2::splat(distance), below + Vec2::splat(distance))
                .iter()
                .any(|solid| solid.penetration(below, distance).is_some())
        })
    }

    /// Takes away the speed each point has along `normal`, so a launch off
    /// the surface facing that way is worth the same however the soft body
    /// happened to be squashing or springing back.
    pub fn cancel_along(&mut self, normal: Vec2) {
        for v in &mut self.velocities {
            *v -= normal * v.dot(normal);
        }
    }

    /// Adds `velocity` to every point: the one way a move gives Tar speed.
    pub fn launch(&mut self, velocity: Vec2) {
        self.add_velocity(velocity);
    }

    /// Replaces the blob's overall velocity with `velocity`, keeping its spin
    /// and wobble (each point's motion relative to the average).
    pub fn set_velocity(&mut self, velocity: Vec2) {
        let delta = velocity - self.velocity();
        for v in &mut self.velocities {
            *v += delta;
        }
        self.clamp_speed();
    }

    /// True if `point` is inside the blob's outline (crossing-number test, so
    /// it works for any shape the soft body squashes into).
    pub fn contains(&self, point: Vec2) -> bool {
        let p = &self.positions;
        let mut inside = false;
        let mut j = p.len() - 1;
        for i in 0..p.len() {
            let (a, b) = (p[i], p[j]);
            if (a.y > point.y) != (b.y > point.y)
                && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x
            {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// True if the straight path from `from` to `to` crosses the outline.
    pub fn crosses(&self, from: Vec2, to: Vec2) -> bool {
        let n = self.positions.len();
        (0..n).any(|i| segments_cross(from, to, self.positions[i], self.positions[(i + 1) % n]))
    }

    /// How far the blob reaches along `axis`: the largest `point · axis`.
    pub fn extent(&self, axis: Vec2) -> f32 {
        self.positions
            .iter()
            .map(|q| q.dot(axis))
            .fold(f32::NEG_INFINITY, f32::max)
    }

    /// Moves the whole body by `by`, then pushes any point that ended up in
    /// the level back out of it, so a shove can never bury the blob in a wall.
    pub fn shift(&mut self, by: Vec2, level: &Level) {
        let radius = self.params.point_radius;
        for q in &mut self.positions {
            *q += by;
            for solid in &level.solids {
                if let Some((normal, depth)) = solid.penetration(*q, radius) {
                    *q += normal * depth;
                }
            }
        }
    }

    /// Adds `delta` to every point's velocity.
    pub fn add_velocity(&mut self, delta: Vec2) {
        for v in &mut self.velocities {
            *v += delta;
        }
        self.clamp_speed();
    }

    /// Removes part of the upward velocity, for variable jump height.
    pub fn cut_rise(&mut self, keep: f32) {
        for v in &mut self.velocities {
            if v.y > 0.0 {
                v.y *= keep;
            }
        }
    }

    /// Advances the simulation by `dt` seconds. `roll` is -1 (left) to 1
    /// (right); `bouncy` rebounds off whatever it hits (the pinball bounce).
    ///
    /// Returns the rebound if the blob bounced this step: a bouncy blob off
    /// anything, or any blob off a spring surface.
    pub fn step(&mut self, level: &Level, dt: f32, roll: f32, bouncy: bool) -> Option<Rebound> {
        let incoming = self.velocity();
        let p = &self.params;
        let n = self.positions.len();
        let roll = roll.clamp(-1.0, 1.0);
        let gravity = p.gravity * self.gravity_scale;
        let airborne = self.touching_count() == 0;
        let center = self.center();
        let damping = (1.0 - p.linear_damping * self.drag_scale * dt).max(0.0);
        let traction = self.traction();
        let terminal = self.terminal_speed();

        // 1. Integrate forces and predict new positions.
        for i in 0..n {
            let mut accel = gravity;
            let radial = self.positions[i] - center;
            // Clockwise tangent: spinning clockwise rolls the blob to the right.
            let tangent = Vec2::new(radial.y, -radial.x).normalize_or_zero();
            accel += tangent * roll * p.roll_accel * self.drive_scale * traction / self.scale;
            if airborne {
                accel.x += roll * p.air_accel * self.drive_scale;
            }
            let v = ((self.velocities[i] + accel * dt) * damping).clamp_length_max(terminal);
            self.velocities[i] = v;
            self.scratch[i] = self.positions[i] + v * dt;
        }

        // 2. Solve constraints on the predicted positions.
        let shape_k = p.shape_stiffness;
        let friction = if bouncy {
            p.bounce_friction
        } else {
            p.friction
        } * self.friction_scale;
        let surface = Surface {
            radius: p.point_radius,
            slop: p.contact_slop,
            friction,
            surfaces: &p.surfaces,
        };
        self.contacts.fill(None);
        self.kinds.fill(SurfaceKind::Plain);
        let scale = self.scale;
        let offsets: Vec<Vec2> = self.rest_offsets.iter().map(|o| *o * scale).collect();
        // Only the solids near the body can be touched this step.
        let reach = surface.radius + surface.slop;
        let (lo, hi) = self.scratch.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), q| (lo.min(*q), hi.max(*q)),
        );
        let margin = Vec2::splat(reach + p.broadphase_margin);
        let near = level.near(lo - margin, hi + margin);
        for _ in 0..p.solver_iterations.max(1) {
            solve_edges(
                &mut self.scratch,
                &self.inv_mass,
                self.rest_edge * scale,
                p.edge_stiffness,
            );
            solve_area(
                &mut self.scratch,
                &self.inv_mass,
                self.rest_area * scale * scale,
                p.area_stiffness,
            );
            solve_shape(&mut self.scratch, &self.inv_mass, &offsets, shape_k);
            surface.solve(
                &mut self.scratch,
                &self.positions,
                &mut self.contacts,
                &mut self.kinds,
                &near,
            );
        }

        // 3. Derive velocities from the corrected positions.
        for i in 0..n {
            let mut v = (self.scratch[i] - self.positions[i]) / dt;
            if let Some(normal) = self.contacts[i] {
                // Remove any velocity into the surface. Bouncing is step 4.
                v -= normal * v.dot(normal).min(0.0);
            }
            self.velocities[i] = v;
            self.positions[i] = self.scratch[i];
        }
        self.clamp_speed();

        // 4. Bounce: reflect the body's incoming velocity off the surfaces it hit.
        // Done for the whole body, not per point, so rebounds are crisp and predictable.
        // A spring surface throws the blob back whatever it was doing, at
        // least as fast as the surface says; a bouncy blob rebounds off
        // anything it lands on.
        let spring = self
            .touching()
            .filter(|&(_, kind)| p_spring(&self.params, kind) > 0.0)
            .fold(
                (Vec2::ZERO, SurfaceKind::Plain),
                |(sum, best), (n, kind)| {
                    let faster = p_spring(&self.params, kind) > p_spring(&self.params, best);
                    (sum + n, if faster { kind } else { best })
                },
            );
        if let Some(normal) = spring.0.try_normalize() {
            let into = incoming.dot(normal);
            if into <= 0.0 {
                let traits = self.params.surfaces.of(spring.1);
                let out = (-into * traits.spring_restitution).max(traits.spring_speed);
                self.set_velocity(incoming - normal * into + normal * out);
                return Some(Rebound {
                    incoming,
                    normal,
                    sprung: true,
                });
            }
        }
        if !bouncy {
            return None;
        }
        let normal = self
            .contacts
            .iter()
            .flatten()
            .copied()
            .sum::<Vec2>()
            .try_normalize()?;
        let into = incoming.dot(normal);
        if into > -self.params.min_bounce_speed {
            return None;
        }
        let rebound = incoming - normal * into * (1.0 + self.params.restitution);
        self.set_velocity(rebound);
        Some(Rebound {
            incoming,
            normal,
            sprung: false,
        })
    }
}

/// How hard a surface of this kind throws things back (0: not at all).
fn p_spring(params: &BlobParams, kind: SurfaceKind) -> f32 {
    params.surfaces.of(kind).spring_speed
}

/// True if segment `a`-`b` and segment `c`-`d` intersect.
fn segments_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let r = b - a;
    let s = d - c;
    let denom = r.perp_dot(s);
    if denom == 0.0 {
        return false;
    }
    let t = (c - a).perp_dot(s) / denom;
    let u = (c - a).perp_dot(r) / denom;
    (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
}

fn polygon_area(points: &[Vec2]) -> f32 {
    let n = points.len();
    (0..n)
        .map(|i| points[i].perp_dot(points[(i + 1) % n]))
        .sum::<f32>()
        // math: the shoelace formula halves the sum.
        * 0.5
}

fn solve_edges(points: &mut [Vec2], inv_mass: &[f32], rest: f32, k: f32) {
    let n = points.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let w = inv_mass[i] + inv_mass[j];
        let delta = points[j] - points[i];
        let len = delta.length();
        if len <= f32::EPSILON || w <= 0.0 {
            continue;
        }
        let correction = delta * ((len - rest) / len) * k / w;
        points[i] += correction * inv_mass[i];
        points[j] -= correction * inv_mass[j];
    }
}

/// Pushes every point along the area gradient so the enclosed area returns
/// to `rest`. This is the "pressure" that makes the blob a blob, not a rope.
fn solve_area(points: &mut [Vec2], inv_mass: &[f32], rest: f32, k: f32) {
    let n = points.len();
    let area = polygon_area(points);
    // dA/dp_i = ½ · perp(p_{i+1} − p_{i−1}). All gradients come from the same
    // configuration, so compute them before moving anything.
    let gradients: Vec<Vec2> = (0..n)
        .map(|i| {
            let prev = points[(i + n - 1) % n];
            let next = points[(i + 1) % n];
            // math: half the chord between the neighbours.
            Vec2::new(next.y - prev.y, prev.x - next.x) * 0.5
        })
        .collect();
    let denominator: f32 = gradients
        .iter()
        .zip(inv_mass)
        .map(|(g, w)| g.length_squared() * w)
        .sum();
    if denominator <= f32::EPSILON {
        return;
    }
    let lambda = (rest - area) / denominator * k;
    for ((point, g), w) in points.iter_mut().zip(gradients).zip(inv_mass) {
        *point += g * lambda * *w;
    }
}

/// Weak 2D shape matching: find the best-fit rotation of the rest shape onto
/// the current points and pull each point a little toward it. This keeps the
/// blob from folding inside out without making it rigid.
fn solve_shape(points: &mut [Vec2], inv_mass: &[f32], rest_offsets: &[Vec2], k: f32) {
    if k <= 0.0 {
        return;
    }
    let total: f32 = inv_mass.iter().map(|w| 1.0 / w).sum();
    let center = points
        .iter()
        .zip(inv_mass)
        .map(|(p, w)| *p / *w)
        .sum::<Vec2>()
        / total;
    let (mut sin, mut cos) = (0.0, 0.0);
    for (p, q) in points.iter().zip(rest_offsets) {
        let r = *p - center;
        sin += q.perp_dot(r);
        cos += q.dot(r);
    }
    let rotation = Vec2::new(cos, sin).normalize_or(Vec2::X);
    for ((p, q), w) in points.iter_mut().zip(rest_offsets).zip(inv_mass) {
        let goal = center + rotation.rotate(*q);
        *p += (goal - *p) * (k * w).min(1.0);
    }
}

/// Contact handling against the level: push-out and positional friction.
struct Surface<'a> {
    radius: f32,
    slop: f32,
    friction: f32,
    surfaces: &'a SurfaceTable,
}

impl Surface<'_> {
    fn solve(
        &self,
        points: &mut [Vec2],
        start: &[Vec2],
        contacts: &mut [Option<Vec2>],
        kinds: &mut [SurfaceKind],
        solids: &[&Solid],
    ) {
        let reach = self.radius + self.slop;
        for i in 0..points.len() {
            for solid in solids {
                let Some((normal, depth)) = solid.penetration(points[i], reach) else {
                    continue;
                };
                // depth = reach - distance, so `radius - distance` is:
                let overlap = depth - (reach - self.radius);
                if overlap <= -self.slop {
                    continue;
                }
                contacts[i] = Some(normal);
                kinds[i] = solid.surface;
                let traits = self.surfaces.of(solid.surface);
                if overlap > 0.0 {
                    points[i] += normal * overlap;
                }
                // Positional friction: undo part of this step's sliding along the surface.
                let moved = points[i] - start[i];
                let sliding = moved - normal * moved.dot(normal);
                points[i] -= sliding * self.friction * traits.traction;
            }
        }
    }
}
