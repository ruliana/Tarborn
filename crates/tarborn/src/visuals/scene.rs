//! Draws the burning-tar scene from the pure looks: the flame on Tar, the
//! trail of fire in props, critters, water and the chain's rings. Every
//! number comes from `visuals.ron`; the maths is in the sibling modules.

use bevy::prelude::*;
use tarborn_sim::critters::{Condition, Enemy};
use tarborn_sim::hazard::Hazard;
use tarborn_sim::props::{Burn, MaterialSet, Prop};
use tarborn_sim::sim::Sim;

use super::burn::{BurnTuning, prop_look};
use super::critters::{CritterTuning, critter_look};
use super::face::{Eye, draw_eye};
use super::feedback::{ChainFeedback, ChainTuning, ring_radius};
use super::fill::Fill;
use super::flame::{FlameLook, FlameTuning};
use super::tuning::{VisualTuning, WaterLook, srgb};
use crate::PIXELS_PER_METER;

/// Segments of a circle or ring.
const SEGMENTS: usize = 24;
/// Steps along a water surface or a flame tongue.
const STEPS: usize = 8;

fn mix(a: (f32, f32, f32), b: (f32, f32, f32), k: f32) -> Color {
    let k = k.clamp(0.0, 1.0);
    Color::srgb(
        a.0 + (b.0 - a.0) * k,
        a.1 + (b.1 - a.1) * k,
        a.2 + (b.2 - a.2) * k,
    )
}

/// A tongue of flame: a teardrop from `base` up `height`, `width` wide, leaning `lean`.
fn tongue(
    fill: &mut Fill,
    base: Vec2,
    width: f32,
    height: f32,
    lean: f32,
    outer: Color,
    inner: Color,
) {
    let shape = |w: f32, h: f32| -> Vec<Vec2> {
        let mut points = Vec::with_capacity(STEPS * 2 + 1);
        for k in 0..=STEPS {
            let t = k as f32 / STEPS as f32;
            let half = w * 0.5 * (std::f32::consts::PI * t).sin().powf(0.8) * (1.0 - t * 0.35);
            points.push(base + Vec2::new(-half + lean * t * t * h * 0.3, t * h));
        }
        for k in (0..=STEPS).rev() {
            let t = k as f32 / STEPS as f32;
            let half = w * 0.5 * (std::f32::consts::PI * t).sin().powf(0.8) * (1.0 - t * 0.35);
            points.push(base + Vec2::new(half + lean * t * t * h * 0.3, t * h));
        }
        points
    };
    fill.polygon(&shape(width, height), outer);
    fill.polygon(&shape(width * 0.55, height * 0.62), inner);
}

fn bounds(outline: &[Vec2]) -> (Vec2, Vec2) {
    outline.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
        (lo.min(*p), hi.max(*p))
    })
}

/// A soft halo round the body; drawn under it so the body stays black.
pub fn halo(fill: &mut Fill, outline: &[Vec2], look: FlameLook, t: &FlameTuning) {
    if outline.len() < 3 {
        return;
    }
    let (lo, hi) = bounds(outline);
    let centre = (lo + hi) * 0.5;
    let radius = (hi - lo).min_element() * 0.5;
    let ember = srgb(t.ember);
    fill.glow(
        centre,
        radius * t.halo_radius,
        SEGMENTS,
        ember.with_alpha(t.halo_alpha * look.glow),
        ember.with_alpha(0.0),
    );
}

/// Tongues of flame rising from the top of Tar's outline.
pub fn flame(fill: &mut Fill, outline: &[Vec2], look: FlameLook, t: &FlameTuning, time: f32) {
    if outline.len() < 3 {
        return;
    }
    let (lo, hi) = bounds(outline);
    let radius = (hi - lo).min_element() * 0.5;
    let ember = srgb(t.ember);
    let n = t.tongues.max(1);
    let width = (hi.x - lo.x) / n as f32 * 2.0;
    for k in 0..n {
        let across = if n == 1 {
            0.5
        } else {
            k as f32 / (n - 1) as f32
        };
        let x = lo.x + (hi.x - lo.x) * (0.15 + 0.7 * across);
        // The body's top at this x: the highest outline point near it.
        let top = outline
            .iter()
            .filter(|p| (p.x - x).abs() <= (hi.x - lo.x) / n as f32)
            .map(|p| p.y)
            .fold(f32::MIN, f32::max);
        if top == f32::MIN {
            continue;
        }
        // The middle tongues are the tallest; each sways on its own phase.
        let centre_weight = 1.0 - (across - 0.5).abs() * 1.2;
        let phase = time * t.flicker_hz * std::f32::consts::TAU + k as f32 * 2.1;
        let height = look.tongue * centre_weight * (1.0 + t.flicker * phase.sin());
        // Sink the base a little into the body so it never floats.
        tongue(
            fill,
            Vec2::new(x, top - radius * 0.12),
            width,
            height.max(0.0),
            (phase * 0.7).sin(),
            ember.with_alpha(0.85 * look.glow.max(0.3)),
            srgb(t.hot).with_alpha(0.9),
        );
    }
}

