//! Clinging has a limit on turning corners: Tar can crawl from a floor up a
//! wall and across a ceiling (a turn of 180 degrees) but not on round to the
//! far wall (270), and the limit is a feel parameter.

use glam::Vec2;
use tarborn_sim::{DT, Intent, Level, Sim, Solid, TarModes};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// A closed box: floor, ceiling, left and right walls, 12 wide and 5 high inside.
fn box_room() -> Level {
    Level {
        solids: vec![
            Solid::rect(v(-20.0, -2.0), v(20.0, 0.0)),
            Solid::rect(v(-20.0, 5.0), v(20.0, 7.0)),
            Solid::rect(v(-8.0, 0.0), v(-6.0, 5.0)),
            Solid::rect(v(6.0, 0.0), v(8.0, 5.0)),
        ],
    }
}

/// Grips and pushes up the right wall, then left along the ceiling, as a
/// player would; once on the far wall it only holds Grip. Returns the height
/// the blob is at two seconds after reaching the far wall.
fn crawl_round(max_turn: f32) -> f32 {
    let mut sim = Sim::new(box_room(), v(5.0, 0.6));
    sim.controller.params.max_cling_turn = max_turn;
    let mut on_ceiling_once = false;
    let mut far_wall_since = None;
    let mut height = f32::NAN;
    for t in 0..(25.0 / DT) as usize {
        let on_left_wall = sim.blob.contacts.iter().flatten().any(|n| n.x > 0.5);
        if sim.blob.contacts.iter().flatten().any(|n| n.y < -0.5) {
            on_ceiling_once = true;
        }
        if on_left_wall && on_ceiling_once && far_wall_since.is_none() {
            far_wall_since = Some(t);
        }
        let aim = if far_wall_since.is_some() {
            Vec2::ZERO
        } else if on_ceiling_once {
            v(-1.0, 0.0)
        } else {
            v(1.0, 1.0).normalize()
        };
        sim.step(Intent {
            roll: aim.x,
            aim,
            modes: TarModes {
                sticky: true,
                bouncy: false,
            },
            ..Default::default()
        });
        if far_wall_since.is_some_and(|since| t == since + (2.0 / DT) as usize) {
            height = sim.blob.center().y;
        }
    }
    assert!(on_ceiling_once, "the blob should reach the ceiling");
    height
}

#[test]
fn a_wall_to_ceiling_turn_is_fine_but_the_far_wall_is_too_much() {
    let unlimited = crawl_round(100.0);
    let limited = crawl_round(
        Sim::new(box_room(), v(0.0, 0.6))
            .controller
            .params
            .max_cling_turn,
    );
    assert!(
        unlimited > 3.0,
        "with no limit it hangs on the far wall ({unlimited})"
    );
    assert!(
        limited < 1.5,
        "by default it lets go of the far wall ({limited})"
    );
}

#[test]
fn a_wall_to_ceiling_turn_is_allowed() {
    // Clinging to the ceiling after climbing the right wall: 180 degrees from the floor.
    let mut sim = Sim::new(box_room(), v(5.0, 0.6));
    let mut crawled = false;
    for _ in 0..(8.0 / DT) as usize {
        let ceiling = sim.blob.contacts.iter().flatten().any(|n| n.y < -0.5);
        let aim = if ceiling {
            v(-1.0, 0.0)
        } else {
            v(1.0, 1.0).normalize()
        };
        sim.step(Intent {
            roll: aim.x,
            aim,
            modes: TarModes {
                sticky: true,
                bouncy: false,
            },
            ..Default::default()
        });
        crawled |= ceiling && sim.blob.center().x < 0.0;
    }
    assert!(crawled, "the blob crawls along the ceiling after a wall");
}
