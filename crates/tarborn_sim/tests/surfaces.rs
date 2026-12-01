//! Slippery and bouncy surfaces: what each kind does to the blob.

use glam::Vec2;
use tarborn_sim::{DT, Event, Intent, Level, Sim, Solid, SurfaceKind};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn run(sim: &mut Sim, intent: Intent, seconds: f32) -> Vec<Event> {
    (0..(seconds / DT).round() as usize)
        .flat_map(|_| sim.step(intent))
        .collect()
}

fn push(roll: f32) -> Intent {
    Intent {
        roll,
        ..Default::default()
    }
}

fn grip(roll: f32) -> Intent {
    Intent {
        roll,
        modes: tarborn_sim::TarModes {
            sticky: true,
            bouncy: false,
        },
        ..Default::default()
    }
}

/// A long floor of one kind of surface.
fn floor_of(kind: SurfaceKind) -> Level {
    Level {
        solids: vec![
            Solid::rect(v(-200.0, -2.0), v(200.0, 0.0)),
            Solid::rect(v(-200.0, 0.0), v(200.0, 0.1)).with_surface(kind),
        ],
    }
}

/// Gets the blob moving along the floor, lets go of the stick, and reports
/// how far it drifts in the next second.
fn drift_after_letting_go(kind: SurfaceKind) -> f32 {
    let mut sim = Sim::new(floor_of(kind), v(0.0, 0.7));
    run(&mut sim, Intent::default(), 1.0);
    sim.blob.set_velocity(v(8.0, 0.0));
    let at = sim.blob.center().x;
    run(&mut sim, Intent::default(), 1.0);
    sim.blob.center().x - at
}

#[test]
fn tar_stops_where_the_stick_lets_go_on_plain_ground_but_not_on_oil() {
    let plain = drift_after_letting_go(SurfaceKind::Plain);
    let oil = drift_after_letting_go(SurfaceKind::Slippery);
    assert!(plain < 2.0, "drifted {plain} on plain ground");
    assert!(oil > 5.0, "drifted only {oil} on oil");
}

#[test]
fn oil_gives_no_push_from_standing() {
    let mut sim = Sim::new(floor_of(SurfaceKind::Slippery), v(0.0, 0.7));
    run(&mut sim, Intent::default(), 1.0);
    let at = sim.blob.center().x;
    run(&mut sim, push(1.0), 1.0);
    let moved = sim.blob.center().x - at;
    assert!(moved < 1.0, "pushed {moved} m along oil from standing");
}

#[test]
fn nothing_grips_oil_on_a_wall() {
    let wall = |kind| Level {
        solids: vec![
            Solid::rect(v(-200.0, -2.0), v(200.0, 0.0)),
            Solid::rect(v(2.0, 0.0), v(2.2, 40.0)).with_surface(kind),
        ],
    };
    let hang = |kind| {
        let mut sim = Sim::new(wall(kind), v(1.4, 6.0));
        run(&mut sim, grip(1.0), 1.5);
        sim.blob.center().y
    };
    assert!(hang(SurfaceKind::Plain) > 4.0, "plain wall didn't hold");
    assert!(hang(SurfaceKind::Slippery) < 1.5, "oil wall held Tar");
}

#[test]
fn a_cushion_throws_the_blob_back_and_never_lets_it_rest() {
    let mut sim = Sim::new(floor_of(SurfaceKind::Bouncy), v(0.0, 0.7));
    let launch = sim.blob.params.surfaces.bouncy.spring_speed;
    let mut best = 0.0f32;
    let mut bounces = 0;
    for _ in 0..(4.0 / DT) as usize {
        let events = sim.step(Intent::default());
        bounces += events
            .iter()
            .filter(|e| matches!(e, Event::Bounced { .. }))
            .count();
        best = best.max(sim.blob.velocity().y);
    }
    assert!(bounces >= 3, "bounced only {bounces} times in 4 s");
    assert!(best > launch * 0.9, "left at only {best} m/s");
}

#[test]
fn a_cushion_cannot_be_gripped() {
    let mut sim = Sim::new(floor_of(SurfaceKind::Bouncy), v(0.0, 0.7));
    run(&mut sim, grip(0.0), 2.0);
    let held = sim.blob.contacts.iter().flatten().count();
    assert!(
        held < sim.blob.positions.len() / 2,
        "{held} points on the cushion while gripping"
    );
}
