//! Organic enemy motion: softer outlines, breathing, squash and stretch that
//! follows how an enemy moves, and little hops instead of sliding. Visual
//! only: the simulation, hitboxes and timings are untouched; this only bends
//! the drawing around where the simulation says an enemy is.
//!
//! The look is a list of variants in `visuals.ron` (`organic`); the toggle menu (0) cycles them
//! in play so they can be compared. Every number is in the variant.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use serde::Deserialize;
use tarborn_sim::Enemy;

use super::face::Pose;

/// The variants, and which one shows first.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct OrganicLook {
    /// Index into `variants` shown when the game starts (O cycles).
    pub start: usize,
    /// How long the variant's name shows after it is cycled, seconds, and its size (px).
    pub label_time: f32,
    pub label_size: f32,
    pub label_color: super::tuning::Rgb,
    pub variants: Vec<OrganicVariant>,
}

/// One way of making enemies move. All zeros is the original rigid look.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct OrganicVariant {
    pub name: String,

    /// Corner rounding: passes of corner cutting over the outline (0 = sharp)
    /// and how far along each edge a cut starts (0..0.5).
    pub soften_passes: u32,
    pub soften_cut: f32,
    /// The outline is resampled to this many points (needed by the jelly
    /// wobble; 0 = keep the shape's own points).
    pub outline_points: u32,

    /// Multiplies each state's breathing (the height pulse in its mood).
    pub breath_scale: f32,
    /// Swelling: the whole body grows and shrinks by this fraction, at this
    /// rate (Hz). Faster when alert, see `swell_alert`.
    pub swell: f32,
    pub swell_hz: f32,
    /// Swell rate multiplier while moving at `hop_full_speed` or faster.
    pub swell_alert: f32,

    /// Lean into the motion: a spring pulls the body's shear toward
    /// `lean_per_speed` × horizontal speed (m/s). Low damping makes it lag
    /// when starting and overshoot (a wobble) when stopping.
    pub lean_per_speed: f32,
    pub lean_max: f32,
    pub lean_stiffness: f32,
    pub lean_damping: f32,

    /// Landing squash: a spring on the body's height, kicked by the speed it
    /// lands at (per m/s), and by each hop's touchdown (`hop_kick`).
    pub land_squash: f32,
    pub squash_max: f32,
    pub squash_stiffness: f32,
    pub squash_damping: f32,
    /// Falling or jumping stretches the body along its vertical speed (per m/s).
    pub air_stretch: f32,
    pub air_stretch_max: f32,

    /// Hops: while walking, the drawing hops this high (fraction of the
    /// radius) once every `hop_length` metres. 0 height = it slides.
    pub hop_height: f32,
    pub hop_length: f32,
    /// Hops ease in from rest and reach full height at this speed (m/s).
    pub hop_full_speed: f32,
    /// Below this speed it finishes the hop it's in and then rests.
    pub hop_min_speed: f32,
    /// How fast hopping eases in and out (per second).
    pub hop_blend: f32,
    /// Stretch at the top of a hop, and the squash kick each touchdown gives.
    pub hop_stretch: f32,
    pub hop_kick: f32,

    /// Jelly: the outline ripples by this fraction of the radius, in this
    /// many lobes, travelling at this rate (Hz). Speed adds more.
    pub jelly: f32,
    pub jelly_lobes: f32,
    pub jelly_hz: f32,
    pub jelly_per_speed: f32,
}

/// Which variant is showing. Kept apart from the per-enemy memory so a
/// restart keeps the choice.
#[derive(Resource, Default)]
pub struct OrganicChoice {
    pub index: Option<usize>,
    /// Seconds the name label has left.
    pub label_left: f32,
}

impl OrganicChoice {
    pub fn current<'a>(&self, look: &'a OrganicLook) -> Option<&'a OrganicVariant> {
        let n = look.variants.len();
        if n == 0 {
            return None;
        }
        Some(&look.variants[self.index.unwrap_or(look.start) % n])
    }

    pub fn cycle(&mut self, look: &OrganicLook) {
        let n = look.variants.len().max(1);
        self.index = Some((self.index.unwrap_or(look.start) + 1) % n);
        self.label_left = look.label_time;
    }
}

/// The on-screen name of the variant, shown for a moment after it is cycled.
#[derive(Component)]
pub struct OrganicLabel;

pub fn spawn_label(mut commands: Commands, tuning: Res<super::VisualTuning>) {
    commands.spawn((
        OrganicLabel,
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(tuning.organic.label_size),
            ..default()
        },
        TextColor(super::tuning::srgb(tuning.organic.label_color)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(tuning.organic.label_size),
            left: Val::Px(tuning.organic.label_size),
            ..default()
        },
        GlobalZIndex(90),
    ));
}

