//! Slam: Expand in the air with the stick pushed down.

mod common;

use common::{param, v};
use tarborn_sim::moves::MoveKind;
use tarborn_sim::testkit::{Room, Scenario, Verb};

fn falling() -> Scenario {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 8.0));
    // Past the coyote time of a teleport: Tar is properly in the air.
    s.run(20);
    s
}

#[test]
fn expand_in_the_air_with_the_stick_down_slams() {
    let speed = param("moves.ron", "slam.speed");
    let mut s = falling();
    s.push(0.0, -1.0, 5).press(Verb::Expand).run(2);
    let kinds: Vec<MoveKind> = s.moves().iter().map(|m| m.kind).collect();
    assert_eq!(kinds, [MoveKind::Slam], "{:?}", s.log);
    assert!(
        s.sim.blob.velocity().y <= -speed,
        "a slam is at least {speed} m/s down, was {}",
        s.sim.blob.velocity().y
    );
}

#[test]
fn expand_in_the_air_without_the_stick_down_does_nothing() {
    let mut s = falling();
    s.press(Verb::Expand).run(2);
    assert!(s.moves().is_empty(), "{:?}", s.log);
}
