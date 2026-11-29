//! The reach model agrees with the simulation: a ledge it says a move
//! reaches, the move reaches when played on real geometry, and one well
//! past its reach, the move misses.

use glam::Vec2;
use tarborn_pcg::tape::intent;
use tarborn_pcg::{Buttons, ReachModel};
use tarborn_sim::{Level, Sim, Solid};

/// Plays `name` from rest on a floor at height 0 toward a ledge whose near
/// edge is `gap` metres past the launch point and whose top is `dy` above
/// the floor. True if the blob ends up standing on the ledge.
fn lands(model: &ReachModel, name: &str, gap: f32, dy: f32) -> bool {
    let m = model.get(name).unwrap();
    let spec = &m.spec;
    let v = Vec2::new;
    // Launch point: where the run-up ends, measured on the same flat floor.
    let launch = m.run_up_distance;
    let radius = tarborn_sim::BlobParams::default().radius;
    let edge = launch + radius;
    let far = edge + gap;
    let level = Level {
        solids: vec![
            Solid::rect(v(-50.0, -2.0), v(edge, 0.0)),
            Solid::rect(v(far, -20.0), v(far + 30.0, dy)),
            Solid::rect(v(-50.0, -22.0), v(200.0, -20.0)),
        ],
    };
    let mut sim = Sim::new(level, v(0.0, 1.0));
    let mut last = Buttons::NONE;
    let mut step = |sim: &mut Sim, now: Buttons| {
        sim.step(intent(now, last));
        last = now;
    };
    for _ in 0..model.params.settle_ticks {
        step(&mut sim, Buttons::NONE);
    }
    for _ in 0..spec.run_up {
        step(&mut sim, Buttons::dir(Vec2::X));
    }
    for _ in 0..spec.charge {
        step(&mut sim, Buttons::dir(spec.dir).with_grip());
    }
    for tick in 0..model.params.follow_ticks {
        let mut now = Buttons::dir(spec.dir);
        if tick < spec.jump {
            now = now.with_jump();
            if spec.charge > 0 {
                now = now.with_grip();
            }
        }
        step(&mut sim, now);
    }
    let c = sim.blob.center();
    c.x > far && c.y > dy
}

#[test]
fn reach_agrees_with_the_simulation() {
    let model = ReachModel::standard();
    let tolerance = 0.85;
    for name in ["jump", "run_jump", "burst_diag"] {
        for dy in [-2.0, 0.0, 1.0] {
            let reach = model.reach(name, dy + 0.6);
            assert!(reach > 1.0, "{name} at {dy}: reach {reach}");
            assert!(
                lands(&model, name, reach * tolerance - 0.5, dy),
                "{name}: a {dy} m ledge {:.2} m away should be reached (model says {reach:.2})",
                reach * tolerance - 0.5
            );
            // Soft corners forgive a little: a blob whose centre passes the
            // ledge's edge up to a body width low still rolls up onto it. So
            // the miss is checked past the reach a full metre lower.
            let low = model.reach(name, dy - 1.0);
            assert!(
                !lands(&model, name, low / tolerance + 1.0, dy),
                "{name}: a {dy} m ledge {:.2} m away should be missed (model says {low:.2})",
                low / tolerance + 1.0
            );
        }
    }
}

#[test]
fn measuring_is_deterministic_and_ordered() {
    let a = ReachModel::standard();
    let b = ReachModel::standard();
    assert_eq!(a, b);
    // Higher targets are never reached further out.
    for m in &a.moves {
        for w in m.envelope.windows(2) {
            assert!(w[1] <= w[0] + 1e-4, "{}: {:?}", m.spec.name, m.envelope);
        }
    }
    // A run-up carries a jump further than standing still.
    assert!(a.reach("run_jump", 0.0) > a.reach("jump", 0.0));
    // A charged burst straight up rises higher than any jump.
    assert!(a.peak("burst_up") > a.peak("run_jump"));
}
