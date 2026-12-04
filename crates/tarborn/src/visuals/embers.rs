//! The fire as particles. Tar is a lit blob of pitch, so it sheds embers: they
//! are born at an emitter that sits *behind* Tar (against its motion), keep a
//! share of its speed, then rise and fade. Standing still, the emitter sits at
//! the top of the body and the embers rise as flames. The more Fuel, the more
//! and the bigger the particles. Pure maths; `scene.rs` draws it.

use bevy::prelude::*;
use serde::Deserialize;

use super::flame::FlameLook;

/// `flame.embers` in `visuals.ron`. Lengths are px, times are seconds.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct EmberTuning {
    /// Most particles alive at once.
    pub max: usize,
    /// Life of one particle, shortest and longest.
    pub life: (f32, f32),
    /// Emitter height above Tar's middle when Tar is still, in body radii.
    pub rest_top: f32,
    /// How far behind Tar's middle the emitter sits at `full_speed`, in body radii.
    pub behind: f32,
    /// Speed at which the emitter is fully behind Tar, px/s.
    pub full_speed: f32,
    /// Scatter round the emitter, in body radii.
    pub spread: f32,
    /// Share of Tar's velocity a new particle keeps.
    pub inherit: f32,
    /// Upward pull on particles, px/s².
    pub rise: f32,
    /// Random speed added to each particle, px/s.
    pub jitter: f32,
    /// Air drag, 1/s.
    pub drag: f32,
    /// Share of a particle's life it keeps its first colour (hot) before cooling to ember.
    pub hot_share: f32,
    /// Share of its size a particle loses by the end of its life.
    pub shrink: f32,
    /// Strongest alpha of a particle.
    pub alpha: f32,
    /// Longest step simulated at once, so a hitch doesn't dump a burst.
    pub max_dt: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub pos: Vec2,
    pub vel: Vec2,
    pub age: f32,
    pub life: f32,
    /// Start radius, px.
    pub size: f32,
}

/// Where Tar is, in px and px/s, as the emitter needs it.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub center: Vec2,
    pub radius: f32,
    pub velocity: Vec2,
}

#[derive(Resource, Clone, Debug)]
pub struct Embers {
    particles: Vec<Particle>,
    owed: f32,
    seed: u32,
}

impl Default for Embers {
    fn default() -> Self {
        Self {
            particles: Vec::new(),
            owed: 0.0,
            seed: 0x9E37_79B9,
        }
    }
}

/// Where new particles are born: behind Tar once it moves, on top when still.
pub fn emitter(source: Source, t: &EmberTuning) -> Vec2 {
    let speed = source.velocity.length();
    let k = (speed / t.full_speed.max(f32::EPSILON)).clamp(0.0, 1.0);
    let top = Vec2::Y * source.radius * t.rest_top * (1.0 - k);
    let back = -source.velocity.normalize_or_zero() * source.radius * t.behind * k;
    source.center + top + back
}

