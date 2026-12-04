//! Pinball is a mode: Expand held in the air. It bounces off walls and
//! ceilings as it does off floors, and a chain gets faster.

mod common;

use common::v;
use tarborn_sim::intent::{Button, Intent};
use tarborn_sim::moves::MoveKind;
use tarborn_sim::testkit::{Room, Scenario, Verb};
use tarborn_sim::{Level, Sim, Solid};

fn count(s: &Scenario, kind: MoveKind) -> usize {
    s.moves().iter().filter(|m| m.kind == kind).count()
}

#[test]
fn an_expand_press_in_the_air_enters_the_mode_at_once() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 30.0));
    // Past the coyote time: nothing here to jump from.
    s.run(30);
    assert!(!s.sim.movement.pinball);
    s.press(Verb::Expand).hold(Verb::Expand, 600);
    s.run(2);
    assert!(
        s.sim.movement.pinball,
        "Expand pressed in the air is the mode"
    );
}

#[test]
fn holding_through_a_jump_is_the_mode_once_the_hold_counts() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 0.6)).settle();
    s.press(Verb::Expand).hold(Verb::Expand, 600);
    s.run(10);
    assert!(!s.grounded());
    assert!(
        !s.sim.movement.pinball,
        "a tap's worth of hold is only a jump"
    );
    s.run(30);
    assert!(s.sim.movement.pinball, "held on, it is the mode");
}

#[test]
fn a_press_near_the_floor_is_a_timed_bounce_not_the_mode() {
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 3.0));
    s.run(35);
    assert!(!s.grounded());
    s.press(Verb::Expand).run(1);
    assert!(
        !s.sim.movement.pinball,
        "a landing press waits for the floor"
    );
}

#[test]
fn holding_through_a_wall_keeps_bouncing_and_never_clings() {
    let room = Room::floor().with_wall(-4.0, 60.0).with_wall(4.0, 60.0);
    let mut s = Scenario::new(room).tar_at(v(0.0, 20.0));
    s.hold(Verb::Expand, 5000);
    s.push(1.0, 0.0, 5000);
    s.run(1200);
    let walls = count(&s, MoveKind::PinballBounce);
    assert!(walls >= 6, "it kept bouncing: {walls}");
    assert_eq!(count(&s, MoveKind::Cling), 0, "{:?}", s.log);
}

#[test]
fn a_narrow_corridor_makes_pinball_fast() {
    // Two walls 3 m apart: each bounce leaves faster than it arrived.
    let room = Room::floor().with_wall(-1.5, 200.0).with_wall(1.5, 200.0);
    let mut s = Scenario::new(room).tar_at(v(0.0, 20.0));
    s.hold(Verb::Expand, 5000);
    s.push(1.0, 0.0, 5000);
    let terminal = s.sim.blob.terminal_speed();
    let mut fastest = 0.0_f32;
    for _ in 0..1500 {
        s.run(1);
        fastest = fastest.max(s.sim.blob.velocity().length());
    }
    assert!(
        fastest > terminal * 0.9,
        "only reached {fastest} of {terminal}"
    );
}

/// Tar in a shaft `width` wide, tall enough to never reach the top. With
/// `pinball`, Tar jumps and holds Expand; without, it wall-jumps as well as
/// can be done: Expand the moment it clings, which is the instant kick.
/// Returns how high Tar's centre is after each whole second.
fn climb(width: f32, pinball: bool, seconds: u32) -> Vec<f32> {
    let half = width * 0.5;
    let solids = vec![
        Solid::rect(v(-60.0, -2.0), v(60.0, 0.0)),
        Solid::rect(v(-half - 1.0, 0.0), v(-half, 400.0)),
        Solid::rect(v(half, 0.0), v(half + 1.0, 400.0)),
    ];
    let mut sim = Sim::new(
        Level {
            solids,
            ..Level::default()
        },
        v(0.0, 0.6),
    );
    let mut heights = Vec::new();
    let mut last_side = 1.0;
    for i in 0..(seconds * 120) as usize {
        let mut intent = Intent::default();
        if pinball {
            intent.stick = v(1.0, 0.0);
            intent.expand = if i == 10 {
                Button::press()
            } else {
                Button::hold()
            };
        } else {
            // Press for the floor jump, then Expand the tick a cling starts,
            // pushing toward the next wall.
            let clinging = sim
                .movement
                .cling
                .as_ref()
                .is_some_and(|c| c.elapsed < 0.02);
            if let Some(c) = sim.movement.cling.as_ref() {
                last_side = -c.normal.x.signum();
            }
            intent.stick = v(-last_side, 0.0);
            if i == 10 || clinging {
                intent.expand = Button::press();
            }
        }
        sim.step(&intent);
        if i % 120 == 119 {
            heights.push(sim.blob.center().y);
        }
    }
    heights
}

#[test]
fn pinball_climbs_a_shaft_faster_than_wall_jumping() {
    for width in [3.0, 5.0] {
        let pin = climb(width, true, 8);
        let wall = climb(width, false, 8);
        println!("width {width}: pinball {pin:.1?} wall-jump {wall:.1?}");
        assert!(
            pin[7] > wall[7] * 1.2,
            "width {width}: pinball {pin:?} vs wall-jump {wall:?}"
        );
    }
}
