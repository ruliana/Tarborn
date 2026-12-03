//! How the controls feel: Dead Cells responsive, forgiving about edges.

mod common;

use common::{param, v};
use tarborn_sim::TICKS_PER_SECOND;
use tarborn_sim::moves::MoveKind;
use tarborn_sim::testkit::{Room, Scenario, Verb};

#[test]
#[ignore = "W1.31"]
fn tar_stops_where_the_stick_is_let_go() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 3.0)).settle();
    s.push(1.0, 0.0, 120).run(120);
    assert!(s.speed() > 5.0, "Tar should be running: {}", s.speed());
    s.run(30);
    assert!(
        s.speed() < 1.0,
        "a quarter second after letting go Tar still moves at {}",
        s.speed()
    );
}

#[test]
#[ignore = "W1.32"]
fn a_jump_pressed_just_after_running_off_an_edge_still_jumps() {
    let coyote = param("moves.ron", "steer.coyote_time");
    let room = Room::floor().with_gap(2.0, 6.0);
    let mut base = Scenario::new(room).tar_at(v(0.0, 3.0)).settle();
    base.push(1.0, 0.0, 100_000);
    let mut left = 0;
    for _ in 0..400 {
        base.run(1);
        if !base.grounded() {
            left = base.sim.tick;
            break;
        }
    }
    assert!(left > 0, "Tar never ran off the edge");
    let inside = (coyote * TICKS_PER_SECOND) as u64 / 2;
    let beyond = (coyote * TICKS_PER_SECOND) as u64 + 6;
    let jumps = |after: u64| {
        let mut s = base.clone();
        s.press(Verb::Expand).at_tick(left + after);
        s.run(after as u32 + 2);
        s.moves().iter().any(|m| m.kind == MoveKind::Jump)
    };
    assert!(
        jumps(inside),
        "a press {inside} ticks after the edge should jump"
    );
    assert!(
        !jumps(beyond),
        "a press {beyond} ticks after the edge should not"
    );
}
