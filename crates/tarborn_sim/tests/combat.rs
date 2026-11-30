//! Behavioural tests for hitting things and getting hurt.

use glam::Vec2;
use tarborn_sim::{
    Attacker, DT, Enemy, Event, HitKind, Intent, Level, Sim, Solid, State, TarModes,
};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn ticks(seconds: f32) -> usize {
    (seconds / DT).round() as usize
}

fn run(sim: &mut Sim, intent: Intent, seconds: f32) -> Vec<Event> {
    (0..ticks(seconds)).flat_map(|_| sim.step(intent)).collect()
}

fn hits(events: &[Event]) -> Vec<HitKind> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Hit {
                by: Attacker::Player,
                kind,
                ..
            } => Some(*kind),
            _ => None,
        })
        .collect()
}

const BOUNCY: TarModes = TarModes {
    sticky: false,
    bouncy: true,
};

fn flat_floor() -> Level {
    Level {
        solids: vec![Solid::rect(v(-100.0, -2.0), v(100.0, 0.0))],
    }
}

/// The blob settled on a floor with a dummy `gap` metres to its right.
fn facing_dummy(gap: f32) -> Sim {
    let mut sim = Sim::new(flat_floor(), v(0.0, 0.6));
    sim.enemies.push(Enemy::dummy(v(0.5 + 0.6 + gap, 0.6)));
    run(&mut sim, Intent::default(), 1.0);
    sim
}

fn lunge(aim: Vec2) -> Intent {
    Intent {
        aim,
        lunge_pressed: true,
        ..Default::default()
    }
}

#[test]
fn lunge_into_a_dummy_hits_it_once() {
    let mut sim = facing_dummy(1.0);
    let mut events = sim.step(lunge(v(1.0, 0.0)));
    events.extend(run(&mut sim, Intent::default(), 0.5));
    assert_eq!(hits(&events), vec![HitKind::Lunge]);
    let dummy = &sim.enemies[0];
    assert_eq!(dummy.health, dummy.max_health - sim.combat.lunge_damage);
}

#[test]
fn a_hit_knocks_the_dummy_away() {
    let mut sim = facing_dummy(1.0);
    let start = sim.enemies[0].position.x;
    sim.step(lunge(v(1.0, 0.0)));
    run(&mut sim, Intent::default(), 0.5);
    assert!(sim.enemies[0].position.x > start + 0.5);
}

#[test]
fn hitting_refreshes_the_air_lunge() {
    // In the air, next to a dummy standing on a narrow post.
    let level = Level {
        solids: vec![
            Solid::rect(v(-100.0, -102.0), v(100.0, -100.0)),
            Solid::rect(v(2.3, -10.0), v(2.7, -0.6)),
        ],
    };
    let mut sim = Sim::new(level, v(0.0, 0.0));
    sim.enemies.push(Enemy::dummy(v(2.5, 0.0)));
    let mut events = sim.step(lunge(v(1.0, 0.0)));
    events.extend(run(&mut sim, Intent::default(), 0.3));
    assert_eq!(hits(&events), vec![HitKind::Lunge], "first lunge missed");
    assert!(sim.blob.touching_count() == 0, "landed already");
    let second = sim.step(lunge(v(-1.0, 0.0)));
    assert!(
        second.iter().any(|e| matches!(e, Event::Lunged { .. })),
        "no second air lunge: {second:?}"
    );
}

#[test]
fn rolling_gently_into_a_dummy_does_not_hurt_it() {
    let mut sim = facing_dummy(0.5);
    let events = run(
        &mut sim,
        Intent {
            roll: 1.0,
            ..Default::default()
        },
        1.0,
    );
    assert!(hits(&events).is_empty(), "{events:?}");
}

/// Running into an enemy doesn't hurt it, from any run-up, in any mode.
#[test]
fn rolling_into_a_dummy_from_any_run_up_does_not_hurt_it() {
    for modes in [TarModes::default(), BOUNCY] {
        for gap in [0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 10.0, 25.0] {
            let mut sim = facing_dummy(gap);
            let mut events = Vec::new();
            let mut closest = f32::INFINITY;
            for _ in 0..ticks(6.0) {
                events.extend(sim.step(Intent {
                    roll: 1.0,
                    modes,
                    ..Default::default()
                }));
                closest = closest.min(sim.blob.center().distance(sim.enemies[0].position));
            }
            assert!(
                closest < 1.3,
                "{modes:?} gap={gap}: never reached the dummy"
            );
            // Running hurts nothing. A bouncy blob that hops onto the dummy
            // and lands on top of it has pogoed, which is a move, not a run.
            let hurt: Vec<_> = hits(&events)
                .into_iter()
                .filter(|k| *k != HitKind::Pogo)
                .collect();
            assert!(hurt.is_empty(), "{modes:?} gap={gap}: {events:?}");
        }
    }
}

