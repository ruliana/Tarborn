//! The guard's baton: its shield and its weapon. Held up in front while it
//! defends, raised overhead when it sees the player jump (the simulation's
//! `baton_raised`, which blocks hits from above), drawn back on the windup
//! and swung down on the strike. Every pose and number is in `visuals.ron`
//! under `baton`.

use bevy::prelude::*;
use serde::Deserialize;
use tarborn_sim::{AttackPhase, Enemy, State};

use super::fill::Fill;
use super::ink::{Lines, Tier};
use super::tuning::{Rgb, srgb};

/// Where the hand holds the baton and which way it points.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct BatonPose {
    /// The grip, from the body centre in body radii: x toward the facing
    /// side, y up.
    pub grip: (f32, f32),
    /// Degrees: 0 points forward, 90 straight up, -90 down.
    pub angle: f32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct BatonLook {
    /// Length in body radii, and thickness in px.
    pub length: f32,
    pub width: f32,
    /// The knob at its end, px.
    pub knob: f32,
    pub color: Rgb,
    /// How fast it moves to a new pose (per second), and faster on the swing.
    pub blend: f32,
    pub swing_blend: f32,
    pub held: BatonPose,
    pub raised: BatonPose,
    pub windup: BatonPose,
    pub strike: BatonPose,
    pub recover: BatonPose,
    /// Dizzy, surprised, searching, unaware: hanging loose.
    pub loose: BatonPose,
    pub prone: BatonPose,
}

impl BatonLook {
    /// The pose the guard's state asks for.
    pub fn target(&self, enemy: &Enemy) -> BatonPose {
        match enemy.state {
            _ if enemy.baton_raised() => self.raised,
            State::Defending | State::Chasing => self.held,
            State::Attacking(AttackPhase::Windup) => self.windup,
            State::Attacking(AttackPhase::Strike) => self.strike,
            State::Attacking(AttackPhase::Recover) => self.recover,
            State::Prone => self.prone,
            _ => self.loose,
        }
    }

    /// How fast to blend toward the pose for this state, per second.
    pub fn rate(&self, enemy: &Enemy) -> f32 {
        if enemy.state == State::Attacking(AttackPhase::Strike) {
            self.swing_blend
        } else {
            self.blend
        }
    }
}

impl BatonPose {
    pub fn lerp(self, to: BatonPose, k: f32) -> BatonPose {
        BatonPose {
            grip: (
                self.grip.0 + (to.grip.0 - self.grip.0) * k,
                self.grip.1 + (to.grip.1 - self.grip.1) * k,
            ),
            angle: self.angle + (to.angle - self.angle) * k,
        }
    }

    /// The grip relative to the body centre (px) and the unit direction the
    /// baton points, for a body of radius `r` facing `facing`.
    pub fn place(&self, r: f32, facing: f32) -> (Vec2, Vec2) {
        let a = self.angle.to_radians();
        (
            Vec2::new(self.grip.0 * facing, self.grip.1) * r,
            Vec2::new(a.cos() * facing, a.sin()),
        )
    }
}

/// `dir` turned toward the horizontal (same side) just enough that a stick
/// of `length` from `grip` ends no lower than `floor` (all relative to the
/// body centre, px).
pub fn above(grip: Vec2, dir: Vec2, length: f32, floor: f32) -> Vec2 {
    if length <= 0.0 || grip.y + dir.y * length >= floor {
        return dir;
    }
    let y = ((floor - grip.y) / length).clamp(-1.0, 1.0);
    let side = if dir.x.abs() > 1e-4 {
        dir.x.signum()
    } else {
        1.0
    };
    Vec2::new(side * (1.0 - y * y).max(0.0).sqrt(), y)
}

/// Draws the baton from `grip` (world px) along `dir`, inked like every
/// other held thing: halo, outline, then the wood.
pub fn draw(fill: &mut Fill, look: &BatonLook, grip: Vec2, dir: Vec2, r: f32, lines: &Lines) {
    let tip = grip + dir * look.length * r;
    let line = lines.weight(Tier::Outline, look.width * 0.5);
    let halo = lines.halo(line);
    let stick = |fill: &mut Fill, grow: f32, color: Color| {
        fill.segment(grip, tip, look.width + grow * 2.0, color);
        fill.circle(tip, look.knob + grow, 12, color);
        fill.circle(grip, look.width * 0.5 + grow, 8, color);
    };
    if halo > 0.0 {
        stick(fill, line + halo, lines.halo_color());
    }
    if line > 0.0 {
        stick(fill, line, lines.color());
    }
    stick(fill, 0.0, srgb(look.color));
}

#[cfg(test)]
mod above_tests {
    use super::*;

    #[test]
    fn a_baton_pointing_into_the_floor_levels_out() {
        let grip = Vec2::new(10.0, -5.0);
        let down = Vec2::new(0.2, -1.0).normalize();
        let d = above(grip, down, 30.0, -20.0);
        assert!((grip.y + d.y * 30.0 - -20.0).abs() < 1e-3);
        assert!(d.x > 0.0 && (d.length() - 1.0).abs() < 1e-4);
        let up = Vec2::new(0.0, 1.0);
        assert_eq!(above(grip, up, 30.0, -20.0), up);
    }
}
