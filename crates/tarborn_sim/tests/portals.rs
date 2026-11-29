//! Enemies only come back out of portals, and a portal always telegraphs
//! before it spits one out.

use glam::Vec2;
use tarborn_sim::{
    DT, Enemy, EnemyKind, Event, Intent, Level, Portal, PortalParams, PortalPhase, Sim, Solid,
};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn flat_floor() -> Level {
    Level {
        solids: vec![Solid::rect(v(-100.0, -2.0), v(100.0, 0.0))],
    }
}

fn ticks(seconds: f32) -> usize {
    (seconds / DT).round() as usize
}

fn run(sim: &mut Sim, seconds: f32) -> Vec<(u64, Event)> {
    let mut out = Vec::new();
    for _ in 0..ticks(seconds) {
        let events = sim.step(Intent::default());
        out.extend(events.into_iter().map(|e| (sim.tick, e)));
    }
    out
}

/// A sim with the blob far to the left and a grub portal on the right.
fn with_portal(params: PortalParams) -> Sim {
    let mut sim = Sim::new(flat_floor(), v(-8.0, 0.6));
    sim.portals = vec![Portal::new(EnemyKind::Grub, v(5.0, 0.6), Vec2::Y, params)];
    sim
}

#[test]
fn a_portal_telegraphs_then_spits_its_enemy() {
    let params = PortalParams::default();
    let mut sim = with_portal(params.clone());
    let events = run(&mut sim, params.telegraph + 0.2);
    let spat: Vec<u64> = events
        .iter()
        .filter(|(_, e)| matches!(e, Event::PortalSpat { .. }))
        .map(|(t, _)| *t)
        .collect();
    assert_eq!(spat.len(), 1, "spits exactly one grub");
    let expected = ticks(params.telegraph) as i64;
    assert!(
        (spat[0] as i64 - expected).abs() <= 1,
        "spat at tick {}, not after the {expected}-tick telegraph",
        spat[0]
    );
    assert_eq!(sim.enemies.len(), 1);
    assert_eq!(sim.enemies[0].kind, EnemyKind::Grub);
    assert!(sim.enemies[0].alive());
}

#[test]
fn a_dead_enemy_comes_back_only_after_a_visible_telegraph() {
    let params = PortalParams::default();
    let mut sim = with_portal(params.clone());
    run(&mut sim, params.telegraph + 0.2);
    sim.enemies[0].health = 0.0;
    sim.enemies[0].dead = true;
    let events = run(&mut sim, params.delay + params.telegraph + 0.2);
    let opening = events
        .iter()
        .find(|(_, e)| matches!(e, Event::PortalOpening { .. }))
        .map(|(t, _)| *t)
        .expect("telegraphs");
    let spat = events
        .iter()
        .find(|(_, e)| matches!(e, Event::PortalSpat { .. }))
        .map(|(t, _)| *t)
        .expect("spits again");
    let warned = (spat - opening) as f32 * DT;
    assert!(
        warned >= params.telegraph - DT,
        "only {warned:.2} s of warning"
    );
    assert!(sim.enemies[0].alive());
    assert_eq!(sim.enemies.len(), 1, "the new enemy reuses the old slot");
}

#[test]
fn a_portal_never_spits_into_the_blob() {
    let params = PortalParams::default();
    let mut sim = Sim::new(flat_floor(), v(5.0, 0.6));
    sim.portals = vec![Portal::new(
        EnemyKind::Brute,
        v(5.0, 0.9),
        Vec2::Y,
        params.clone(),
    )];
    run(&mut sim, params.telegraph + 1.0);
    assert!(
        sim.enemies.is_empty(),
        "spat while the blob sat on the mouth"
    );
    assert_eq!(sim.portals[0].phase, PortalPhase::Telegraph(0.0));
    assert_eq!(sim.portals[0].charge(), 1.0, "keeps telegraphing");
    // Step away and it spits.
    sim.blob.set_velocity(v(-12.0, 0.0));
    for _ in 0..ticks(1.5) {
        sim.step(Intent {
            roll: -1.0,
            ..Default::default()
        });
    }
    assert_eq!(sim.enemies.len(), 1);
    assert!(!sim.blob.contains(sim.enemies[0].position));
}

#[test]
fn the_training_room_brings_enemies_back_through_portals() {
    let mut sim = Sim::training_room(v(0.0, 2.0));
    let count = sim.enemies.len();
    assert_eq!(sim.portals.len(), count);
    let dummy = sim
        .enemies
        .iter()
        .position(|e| e.kind == EnemyKind::Dummy)
        .unwrap();
    sim.enemies[dummy].dead = true;
    let params = &sim.portals[dummy].params;
    let wait = params.delay + params.telegraph + 0.2;
    run(&mut sim, wait);
    assert!(sim.enemies[dummy].alive());
    assert_eq!(sim.enemies.len(), count);
}

#[test]
fn an_enemy_without_a_portal_never_comes_back() {
    let mut sim = Sim::new(flat_floor(), v(-8.0, 0.6));
    sim.enemies.push(Enemy::dummy(v(5.0, 0.6)));
    sim.enemies[0].dead = true;
    run(&mut sim, 20.0);
    assert!(!sim.enemies[0].alive());
}

#[test]
fn a_portal_never_replaces_a_living_enemy() {
    let params = PortalParams::default();
    let mut sim = Sim::new(flat_floor(), v(-8.0, 0.6));
    sim.enemies.push(Enemy::grub(v(5.0, 0.35)));
    let mut portal = Portal::keeping(0, &sim.enemies[0], v(5.0, 0.6), Vec2::Y, params.clone());
    // Even if it was told to telegraph, a living child stays.
    portal.phase = PortalPhase::Telegraph(0.0);
    sim.portals = vec![portal];
    sim.enemies[0].health = 3.0;
    let events = run(&mut sim, params.telegraph + 0.5);
    assert!(
        !events
            .iter()
            .any(|(_, e)| matches!(e, Event::PortalSpat { .. }))
    );
    assert_eq!(sim.enemies[0].health, 3.0);
}