/// Flammable props: pale and dry, burning, charred, ash.
pub fn props(fill: &mut Fill, sim: &Sim, t: &VisualTuning, time: f32) {
    let materials = MaterialSet::built_in();
    for (index, prop) in sim.level.props.iter().enumerate() {
        let burn_time = materials.get(&prop.material).map_or(0.0, |m| m.burn_time);
        let look = prop_look(prop.burn, burn_time, &t.burn);
        let own = t.burn.material(&prop.material);
        let body = mix(own.fill, t.burn.scorch, look.scorch);
        let body = if prop.burn == Burn::Ash {
            srgb(t.burn.ash)
        } else {
            body
        };
        for part in prop.shape.convex_parts(t.level.arc_tolerance) {
            let px: Vec<Vec2> = part.iter().map(|p| *p * PIXELS_PER_METER).collect();
            fill.polygon(&px, body);
        }
        if look.fire > 0.0 {
            prop_fire(fill, prop, look.fire, &t.burn, time + index as f32 * 0.37);
        }
    }
}

fn prop_fire(fill: &mut Fill, prop: &Prop, fire: f32, t: &BurnTuning, time: f32) {
    let (lo, hi) = prop.shape.bounds();
    let (lo, hi) = (lo * PIXELS_PER_METER, hi * PIXELS_PER_METER);
    let n = t.tongues.max(1);
    let width = (hi.x - lo.x) / n as f32 * 1.4;
    for k in 0..n {
        let x = lo.x + (hi.x - lo.x) * (k as f32 + 0.5) / n as f32;
        let phase = time * t.flicker_hz * std::f32::consts::TAU + k as f32 * 1.7;
        let height = (hi.y - lo.y) * t.tongue_height * fire * (1.0 + t.flicker * phase.sin());
        tongue(
            fill,
            Vec2::new(x, lo.y + (hi.y - lo.y) * 0.5),
            width,
            height,
            phase.sin() * 0.5,
            srgb(t.flame).with_alpha(0.9),
            srgb(t.flame_hot),
        );
    }
}

/// A critter: a pale body, eyes, scorch and smoke. Eyes go to `eyes`.
pub fn critter(
    fill: &mut Fill,
    eyes: &mut Fill,
    enemy: &Enemy,
    t: &CritterTuning,
    time: f32,
    border: f32,
) {
    let look = critter_look(enemy.behaviour, enemy.condition, enemy.role.pass_out, t);
    let role = t.role(&enemy.role.name);
    let (lo, hi) = enemy.bounds();
    let (lo, hi) = (lo * PIXELS_PER_METER, hi * PIXELS_PER_METER);
    let size = hi - lo;
    let body = match enemy.condition {
        Condition::Dead => srgb(t.charred),
        _ => mix(role.fill, t.scorched, look.scorch * t.scorch_share),
    };
    // A rounded standing body: a box with an ellipse for a head.
    let radius = size.x * 0.5;
    let middle = (lo.x + hi.x) * 0.5;
    fill.rect(
        Vec2::new(middle, lo.y + (size.y - radius) * 0.5),
        Vec2::new(size.x, size.y - radius),
        body,
    );
    fill.ellipse(
        Vec2::new(middle, hi.y - radius),
        Vec2::splat(radius),
        0.0,
        SEGMENTS,
        body,
    );
    let facing = if enemy.facing < 0.0 { -1.0 } else { 1.0 };
    let eye_size = Vec2::new(t.eyes.size.0, t.eyes.size.1) * size.x;
    let eye_y = lo.y + size.y * (0.5 + t.eyes.up);
    let white = srgb(t.white);
    for side in [-1.0, 1.0] {
        let x = middle + (side * t.eyes.spacing * 0.5 + facing * 0.08) * size.x;
        draw_eye(
            eyes,
            &Eye {
                center: Vec2::new(x, eye_y),
                size: eye_size,
                open: look.open,
                slant: 0.0,
                gaze: Vec2::new(facing * 0.6, 0.0),
                pupil: eye_size.min_element() * 0.55,
                white,
                iris: srgb(t.pupil),
                lid: body,
                crossed: look.crossed,
                x_width: 0.25,
                border,
                border_color: srgb(t.pupil),
            },
        );
    }
    if look.smoulder > 0.0 {
        smoulder(
            fill,
            Vec2::new(middle, hi.y),
            look.smoulder,
            t,
            time,
            enemy.id,
        );
    }
}