pub fn update_label(
    choice: Res<OrganicChoice>,
    tuning: Res<super::VisualTuning>,
    label: Single<(&mut Text, &mut TextColor), With<OrganicLabel>>,
) {
    let (mut text, mut color) = label.into_inner();
    let look = &tuning.organic;
    let name = choice.current(look).map(|v| v.name.as_str()).unwrap_or("");
    let wanted = format!("Enemy motion: {name}  (O)");
    if text.0 != wanted {
        text.0 = wanted;
    }
    let alpha = (choice.label_left / look.label_time.max(1e-3) * 3.0).min(1.0);
    let base = super::tuning::srgb(look.label_color);
    color.set_if_neq(TextColor(base.with_alpha(alpha)));
}

/// One enemy's motion memory.
#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    lean: f32,
    lean_v: f32,
    /// Height change from squash (negative = squashed).
    squash: f32,
    squash_v: f32,
    /// Hops done so far; the fraction is how far into the current one.
    hop: f32,
    /// 0..1, how much it is hopping.
    hopping: f32,
    was_on_ground: bool,
    fall_speed: f32,
}

/// What the drawing does to one enemy this frame.
#[derive(Clone, Copy, Debug)]
pub struct Bend {
    /// Added to the drawn position (px): the hop.
    pub lift: Vec2,
    /// Height multiplier (width follows to keep the volume).
    pub stretch: f32,
    /// Extra shear (per unit of height), already signed.
    pub shear: f32,
    /// Uniform scale: swelling.
    pub swell: f32,
}

impl Bend {
    pub const NONE: Bend = Bend {
        lift: Vec2::ZERO,
        stretch: 1.0,
        shear: 0.0,
        swell: 1.0,
    };

    pub fn pose(&self, pose: Pose) -> Pose {
        pose.bent(self.stretch, self.shear, self.swell)
    }
}

/// Longest step the springs take at once, seconds.
const MAX_STEP: f32 = 1.0 / 240.0;

impl Motion {
    /// Advances this enemy's motion by `dt` and says how to bend it.
    /// `free` is false while it is held or thrown (no hops).
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        v: &OrganicVariant,
        enemy: &Enemy,
        free: bool,
        r: f32,
        now: f32,
        phase: f32,
        dt: f32,
    ) -> Bend {
        let dt = dt.min(0.1);
        let speed = enemy.velocity.x.abs();
        let grounded = enemy.on_ground && free;

        // Landing: kick the squash spring by how hard it came down.
        if grounded && !self.was_on_ground {
            self.squash_v -= self.fall_speed * v.land_squash;
        }
        if !enemy.on_ground {
            self.fall_speed = (-enemy.velocity.y).max(0.0);
        }
        self.was_on_ground = grounded;

        // Hops ease in while walking, and the one in progress always lands.
        let want = if grounded && speed > v.hop_min_speed {
            (speed / v.hop_full_speed.max(1e-3)).min(1.0)
        } else {
            0.0
        };
        self.hopping += (want - self.hopping) * (1.0 - (-v.hop_blend * dt).exp());
        let before = self.hop;
        if v.hop_height > 0.0 && v.hop_length > 0.0 {
            if grounded && speed > v.hop_min_speed {
                self.hop += speed * dt / v.hop_length;
            } else if self.hop.fract() > 0.0 {
                // Finish this hop at its own pace, then rest on the ground.
                let next = self.hop.floor() + 1.0;
                let pace = v.hop_full_speed.max(v.hop_min_speed) * dt / v.hop_length;
                self.hop = (self.hop + pace).min(next);
            }
        }
        if self.hop.floor() > before.floor() {
            self.squash_v -= v.hop_kick * self.hopping;
        }

        // Springs.
        let lean_target = (enemy.velocity.x * v.lean_per_speed).clamp(-v.lean_max, v.lean_max);
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(MAX_STEP);
            left -= h;
            let a = v.lean_stiffness * (lean_target - self.lean) - v.lean_damping * self.lean_v;
            self.lean_v += a * h;
            self.lean += self.lean_v * h;
            let a = -v.squash_stiffness * self.squash - v.squash_damping * self.squash_v;
            self.squash_v += a * h;
            self.squash += self.squash_v * h;
        }
        self.lean = self.lean.clamp(-v.lean_max, v.lean_max);
        self.squash = self.squash.clamp(-v.squash_max, v.squash_max);

        let arc = (self.hop.fract() * PI).sin();
        let lift = Vec2::Y * arc * v.hop_height * r * self.hopping;
        let air = if enemy.on_ground {
            0.0
        } else {
            (enemy.velocity.y.abs() * v.air_stretch).min(v.air_stretch_max)
        };
        let stretch = (1.0 + self.squash + air + arc * v.hop_stretch * self.hopping).max(0.2);
        let alert = 1.0 + (v.swell_alert - 1.0) * (speed / v.hop_full_speed.max(1e-3)).min(1.0);
        let swell = 1.0 + v.swell * (now * v.swell_hz * alert * TAU + phase).sin();
        Bend {
            lift,
            stretch,
            shear: self.lean,
            swell,
        }
    }
}

