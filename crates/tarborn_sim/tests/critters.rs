//! The walking dummy: how it moves, how it dies, what a role file may say.

use glam::Vec2;
use tarborn_sim::Sim;
use tarborn_sim::Solid;
use tarborn_sim::critters::{Condition, CritterEvent, Role, RoleBook};
use tarborn_sim::event::Event;
use tarborn_sim::hazard::{Hazard, HazardRegion};
use tarborn_sim::intent::Intent;
use tarborn_sim::testkit::Room;

const DUMMY: &str = include_str!("../../tarborn/assets/roles/dummy.ron");

/// A platform from x = -4 (a wall) to x = 6 (a ledge), with Tar far away on
/// the floor to the left of the wall, and one dummy at the origin.
fn platform() -> Sim {
    let room = Room::floor().with_gap(6.0, 90.0).with_wall(-4.0, 3.0);
    let mut sim = Sim::new(room.level, Vec2::new(-50.0, 1.0));
    sim.critters
        .spawn(&sim.params.roles, "dummy", Vec2::ZERO)
        .expect("dummy role");
    sim
}

fn run(sim: &mut Sim, ticks: u32) -> Vec<(u64, Event)> {
    let mut log = Vec::new();
    for _ in 0..ticks {
        let tick = sim.tick + 1;
        log.extend(sim.step(&Intent::default()).into_iter().map(|e| (tick, e)));
    }
    log
}

fn half_width(sim: &Sim) -> f32 {
    sim.critters.enemies[0].role.size.x / 2.0
}

fn count(log: &[(u64, Event)], name: &str) -> usize {
    log.iter().filter(|(_, e)| e.name().0 == name).count()
}

#[test]
fn the_dummy_role_loads_from_its_file() {
    let book = RoleBook::built_in();
    let dummy = book.get("dummy").expect("dummy.ron is built in");
    assert_eq!(dummy.name, "dummy");
    assert!(dummy.pass_out > 0.0);
    assert!(Role::from_ron(DUMMY).is_ok());
}

#[test]
fn a_role_file_with_a_health_key_fails_to_load() {
    let with_health = DUMMY.replacen("name: \"dummy\",", "name: \"dummy\",\n    health: 3,", 1);
    assert!(with_health.contains("health: 3"));
    assert!(Role::from_ron(&with_health).is_err());
}

#[test]
fn a_role_file_with_any_unknown_key_fails_to_load() {
    let top = DUMMY.replacen("pass_out: 5.0,", "pass_out: 5.0,\n    colour: Red,", 1);
    assert!(Role::from_ron(&top).is_err(), "unknown top-level key");
    let nested = DUMMY.replacen("cooldown: 0.5", "cooldown: 0.5, damage: 1.0", 1);
    assert!(Role::from_ron(&nested).is_err(), "unknown nested key");
}

