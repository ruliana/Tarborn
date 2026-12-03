//! Motion: the one answer to "what is Tar doing", set once per tick.

mod common;

use common::v;
use tarborn_sim::motion::Motion;
use tarborn_sim::testkit::{Room, Scenario, Verb};

#[test]
#[ignore = "W1.24"]
fn motion_follows_what_tar_does() {
    let mut s = Scenario::new(Room::floor().with_ceiling(3.0).with_wall(8.0, 20.0))
        .tar_at(v(0.0, 3.0))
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