#[test]
fn sliding_into_a_dummy_fast_hurts_it() {
    let mut sim = facing_dummy(1.5);
    sim.blob.set_velocity(v(18.0, 0.0));
    let events = run(
        &mut sim,
        Intent {
            modes: BOUNCY,
            ..Default::default()
        },
        0.3,
    );
    assert_eq!(
        hits(&events),
        vec![HitKind::Impact],
        "{events:?} v={}",
        sim.blob.velocity()
    );
}

#[test]
fn lunge_aim_assist_finds_a_dummy_slightly_off_line() {
    let mut sim = Sim::new(flat_floor(), v(0.0, 0.6));
    sim.enemies.push(Enemy::dummy(v(3.0, 2.0)));
    run(&mut sim, Intent::default(), 0.3);
    // The dummy is about 25° above straight ahead and still falling.
    let mut events = sim.step(lunge(v(1.0, 0.0)));
    events.extend(run(&mut sim, Intent::default(), 0.3));
    assert!(hits(&events).contains(&HitKind::Lunge), "{events:?}");
}

#[test]
fn slam_shockwave_hits_nearby_enemies_without_touching_them() {
    let mut sim = Sim::new(flat_floor(), v(0.0, 4.0));
    sim.enemies.push(Enemy::dummy(v(2.0, 0.6)));
    run(&mut sim, Intent::default(), 0.1);
    let mut events = sim.step(lunge(v(0.0, -1.0)));
    events.extend(run(&mut sim, Intent::default(), 0.6));
    assert_eq!(hits(&events), vec![HitKind::Shockwave]);
}

#[test]
fn slam_onto_an_enemy_bounces_the_player_up() {
    let mut sim = Sim::new(flat_floor(), v(0.0, 4.0));
    sim.enemies.push(Enemy::dummy(v(0.0, 0.6)));
    run(&mut sim, Intent::default(), 0.1);
    let mut events = sim.step(lunge(v(0.0, -1.0)));
    let mut rose = false;
    for _ in 0..ticks(0.6) {
        events.extend(sim.step(Intent::default()));
        rose |= hits(&events).contains(&HitKind::Slam) && sim.blob.velocity().y > 8.0;
    }
    assert!(hits(&events).contains(&HitKind::Slam), "{events:?}");
    assert!(rose, "did not bounce off the enemy");
}

#[test]
fn bouncy_landing_on_an_enemy_pogos() {
    let mut sim = Sim::new(flat_floor(), v(0.0, 4.0));
    sim.enemies.push(Enemy::dummy(v(0.0, 0.6)));
    let events = run(
        &mut sim,
        Intent {
            modes: BOUNCY,
            ..Default::default()
        },
        1.0,
    );
    assert!(hits(&events).contains(&HitKind::Pogo), "{events:?}");
}

#[test]
fn hits_freeze_the_world_briefly_without_losing_input() {
    let mut sim = facing_dummy(1.0);
    sim.step(lunge(v(1.0, 0.0)));
    while !sim.in_hitstop() {
        sim.step(Intent::default());
    }
    let frozen = sim.blob.positions.clone();
    // Jump pressed during hitstop.
    sim.step(Intent {
        jump_pressed: true,
        jump_held: true,
        ..Default::default()
    });
    assert_eq!(sim.blob.positions, frozen, "moved during hitstop");
    let mut jumped = false;
    for _ in 0..ticks(0.2) {
        jumped |= sim
            .step(Intent {
                jump_held: true,
                ..Default::default()
            })
            .iter()
            .any(|e| matches!(e, Event::Jumped { .. }));
    }
    assert!(jumped, "the jump pressed during hitstop was lost");
}

#[test]
fn passing_out_drops_tar_that_heals() {
    let mut sim = facing_dummy(1.0);
    sim.enemies[0].health = 10.0;
    sim.health = sim.max_health - 1;
    let mut events = sim.step(lunge(v(1.0, 0.0)));
    events.extend(run(&mut sim, Intent::default(), 0.3));
    assert!(events.iter().any(|e| matches!(e, Event::PassedOut { .. })));
    assert_eq!(sim.pickups.len(), 1);
    // Roll over to the drop.
    let events = run(
        &mut sim,
        Intent {
            roll: 1.0,
            ..Default::default()
        },
        1.5,
    );
    assert!(
        events.iter().any(|e| matches!(e, Event::Healed { .. })),
        "never picked it up"
    );
    assert_eq!(sim.health, sim.max_health);
}

