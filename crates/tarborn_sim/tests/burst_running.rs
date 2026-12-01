//! A burst works the same standing and running.

use glam::Vec2;
use tarborn_sim::{DT, Event, Intent, Level, Sim, Solid, TarModes};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn floor() -> Level {
    Level {
        solids: vec![Solid::rect(v(-300.0, -2.0), v(300.0, 0.0))],
    }
}

fn input(stick: Vec2, grip: bool, jump_pressed: bool, jump_held: bool) -> Intent {
    Intent {
        roll: stick.x,
        aim: stick,
        jump_pressed,
        jump_held,
        modes: TarModes {
            sticky: grip,
            bouncy: false,
        },
        ..Default::default()
    }
}

/// Settles, rolls at `stick` for `run` seconds, holds Grip (still rolling)
/// for `charge` seconds, presses Jump, holds it for 0.3 s, then follows the
/// blob for 2 s. Returns what happened and the highest the centre got above
/// the floor.
fn burst(stick: Vec2, run: f32, charge: f32) -> (Vec<Event>, f32) {
    let mut sim = Sim::new(floor(), v(0.0, 0.6));
    for _ in 0..(1.0 / DT) as usize {
        sim.step(Intent::default());
    }
    for _ in 0..(run / DT) as usize {
        sim.step(input(stick, false, false, false));
    }
    for _ in 0..(charge / DT) as usize {
        sim.step(input(stick, true, false, false));
    }
    let mut events = sim.step(input(stick, true, true, true));
    let mut peak = sim.blob.center().y;
    for t in 0..(2.0 / DT) as usize {
        let jump = (t as f32 * DT) < 0.3;
        events.extend(sim.step(input(stick, true, false, jump)));
        peak = peak.max(sim.blob.center().y);
    }
    (events, peak)
}

fn launched(events: &[Event]) -> bool {
    events.iter().any(|e| matches!(e, Event::Launched { .. }))
}

#[test]
fn a_standing_burst_goes_high() {
    let (events, peak) = burst(Vec2::ZERO, 0.0, 0.6);
    assert!(launched(&events));
    assert!(peak > 6.0, "{peak}");
}

/// The bug: with the stick flat (running), the burst went along the floor
/// and barely left it.
#[test]
fn a_running_burst_leaves_the_floor_whenever_it_starts() {
    for run in [0.1, 0.3, 1.0] {
        let (events, peak) = burst(v(1.0, 0.0), run, 0.6);
        assert!(launched(&events), "run {run}");
        assert!(peak > 4.0, "ran {run} s, burst only rose {peak}");
    }
}

#[test]
fn a_running_burst_keeps_its_forward_speed() {
    let mut sim = Sim::new(floor(), v(0.0, 0.6));
    let go = input(v(1.0, 0.0), false, false, false);
    for _ in 0..(1.5 / DT) as usize {
        sim.step(go);
    }
    for _ in 0..(0.3 / DT) as usize {
        sim.step(input(v(1.0, 0.0), true, false, false));
    }
    sim.step(input(v(1.0, 0.0), true, true, true));
    assert!(sim.blob.velocity().x > 5.0, "{}", sim.blob.velocity());
}
