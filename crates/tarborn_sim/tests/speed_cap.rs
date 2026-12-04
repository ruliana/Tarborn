//! The speed cap: Tar's terminal speed is the fastest a point can move
//! without a step carrying it through the thinnest solid, less a margin.
//! Nothing Tar does can pass it, and at it nothing can tunnel.

use glam::Vec2;
use tarborn_sim::intent::{Button, Intent};
use tarborn_sim::{DT, Level, Sim, Solid};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// A slab as thin as the world allows, with Tar a little way off.
fn slab_world() -> (Sim, f32, f32) {
    let slab_x = 4.0;
    let sim = Sim::new(
        Level {
            solids: vec![Solid::rect(v(slab_x, -40.0), v(slab_x + 0.5, 40.0))],
            ..Level::default()
        },
        v(0.0, 0.0),
    );
    let thick = sim.blob.params.min_solid_thickness;
    (sim, slab_x, thick)
}

/// Fires Tar at the slab at `speed` along `angle`, starting `phase` metres
/// along (a different phase of the step each time); true when any point of
/// Tar ends up past the slab.
fn tunnels(cap_lifted: bool, speed: f32, angle: f32, phase: f32) -> bool {
    let (mut sim, slab_x, thick) = slab_world();
    if cap_lifted {
        // Measure the physics, not the limiter.
        sim.blob.params.min_solid_thickness = 1000.0;
    }
    sim.blob.shift(v(phase, 0.0), &sim.level);
    sim.blob.set_velocity(Vec2::from_angle(angle) * speed);
    for _ in 0..120 {
        sim.step(&Intent::default());
        if sim.blob.positions.iter().any(|p| p.x > slab_x + thick) {
            return true;
        }
    }
    false
}

fn sweep(cap_lifted: bool, speed: f32) -> bool {
    (0..25).any(|k| {
        [0.0, 0.3, 0.6, 1.0, -0.4]
            .into_iter()
            .any(|angle| tunnels(cap_lifted, speed, angle, 0.01 * k as f32))
    })
}

#[test]
fn terminal_speed_sits_the_margin_under_the_safe_speed() {
    let (sim, _, _) = slab_world();
    let b = &sim.blob;
    let expected = b.max_safe_speed() * (1.0 - b.params.terminal_margin);
    assert!((b.terminal_speed() - expected).abs() < 1e-3);
    assert!(b.params.terminal_margin >= 0.2, "at least 20% under");
    // A step at the safe speed is no further than half the slab plus the
    // point's radius.
    let step = b.max_safe_speed() * DT;
    assert!((step - (b.params.min_solid_thickness * 0.5 + b.params.point_radius)).abs() < 1e-4);
}

#[test]
fn the_safe_speed_really_is_safe_with_the_physics_left_alone() {
    // Even with the cap lifted, Tar at the safe speed (and well past it)
    // never gets through the thinnest slab.
    let (sim, _, _) = slab_world();
    let safe = sim.blob.max_safe_speed();
    assert!(!sweep(true, safe), "tunnelled at the safe speed {safe}");
    assert!(!sweep(true, safe * 1.1), "no room left over the safe speed");
}

#[test]
fn a_huge_launch_is_held_to_terminal_speed_and_never_tunnels() {
    let (sim, _, _) = slab_world();
    let terminal = sim.blob.terminal_speed();
    for speed in [terminal, terminal * 2.0, 500.0] {
        assert!(!sweep(false, speed), "tunnelled when launched at {speed}");
    }
}

#[test]
fn no_point_ever_moves_faster_than_terminal_speed() {
    // A pinball chain, slammed against walls and floor, with launches on
    // top: every point of the body stays at or under terminal speed.
    let mut sim = Sim::new(
        Level {
            solids: vec![
                Solid::rect(v(-60.0, -2.0), v(60.0, 0.0)),
                Solid::rect(v(-3.0, 0.0), v(-2.5, 60.0)),
                Solid::rect(v(2.5, 0.0), v(3.0, 60.0)),
            ],
            ..Level::default()
        },
        v(0.0, 8.0),
    );
    let terminal = sim.blob.terminal_speed();
    let held = Intent {
        expand: Button::hold(),
        stick: v(1.0, 0.0),
        ..Default::default()
    };
    let mut fastest = 0.0_f32;
    for i in 0..4000 {
        sim.step(&held);
        if i % 400 == 0 {
            sim.blob.launch(v(300.0, 300.0));
        }
        for vel in &sim.blob.velocities {
            fastest = fastest.max(vel.length());
        }
    }
    assert!(fastest <= terminal + 1e-3, "{fastest} over {terminal}");
    assert!(
        fastest > terminal * 0.9,
        "the test never got near the cap: {fastest}"
    );
}