#[test]
fn health_running_out_passes_out_and_never_kills() {
    let mut sim = facing_dummy(1.0);
    sim.enemies[0].health = 1.0;
    sim.step(lunge(v(1.0, 0.0)));
    run(&mut sim, Intent::default(), 0.3);
    let e = &sim.enemies[0];
    assert!(e.alive() && !e.awake(), "should lie there passed out");
    assert_eq!(e.state, State::Prone);
    // It stays where it is, solid, for the whole time and then wakes.
    let out = sim.enemy_params.pass_out_time;
    run(&mut sim, Intent::default(), out - 1.0);
    assert!(sim.enemies[0].alive() && !sim.enemies[0].awake());
    let events = run(&mut sim, Intent::default(), 1.5);
    assert!(sim.enemies[0].awake(), "never woke up");
    assert!(events.iter().any(|e| matches!(e, Event::WokeUp { .. })));
    let full = sim.enemies[0].max_health * sim.enemy_params.wake_health;
    assert_eq!(sim.enemies[0].health, full);
}

#[test]
fn a_body_that_is_out_cannot_be_hurt_or_pay_twice() {
    let mut sim = facing_dummy(1.0);
    sim.enemies[0].health = 1.0;
    sim.step(lunge(v(1.0, 0.0)));
    run(&mut sim, Intent::default(), 0.3);
    assert_eq!(sim.pickups.len(), 1);
    let health = sim.enemies[0].health;
    sim.enemies[0].out = 0.0;
    sim.enemies[0].health = 1.0;
    sim.enemies[0].hit_cooldown = 0.0;
    // Woken and knocked out again: no second drop.
    sim.step(lunge(v(1.0, 0.0)));
    run(&mut sim, Intent::default(), 0.3);
    assert_eq!(health, 0.0);
    assert_eq!(sim.pickups.len(), 1);
}

#[test]
fn only_hazards_kill_enemies_and_bodies_too() {
    let mut sim = Sim::new(flat_floor(), v(-6.0, 0.6));
    sim.hazards.push(Solid::rect(v(4.0, 0.0), v(6.0, 0.3)));
    sim.enemies.push(Enemy::dummy(v(5.0, 0.9)));
    let mut passed = Enemy::dummy(v(5.0, 0.9));
    passed.pass_out(&sim.enemy_params);
    sim.enemies.push(passed);
    sim.enemies.push(Enemy::dummy(v(0.0, 0.9)));
    let events = run(&mut sim, Intent::default(), 0.5);
    let killed = events
        .iter()
        .filter(|e| matches!(e, Event::Killed { .. }))
        .count();
    assert_eq!(killed, 2, "awake and out both die in spikes");
    assert!(!sim.enemies[0].alive() && !sim.enemies[1].alive());
    assert!(sim.enemies[2].alive());
}

fn on_spikes() -> Sim {
    let mut sim = Sim::new(flat_floor(), v(0.0, 0.6));
    sim.hazards.push(Solid::rect(v(-1.0, 0.0), v(1.0, 0.3)));
    sim
}

#[test]
fn spikes_hurt_once_then_grant_invulnerability() {
    let mut sim = on_spikes();
    let events = run(&mut sim, Intent::default(), 0.5);
    let hurts = events
        .iter()
        .filter(|e| matches!(e, Event::PlayerHurt { .. }))
        .count();
    assert_eq!(hurts, 1);
    assert_eq!(
        sim.health, sim.max_health,
        "a hit stuns, it never costs health"
    );
    assert!(sim.stunned());
    assert!(sim.player_invulnerable());
}

#[test]
fn lunging_into_spikes_stuns() {
    // An attack's invulnerability guards against enemies, not the level.
    let mut sim = Sim::new(flat_floor(), v(-3.0, 0.6));
    run(&mut sim, Intent::default(), 1.0);
    sim.hazards.push(Solid::rect(v(-1.0, 0.0), v(-0.5, 0.3)));
    let mut events = sim.step(lunge(v(1.0, 0.0)));
    events.extend(run(&mut sim, Intent::default(), 0.15));
    assert!(
        events.iter().any(|e| matches!(e, Event::PlayerHurt { .. })),
        "{events:?}"
    );
    assert!(sim.stunned());
}

