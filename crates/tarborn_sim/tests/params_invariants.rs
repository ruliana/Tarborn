//! Facts about the shipped parameter files that must always hold.

mod common;

use common::param;
use tarborn_sim::ladder::SkillLadderSet;

#[test]
fn the_roll_cap_is_below_the_hop_limit_which_is_below_the_slowest_bounce() {
    let cap = param("moves.ron", "steer.roll_cap");
    let limit = param("moves.ron", "hop.limit");
    let jump = param("moves.ron", "jump_speed");
    let ladders = SkillLadderSet::built_in();
    let lowest_gain = ladders
        .landing
        .rungs
        .iter()
        .map(|r| r.gain)
        .fold(f32::MAX, f32::min);
    let slowest_bounce = jump * lowest_gain;
    assert!(
        cap < limit,
        "roll cap {cap} must be below hop limit {limit}"
    );
    assert!(
        limit < slowest_bounce,
        "hop limit {limit} must be below the slowest bounce {slowest_bounce}"
    );
}

#[test]
fn ladders_are_ordered_never_punish_and_the_lowest_rung_is_forgiving() {
    let ladders = SkillLadderSet::built_in();
    for (name, ladder) in [("landing", &ladders.landing), ("wall", &ladders.wall)] {
        assert!(!ladder.rungs.is_empty(), "{name} has no rungs");
        for pair in ladder.rungs.windows(2) {
            assert!(
                pair[0].max_offset < pair[1].max_offset,
                "{name}: windows must widen"
            );
            assert!(pair[0].gain > pair[1].gain, "{name}: gains must fall");
        }
        assert!(
            ladder.rungs.iter().all(|r| r.gain >= 1.0),
            "{name}: a rung must never be worse than no input"
        );
        let widest = ladder.rungs.last().unwrap().max_offset;
        assert!(
            widest >= 2.0 / 60.0,
            "{name}: the lowest rung must allow two display frames, has {widest} s"
        );
    }
}

#[test]
fn the_wall_ladder_orders_all_five_rungs_and_covers_the_hold() {
    let wall = &SkillLadderSet::built_in().wall;
    let shrink = param("moves.ron", "kick.shrink_gain");
    let best = wall.rungs.first().unwrap().gain;
    let late = wall.rungs.last().unwrap().gain;
    assert!(shrink > 1.0, "a shrink kick must beat the plain kick");
    assert!(late > 1.0, "a late kick must beat a slide kick (gain 1.0)");
    assert!(
        late * shrink < best,
        "a late shrink-kick ({}) must stay below an instant kick ({best})",
        late * shrink
    );
    let hold = param("cling.ron", "hold_time");
    assert!(
        wall.rungs.last().unwrap().max_offset >= hold,
        "the wall ladder must cover the whole hold ({hold} s)"
    );
}

#[test]
fn the_vocabulary_is_in_the_files() {
    let jump = param("moves.ron", "jump_speed");
    assert!(param("moves.ron", "hop.speed") < jump);
    assert!(param("moves.ron", "high_jump.gain") > 1.0);
    assert!(param("moves.ron", "high_jump.hold_time") > 0.0);
    assert!(param("moves.ron", "pinball.cap") > 0.0);
    assert!(param("moves.ron", "hop.chain_window") > 0.0);
    assert!(param("moves.ron", "hop.gain") > 0.0);
    assert_eq!(
        param("moves.ron", "steer.momentum"),
        0.0,
        "Dead Cells by default"
    );
    assert!(param("cling.ron", "hold_time") > 0.0);
    assert!(param("cling.ron", "slide_time") > 0.0);
    assert!(param("cling.ron", "droop_time") > 0.0);
}

#[test]
#[ignore = "W1C.1"]
fn cling_gain_lives_on_materials_only() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tarborn/assets");
    let sim = std::fs::read_to_string(dir.join("sim.ron")).unwrap();
    assert!(
        !sim.contains("cling_gain"),
        "sim.ron still carries a second copy of cling_gain"
    );
    let materials = std::fs::read_to_string(dir.join("materials.ron")).unwrap();
    assert!(materials.contains("cling_gain"));
}

#[test]
fn no_grip_is_left_in_the_blob_parameters() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tarborn/assets");
    let text = std::fs::read_to_string(dir.join("sim.ron")).unwrap();
    assert!(!text.contains("grip"), "sim.ron still has grip settings");
    assert!(
        !text.contains("unstick"),
        "sim.ron still has unstick settings"
    );
}
