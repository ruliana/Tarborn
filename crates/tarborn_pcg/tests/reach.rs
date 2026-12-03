//! The reach model agrees with the simulation: a ledge it says a move
//! reaches, the move reaches when played on real geometry; and the moves
//! keep their order (hop, jump, high jump).

use glam::Vec2;
use tarborn_pcg::reach::{ReachModel, ReachParams};
use tarborn_pcg::tape::{Tape, play};
use tarborn_sim::moves::MoveKind;
use tarborn_sim::{Level, Sim, Solid};

/// Plays `name` from rest on a floor at height 0 toward a ledge whose near
/// edge is `gap` metres past the launch point and whose top is `dy` above
/// the floor. True if Tar ends up standing on the ledge.
fn lands(model: &ReachModel, name: &str, gap: f32, dy: f32) -> bool {
    let m = model.get(name).unwrap();
    let v = Vec2::new;
    let radius = tarborn_sim::BlobParams::default().radius;
    let edge = m.run_up_distance + radius;
    let far = edge + gap;
    let level = Level {
        solids: vec![
            Solid::rect(v(-50.0, -2.0), v(edge, 0.0)),
            Solid::rect(v(far, -20.0), v(far + 30.0, dy)),
            Solid::rect(v(-50.0, -22.0), v(200.0, -20.0)),
        ],
        ..Level::default()
    };
    let mut sim = Sim::new(level, v(0.0, 1.0));
    play(&mut sim, &Tape::new(), model.params.settle_ticks);
    play(
        &mut sim,
        &m.spec.tape(),
        model.params.follow_ticks + m.spec.input_ticks(),
    );
    let c = sim.blob.center();
    c.x > far && c.y > dy
}

#[test]
#[ignore = "W5.6"]
fn the_model_measures_every_move_in_the_file() {
    let model = ReachModel::standard();
    assert_eq!(model.moves.len(), model.params.moves.len());
    for name in [
        "jump",
        "run_jump",
        "high_jump",
        "run_high_jump",
        "hop",
        "run_hop",
    ] {
        let m = model
            .get(name)
            .unwrap_or_else(|| panic!("{name} is not measured"));
        assert!(m.peak > 0.5, "{name} peaks at {}", m.peak);
        assert!(m.rise_ticks > 0, "{name}");
    }
    let kinds: Vec<MoveKind> = model.params.moves.iter().map(|m| m.kind).collect();
    for k in [MoveKind::Jump, MoveKind::HighJump, MoveKind::Hop] {
        assert!(kinds.contains(&k), "{k:?}");
    }
}

#[test]
#[ignore = "W5.6"]
fn reach_agrees_with_the_simulation() {
    let model = ReachModel::standard();
    let tolerance = 0.85;
    for name in [
        "jump",
        "run_jump",
        "high_jump",
        "run_high_jump",
        "hop",
        "run_hop",
    ] {
        let mut tested = 0;
        for dy in [-2.0, 0.0, 1.0] {
            // Only ledges the move is high enough to reach.
            if model.peak(name) < dy + 1.0 {
                continue;
            }
            tested += 1;
            let reach = model.reach(name, dy + 0.6);
            assert!(reach > 1.0, "{name} at {dy}: reach {reach}");
            let near = reach * tolerance - 0.5;
            assert!(
                lands(&model, name, near, dy),
                "{name}: a {dy} m ledge {near:.2} m away should be reached (model says {reach:.2})"
            );
            assert!(
                !lands(&model, name, reach * 2.0 + 3.0, dy),
                "{name}: a {dy} m ledge far past the model's reach {reach:.2} should be missed"
            );
        }
        assert!(tested > 0, "{name} was tested on no ledge");
    }
}

#[test]
#[ignore = "W5.6"]
fn a_hop_is_lower_than_a_jump_which_is_lower_than_a_high_jump() {
    let model = ReachModel::standard();
    let (hop, jump, high) = (
        model.peak("hop"),
        model.peak("jump"),
        model.peak("high_jump"),
    );
    assert!(
        hop < jump && jump < high,
        "hop {hop}, jump {jump}, high jump {high}"
    );
}

#[test]
#[ignore = "W5.6"]
fn a_run_up_carries_a_jump_further() {
    let model = ReachModel::standard();
    assert!(model.reach("run_jump", 0.0) > model.reach("jump", 0.0));
    assert!(model.get("run_jump").unwrap().launch_speed > model.get("jump").unwrap().launch_speed);
}

#[test]
#[ignore = "W5.6"]
fn the_envelope_never_grows_with_height() {
    let model = ReachModel::standard();
    assert!(model.peak("jump") > 0.5, "the model measured something");
    for m in &model.moves {
        let mut last = f32::MAX;
        for i in 0..20 {
            let r = m.reach(&model.params, -2.0 + i as f32 * 0.25);
            assert!(
                r <= last + 1e-4,
                "{}: reach grew from {last} to {r}",
                m.spec.name
            );
            last = r;
        }
    }
    assert!(model.furthest(0.0) >= model.reach("jump", 0.0));
    assert_eq!(
        model.best(&["jump", "hop"], 0.0),
        model.reach("jump", 0.0).max(model.reach("hop", 0.0))
    );
}

#[test]
fn the_model_follows_the_moves_file() {
    let a = ReachModel::standard();
    assert_eq!(
        a,
        ReachModel::standard(),
        "measuring twice gives the same model"
    );
    let params = ReachParams::load(&tarborn_pcg::assets_dir().join("pcg/reach.ron")).unwrap();
    assert_eq!(params, ReachParams::default());
}
