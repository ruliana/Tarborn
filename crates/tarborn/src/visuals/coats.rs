//! Coated ground: slippery oil you can see sliding and cushions that squash
//! under Tar. The simulation knows a coat only as a thin slab with a
//! [`SurfaceKind`]; here each is drawn along the ground it lies on, from the
//! numbers in `visuals.ron` (`coats`). It is redrawn every frame, since both
//! ripple and squash move.

use bevy::prelude::*;
use tarborn_sim::level::Edge;
use tarborn_sim::moves::MoveKind;
use tarborn_sim::{Event, Level, Solid, SurfaceKind};

use super::fill::Fill;
use super::ink::{self, InkChoice, Lines};
use super::tuning::{CoatLook, srgb};
use super::{Look, VisualTuning};
use crate::{Game, PIXELS_PER_METER};

/// The mesh the coats are drawn into.
#[derive(Component)]
pub struct CoatLayer;

/// A coat's slab in its own frame: `base` is the edge it lies on (px), `x`
/// runs along it (a straight line, or an arc followed exactly) and `y` away
/// from the ground. Lengths in px.
struct Strip {
    base: Edge,
    len: f32,
    height: f32,
}

impl Strip {
    /// Where (`x` along, `y` up) is, in world px.
    fn at(&self, x: f32, y: f32) -> Vec2 {
        self.base.point_at(x) - self.base.right_at(x) * y
    }

    /// Where a point lies in the strip's frame: how far along its base the
    /// nearest point is (past either end for a straight base), and how far
    /// above it.
    fn local(&self, p: Vec2) -> Vec2 {
        match self.base {
            Edge::Line { from, .. } => {
                let d = p - from;
                let dir = self.base.tangent_at(0.0);
                Vec2::new(d.dot(dir), d.dot(-self.base.right_at(0.0)))
            }
            Edge::Arc { .. } => {
                let x = self.base.nearest_s(p);
                Vec2::new(x, (p - self.base.point_at(x)).dot(-self.base.right_at(x)))
            }
        }
    }

    /// The slab's frame: its base is the longer of its two longest edges
    /// that has ground behind it.
    fn of(solid: &Solid, level: &Level, probe: f32) -> Option<Strip> {
        let mut by_length: Vec<Edge> = solid.edges().collect();
        by_length.sort_by(|a, b| b.length().total_cmp(&a.length()));
        for edge in by_length.into_iter().take(2) {
            let mid = edge.point_at(edge.length() * 0.5); // math: the middle
            let behind = mid + edge.normal_near(mid) * probe;
            let on_ground = level
                .solids
                .iter()
                .filter(|s| s.surface == SurfaceKind::Plain)
                .any(|s| s.penetration(behind, 0.0).is_some());
            if on_ground {
                let height = solid
                    .vertices
                    .iter()
                    .map(|v| v.distance(edge.closest_point(*v)))
                    .fold(0.0_f32, f32::max);
                let base = Edge::new(
                    edge.from() * PIXELS_PER_METER,
                    edge.to() * PIXELS_PER_METER,
                    edge.bulge(),
                );
                return Some(Strip {
                    len: base.length(),
                    base,
                    height: height * PIXELS_PER_METER,
                });
            }
        }
        None
    }
}

/// A cushion's squash: a spring pushed in where Tar was thrown.
#[derive(Clone, Copy, Default)]
pub struct Squash {
    /// Where along the cushion (px).
    s: f32,
    x: f32,
    v: f32,
}

pub fn update(
    game: Res<Game>,
    tuning: Res<VisualTuning>,
    (look, ink_choice, time): (Res<Look>, Res<InkChoice>, Res<Time>),
    layer: Single<&Mesh2d, With<CoatLayer>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut squash: Local<Vec<Squash>>,
) {
    if !look.filled() {
        return;
    }
    let sim = &game.sim;
    let look = &tuning.coats;
    let strips: Vec<(SurfaceKind, Strip)> = sim
        .level
        .solids
        .iter()
        .filter(|s| s.surface != SurfaceKind::Plain)
        .filter_map(|s| Some((s.surface, Strip::of(s, &sim.level, look.probe)?)))
        .collect();
    squash.resize(strips.len(), Squash::default());

    let tar = sim.blob.center() * PIXELS_PER_METER;
    let radius = sim.blob.params.radius * PIXELS_PER_METER;
    // A bounce squashes the cushion Tar was on.
    if game
        .visual_events
        .iter()
        .any(|e| matches!(e, Event::Move(m) if matches!(m.kind, MoveKind::PinballBounce | MoveKind::TimedBounce | MoveKind::ShrinkBounce)))
        && let Some((i, strip)) = nearest(&strips, tar)
    {
        squash[i] = Squash {
            s: strip.local(tar).x,
            x: 1.0,
            v: 0.0,
        };
    }
    let dt = time.delta_secs().min(look.max_step);
    let k = (look.squash_hz * std::f32::consts::TAU).powi(2);
    for q in squash.iter_mut() {
        q.v += (-k * q.x - look.squash_damping * q.v) * dt;
        q.x += q.v * dt;
    }

    let lines = Lines::dressing(&tuning, &ink_choice);
    let now = time.elapsed_secs();
    let mut fill = Fill::default();
    for (i, (kind, strip)) in strips.iter().enumerate() {
        match kind {
            SurfaceKind::Slippery => oil(&mut fill, &lines, look, strip, now, i),
            SurfaceKind::Bouncy => cushion(&mut fill, &lines, look, strip, tar, radius, squash[i]),
            SurfaceKind::Plain => {}
        }
    }
    if let Some(mut mesh) = meshes.get_mut(&layer.0) {
        *mesh = fill.into_mesh();
    }
}