fn smoulder(fill: &mut Fill, top: Vec2, strength: f32, t: &CritterTuning, time: f32, id: usize) {
    let ember = srgb(t.ember);
    fill.glow(
        top + Vec2::new(0.0, -4.0),
        10.0 * strength,
        12,
        ember.with_alpha(0.7 * strength),
        ember.with_alpha(0.0),
    );
    let smoke = srgb(t.smoke);
    for k in 0..t.wisps.max(1) {
        let cycle =
            (time * t.wisp_hz + k as f32 / t.wisps.max(1) as f32 + id as f32 * 0.31).fract();
        let y = cycle * t.wisp_height;
        let sway = (cycle * std::f32::consts::TAU + k as f32).sin() * 6.0;
        let alpha = (1.0 - cycle) * 0.5 * strength;
        fill.circle(
            top + Vec2::new(sway + (k as f32 - 1.0) * 5.0, y),
            3.0 + cycle * 5.0,
            10,
            smoke.with_alpha(alpha),
        );
    }
}

/// Water: a translucent pool with a rippling bright surface.
pub fn water(fill: &mut Fill, sim: &Sim, t: &WaterLook, arc_tolerance: f32, time: f32) {
    for region in sim
        .level
        .hazards
        .iter()
        .filter(|r| r.hazard == Hazard::Water)
    {
        for part in region.shape.convex_parts(arc_tolerance) {
            let px: Vec<Vec2> = part.iter().map(|p| *p * PIXELS_PER_METER).collect();
            fill.polygon(&px, srgb(t.fill).with_alpha(t.alpha));
        }
        // The surface: the top of the pool, rippling.
        let (lo, hi) = region.shape.bounds();
        let (lo, hi) = (lo * PIXELS_PER_METER, hi * PIXELS_PER_METER);
        let line: Vec<Vec2> = (0..=STEPS * 4)
            .map(|k| {
                let x = lo.x + (hi.x - lo.x) * k as f32 / (STEPS * 4) as f32;
                let wave = (x * 0.05 + time * t.ripple_hz * std::f32::consts::TAU).sin() * t.ripple;
                Vec2::new(x, hi.y + wave)
            })
            .collect();
        fill.polyline(&line, t.surface_width, srgb(t.surface));
    }
}

/// The chain's rings and the sparks flying off them.
pub fn rings(fill: &mut Fill, feedback: &ChainFeedback, t: &ChainTuning) {
    let color = srgb(t.color);
    for pulse in feedback.pulses() {
        let radius = ring_radius(pulse, t);
        let fade = (1.0 - pulse.age / t.life.max(f32::EPSILON)).clamp(0.0, 1.0) * pulse.strength;
        let points: Vec<Vec2> = (0..=SEGMENTS)
            .map(|k| {
                pulse.at
                    + Vec2::from_angle(k as f32 / SEGMENTS as f32 * std::f32::consts::TAU) * radius
            })
            .collect();
        fill.polyline(
            &points,
            t.width * (0.5 + pulse.strength) * pulse.scale,
            color.with_alpha(fade),
        );
        for k in 0..t.sparks {
            let angle = (k as f32 + 0.5) / t.sparks.max(1) as f32 * std::f32::consts::TAU;
            let at =
                pulse.at + Vec2::from_angle(angle) * (t.spark_speed * pulse.age + radius * 0.3);
            fill.circle(
                at,
                t.spark_size * pulse.scale.sqrt(),
                6,
                color.with_alpha(fade),
            );
        }
    }
}
