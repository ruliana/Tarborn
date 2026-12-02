//! Clinging has a limit on corners: Tar clings round inside corners (a wall
//! into a ceiling, 90 degrees open) but holds at the edge of an outside corner
//! (over the edge of a block, 270 open), unless the bend is gentle. The limit
//! is a feel parameter.

use glam::Vec2;
use tarborn_sim::level::{Edge, arc_points};
use tarborn_sim::{DT, Intent, Level, Sim, Solid, TarModes};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn grip(aim: Vec2) -> Intent {
    Intent {
        roll: aim.x,
        aim,
        modes: TarModes {
            sticky: true,
            bouncy: false,
        },
        ..Default::default()
    }
}

/// A floor and a block standing on it, x from 0 to 8, y from 0 to 6, whose
/// top-left corner is square or rounded with the given radius.
fn block(round: Option<f32>) -> Level {
    let mut top = vec![v(0.0, 0.0), v(8.0, 0.0), v(8.0, 6.0)];
    match round {
        None => top.push(v(0.0, 6.0)),
        Some(r) => {
            top.push(v(r, 6.0));
            top.extend(arc_points(
                v(r, 6.0 - r),
                r,
                std::f32::consts::FRAC_PI_2,
                std::f32::consts::PI,
                8,
            ));
        }
    }
    Level {
        solids: vec![
            Solid::rect(v(-30.0, -2.0), v(30.0, 0.0)),
            Solid::convex(top),
        ],
    }
}

/// The same block with its top-left corner rounded by an exact arc of
/// radius `r` (no polygon pieces).
fn block_exact(r: f32) -> Level {
    let line = |a: Vec2, b: Vec2| Edge::Line { from: a, to: b };
    let corner = Edge::arc(
        v(r, 6.0 - r),
        r,
        std::f32::consts::FRAC_PI_2,
        std::f32::consts::FRAC_PI_2,
    );
    Level {
        solids: vec![
            Solid::rect(v(-30.0, -2.0), v(30.0, 0.0)),
            Solid::from_edges(&[
                line(v(0.0, 0.0), v(8.0, 0.0)),
                line(v(8.0, 0.0), v(8.0, 6.0)),
                line(v(8.0, 6.0), corner.from()),
                corner,
                line(corner.to(), v(0.0, 0.0)),
            ]),
        ],
    }
}

/// Starts beside the block's left face, grips and climbs it pushing up and
/// right, so Tar goes over the top-left edge. Returns whether it got on
/// top, the highest it got, and whether the sim holds it back.
fn climb_over(round: Option<f32>, max_open: f32) -> (bool, f32, bool) {
    climb(block(round), max_open)
}

fn climb(level: Level, max_open: f32) -> (bool, f32, bool) {
    let mut sim = Sim::new(level, v(-1.0, 0.6));
    sim.controller.params.max_open_angle = max_open;
    let mut on_top = false;
    let mut top = 0.0f32;
    let mut held = false;
    for _ in 0..(12.0 / DT) as usize {
        sim.step(grip(v(1.0, 1.0).normalize()));
        on_top |= sim.blob.center().y > 5.5 && sim.blob.center().x > 3.0;
        top = top.max(sim.blob.center().y);
        // Only the top-left edge counts: the block's far edge is square too.
        held |= sim.controller.cling_blocked() && sim.blob.center().x < 2.0;
    }
    (on_top, top, held)
}

fn default_open() -> f32 {
    Sim::new(block(None), v(0.0, 0.6))
        .controller
        .params
        .max_open_angle
}

#[test]
fn tar_holds_at_the_edge_of_an_outside_corner() {
    let (over, _, _) = climb_over(None, 400f32.to_radians());
    assert!(over, "with no limit it climbs over the edge");
    let (over, top, held) = climb_over(None, default_open());
    assert!(!over, "by default it stays on the wall");
    assert!(held, "and the sim says the push is held back");
    assert!(top > 4.0, "having climbed most of the way up ({top})");
}

#[test]
fn a_wide_round_corner_lets_tar_keep_going() {
    let (over, _, held) = climb_over(Some(4.0), default_open());
    assert!(over, "a wide round corner doesn't stop it");
    assert!(!held, "and it isn't held back");
}

#[test]
fn inside_corners_are_never_a_problem() {
    // The inside of a box: floor, right wall and ceiling.
    let level = Level {
        solids: vec![
            Solid::rect(v(-20.0, -2.0), v(20.0, 0.0)),
            Solid::rect(v(-20.0, 5.0), v(20.0, 7.0)),
            Solid::rect(v(6.0, 0.0), v(8.0, 5.0)),
        ],
    };
    let mut sim = Sim::new(level, v(5.0, 0.6));
    let mut crawled = false;
    for _ in 0..(8.0 / DT) as usize {
        let ceiling = sim.blob.contacts.iter().flatten().any(|n| n.y < -0.9);
        let aim = if ceiling {
            v(-1.0, 0.0)
        } else {
            v(1.0, 1.0).normalize()
        };
        sim.step(grip(aim));
        crawled |= ceiling && sim.blob.center().x < 0.0;
        if crawled {
            break;
        }
        assert!(!sim.controller.cling_blocked());
    }
    assert!(crawled, "Tar crawls from the wall along the ceiling");
}

#[test]
fn the_tightest_radius_follows_the_two_numbers() {
    let params = Sim::new(block(None), v(0.0, 0.6)).controller.params;
    let r = params.tightest_cling_radius();
    assert!(r > 0.1 && r < 2.0, "{r}");
    // A round corner of about that radius is the border between holding and going.
    let (over, _, _) = climb_over(Some(r * 3.0), params.max_open_angle);
    assert!(over, "a corner three times the tightest radius passes");
}

#[test]
fn an_exact_arc_corner_is_gentle_down_to_the_tightest_radius() {
    let params = Sim::new(block(None), v(0.0, 0.6)).controller.params;
    // The tightest arc the editor allows (1 m) must never hold Tar back:
    // that is what makes a minimum radius safe for the corner rule.
    let minimum = 1.0;
    assert!(minimum >= params.tightest_cling_radius());
    for r in [minimum, 2.0, 4.0] {
        let (over, _, held) = climb(block_exact(r), params.max_open_angle);
        assert!(over, "an exact round corner of {r} m lets Tar keep going");
        assert!(!held, "and does not hold it back ({r} m)");
    }
}
