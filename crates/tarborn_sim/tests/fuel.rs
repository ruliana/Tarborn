//! The fuel meter: chain gains in, Motion drain out, bonus to jumps and
//! hang time. Unit tests feed synthetic gains and Motion values; the
//! scenario tests check the bonus reaches a real jump.

use glam::Vec2;
use tarborn_sim::DT;
use tarborn_sim::fuel::{Fuel, FuelBonus, FuelEvent, FuelParams};
use tarborn_sim::intent::Intent;
use tarborn_sim::motion::Motion;
use tarborn_sim::sim::Sim;
use tarborn_sim::testkit::{Room, Scenario, Verb};

fn params() -> FuelParams {
    FuelParams::built_in().clone()
}

/// The level after `ticks` ticks in `motion`, starting at `level`.
fn after(level: f32, motion: Motion, ticks: u32) -> f32 {
    let p = params();
    let mut fuel = Fuel { level };
    for _ in 0..ticks {
        fuel.step(motion, 0.0, &p, DT);
    }
    fuel.level
}

#[test]
fn thirty_seconds_in_the_air_drain_nothing() {
    let ticks = (30.0 / DT) as u32;
    for level in [0.2, 0.6, 1.0] {
        assert_eq!(after(level, Motion::Airborne, ticks), level);
    }
}

#[test]
fn rolling_drains_less_than_stopped() {
    let ticks = (1.0 / DT) as u32;
    let rolled = 0.5 - after(0.5, Motion::Rolling, ticks);
    let stopped = 0.5 - after(0.5, Motion::Stopped, ticks);
    assert!(rolled > 0.0, "rolling drains a little: {rolled}");
    assert!(stopped > rolled, "stopped {stopped} <= rolling {rolled}");
}

#[test]
fn both_drain_faster_at_higher_levels() {
    let ticks = 12;
    for motion in [Motion::Rolling, Motion::Stopped] {
        let low = 0.3 - after(0.3, motion, ticks);
        let high = 0.9 - after(0.9, motion, ticks);
        assert!(high > low, "{motion:?}: high {high} <= low {low}");
    }
}

#[test]
fn the_drain_rate_is_what_fuel_ron_says() {
    // At level 0 the leak adds nothing, so the rate is the file's, per second.
    let p = params();
    let mut fuel = Fuel { level: 0.0 };
    fuel.step(Motion::Stopped, 0.5, &p, DT);
    let before = fuel.level;
    fuel.step(Motion::Stopped, 0.0, &p, DT);
    let lost = before - fuel.level;
    let expected = p.drain.stopped * (1.0 + p.leak * before) * DT;
    assert!(
        (lost - expected).abs() < 1e-6,
        "lost {lost}, expected {expected}"
    );
}

#[test]
fn a_gain_adds_to_the_level() {
    let p = params();
    let mut fuel = Fuel { level: 0.1 };
    fuel.step(Motion::Airborne, 0.2, &p, DT);
    assert!((fuel.level - 0.3).abs() < 1e-6, "{}", fuel.level);
}

#[test]
fn the_level_stays_between_empty_and_full() {
    let p = params();
    let mut fuel = Fuel { level: 0.9 };
    fuel.step(Motion::Airborne, 5.0, &p, DT);
    assert_eq!(fuel.level, 1.0);
    let mut fuel = Fuel { level: 0.0001 };
    for _ in 0..1000 {
        fuel.step(Motion::Stopped, 0.0, &p, DT);
    }
    assert_eq!(fuel.level, 0.0);
}

#[test]
fn full_is_announced_once_per_fill() {
    let p = params();
    let mut fuel = Fuel { level: 0.95 };
    assert_eq!(fuel.step(Motion::Airborne, 0.0, &p, DT), None);
    assert_eq!(
        fuel.step(Motion::Airborne, 0.1, &p, DT),
        Some(FuelEvent::Full)
    );
    assert_eq!(fuel.step(Motion::Airborne, 0.1, &p, DT), None, "still full");
    // Drain it a little, then refill: announced again.
    for _ in 0..240 {
        fuel.step(Motion::Stopped, 0.0, &p, DT);
    }
    assert!(fuel.level < 1.0);
    assert_eq!(
        fuel.step(Motion::Airborne, 1.0, &p, DT),
        Some(FuelEvent::Full)
    );
}

#[test]
fn the_bonus_grows_with_the_level_and_is_nothing_when_empty() {
    let p = params();
    assert_eq!(p.bonus(0.0), FuelBonus::NONE);
    let mut last = p.bonus(0.0);
    for step in 1..=10 {
        let bonus = p.bonus(step as f32 / 10.0);
        assert!(bonus.hang > last.hang && bonus.jump > last.jump, "{step}");
        last = bonus;
    }
    assert_eq!(last.hang, p.hang_at_full);
    assert_eq!(last.jump, p.jump_at_full);
}

#[test]
fn the_pipeline_feeds_the_chain_gain_into_the_fuel() {
    let mut s = Scenario::new(Room::floor())
        .tar_at(Vec2::new(0.0, 3.0))
        .settle();
    // Make a plain jump a link, with no code change.
    s.sim.params.fuel.links.insert("Move.Jump".into(), 0.3);
    s.press(Verb::Expand).run(2);
    assert_eq!(s.moves().len(), 1);
    assert_eq!(s.sim.chain.len(), 1, "{:?}", s.sim.chain);
    let level = s.fuel().level;
    assert!(level > 0.0 && level <= 0.3, "{level}");
}

