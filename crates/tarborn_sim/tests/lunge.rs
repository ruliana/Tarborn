//! Lunge: Expand in the air with an enemy in reach is a dash at it.

mod common;

use common::{param, v};
use tarborn_sim::moves::MoveKind;
use tarborn_sim::testkit::{Anchor, Room, Scenario, Verb};

/// Tar in the air above a floor with a dummy standing on it, to Tar's
/// right. Tar has been falling long enough that it is not a coyote jump.
fn in_the_air(dummy_x: f32) -> Scenario {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 2.6));
    s.sim.critters.spawn("dummy", v(dummy_x, 0.0)).unwrap();
    s.run(20);
    s
}

fn count(s: &Scenario, name: &str) -> usize {
    s.log.iter().filter(|(_, e)| e.name().0 == name).count()
}

#[test]
#[ignore = "W1L.40"]
fn expand_in_the_air_with_an_enemy_in_reach_lunges_at_it() {
    let speed = param("moves.ron", "lunge.speed");
    let mut s = in_the_air(4.0);
    let to_enemy = v(4.0, 0.7) - s.sim.blob.center();
    s.press(Verb::Expand).run(2);
    assert_eq!(count(&s, "Move.Lunge"), 1, "{:?}", s.log);
    let velocity = s.sim.blob.velocity();
    assert!(
        velocity.length() > speed * 0.9,
        "a lunge moves at about {speed} m/s, was {}",
        velocity.length()
    );
    assert!(
        velocity.normalize().dot(to_enemy.normalize()) > 0.98,
        "it should head at the enemy: {velocity} against {to_enemy}"
    );
}

#[test]
#[ignore = "W1L.41"]
fn a_lunge_that_arrives_knocks_the_enemy_out() {
    let mut s = in_the_air(4.0);
    s.press(Verb::Expand).run(60);
    assert_eq!(count(&s, "Critter.KnockedOut"), 1, "{:?}", s.log);
}

#[test]
#[ignore = "W1L.42"]
fn no_enemy_in_reach_means_no_lunge() {
    let range = param("moves.ron", "lunge.range");
    let mut s = in_the_air(range + 4.0);
    s.press(Verb::Expand).run(5);
    assert!(s.moves().is_empty(), "{:?}", s.log);
}

#[test]
#[ignore = "W1L.43"]
fn a_lunge_flies_straight_without_gravity() {
    let mut s = in_the_air(4.0);
    let from = s.sim.blob.center();
    s.press(Verb::Expand).run(1);
    assert_eq!(count(&s, "Move.Lunge"), 1, "{:?}", s.log);
    let first = s.sim.blob.velocity();
    s.run(8);
    let flown = s.sim.blob.center() - from;
    let line = first.normalize();
    let off = flown - line * flown.dot(line);
    assert!(off.length() < 0.15, "drifted {} off the line", off.length());
}

#[test]
#[ignore = "W1L.44"]
fn there_is_one_lunge_per_air_time_until_something_is_hit() {
    let mut s = in_the_air(4.0);
    s.press(Verb::Expand).run(3);
    s.press(Verb::Expand).run(3);
    assert_eq!(count(&s, "Move.Lunge"), 1, "{:?}", s.log);
}

#[test]
#[ignore = "W1L.45"]
fn hitting_an_enemy_gives_the_lunge_back() {
    let mut s = in_the_air(3.5);
    s.sim.critters.spawn("dummy", v(7.5, 0.0)).unwrap();
    s.press(Verb::Expand);
    for _ in 0..80 {
        s.run(1);
        if count(&s, "Critter.KnockedOut") == 1 {
            break;
        }
    }
    assert_eq!(count(&s, "Critter.KnockedOut"), 1, "{:?}", s.log);
    s.press(Verb::Expand).run(4);
    assert_eq!(count(&s, "Move.Lunge"), 2, "{:?}", s.log);
}

#[test]
fn a_press_at_landing_next_to_an_enemy_is_still_a_timed_bounce() {
    let mut s = Scenario::new(Room::floor())
        .tar_at(v(0.0, 3.0))
        .settle()
        .drop_from(3.0);
    s.sim.critters.spawn("dummy", v(2.5, 0.0)).unwrap();
    let mut probe = s.clone();
    for _ in 0..600 {
        if probe.contact_tick().is_some() {
            break;
        }
        probe.run(1);
    }
    let contact = probe.contact_tick().expect("Tar never landed");
    s.press(Verb::Expand).at_tick(contact);
    s.run(contact as u32 + 5);
    let kinds: Vec<MoveKind> = s.moves().iter().map(|m| m.kind).collect();
    assert_eq!(kinds, [MoveKind::TimedBounce], "{:?}", s.log);
    let _ = Anchor::Contact;
}

#[test]
#[ignore = "W1L.47"]
fn the_lunge_numbers_are_in_the_file() {
    assert!(param("moves.ron", "lunge.speed") > param("moves.ron", "steer.roll_cap"));
    assert!(param("moves.ron", "lunge.range") > 0.0);
    assert!(param("moves.ron", "lunge.max_time") > 0.0);
    assert!(param("moves.ron", "lunge.aim_angle") > 0.0);
    let keep = param("moves.ron", "lunge.exit_keep");
    assert!(keep > 0.0 && keep <= 1.0);
    assert!(param("moves.ron", "lunge.floor_clearance") > 0.0);
}