/// The strip nearest to `p`, with its number.
fn nearest(strips: &[(SurfaceKind, Strip)], p: Vec2) -> Option<(usize, &Strip)> {
    strips
        .iter()
        .enumerate()
        .map(|(i, (_, s))| {
            let l = s.local(p);
            let along = l.x.clamp(0.0, s.len);
            let away = Vec2::new(l.x - along, l.y).length();
            (i, s, away)
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, s, _)| (i, s))
}

/// How high a slab's end rises: rounded over `round` px, then full height.
fn lip(x: f32, len: f32, round: f32) -> f32 {
    let r = round.min(len * 0.5).max(1e-3);
    let d = (x.min(len - x) / r).clamp(0.0, 1.0);
    // math: a quarter circle, y = sqrt(1 - (1 - d)^2).
    (1.0 - (1.0 - d) * (1.0 - d)).sqrt()
}

/// The closed outline of a slab: along its base, then back over a top that
/// is `top(x)` high.
fn outline(strip: &Strip, steps: usize, top: impl Fn(f32) -> f32) -> Vec<Vec2> {
    let mut points = vec![strip.at(0.0, 0.0), strip.at(strip.len, 0.0)];
    for k in (0..=steps).rev() {
        let x = strip.len * k as f32 / steps as f32;
        points.push(strip.at(x, top(x).max(0.0)));
    }
    points
}

/// Slime: a glossy puddle, its surface rippling, a shine sliding over it.
fn oil(fill: &mut Fill, lines: &Lines, look: &CoatLook, strip: &Strip, now: f32, which: usize) {
    let look = &look.slippery;
    let h = strip.height;
    let phase = now * look.ripple_speed + which as f32 * look.ripple_offset;
    let top = |x: f32| {
        let taper = lip(x, strip.len, look.end_round * h);
        let ripple = (x / look.ripple_length * std::f32::consts::TAU + phase).sin();
        h * taper + look.ripple_amplitude * ripple * taper + look.swell * h * taper
    };
    let steps = ((strip.len / look.step).ceil() as usize).max(2);
    let body = outline(strip, steps, top);
    let middle = strip.at(strip.len * 0.5, h * 0.5);
    ink::star(fill, lines, middle, &body, h * 0.5, srgb(look.fill));
    // Shine: short bright dashes just under the surface.
    for d in 0..look.shine_count {
        let centre = ((d as f32 + 0.5) / look.shine_count as f32
            + (now * look.shine_speed + which as f32 * 0.37).fract() / look.shine_count as f32)
            .fract();
        let half = look.shine_length * 0.5;
        let (x0, x1) = (
            (centre * strip.len - half).max(0.0),
            (centre * strip.len + half).min(strip.len),
        );
        if x1 - x0 < 1.0 {
            continue;
        }
        let points: Vec<Vec2> = (0..=4)
            .map(|k| {
                let x = x0 + (x1 - x0) * k as f32 / 4.0;
                strip.at(x, (top(x) - look.shine_inset).max(h * 0.3))
            })
            .collect();
        fill.polyline(&points, look.shine_width, srgb(look.shine));
    }
}

/// A cushion: puffed up, squashed flat where Tar sits and dented where Tar
/// was thrown off, springing back after.
fn cushion(
    fill: &mut Fill,
    lines: &Lines,
    look: &CoatLook,
    strip: &Strip,
    tar: Vec2,
    radius: f32,
    squash: Squash,
) {
    let look = &look.bouncy;
    let h = strip.height;
    // Tar pressing: how close it is above the cushion, and where.
    let at = strip.local(tar);
    let press = (1.0 - (at.y - radius) / look.press_reach).clamp(0.0, 1.0);
    let sigma = radius * look.dent_width;
    let bump = |x: f32, centre: f32| (-((x - centre) / sigma).powi(2)).exp();
    let top = |x: f32| {
        let taper = lip(x, strip.len, look.end_round * h);
        // math: 2x/len - 1 runs -1..1 across the cushion; a half-ellipse puff.
        let across = 2.0 * x / strip.len - 1.0;
        let puff = look.puff * (1.0 - across * across).max(0.0).sqrt();
        let pressed = 1.0 - press * bump(x, at.x);
        h * taper + puff * pressed - squash.x * look.squash_depth * bump(x, squash.s)
    };
    let steps = ((strip.len / look.step).ceil() as usize).max(2);
    let body = outline(strip, steps, top);
    let middle = strip.at(strip.len * 0.5, h * 0.5);
    ink::star(fill, lines, middle, &body, h * 0.5, srgb(look.fill));
    // Buttons: tufting dimples along the middle, sinking with the surface.
    let buttons = (strip.len / look.button_gap).floor() as usize;
    for b in 0..buttons {
        let x = (b as f32 + 0.5) * strip.len / buttons as f32;
        let p = strip.at(x, top(x) - look.button_inset);
        fill.circle(p, look.button_radius, 8, srgb(look.button));
    }
    // A highlight along the crown.
    let points: Vec<Vec2> = (0..=steps)
        .map(|k| {
            let x = strip.len * (0.1 + 0.8 * k as f32 / steps as f32);
            strip.at(x, top(x) - look.highlight_inset)
        })
        .collect();
    fill.polyline(&points, look.highlight_width, srgb(look.highlight));
}