#[test]
fn no_health_exists_in_the_simulation() {
    let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    let mut dirs = vec![src];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "rs") {
                for (n, line) in std::fs::read_to_string(&path).unwrap().lines().enumerate() {
                    let code = line.split("//").next().unwrap_or("").to_lowercase();
                    if ["health", "hitpoints", "hit_points", "hp:"]
                        .iter()
                        .any(|w| code.contains(w))
                    {
                        found.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "health in code: {found:?}");
}

#[test]
fn the_dummy_walks_at_the_role_speed() {
    let mut sim = platform();
    let speed = match sim.critters.enemies[0].role.locomotion {
        tarborn_sim::critters::Locomotion::Walk { speed, .. } => speed,
    };
    run(&mut sim, 120);
    let moved = sim.critters.enemies[0].pos.x;
    assert!((moved - speed).abs() < speed * 0.05, "moved {moved} in 1 s");
}

#[test]
fn the_dummy_turns_at_the_wall_and_the_ledge_and_never_leaves_the_platform() {
    let mut sim = platform();
    let half = half_width(&sim);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    let mut turns = 0;
    let mut facing = sim.critters.enemies[0].facing;
    for _ in 0..2400 {
        sim.step(&Intent::default());
        let e = &sim.critters.enemies[0];
        lo = lo.min(e.pos.x - half);
        hi = hi.max(e.pos.x + half);
        if e.facing != facing {
            turns += 1;
            facing = e.facing;
        }
        assert_eq!(e.pos.y, 0.0, "stays on the floor");
        assert_eq!(e.condition, Condition::Awake);
    }
    let step = 0.05;
    assert!(lo >= -4.0 - step, "back edge reached {lo}, past the wall");
    assert!(hi <= 6.0 + step, "front edge reached {hi}, past the ledge");
    assert!(lo < -4.0 + 0.3, "never got to the wall: {lo}");
    assert!(hi > 6.0 - 0.3, "never got to the ledge: {hi}");
    assert!(turns >= 3, "turned {turns} times in 20 s");
}

#[test]
fn an_undisturbed_dummy_makes_no_events() {
    let mut sim = platform();
    let log: Vec<_> = run(&mut sim, 1200)
        .into_iter()
        .filter(|(_, e)| !matches!(e, tarborn_sim::Event::Motion(_)))
        .collect();
    assert!(log.is_empty(), "{log:?}");
}

#[test]
fn two_runs_of_the_same_world_walk_the_same() {
    let (mut a, mut b) = (platform(), platform());
    run(&mut a, 1500);
    run(&mut b, 1500);
    assert_ne!(a.critters.enemies[0].pos.x, 0.0, "it walked");
    assert_eq!(a.critters.enemies[0].pos, b.critters.enemies[0].pos);
    assert_eq!(a.critters.enemies[0].facing, b.critters.enemies[0].facing);
}

fn spikes(x0: f32, x1: f32) -> HazardRegion {
    HazardRegion {
        hazard: Hazard::Spikes,
        shape: Solid::rect(Vec2::new(x0, 0.0), Vec2::new(x1, 0.3)),
    }
}

#[test]
fn spikes_kill_a_dummy_for_good() {
    let mut sim = platform();
    sim.level.hazards.push(spikes(2.0, 3.0));
    let log = run(&mut sim, 600);
    assert_eq!(count(&log, "Critter.Died"), 1, "{log:?}");
    assert_eq!(sim.critters.enemies[0].condition, Condition::Dead);
    let later = run(&mut sim, 2400);
    assert!(later.is_empty(), "a dead critter does nothing: {later:?}");
    assert_eq!(sim.critters.enemies[0].condition, Condition::Dead);
}

#[test]
fn a_dummy_that_is_out_still_dies_on_spikes() {
    let mut sim = platform();
    sim.level.hazards.push(spikes(-1.0, 1.0));
    sim.critters.enemies[0].condition = Condition::Out { left: 5.0 };
    let log = run(&mut sim, 5);
    assert!(
        log.iter()
            .any(|(_, e)| matches!(e, Event::Critter(CritterEvent::Died { .. })))
    );
    let later = run(&mut sim, 1500);
    assert_eq!(count(&later, "Critter.GotUp"), 0, "dead for good");
    assert_eq!(sim.critters.enemies[0].condition, Condition::Dead);
}

#[test]
fn a_water_zone_kills_too() {
    let mut sim = platform();
    sim.level.hazards.push(HazardRegion {
        hazard: Hazard::Water,
        ..spikes(-1.0, 1.0)
    });
    let log = run(&mut sim, 5);
    assert_eq!(count(&log, "Critter.Died"), 1, "{log:?}");
}

#[test]
fn critter_events_say_which_critter_and_where() {
    let mut sim = platform();
    sim.critters
        .spawn(&sim.params.roles, "dummy", Vec2::new(1.5, 0.0))
        .expect("a second dummy");
    sim.critters.enemies[0].condition = Condition::Out { left: 0.05 };
    sim.critters.enemies[1].condition = Condition::Out { left: 5.0 };
    sim.level.hazards.push(spikes(1.0, 2.0));
    let log = run(&mut sim, 20);
    let died = log.iter().find_map(|(_, e)| match e {
        Event::Critter(CritterEvent::Died { id, at }) => Some((*id, *at)),
        _ => None,
    });
    let (id, at) = died.expect("the second dummy dies on the spikes");
    assert_eq!(id, sim.critters.enemies[1].id);
    assert!((at - sim.critters.enemies[1].pos).length() < 0.2, "{at}");
    let got_up = log.iter().find_map(|(_, e)| match e {
        Event::Critter(CritterEvent::GotUp { id, at }) => Some((*id, *at)),
        _ => None,
    });
    let (id, at) = got_up.expect("the first dummy gets up");
    assert_eq!(id, sim.critters.enemies[0].id);
    assert!(at.x.abs() < 1.0, "{at}");
}