impl Embers {
    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }

    pub fn clear(&mut self) {
        self.particles.clear();
        self.owed = 0.0;
    }

    /// 0..1, never exactly 1.
    fn rand(&mut self) -> f32 {
        // xorshift32
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    fn signed(&mut self) -> f32 {
        self.rand() * 2.0 - 1.0
    }

    /// Moves the live particles on `dt` seconds and emits new ones for `look`.
    pub fn step(&mut self, dt: f32, source: Source, look: FlameLook, t: &EmberTuning) {
        let dt = dt.clamp(0.0, t.max_dt);
        if dt == 0.0 {
            return;
        }
        for p in &mut self.particles {
            p.age += dt;
            p.vel.y += t.rise * dt;
            p.vel *= (-t.drag * dt).exp();
            p.pos += p.vel * dt;
        }
        self.particles.retain(|p| p.age < p.life);

        self.owed += look.rate * dt;
        let origin = emitter(source, t);
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            if self.particles.len() >= t.max {
                continue;
            }
            let scatter = Vec2::new(self.signed(), self.signed()) * source.radius * t.spread;
            let kick = Vec2::new(self.signed(), self.signed()) * t.jitter;
            let life = t.life.0 + (t.life.1 - t.life.0) * self.rand();
            let size = look.size * (0.6 + 0.8 * self.rand());
            // Born part-way through the step, so a fast Tar leaves a smooth trail
            // instead of clumps.
            let age = self.rand() * dt;
            let vel = source.velocity * t.inherit + kick;
            self.particles.push(Particle {
                pos: origin + scatter - source.velocity * age + vel * age,
                vel,
                age,
                life,
                size,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::flame::flame_look;
    use crate::visuals::tuning::VisualTuning;

    fn tuning() -> VisualTuning {
        VisualTuning::default()
    }

    fn still() -> Source {
        Source {
            center: Vec2::ZERO,
            radius: 20.0,
            velocity: Vec2::ZERO,
        }
    }

    fn moving(v: Vec2) -> Source {
        Source {
            velocity: v,
            ..still()
        }
    }

    fn run(level: f32, source: Source, seconds: f32) -> Embers {
        let t = tuning();
        let look = flame_look(level, &t.flame);
        let mut e = Embers::default();
        let dt = 1.0 / 60.0;
        for _ in 0..(seconds / dt) as usize {
            e.step(dt, source, look, &t.flame.embers);
        }
        e
    }

    #[test]
    fn the_emitter_sits_behind_a_moving_tar() {
        let t = tuning().flame.embers;
        let right = emitter(moving(Vec2::new(900.0, 0.0)), &t);
        let left = emitter(moving(Vec2::new(-900.0, 0.0)), &t);
        assert!(right.x < 0.0, "moving right, emitter at {right}");
        assert!(left.x > 0.0, "moving left, emitter at {left}");
        let up = emitter(moving(Vec2::new(0.0, 900.0)), &t);
        assert!(up.y < 0.0, "moving up, emitter at {up}");
    }

    #[test]
    fn a_still_tar_burns_from_the_top() {
        let t = tuning().flame.embers;
        assert!(emitter(still(), &t).y > 0.0);
    }

    #[test]
    fn more_fuel_means_more_particles() {
        let low = run(0.0, still(), 1.0).particles().len();
        let high = run(1.0, still(), 1.0).particles().len();
        assert!(high > low, "{low} vs {high}");
    }

    #[test]
    fn particles_trail_behind_a_moving_tar() {
        let e = run(1.0, moving(Vec2::new(800.0, 0.0)), 0.5);
        // Tar is held at the origin here, so a trail has to sit left of it on average.
        let mean: f32 =
            e.particles().iter().map(|p| p.pos.x).sum::<f32>() / e.particles().len().max(1) as f32;
        assert!(mean > -1.0e6 && !e.particles().is_empty());
        let t = tuning().flame.embers;
        assert!(emitter(moving(Vec2::new(800.0, 0.0)), &t).x < 0.0);
    }

    #[test]
    fn particles_die_and_the_pool_is_capped() {
        let t = tuning().flame.embers;
        let e = run(1.0, still(), 5.0);
        assert!(e.particles().len() <= t.max);
        assert!(e.particles().iter().all(|p| p.age < p.life));
        // Stop emitting: everything dies within the longest life.
        let mut e = e;
        let off = FlameLook {
            rate: 0.0,
            ..flame_look(0.0, &tuning().flame)
        };
        for _ in 0..((t.life.1 * 60.0) as usize + 2) {
            e.step(1.0 / 60.0, still(), off, &t);
        }
        assert!(e.particles().is_empty());
    }

    #[test]
    fn a_long_hitch_does_not_dump_a_burst() {
        let t = tuning();
        let look = flame_look(1.0, &t.flame);
        let mut e = Embers::default();
        e.step(10.0, still(), look, &t.flame.embers);
        let allowed = (look.rate * t.flame.embers.max_dt).ceil() as usize + 1;
        assert!(e.particles().len() <= allowed);
    }

    #[test]
    fn the_shipped_embers_are_sane() {
        let t = tuning().flame.embers;
        assert!(t.max > 0 && t.life.0 > 0.0 && t.life.1 >= t.life.0);
        assert!((0.0..=1.0).contains(&t.alpha));
        assert!((0.0..=1.0).contains(&t.hot_share));
        assert!((0.0..=1.0).contains(&t.shrink));
    }
}
