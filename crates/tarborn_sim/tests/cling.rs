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

/// Grips and pushes up the right wall, then keeps pushing left and down along the
/// ceiling into the far corner and on down the far wall, holding Grip and the stick the whole time.
/// Returns where the blob ended up, and whether the sim says the push is
/// being held back.
fn crawl_round(max_turn: f32) -> (Vec2, bool, bool) {
    let mut sim = Sim::new(box_room(), v(5.0, 0.6));
    sim.controller.params.max_cling_turn = max_turn;
    let mut on_ceiling_once = false;
    for _ in 0..(20.0 / DT) as usize {
        if sim.blob.contacts.iter().flatten().any(|n| n.y < -0.5) {
            on_ceiling_once = true;
        }
        let on_left_wall = sim.blob.contacts.iter().flatten().any(|n| n.x > 0.5);
        let aim = if on_left_wall {
            v(0.0, -1.0)
        } else if on_ceiling_once {
            v(-1.0, 0.0)
        } else {
            v(1.0, 1.0).normalize()
        };
        sim.step(Intent {
            roll: if on_left_wall { -0.5 } else { aim.x },
            aim,
            modes: TarModes {
                sticky: true,
                bouncy: false,
            },
            ..Default::default()
        });
    }
    assert!(on_ceiling_once, "the blob should reach the ceiling");
    (
        sim.blob.center(),
        sim.blob.touching_count() > 0,
        sim.controller.cling_blocked(),
    )
}

#[test]
fn the_far_wall_is_too_much_so_tar_holds_at_the_edge() {
    let (free, _, free_blocked) = crawl_round(100.0);
    let default = Sim::new(box_room(), v(0.0, 0.6))
        .controller
        .params
        .max_cling_turn;
    let (held, clinging, blocked) = crawl_round(default);
    assert!(
        free.y < 1.5 && !free_blocked,
        "with no limit it climbs down the far wall ({free})"
    );
    assert!(
        clinging && held.y > 3.0,
        "by default it holds at the edge, not falling ({held})"
    );
    assert!(blocked, "and the sim says the push is held back");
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

/// Climbs the right wall and crawls onto the ceiling; returns how far the
/// cling has turned there. The wall meets the ceiling in a square corner, or
/// in a round one of the given radius.
fn turned_on_the_ceiling(round: Option<f32>) -> f32 {
    let mut level = box_room();
    if let Some(radius) = round {
        let corner = v(6.0, 5.0);
        level.solids.extend(tarborn_sim::level::fillet(
            corner,
            corner - v(radius, radius),
            radius,
            0.0,
            std::f32::consts::FRAC_PI_2,
            12,
        ));
    }
    let mut sim = Sim::new(level, v(5.0, 0.6));
    let mut seen = 0.0;
    for _ in 0..(12.0 / DT) as usize {
        let ceiling = sim.blob.contacts.iter().flatten().any(|n| n.y < -0.9);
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
        if ceiling && sim.blob.center().x < 0.0 {
            seen = sim.controller.cling_turn().abs();
            break;
        }
    }
    seen
}

#[test]
fn a_wide_round_corner_does_not_count_toward_the_limit() {
    let square = turned_on_the_ceiling(None);
    let round = turned_on_the_ceiling(Some(4.0));
    assert!(
        square > 150f32.to_radians(),
        "a square corner counts ({square})"
    );
    assert!(
        round < 120f32.to_radians(),
        "a wide round one doesn't ({round})"
    );
}
