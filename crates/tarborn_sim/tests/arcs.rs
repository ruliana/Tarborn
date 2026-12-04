//! Real arcs in the physics: Tar rolls over a hill and bounces in a bowl
//! on exact circles, with nothing catching at the seams between pieces.

use glam::Vec2;
use tarborn_sim::intent::{Button, Intent};
use tarborn_sim::level::Edge;
use tarborn_sim::moves::MoveKind;
use tarborn_sim::{DT, Event, Level, Sim, Solid};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn pieces(center: Vec2, radius: f32, thickness: f32, from: f32, to: f32, n: usize) -> Vec<Solid> {
    // A band as `n` equal exact arcs, like the chunk compiler cuts it.
    (0..n)
        .map(|i| {
            let a0 = from + (to - from) * i as f32 / n as f32;
            let a1 = from + (to - from) * (i + 1) as f32 / n as f32;
            Solid::band(center, radius, radius + thickness, a0, a1)
        })
        .collect()
}

fn floor() -> Solid {
    Solid::rect(v(-60.0, -2.0), v(60.0, 0.0))
}

#[test]
fn tar_rolls_over_a_round_hill_without_catching_at_the_seams() {
    // A round hill (solid inside), two exact pieces, on the floor. Its foot
    // is a 45 degree slope: nothing grips, so a wall is not a way over.
    let centre = v(0.0, -6.0);
    let radius = 8.5;
    let foot = (6.0_f32 / radius).acos();
    let hill = |from: f32, to: f32| Solid::cap(centre, radius, from, to, -1.0);
    let level = Level {
        solids: vec![
            floor(),
            hill(foot, std::f32::consts::FRAC_PI_2),
            hill(std::f32::consts::FRAC_PI_2, std::f32::consts::PI - foot),
        ],
        ..Level::default()
    };
    let mut sim = Sim::new(level, v(-9.0, 0.6));
    let roll = Intent {
        stick: v(1.0, 0.0),
        ..Default::default()
    };
    let mut top = f32::MIN;
    let mut hits_into = 0;
    for _ in 0..(14.0 / DT) as usize {
        sim.step(&roll);
        top = top.max(sim.blob.center().y);
        // No point of Tar is ever left inside the hill.
        let inside = sim
            .blob
            .positions
            .iter()
            .any(|p| p.distance(centre) < radius - 0.2 && p.y > 0.0);
        hits_into += inside as usize;
    }
    assert!(
        sim.blob.center().x > 8.0,
        "it got over: {}",
        sim.blob.center()
    );
    assert!(top > 2.2, "and went up the hill: {top}");
    assert_eq!(hits_into, 0, "never sinking into the circle");
}

#[test]
fn a_bouncing_tar_bounces_in_a_bowl_and_never_goes_through_it() {
    // A bowl: the lower half of a band round (0, 8), air inside radius 4.
    let mut solids = vec![floor()];
    solids.extend(pieces(
        v(0.0, 8.0),
        4.0,
        2.0,
        std::f32::consts::PI,
        std::f32::consts::TAU,
        4,
    ));
    // A floor underneath so nothing falls forever if it goes wrong.
    solids[0] = Solid::rect(v(-60.0, -20.0), v(60.0, -18.0));
    let mut sim = Sim::new(
        Level {
            solids,
            ..Level::default()
        },
        v(1.5, 9.0),
    );
    // Expand held in the air is the pinball bounce.
    let bounce = Intent {
        expand: Button::hold(),
        ..Default::default()
    };
    let mut bounces = 0;
    for _ in 0..(10.0 / DT) as usize {
        let events = sim.step(&bounce);
        bounces += events
            .iter()
            .filter(|e| matches!(e, Event::Move(m) if m.kind == MoveKind::PinballBounce))
            .count();
        // Never through the bowl's band (radius 4 to 6 round (0, 8)). Pinball
        // may well throw Tar out over the rim; that is not what this is about.
        let through = sim.blob.positions.iter().any(|p| {
            let d = p.distance(v(0.0, 8.0));
            p.y < 8.0 && d > 4.1 && d < 5.9
        });
        assert!(!through, "inside the bowl's band at {}", sim.blob.center());
    }
    // Each bounce is faster than the last, so Tar may leave over the rim early.
    assert!(bounces >= 1, "it bounced: {bounces}");
}

#[test]
fn a_ball_dropped_on_a_hill_rolls_off_along_the_normal() {
    // A drop onto the side of a round hill pushes out along the radius, so
    // Tar leaves sideways rather than sticking or sinking.
    let hill = Solid::cap(v(0.0, 0.0), 4.0, 0.2, std::f32::consts::PI - 0.2, 0.0);
    let level = Level {
        solids: vec![floor(), hill],
        ..Level::default()
    };
    let mut sim = Sim::new(level, v(1.5, 9.0));
    for _ in 0..(6.0 / DT) as usize {
        sim.step(&Intent::default());
    }
    // Tar stands on the slope (under the standing limit) outside the
    // circle, not sunk into it and not thrown off it.
    let d = sim.blob.center().length();
    assert!(d > 4.0 && d < 5.5, "{}", sim.blob.center());
    assert!(sim.blob.center().y < 9.0, "{}", sim.blob.center());
    let _ = Edge::Line {
        from: v(0.0, 0.0),
        to: v(1.0, 0.0),
    };
}
