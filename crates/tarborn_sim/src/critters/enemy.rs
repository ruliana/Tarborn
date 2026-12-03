//! One critter in the world: its role, what it is doing and whether it is
//! up. Behaviour and condition are separate; neither is health.

use std::sync::Arc;

use glam::Vec2;

use super::role::{Locomotion, Role};
use crate::DT;
use crate::level::Level;

/// What a critter is doing. Only walking for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behaviour {
    Walking,
}

/// Whether a critter is up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Condition {
    Awake,
    /// Knocked out; seconds left before it gets up.
    Out {
        left: f32,
    },
    /// Killed by a hazard, for good.
    Dead,
}

impl Condition {
    /// Out and dead critters are solid bodies; awake ones are not.
    pub fn is_body(&self) -> bool {
        !matches!(self, Condition::Awake)
    }
}

/// A critter.
#[derive(Clone, Debug)]
pub struct Enemy {
    pub id: usize,
    pub role: Arc<Role>,
    /// Bottom centre of the body.
    pub pos: Vec2,
    /// 1 walking right, -1 walking left.
    pub facing: f32,
    pub behaviour: Behaviour,
    pub condition: Condition,
    /// Seconds before this critter can bump Tar again.
    pub bump_wait: f32,
}

impl Enemy {
    /// Corners of the body's box: lowest, highest.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        let half = self.role.size.x * 0.5; // math: half the width
        (
            Vec2::new(self.pos.x - half, self.pos.y),
            Vec2::new(self.pos.x + half, self.pos.y + self.role.size.y),
        )
    }

    /// How a disc of `radius` at `center` overlaps the body: the way out
    /// (unit) and how deep, or none.
    pub fn contact(&self, center: Vec2, radius: f32) -> Option<(Vec2, f32)> {
        let (lo, hi) = self.bounds();
        let closest = center.clamp(lo, hi);
        let gap = center - closest;
        let distance = gap.length();
        if distance > 0.0 {
            return (distance < radius).then(|| (gap / distance, radius - distance));
        }
        // The centre is inside the box: leave by the nearest face.
        let faces = [
            (center.x - lo.x, Vec2::NEG_X),
            (hi.x - center.x, Vec2::X),
            (center.y - lo.y, Vec2::NEG_Y),
            (hi.y - center.y, Vec2::Y),
        ];
        let (depth, normal) = faces
            .into_iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((0.0, Vec2::Y));
        Some((normal, depth + radius))
    }

    /// One tick of walking: on along the platform, or round at a wall or a
    /// ledge.
    pub fn walk(&mut self, level: &Level) {
        let Locomotion::Walk {
            speed,
            wall_probe,
            ledge_probe,
        } = self.role.locomotion;
        let half = self.role.size.x * 0.5; // math: half the width
        let step = self.facing * speed * DT;
        let chest = Vec2::new(self.pos.x, self.pos.y + self.role.size.y * 0.5); // math: mid-height
        let wall = level
            .raycast(
                chest,
                Vec2::new(self.facing, 0.0),
                half + step.abs() + wall_probe,
            )
            .is_some();
        // Floor under the front foot, looked for from a little above it.
        let foot = Vec2::new(
            self.pos.x + step + self.facing * half,
            self.pos.y + ledge_probe,
        );
        let ledge = level
            .raycast(foot, Vec2::NEG_Y, ledge_probe * 2.0) // math: from above to below the foot
            .is_none();
        if wall || ledge {
            self.facing = -self.facing;
            return;
        }
        self.pos.x += step;
        // Keep the feet on the floor under it, so a gentle slope is walked.
        let above = Vec2::new(self.pos.x, self.pos.y + ledge_probe);
        let look = ledge_probe * 2.0; // math: from above the foot to as far below
        if let Some(distance) = level.raycast(above, Vec2::NEG_Y, look) {
            self.pos.y = above.y - distance;
        }
    }
}
