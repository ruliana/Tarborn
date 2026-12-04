//! Motion: the one answer to "what is Tar doing", set once per tick.

mod common;

use common::v;
use tarborn_sim::motion::Motion;
use tarborn_sim::testkit::{Room, Scenario, Verb};

#[test]
fn motion_follows_what_tar_does() {
    let mut s = Scenario::new(Room::floor().with_ceiling(3.0).with_wall(8.0, 20.0))
        .tar_at(v(0.0, 1.0))
        .settle();
    assert_eq!(s.sim.motion, Motion::Stopped);
    s.push(1.0, 0.0, 30).run(20);
    assert_eq!(s.sim.motion, Motion::Rolling);
    s.release_stick().run(120);
    assert_eq!(s.sim.motion, Motion::Stopped);
    s.press(Verb::Expand).run(8);
    assert_eq!(s.sim.motion, Motion::Airborne);
    s.run(30);
    assert_eq!(s.sim.motion, Motion::Clinging, "up against the ceiling");
}

fn landings(s: &Scenario) -> Vec<f32> {
    s.log
        .iter()
        .filter_map(|(_, e)| match e {
            tarborn_sim::Event::Motion(tarborn_sim::motion::MotionEvent::Landed { speed }) => {
                Some(*speed)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_fall_ends_in_a_landing_event_that_says_how_hard() {
    let mut low = Scenario::new(Room::floor()).tar_at(v(0.0, 2.0));
    low.run(240);
    let mut high = Scenario::new(Room::floor()).tar_at(v(0.0, 8.0));
    high.run(240);
    let (low, high) = (landings(&low), landings(&high));
    assert!(!low.is_empty() && !high.is_empty(), "{low:?} {high:?}");
    assert!(high[0] > low[0], "{high:?} vs {low:?}");
}

#[test]
fn resting_and_rolling_announce_no_landing() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 0.6)).settle();
    let before = landings(&s).len();
    s.push(1.0, 0.0, 240).run(240);
    assert_eq!(landings(&s).len(), before);
}

#[test]
fn a_landing_that_is_a_move_is_not_a_second_event() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 6.0));
    s.hold(Verb::Expand, 400).run(240);
    let names: Vec<String> = s.log.iter().map(|(_, e)| e.name().0).collect();
    assert!(names.iter().any(|n| n == "Move.PinballBounce"), "{names:?}");
    let same_tick = s.log.iter().any(|(t, e)| {
        matches!(e, tarborn_sim::Event::Motion(_))
            && s.log
                .iter()
                .any(|(u, m)| u == t && matches!(m, tarborn_sim::Event::Move(_)))
    });
    assert!(!same_tick, "a bounce is the move, not also a landing");
}
