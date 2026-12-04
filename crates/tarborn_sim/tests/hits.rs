//! One hit knocks a critter out, in the tick of contact, exactly once.

use glam::Vec2;
use tarborn_sim::critters::{Condition, Critters, Role, RoleBook, TarBody};
use tarborn_sim::event::Event;
use tarborn_sim::hazard::Hazard;
use tarborn_sim::hit::{Hit, HitOutcome, HitRule, Hitter, TarHit};
use tarborn_sim::ladder::Rung;
use tarborn_sim::moves::{Launch, MoveEvent, MoveKind};
use tarborn_sim::testkit::{Room, Scenario};
use tarborn_sim::{DT, Sim};

fn dummy() -> std::sync::Arc<Role> {
    RoleBook::built_in().get("dummy").unwrap().clone()
}

fn rule() -> HitRule {
    dummy().hit_rule.clone()
}

fn lunge() -> TarHit {
    TarHit::Move("Move.Lunge".into())
}

fn slam() -> TarHit {
    TarHit::Move("Move.Slam".into())
}

fn hit(by: Hitter) -> Hit {
    Hit { by, dir: Vec2::Y }
}

#[test]
fn every_way_tar_can_hit_knocks_the_dummy_out() {
    for means in [lunge(), slam(), TarHit::Stomp] {
        assert_eq!(
            rule().resolve(&hit(Hitter::Tar(means.clone()))),
            HitOutcome::KnockedOut,
            "{means:?}"
        );
    }
}

#[test]
fn only_hazards_kill() {
    assert_eq!(
        rule().resolve(&hit(Hitter::Hazard(Hazard::Spikes))),
        HitOutcome::Killed
    );
    assert_eq!(
        rule().resolve(&hit(Hitter::Hazard(Hazard::Water))),
        HitOutcome::Killed
    );
    for by in [
        Hitter::Tar(lunge()),
        Hitter::Tar(slam()),
        Hitter::Tar(TarHit::Stomp),
        Hitter::Enemy(1),
    ] {
        assert_ne!(
            rule().resolve(&hit(by.clone())),
            HitOutcome::Killed,
            "{by:?}"
        );
    }
}

#[test]
fn a_way_the_rule_does_not_list_is_shrugged_off() {
    let mut armoured = rule();
    armoured.by = vec!["Move.Slam".into()];
    armoured.stomp_speed = None;
    assert_eq!(
        armoured.resolve(&hit(Hitter::Tar(slam()))),
        HitOutcome::KnockedOut
    );
    assert_eq!(
        armoured.resolve(&hit(Hitter::Tar(lunge()))),
        HitOutcome::Shrugged
    );
    assert_eq!(
        armoured.resolve(&hit(Hitter::Tar(TarHit::Stomp))),
        HitOutcome::Shrugged
    );
}

// --- The stage, driven by hand ----------------------------------------------

/// One dummy at the origin: box x -0.45..0.45, y 0..1.4.
fn one_dummy() -> Critters {
    let mut c = Critters::default();
    c.spawn(&RoleBook::built_in(), "dummy", Vec2::ZERO).unwrap();
    c
}

fn tar(center: Vec2, velocity: Vec2, airborne: bool) -> TarBody {
    TarBody {
        center,
        radius: 0.5,
        velocity,
        airborne,
    }
}

/// Tar's centre 0.3 m deep into the top of the dummy.
const ON_TOP: Vec2 = Vec2::new(0.0, 1.6);
const FAR: Vec2 = Vec2::new(20.0, 20.0);

fn move_event(kind: MoveKind) -> Event {
    let rung = Rung { index: 0, of: 1 };
    Event::Move(MoveEvent {
        kind,
        rung,
        launch: Launch {
            velocity: Vec2::ZERO,
            kind,
            rung,
        },
    })
}

fn names(events: &[Event]) -> Vec<String> {
    events.iter().map(|e| e.name().0).collect()
}

fn pass_out() -> f32 {
    dummy().pass_out
}

