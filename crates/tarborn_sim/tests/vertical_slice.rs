//! The first move end to end on the new contracts: expand on the floor.

use glam::Vec2;
use tarborn_sim::event::Event;
use tarborn_sim::moves::MoveKind;
use tarborn_sim::testkit::{Room, Scenario, Verb};

fn on_the_floor() -> Scenario {
    Scenario::new(Room::floor())
        .tar_at(Vec2::new(0.0, 3.0))
        .settle()
}

#[test]
#[ignore = "W0.12"]
fn expanding_on_the_floor_is_exactly_one_jump() {
    let mut s = on_the_floor();
    s.press(Verb::Expand).run(240);
    let kinds: Vec<MoveKind> = s.moves().iter().map(|m| m.kind).collect();
    assert_eq!(kinds, [MoveKind::Jump], "{:?}", s.log);
    assert!(matches!(&s.log[0].1, Event::Move(_)));
    assert_eq!(s.log[0].1.name().0, "Move.Jump");
}

#[test]
#[ignore = "W0.13"]
fn the_jump_goes_up_at_the_parameter_speed() {
    let mut s = on_the_floor();
    let jump_speed = s.sim.params.moves.jump_speed;
    s.press(Verb::Expand).run(1);
    let moves = s.moves();
    assert_eq!(moves.len(), 1, "expected one move, got {:?}", s.log);
    let launch = moves[0].launch;
    assert_eq!(launch.velocity.y, jump_speed);
    s.run(240);
    assert!(s.peak_height() > 1.0, "peak {}", s.peak_height());
}

#[test]
#[ignore = "W0.14"]
fn nothing_pressed_is_nothing_that_happens() {
    let mut s = on_the_floor();
    s.run(240);
    assert!(s.log.is_empty(), "{:?}", s.log);
    assert!(s.peak_height() < 0.1);
    assert!(s.grounded(), "Tar should still be resting on the floor");
}

#[test]
#[ignore = "W0.15"]
fn the_jump_is_not_repeated_while_airborne() {
    let mut s = on_the_floor();
    s.press(Verb::Expand).run(20);
    s.press(Verb::Expand).run(20);
    assert_eq!(s.moves().len(), 1, "{:?}", s.log);
}
