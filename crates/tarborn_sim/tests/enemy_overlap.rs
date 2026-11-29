//! The blob and an enemy never end up stuck inside each other, however the
//! overlap came about: spawning on top of each other, or moving so fast in
//! one tick that the per-point contact can't see the enemy coming.

use glam::Vec2;
use tarborn_sim::{Blob, DT, Enemy, EnemyKind, Intent, Level, Sim, Solid};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn flat_floor() -> Level {
    Level {
        solids: vec![Solid::rect(v(-100.0, -2.0), v(100.0, 0.0))],
    }
}

/// Crossing-number test: is `point` inside the blob's outline?
fn inside(blob: &Blob, point: Vec2) -> bool {
    let p = &blob.positions;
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

/// Every enemy centre is outside the blob and no blob point is buried in an
/// enemy (within a small tolerance for the soft contact).
fn assert_separated(sim: &Sim, what: &str) {
    for (i, e) in sim.enemies.iter().enumerate() {
        assert!(
            !inside(&sim.blob, e.position),
            "{what}: enemy {i} ({:?}) is inside the blob",
            e.kind
        );
        let reach = e.radius + sim.blob.params.point_radius;
        let deepest = sim
            .blob
            .positions
            .iter()
            .map(|q| q.distance(e.position))
            .fold(f32::INFINITY, f32::min);
        assert!(
            deepest > reach - 0.05,
            "{what}: blob point {deepest:.3} m from enemy {i}, closer than {reach:.3}"
        );
    }
}

fn kinds() -> [EnemyKind; 6] {
    [
        EnemyKind::Dummy,
        EnemyKind::Grub,
        EnemyKind::Guard,
        EnemyKind::Spitter,
        EnemyKind::Skitter,
        EnemyKind::Brute,
    ]
}

#[test]
fn an_enemy_spawned_inside_the_blob_is_pushed_out() {
    for kind in kinds() {
        // Exactly on the blob's centre, and a little off it.
        for offset in [v(0.0, 0.0), v(0.15, -0.1), v(-0.2, 0.1)] {
            let mut sim = Sim::new(flat_floor(), v(0.0, 0.6));
            for _ in 0..60 {
                sim.step(Intent::default());
            }
            let at = sim.blob.center() + offset;
            sim.enemies.push(Enemy::new(kind, at));
            for _ in 0..60 {
                sim.step(Intent::default());
            }
            assert_separated(&sim, &format!("{kind:?} spawned at {offset}"));
        }
    }
}

#[test]
fn an_enemy_spawned_inside_the_airborne_blob_is_pushed_out() {
    for kind in kinds() {
        let mut sim = Sim::new(flat_floor(), v(0.0, 4.0));
        sim.enemies.push(Enemy::new(kind, v(0.0, 4.0)));
        for _ in 0..240 {
            sim.step(Intent::default());
        }
        assert_separated(&sim, &format!("{kind:?} spawned in the air"));
    }
}

#[test]
fn a_fast_blob_never_passes_into_an_enemy() {
    // The blob is flung at an enemy faster than any move makes it, from
    // several angles, and must end up outside it every time.
    for kind in kinds() {
        for speed in [20.0, 32.0, 60.0] {
            for angle in [-40.0_f32, -15.0, 0.0, 20.0] {
                for scale in [1.0, 0.65] {
                    let mut sim = Sim::new(flat_floor(), v(-3.0, 1.5));
                    let mut enemy = Enemy::new(kind, v(0.0, 0.0));
                    enemy.position.y = enemy.radius;
                    sim.enemies.push(enemy);
                    let target = sim.enemies[0].position;
                    let toward = (target - sim.blob.center()).normalize();
                    let dir = Vec2::from_angle(angle.to_radians()).rotate(toward);
                    sim.blob.set_velocity(dir * speed);
                    sim.blob.gravity_scale = 0.0;
                    for _ in 0..(0.4 / DT) as usize {
                        // Coiled (shrunk) blobs are smaller than most enemies.
                        sim.blob.scale = scale;
                        sim.step(Intent::default());
                        assert!(
                            !inside(&sim.blob, sim.enemies[0].position),
                            "{kind:?} at {speed} m/s, {angle} deg, scale {scale}: enemy inside the blob at tick {}",
                            sim.tick
                        );
                    }
                    sim.blob.gravity_scale = 1.0;
                    for _ in 0..120 {
                        sim.step(Intent::default());
                    }
                    assert_separated(&sim, &format!("{kind:?} hit at {speed} m/s, {angle} deg"));
                }
            }
        }
    }
}

#[test]
fn a_fast_enemy_never_passes_into_the_blob() {
    // Thrown or pouncing enemies can be quick too.
    for kind in kinds() {
        for speed in [15.0, 30.0, 60.0] {
            let mut sim = Sim::new(flat_floor(), v(0.0, 0.6));
            for _ in 0..60 {
                sim.step(Intent::default());
            }
            let mut enemy = Enemy::new(kind, v(-4.0, 0.0));
            enemy.position.y = enemy.radius + 0.05;
            enemy.velocity = v(speed, 0.0);
            enemy.thrown = true;
            sim.enemies.push(enemy);
            for _ in 0..(0.5 / DT) as usize {
                sim.step(Intent::default());
                assert!(
                    !inside(&sim.blob, sim.enemies[0].position),
                    "{kind:?} thrown at {speed} m/s: inside the blob at tick {}",
                    sim.tick
                );
            }
        }
    }
}

#[test]
fn a_slam_onto_an_enemy_never_ends_inside_it() {
    for kind in kinds() {
        for speed in [24.0, 32.0] {
            let mut sim = Sim::new(flat_floor(), v(0.0, 4.0));
            let mut enemy = Enemy::new(kind, v(0.0, 0.0));
            enemy.position.y = enemy.radius;
            sim.enemies.push(enemy);
            sim.blob.set_velocity(v(0.0, -speed));
            for _ in 0..(0.6 / DT) as usize {
                sim.step(Intent::default());
                assert!(
                    !inside(&sim.blob, sim.enemies[0].position),
                    "{kind:?} slammed at {speed} m/s: inside the blob at tick {}",
                    sim.tick
                );
            }
        }
    }
}

#[test]
fn a_head_on_collision_never_ends_inside() {
    // Both moving at once: the relative speed is what matters.
    for kind in kinds() {
        for speed in [15.0, 25.0] {
            let mut sim = Sim::new(flat_floor(), v(-2.0, 0.6));
            for _ in 0..30 {
                sim.step(Intent::default());
            }
            let mut enemy = Enemy::new(kind, v(2.0, 0.0));
            enemy.position.y = enemy.radius + 0.05;
            enemy.velocity = v(-speed, 0.0);
            enemy.thrown = true;
            sim.enemies.push(enemy);
            sim.blob.set_velocity(v(speed, 0.0));
            for _ in 0..(0.4 / DT) as usize {
                sim.step(Intent::default());
                assert!(
                    !inside(&sim.blob, sim.enemies[0].position),
                    "{kind:?} head-on at {speed} m/s each: inside the blob at tick {}",
                    sim.tick
                );
            }
        }
    }
}