#[test]
fn a_lunge_that_arrives_knocks_it_out_in_that_tick_with_one_event() {
    let mut c = one_dummy();
    // The lunge happens at tick 10, away from the dummy; Tar arrives at 20.
    let out = c.hit_stage(
        &tar(FAR, Vec2::ZERO, true),
        10,
        &[move_event(MoveKind::Lunge)],
    );
    assert!(out.events.is_empty());
    let out = c.hit_stage(&tar(ON_TOP, Vec2::new(0.0, -1.0), true), 20, &[]);
    assert_eq!(
        names(&out.events)
            .iter()
            .filter(|n| *n == "Critter.KnockedOut")
            .count(),
        1,
        "{:?}",
        out.events
    );
    assert_eq!(
        names(&out.events)
            .iter()
            .filter(|n| *n == "Hit.Landed")
            .count(),
        1
    );
    assert_eq!(c.enemies[0].condition, Condition::Out { left: pass_out() });
}

#[test]
fn a_slam_that_arrives_knocks_it_out() {
    let mut c = one_dummy();
    c.hit_stage(
        &tar(FAR, Vec2::ZERO, true),
        10,
        &[move_event(MoveKind::Slam)],
    );
    let out = c.hit_stage(&tar(ON_TOP, Vec2::new(0.0, -1.0), true), 15, &[]);
    assert!(
        names(&out.events).contains(&"Critter.KnockedOut".to_string()),
        "{:?}",
        out.events
    );
}

#[test]
fn a_lunge_made_long_ago_no_longer_counts() {
    let mut c = one_dummy();
    c.hit_stage(
        &tar(FAR, Vec2::ZERO, true),
        10,
        &[move_event(MoveKind::Lunge)],
    );
    // Control: the same arrival inside the window does knock it out.
    let mut control = one_dummy();
    control.hit_stage(
        &tar(FAR, Vec2::ZERO, true),
        10,
        &[move_event(MoveKind::Lunge)],
    );
    control.hit_stage(&tar(ON_TOP, Vec2::new(0.0, -1.0), true), 12, &[]);
    assert!(matches!(
        control.enemies[0].condition,
        Condition::Out { .. }
    ));
    let late = 10 + (dummy().hit_rule.move_window / DT) as u64 + 5;
    let out = c.hit_stage(&tar(ON_TOP, Vec2::new(0.0, -1.0), true), late, &[]);
    assert!(!names(&out.events).contains(&"Critter.KnockedOut".to_string()));
    assert_eq!(c.enemies[0].condition, Condition::Awake);
}

#[test]
fn arriving_fast_in_the_air_is_a_stomp_that_knocks_it_out() {
    let mut c = one_dummy();
    let fast = dummy().hit_rule.stomp_speed.unwrap() + 1.0;
    let out = c.hit_stage(&tar(ON_TOP, Vec2::new(0.0, -fast), true), 1, &[]);
    assert_eq!(
        names(&out.events)
            .iter()
            .filter(|n| *n == "Critter.KnockedOut")
            .count(),
        1,
        "{:?}",
        out.events
    );
}

#[test]
fn arriving_slowly_or_on_the_ground_is_a_bump_not_a_hit() {
    let role = dummy();
    let fast = role.hit_rule.stomp_speed.unwrap() + 1.0;
    // Slow in the air.
    let mut c = one_dummy();
    let out = c.hit_stage(&tar(ON_TOP, Vec2::new(0.0, -0.5), true), 1, &[]);
    assert!(!names(&out.events).contains(&"Critter.KnockedOut".to_string()));
    assert_eq!(c.enemies[0].condition, Condition::Awake);
    // Fast on the ground: rolling into it.
    let mut c = one_dummy();
    let beside = Vec2::new(-0.8, 0.7);
    let out = c.hit_stage(&tar(beside, Vec2::new(fast, 0.0), false), 1, &[]);
    assert_eq!(names(&out.events), ["Hit.Bumped"], "{:?}", out.events);
    assert_eq!(c.enemies[0].condition, Condition::Awake);
    // Tar is knocked away from it at the knockback speed, whatever its own
    // speed was, and the meter pays; nothing here ends the run.
    let after = Vec2::new(fast, 0.0) + out.velocity;
    assert!(after.x < 0.0, "pushed away: {after:?}");
    assert!((after.x + role.touch.knockback).abs() < 0.01, "{after:?}");
    assert_eq!(out.fuel_drain, role.touch.fuel_drain);
}

