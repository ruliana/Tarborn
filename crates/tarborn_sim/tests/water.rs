//! Hazards: water and spikes put Tar back at the start of the chunk.

use glam::Vec2;
use tarborn_sim::Solid;
use tarborn_sim::event::Event;
use tarborn_sim::hazard::{Hazard, HazardRegion};
use tarborn_sim::props::{Burn, Prop, WorldEvent};
use tarborn_sim::testkit::{Room, Scenario};

const START: Vec2 = Vec2::new(-6.0, 3.0);

/// Tar at rest, a start point elsewhere, and a `hazard` zone around Tar.
fn in_hazard(hazard: Hazard) -> Scenario {
    let mut s = Scenario::new(Room::floor())
        .tar_at(Vec2::new(0.0, 3.0))
        .settle();
    s.sim.level.start = START;
    let c = s.sim.blob.center();
    let shape = Solid::rect(c - Vec2::splat(2.0), c + Vec2::splat(2.0));
    s.sim.level.hazards.push(HazardRegion { hazard, shape });
    s
}

fn resets(s: &Scenario) -> Vec<Hazard> {
    s.log
        .iter()
        .filter_map(|(_, e)| match e {
            Event::World(WorldEvent::Reset { hazard }) => Some(*hazard),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "W4.1"]
fn water_puts_tar_back_at_the_start_of_the_chunk() {
    let mut s = in_hazard(Hazard::Water);
    s.run(1);
    assert_eq!(resets(&s), [Hazard::Water], "{:?}", s.log);
    assert!(
        s.sim.blob.center().distance(START) < 0.01,
        "Tar is at {}",
        s.sim.blob.center()
    );
}

#[test]
#[ignore = "W4.1"]
fn the_reset_is_named_for_the_shared_key() {
    let mut s = in_hazard(Hazard::Water);
    s.run(1);
    assert!(s.log.iter().any(|(_, e)| e.name().0 == "World.Reset"));
}

#[test]
#[ignore = "W4.1"]
fn spikes_are_the_same_kind_of_thing() {
    let mut s = in_hazard(Hazard::Spikes);
    s.run(1);
    assert_eq!(resets(&s), [Hazard::Spikes]);
    assert!(s.sim.blob.center().distance(START) < 0.01);
}

#[test]
#[ignore = "W4.1"]
fn a_reset_leaves_tar_at_rest() {
    let mut s = in_hazard(Hazard::Water);
    s.sim.blob.launch(Vec2::new(6.0, 4.0));
    s.run(1);
    assert_eq!(resets(&s).len(), 1);
    assert!(s.sim.blob.velocity().length() < 0.5);
}

#[test]
#[ignore = "W4.1"]
fn after_the_reset_tar_is_clear_of_the_water_and_not_reset_again() {
    let mut s = in_hazard(Hazard::Water);
    s.run(240);
    assert_eq!(resets(&s).len(), 1);
}

#[test]
fn tar_clear_of_water_is_left_alone() {
    let mut s = in_hazard(Hazard::Water);
    s.sim.level.hazards[0].shape = Solid::rect(Vec2::new(20.0, 0.0), Vec2::new(24.0, 2.0));
    s.run(240);
    assert!(resets(&s).is_empty());
    assert!(s.sim.blob.center().distance(START) > 1.0);
}

#[test]
#[ignore = "W4.1"]
fn a_reset_puts_the_fires_out_so_the_attempt_starts_clean() {
    let mut s = in_hazard(Hazard::Water);
    let far = Solid::rect(Vec2::new(10.0, 0.0), Vec2::new(11.0, 1.0));
    let mut prop = Prop::new(0, far, "paper");
    prop.burn = Burn::Ash;
    s.sim.level.props.push(prop);
    s.run(1);
    assert_eq!(s.sim.level.props[0].burn, Burn::Unlit);
}
