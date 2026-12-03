//! Verifying and checking chunks: both bots from the start to the exit, and
//! the editor's checker on top.

use glam::Vec2;
use tarborn_pcg::check::{CheckParams, Checker};
use tarborn_pcg::flow::{Grade, GradeTable};
use tarborn_pcg::planner::{PlannerParams, was_reset};
use tarborn_pcg::tape::play_until;
use tarborn_pcg::verify::{Verifier, VerifyParams, exit_goal};
use tarborn_pcg::{Chunk, Gate};
use tarborn_sim::Event;

mod common;

/// A verifier whose bots give up quickly, for chunks nobody can finish.
fn impatient() -> Verifier {
    let mut v = Verifier::standard();
    for bot in [&mut v.no_chain, &mut v.chain] {
        bot.planner.params = PlannerParams {
            iterations: 12,
            tick_budget: 600,
            ..bot.planner.params.clone()
        };
    }
    v
}

#[test]
#[ignore = "W5.7"]
fn the_goal_is_inside_the_exit_opening() {
    let chunk = common::flat();
    let depth = VerifyParams::default().exit_depth;
    let goal = exit_goal(&chunk, depth).expect("the hall has an exit");
    assert!((goal.at.x - (30.0 - depth / 2.0)).abs() < 1e-3, "{goal:?}");
    assert!((goal.half.x - depth / 2.0).abs() < 1e-3, "{goal:?}");
    assert!(
        (goal.half.y - 1.5).abs() < 1e-3,
        "an opening 3 m wide: {goal:?}"
    );
    assert!(!goal.contact, "flying through the exit counts");
}

#[test]
#[ignore = "W5.7"]
fn a_chunk_without_an_exit_has_no_goal() {
    let mut chunk = common::flat();
    assert!(exit_goal(&chunk, 1.5).is_some());
    chunk.sockets.retain(|s| s.gate != Gate::Exit);
    assert!(exit_goal(&chunk, 1.5).is_none());
}

#[test]
#[ignore = "W5.7"]
fn a_flat_hall_is_proven_and_the_tapes_replay_from_its_start() {
    let chunk = common::flat();
    let v = Verifier::standard();
    let verdict = v.verify(&chunk);
    assert_eq!(verdict.id, "hall");
    assert!(verdict.proven(&v.params));
    let goal = exit_goal(&chunk, v.params.exit_depth).unwrap();
    for finish in [&verdict.safe, &verdict.fast] {
        let tape = finish.tape.as_ref().expect("a tape");
        let mut sim = chunk.sim();
        play_until(&mut sim, tape, finish.ticks().unwrap() + 100, |s| {
            goal.reached(s)
        });
        assert!(goal.reached(&sim));
    }
}

#[test]
#[ignore = "W5.7"]
fn a_hall_with_a_pit_is_crossed_without_touching_the_water() {
    let chunk = common::pit(6.0);
    let v = Verifier::standard();
    let verdict = v.verify(&chunk);
    assert!(verdict.proven(&v.params), "{:?}", verdict.safe.closest);
    let goal = exit_goal(&chunk, v.params.exit_depth).unwrap();
    let tape = verdict.safe.tape.as_ref().unwrap();
    let mut sim = chunk.sim();
    let run = play_until(&mut sim, tape, verdict.safe.ticks().unwrap() + 100, |s| {
        goal.reached(s)
    });
    let events: Vec<Event> = run.events.iter().map(|(_, e)| e.clone()).collect();
    assert!(!was_reset(&events));
}

#[test]
#[ignore = "W5.7"]
fn a_hall_with_no_way_through_is_not_proven_and_says_how_close_the_bots_got() {
    let chunk = common::blocked();
    let v = impatient();
    let verdict = v.verify(&chunk);
    assert!(!verdict.safe.finished() && !verdict.fast.finished());
    assert!(!verdict.proven(&v.params));
    assert!(verdict.safe.tape.is_none());
    assert!(verdict.safe.closest > 0.0, "{}", verdict.safe.closest);
    assert!(
        verdict.safe.closest < 30.0,
        "the bots got somewhere: {}",
        verdict.safe.closest
    );
}

#[test]
#[ignore = "W5.7"]
fn a_verdict_is_the_same_every_time() {
    let chunk = common::flat();
    let v = Verifier::standard();
    let (a, b) = (v.verify(&chunk), v.verify(&chunk));
    assert!(a.safe.tape.is_some() && a.fast.tape.is_some());
    assert_eq!(a.safe.tape, b.safe.tape);
    assert_eq!(a.fast.tape, b.fast.tape);
    assert_eq!(a.fast.measured, b.fast.measured);
}

#[test]
fn the_verify_and_check_files_match_the_built_in_ones() {
    let dir = tarborn_pcg::assets_dir().join("pcg");
    assert_eq!(
        VerifyParams::load(&dir.join("verify.ron")).unwrap(),
        VerifyParams::default()
    );
    assert_eq!(
        CheckParams::load(&dir.join("check.ron")).unwrap(),
        CheckParams::default()
    );
}

#[test]
#[ignore = "W5.7"]
fn the_checker_refuses_a_chunk_with_bad_data_and_plays_nothing() {
    let mut chunk = common::flat();
    chunk.sockets.retain(|s| s.gate != Gate::Exit);
    let check = Checker::standard().check(&chunk);
    assert!(!check.problems.is_empty());
    assert!(check.verdict.is_none());
    assert!(!check.proven());
    assert!(check.flow().is_none());
    assert!(check.grade(&GradeTable::default()).is_none());
}

#[test]
#[ignore = "W5.7"]
fn the_checker_proves_a_good_chunk_and_reports_its_flow_and_grade() {
    let check = Checker::standard().check(&common::flat());
    assert!(check.problems.is_empty(), "{:?}", check.problems);
    assert!(check.proven());
    let flow = check.flow().expect("a flow report");
    assert!(flow.speed_kept > 0.0 && flow.seconds > 0.0 && flow.lines >= 1);
    let grade = check.grade(&GradeTable::default()).expect("a grade");
    assert!(grade <= Grade::D);
}

#[test]
#[ignore = "W5.7"]
fn the_checker_searches_longer_for_longer_chunks() {
    let checker = Checker::standard();
    let short = checker.extra_search(&common::flat());
    let long_text = common::flat().to_ron().replace("30.0", "60.0");
    let long = Chunk::from_ron(&long_text).expect("a longer hall");
    let (si, st) = short;
    let (li, lt) = checker.extra_search(&long);
    assert!(si > 0 && st > 0, "{short:?}");
    assert!(li > si && lt > st, "{short:?} vs {:?}", (li, lt));
    let metres = long.start_point().distance(Vec2::new(60.0, 3.0));
    assert!(metres > 50.0);
}

#[test]
#[ignore = "W5.7"]
fn the_checker_does_not_prove_a_hall_with_no_way_through() {
    let mut checker = Checker::standard();
    checker.params = CheckParams {
        iterations_per_metre: 0.0,
        ticks_per_metre: 0.0,
    };
    for bot in [&mut checker.verifier.no_chain, &mut checker.verifier.chain] {
        bot.planner.params.iterations = 12;
        bot.planner.params.tick_budget = 600;
    }
    let check = checker.check(&common::blocked());
    assert!(check.verdict.is_some(), "the bots did play it");
    assert!(check.problems.is_empty());
    assert!(!check.proven());
    assert!(check.flow().is_none());
}