#[test]
fn the_same_critter_bumps_only_after_its_cooldown() {
    let mut c = one_dummy();
    let beside = Vec2::new(-0.8, 0.7);
    let rolling = tar(beside, Vec2::new(3.0, 0.0), false);
    let mut bumps = Vec::new();
    for tick in 1..=240 {
        let out = c.hit_stage(&rolling, tick, &[]);
        if names(&out.events).contains(&"Hit.Bumped".to_string()) {
            bumps.push(tick);
        }
    }
    let gap = (dummy().touch.cooldown / DT).round() as u64;
    assert!(bumps.len() >= 3, "{bumps:?}");
    for pair in bumps.windows(2) {
        assert!(pair[1] - pair[0] >= gap, "{bumps:?}");
    }
}

#[test]
fn a_hit_on_an_out_critter_does_nothing_and_does_not_restart_its_clock() {
    let mut c = one_dummy();
    let fast = Vec2::new(0.0, -10.0);
    c.hit_stage(&tar(ON_TOP, fast, true), 1, &[]);
    assert!(
        matches!(c.enemies[0].condition, Condition::Out { .. }),
        "first hit lands"
    );
    c.enemies[0].condition = Condition::Out { left: 2.0 };
    let out = c.hit_stage(&tar(ON_TOP, fast, true), 2, &[move_event(MoveKind::Slam)]);
    for event in names(&out.events) {
        assert!(
            !event.starts_with("Critter.") && event != "Hit.Landed",
            "an out critter answered: {event}"
        );
    }
    assert_eq!(c.enemies[0].condition, Condition::Out { left: 2.0 });
}

#[test]
fn only_the_critter_touched_is_hit() {
    let mut c = one_dummy();
    c.spawn(&RoleBook::built_in(), "dummy", Vec2::new(10.0, 0.0))
        .unwrap();
    c.hit_stage(&tar(ON_TOP, Vec2::new(0.0, -10.0), true), 1, &[]);
    assert!(matches!(c.enemies[0].condition, Condition::Out { .. }));
    assert_eq!(c.enemies[1].condition, Condition::Awake);
}

// --- Through the whole simulation ---------------------------------------------

/// A dummy that stands still, so a drop lands where it is expected to.
fn stander() -> Role {
    let mut role = (*dummy()).clone();
    role.name = "stander".into();
    let tarborn_sim::critters::Locomotion::Walk {
        wall_probe,
        ledge_probe,
        ..
    } = role.locomotion;
    role.locomotion = tarborn_sim::critters::Locomotion::Walk {
        speed: 0.0,
        wall_probe,
        ledge_probe,
    };
    role
}

fn with_stander(tar_at: Vec2) -> Scenario {
    let mut s = Scenario::new(Room::floor()).tar_at(tar_at);
    s.sim.params.roles.insert(stander());
    s.sim
        .critters
        .spawn(&s.sim.params.roles, "stander", Vec2::ZERO)
        .unwrap();
    s
}

fn overlapping(sim: &Sim) -> bool {
    let radius = sim.blob.params.radius * sim.blob.scale;
    sim.critters.enemies[0]
        .contact(sim.blob.center(), radius)
        .is_some()
}

#[test]
fn a_bounce_knocks_it_out_in_the_tick_tar_arrives_exactly_once() {
    let mut s = with_stander(Vec2::new(0.0, 6.0));
    let mut knocked_tick = None;
    for _ in 0..360 {
        s.run(1);
        let tick = s.sim.tick;
        let knocked = s
            .log
            .iter()
            .any(|(t, e)| *t == tick && e.name().0 == "Critter.KnockedOut");
        if knocked && knocked_tick.is_none() {
            knocked_tick = Some(tick);
        }
        assert!(
            knocked_tick.is_some() || !overlapping(&s.sim),
            "Tar sank into an awake critter at tick {tick} without a hit"
        );
    }
    assert!(knocked_tick.is_some(), "never knocked out: {:?}", s.log);
    let n = |name: &str| s.log.iter().filter(|(_, e)| e.name().0 == name).count();
    assert_eq!(n("Critter.KnockedOut"), 1);
    assert_eq!(n("Hit.Landed"), 1);
}