#[test]
fn the_chain_drops_out_of_the_sim_after_the_window() {
    let mut sim = Sim::new(tarborn_sim::Level::default(), Vec2::ZERO);
    sim.params.fuel.links.insert("Move.Jump".into(), 0.3);
    sim.chain.push(
        sim.tick,
        &[tarborn_sim::Event::Move(tarborn_sim::moves::MoveEvent {
            kind: tarborn_sim::moves::MoveKind::Jump,
            rung: tarborn_sim::ladder::Rung { index: 0, of: 2 },
            launch: tarborn_sim::moves::Launch {
                velocity: Vec2::ZERO,
                kind: tarborn_sim::moves::MoveKind::Jump,
                rung: tarborn_sim::ladder::Rung { index: 0, of: 2 },
            },
        })],
        &sim.params.fuel,
    );
    assert_eq!(sim.chain.len(), 1);
    let ticks = ((sim.params.fuel.window + 0.5) / DT) as u32;
    for _ in 0..ticks {
        sim.step(&Intent::default());
    }
    assert!(sim.chain.is_empty(), "{:?}", sim.chain);
}

fn jump_with_fuel(level: f32, params: impl Fn(&mut FuelParams)) -> (f32, u32) {
    let mut s = Scenario::new(Room::floor())
        .tar_at(Vec2::new(0.0, 3.0))
        .settle();
    params(&mut s.sim.params.fuel);
    s.sim.fuel.level = level;
    s.press(Verb::Expand).run(1);
    let mut airborne = 0;
    while airborne < 2000 && !(s.grounded() && airborne > 0) {
        s.run(1);
        airborne += 1;
    }
    (s.peak_height(), airborne)
}

#[test]
fn at_empty_a_jump_is_what_it_was_before_the_fuel_existed() {
    let (empty_peak, empty_air) = jump_with_fuel(0.0, |_| {});
    // The same world with no fuel effect at all, even at full.
    let (plain_peak, plain_air) = jump_with_fuel(1.0, |p| {
        p.hang_at_full = 1.0;
        p.jump_at_full = 1.0;
    });
    assert_eq!(empty_peak, plain_peak);
    assert_eq!(empty_air, plain_air);
}

#[test]
fn at_full_a_jump_reaches_higher_and_hangs_longer() {
    let (empty_peak, empty_air) = jump_with_fuel(0.0, |_| {});
    let (full_peak, full_air) = jump_with_fuel(1.0, |_| {});
    assert!(full_peak > empty_peak * 1.1, "{full_peak} vs {empty_peak}");
    assert!(full_air > empty_air, "{full_air} vs {empty_air} ticks");
}

#[test]
fn fuel_never_changes_the_body_size() {
    let run = |level: f32| {
        let mut s = Scenario::new(Room::floor()).tar_at(Vec2::new(0.0, 6.0));
        s.sim.fuel.level = level;
        // Early in the fall nothing has touched Tar: only fuel could differ.
        s.run(10);
        let early = s.sim.blob.area();
        s.run(230);
        (early, s)
    };
    let (empty_early, empty) = run(0.0);
    let (full_early, full) = run(1.0);
    assert!(
        (empty_early - full_early).abs() <= empty_early * 1e-3,
        "{empty_early} vs {full_early}"
    );
    assert_eq!(empty.sim.blob.rest_area(), full.sim.blob.rest_area());
    assert_eq!(empty.sim.blob.params, full.sim.blob.params);
    assert_eq!(empty.sim.form, full.sim.form);
}

/// The fuel lost over `ticks` ticks of `stick` on the floor, from `start`.
fn lost_on_floor(stick: Vec2, start: f32, ticks: u32) -> (f32, Motion) {
    let mut s = Scenario::new(Room::floor())
        .tar_at(Vec2::new(0.0, 3.0))
        .settle();
    s.sim.fuel.level = start;
    let intent = Intent {
        stick,
        ..Intent::default()
    };
    for _ in 0..ticks {
        s.sim.step(&intent);
    }
    (start - s.sim.fuel.level, s.sim.motion)
}

#[test]
fn the_real_sim_drains_fuel_when_tar_stops() {
    let (lost, motion) = lost_on_floor(Vec2::ZERO, 0.5, 120);
    assert_eq!(motion, Motion::Stopped);
    assert!(lost > 0.0, "a resting Tar lost {lost}");
}

#[test]
fn the_real_sim_drains_less_when_tar_rolls_than_when_it_stops() {
    let (stopped, _) = lost_on_floor(Vec2::ZERO, 0.5, 120);
    let (rolled, motion) = lost_on_floor(Vec2::new(1.0, 0.0), 0.5, 120);
    assert_eq!(motion, Motion::Rolling);
    assert!(rolled > 0.0, "a rolling Tar lost {rolled}");
    assert!(rolled < stopped, "rolling {rolled} >= stopped {stopped}");
}

#[test]
fn the_real_sim_drains_nothing_in_the_air() {
    let mut s = Scenario::new(Room::floor()).tar_at(Vec2::new(0.0, 40.0));
    s.sim.fuel.level = 0.5;
    s.run(60);
    assert_eq!(s.sim.motion, Motion::Airborne);
    assert_eq!(s.sim.fuel.level, 0.5);
}