#[test]
fn tar_never_dies_it_is_stunned_then_protected_after_waking() {
    let mut sim = Sim::new(flat_floor(), v(0.0, 0.6));
    sim.hazards.push(Solid::rect(v(-100.0, 0.0), v(100.0, 0.3)));
    let stun = sim.combat.stun_time;
    let grace = sim.combat.hurt_invulnerability;
    let mut stunned_for = 0.0;
    let mut hurts = Vec::new();
    for tick in 0..ticks(10.0) {
        let events = sim.step(Intent {
            roll: 1.0,
            ..Default::default()
        });
        if sim.stunned() {
            stunned_for += DT;
        }
        for e in events {
            if matches!(e, Event::PlayerHurt { .. }) {
                hurts.push(tick as f32 * DT);
            }
        }
    }
    assert!(!sim.dead && sim.health == sim.max_health);
    assert!((stunned_for - hurts.len() as f32 * stun).abs() < 0.1);
    // Never hurt again until the stun and the grace after waking have passed.
    for pair in hurts.windows(2) {
        assert!(pair[1] - pair[0] >= stun + grace - 0.05, "{hurts:?}");
    }
    assert!(hurts.len() >= 3);
}

#[test]
fn training_room_is_deterministic() {
    let script = |sim: &mut Sim| {
        for t in 0..ticks(4.0) {
            let roll = ((t / 50) % 3) as f32 - 1.0;
            sim.step(Intent {
                roll,
                aim: v(roll, if t % 130 < 60 { -1.0 } else { 0.3 }),
                jump_pressed: t % 80 == 0,
                jump_held: t % 80 < 30,
                lunge_pressed: t % 45 == 20,
                modes: TarModes {
                    sticky: false,
                    bouncy: t % 300 > 200,
                },
            });
        }
    };
    let mut a = Sim::training_room(v(-6.0, 2.0));
    let mut b = a.clone();
    script(&mut a);
    script(&mut b);
    assert_eq!(a.blob.positions, b.blob.positions);
    assert_eq!(a.enemies, b.enemies);
}

/// Holds a dummy, throws it with `aim`, and lets it fly to a stop.
fn thrown_dummy(aim: Vec2, walls: bool) -> (Sim, f32) {
    let mut level = flat_floor();
    if walls {
        level.solids.push(Solid::rect(v(5.0, 0.0), v(6.0, 10.0)));
    }
    let mut sim = Sim::new(level, v(0.0, 0.6));
    sim.enemies.push(Enemy::dummy(v(1.5, 0.6)));
    run(&mut sim, Intent::default(), 1.0);
    sim.enemies[0].held = true;
    sim.held = Some(0);
    let start = sim.enemies[0].position.x;
    sim.step(Intent {
        jump_pressed: true,
        aim,
        modes: TarModes {
            sticky: true,
            ..Default::default()
        },
        ..Default::default()
    });
    run(&mut sim, Intent::default(), 3.0);
    let went = sim.enemies[0].position.x - start;
    (sim, went)
}

#[test]
fn a_throw_is_a_short_low_push() {
    let (sim, went) = thrown_dummy(v(1.0, 5.0), false);
    let screen = 2.0 * sim.view.x;
    // However steeply it was aimed, it carries about half a screen.
    assert!(went > 0.3 * screen && went < 0.7 * screen, "went {went}");
}

#[test]
fn a_thrown_body_hitting_a_wall_is_not_hurt() {
    let (sim, _) = thrown_dummy(v(1.0, 0.0), true);
    let e = &sim.enemies[0];
    assert_eq!(e.health, e.max_health, "a wall isn't a hit");
    assert!(e.awake());
}

#[test]
fn a_thrown_body_that_hits_another_enemy_is_hit_back() {
    let mut sim = Sim::new(flat_floor(), v(0.0, 0.6));
    sim.enemies.push(Enemy::dummy(v(1.5, 0.6)));
    sim.enemies.push(Enemy::dummy(v(5.0, 0.6)));
    run(&mut sim, Intent::default(), 1.0);
    sim.enemies[0].held = true;
    sim.held = Some(0);
    sim.step(Intent {
        jump_pressed: true,
        aim: v(1.0, 0.0),
        ..Default::default()
    });
    run(&mut sim, Intent::default(), 1.0);
    let (a, b) = (&sim.enemies[0], &sim.enemies[1]);
    assert!(b.health < b.max_health, "the one it hit took damage");
    assert!(a.health < a.max_health, "and so did the thrown one");
}
