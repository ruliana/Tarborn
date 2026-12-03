//! The testkit proves itself: rooms are what they say, a scenario settles,
//! and a scripted press lands on exactly the tick it was timed for.

use glam::Vec2;
use tarborn_sim::event::Event;
use tarborn_sim::moves::MoveKind;
use tarborn_sim::testkit::{Anchor, Room, Scenario, Verb};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

#[test]
#[ignore = "W0.1"]
fn a_floor_room_holds_tar_up() {
    let s = Scenario::new(Room::floor()).tar_at(v(0.0, 3.0)).settle();
    assert!(s.grounded(), "Tar fell through the floor");
    assert!(s.speed() < 0.1, "still moving at {}", s.speed());
}

#[test]
#[ignore = "W0.2"]
fn every_room_builder_adds_something_solid() {
    let base = Room::floor().level.solids.len();
    assert!(base >= 1, "the floor is a solid");
    let builders: [(&str, Room); 5] = [
        ("wall", Room::floor().with_wall(10.0, 8.0)),
        ("ceiling", Room::floor().with_ceiling(8.0)),
        ("slope", Room::floor().with_slope(v(0.0, 0.0), 6.0, 3.0)),
        ("gap", Room::floor().with_gap(4.0, 3.0)),
        ("pit", Room::floor().with_pit(4.0, 3.0, 2.0)),
    ];
    for (name, room) in builders {
        assert_ne!(
            room.level.solids,
            Room::floor().level.solids,
            "{name} changed nothing"
        );
    }
}

#[test]
#[ignore = "W0.3"]
fn a_press_lands_on_the_tick_it_was_timed_for() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 3.0)).settle();
    let start = s.sim.tick;
    s.press(Verb::Expand).at_tick(start + 5).run(10);
    let pressed: Vec<u64> = s
        .inputs
        .iter()
        .filter(|(_, i)| i.expand.pressed)
        .map(|(t, _)| *t)
        .collect();
    assert_eq!(pressed, [start + 5]);
}

#[test]
#[ignore = "W0.4"]
fn offsets_are_counted_from_contact() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 0.6)).settle();
    s.press(Verb::Expand).at_offset(Anchor::Contact, -3);
    let mut s = s.drop_from(4.0);
    s.run(400);
    let contact = s.contact_tick();
    assert!(contact.is_some(), "Tar never landed");
    let contact = contact.unwrap();
    let pressed: Vec<u64> = s
        .inputs
        .iter()
        .filter(|(_, i)| i.expand.pressed)
        .map(|(t, _)| *t)
        .collect();
    assert_eq!(pressed, [contact - 3]);
}

#[test]
#[ignore = "W0.5"]
fn a_held_button_stays_down_for_its_ticks() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 3.0)).settle();
    s.hold(Verb::Shrink, 7).run(12);
    let held = s.inputs.iter().filter(|(_, i)| i.shrink.held).count();
    assert_eq!(held, 7);
}

#[test]
#[ignore = "W0.6"]
fn readers_report_what_happened() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 3.0)).settle();
    s.press(Verb::Expand).run(120);
    assert!(s.peak_height() > 1.0, "peak {}", s.peak_height());
    assert!(
        s.moves().iter().any(|m| m.kind == MoveKind::Jump),
        "{:?}",
        s.log
    );
    assert!(s.rung_of(MoveKind::Jump).is_some());
    assert!(s.log.iter().all(|(_, e)| matches!(e, Event::Move(_))));
    assert_eq!(s.fuel().level, 0.0);
}