/// Rounds the corners of a closed outline by corner cutting (Chaikin).
pub fn soften(points: &[Vec2], passes: u32, cut: f32) -> Vec<Vec2> {
    let cut = cut.clamp(0.0, 0.5);
    let mut out = points.to_vec();
    for _ in 0..passes {
        let n = out.len();
        if n < 3 || cut == 0.0 {
            break;
        }
        let mut next = Vec::with_capacity(n * 2);
        for i in 0..n {
            let a = out[i];
            let b = out[(i + 1) % n];
            next.push(a.lerp(b, cut));
            next.push(a.lerp(b, 1.0 - cut));
        }
        out = next;
    }
    out
}

/// The closed outline resampled to `count` points evenly spaced along it.
pub fn resample(points: &[Vec2], count: usize) -> Vec<Vec2> {
    let n = points.len();
    if n < 3 || count < 3 {
        return points.to_vec();
    }
    let lengths: Vec<f32> = (0..n)
        .map(|i| points[i].distance(points[(i + 1) % n]))
        .collect();
    let total: f32 = lengths.iter().sum();
    if total <= 0.0 {
        return points.to_vec();
    }
    let step = total / count as f32;
    let mut out = Vec::with_capacity(count);
    let (mut edge, mut into) = (0, 0.0);
    for k in 0..count {
        let want = k as f32 * step;
        let mut walked: f32 = lengths[..edge].iter().sum::<f32>() + into;
        while walked + (lengths[edge] - into) < want && edge + 1 < n {
            walked += lengths[edge] - into;
            edge += 1;
            into = 0.0;
        }
        into += want - walked;
        let t = if lengths[edge] > 0.0 {
            (into / lengths[edge]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push(points[edge].lerp(points[(edge + 1) % n], t));
    }
    out
}

/// Ripples an outline around `center`: each point moves in or out along its
/// direction from the centre by a travelling wave.
pub fn jelly(points: &mut [Vec2], center: Vec2, amount: f32, lobes: f32, phase: f32) {
    if amount == 0.0 {
        return;
    }
    for p in points.iter_mut() {
        let d = *p - center;
        let angle = d.y.atan2(d.x);
        let wave = (angle * lobes + phase).sin();
        *p += d.normalize_or_zero() * amount * wave;
    }
}

/// The body outline with the variant's softening and jelly applied.
pub fn shape(
    v: &OrganicVariant,
    body: Vec<Vec2>,
    center: Vec2,
    r: f32,
    speed: f32,
    now: f32,
    phase: f32,
) -> Vec<Vec2> {
    let mut body = soften(&body, v.soften_passes, v.soften_cut);
    if v.outline_points >= 3 {
        body = resample(&body, v.outline_points as usize);
    }
    let amount = (v.jelly + v.jelly_per_speed * speed) * r;
    jelly(
        &mut body,
        center,
        amount,
        v.jelly_lobes,
        now * v.jelly_hz * TAU + phase,
    );
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<Vec2> {
        vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ]
    }

    #[test]
    fn soften_rounds_corners_inside_the_shape() {
        let out = soften(&square(), 3, 0.25);
        assert_eq!(out.len(), 32);
        assert!(out.iter().all(|p| p.x.abs() <= 1.0 && p.y.abs() <= 1.0));
        // No point sits on a corner any more.
        assert!(out.iter().all(|p| p.length() < 2f32.sqrt() - 0.05));
    }

    #[test]
    fn resample_spaces_points_evenly() {
        let out = resample(&square(), 16);
        assert_eq!(out.len(), 16);
        for i in 0..16 {
            let d = out[i].distance(out[(i + 1) % 16]);
            assert!((d - 0.5).abs() < 1e-3, "gap {d}");
        }
    }

    #[test]
    fn all_zero_variant_does_not_bend() {
        let v: OrganicLook = ron::from_str(include_str!("../../assets/visuals.ron"))
            .map(|t: super::super::VisualTuning| t.organic)
            .unwrap();
        let rigid = &v.variants[0];
        let enemy = tarborn_sim::Enemy::new(tarborn_sim::EnemyKind::Grub, Vec2::ZERO);
        let mut m = Motion::default();
        for k in 0..100 {
            let b = m.update(rigid, &enemy, true, 20.0, k as f32 * 0.016, 0.0, 0.016);
            assert_eq!(b.lift, Vec2::ZERO);
            assert!((b.stretch - 1.0).abs() < 1e-6);
            assert_eq!(b.shear, 0.0);
            assert_eq!(b.swell, 1.0);
        }
        let body = shape(rigid, square(), Vec2::ZERO, 20.0, 3.0, 1.0, 0.0);
        assert_eq!(body, square());
    }
}
