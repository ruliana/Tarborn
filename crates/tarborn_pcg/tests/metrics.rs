//! Metrics: a flow report per route, with lines and leniency measured by
//! replaying the bots' tapes.

use glam::Vec2;
use tarborn_pcg::flow::FlowReport;
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::planner::{Goal, Plan, Solution};
use tarborn_pcg::tape::{Buttons, Tape, play, play_until};
use tarborn_sim::Sim;

mod common;

/// Flat hall, Tar at rest, and the whole way along it as the goal.
fn start() -> Sim {
    let mut sim = common::flat().sim();
    play(&mut sim, &Tape::new(), 60);
    sim
}

fn exit() -> Goal {
    Goal::region(Vec2::new(29.0, 2.0), Vec2::new(1.0, 2.0))
}

/// Roll right until the goal.
fn rolling() -> Solution {
    let tape = Tape::new().at(0, Buttons::stick(Vec2::X));
    let mut sim = start();
    let run = play_until(&mut sim, &tape, 2000, |s| exit().reached(s));
    assert!(
        exit().reached(&sim),
        "rolling reaches the exit of the flat hall"
    );
    Solution {
        tape,
        ticks: run.ticks,
        moves: Vec::new(),
        pass_rate: 1.0,
    }
}

#[test]
fn the_metrics_file_matches_the_built_in_one() {
    let from_file = MetricParams::load(&tarborn_pcg::assets_dir().join("pcg/metrics.ron")).unwrap();
    assert_eq!(from_file, MetricParams::default());
}

#[test]
fn an_empty_plan_measures_nothing() {
    assert!(
        Metrics::default()
            .measure(&start(), exit(), &Plan::default())
            .is_none()
    );
}

#[test]
#[ignore = "W5.4"]
fn a_route_is_measured_from_the_run_of_its_quickest_solution() {
    let best = rolling();
    let plan = Plan {
        solutions: vec![best.clone()],
        ..Plan::default()
    };
    let metrics = Metrics::default();
    let m = metrics.measure(&start(), exit(), &plan).expect("measured");
    assert_eq!(m.best, best);
    assert_eq!(m.pass_rate, 1.0);
    let mut sim = start();
    let run = play_until(&mut sim, &best.tape, best.ticks, |s| exit().reached(s));
    let direct = FlowReport::of(&run, &metrics.params.flow);
    assert_eq!(m.flow.speed_kept, direct.speed_kept);
    assert_eq!(m.flow.stops_per_min, direct.stops_per_min);
    assert!(m.flow.speed_kept > 0.0 && m.flow.seconds > 0.0);
}

#[test]
#[ignore = "W5.4"]
fn lines_are_the_distinct_solutions_within_the_slack_and_the_gap_is_the_slowest() {
    let best = rolling();
    let metrics = Metrics::default();
    let slack = metrics.params.line_slack;
    let near = Solution {
        ticks: best.ticks + 10,
        moves: vec!["Move.Hop".into()],
        ..best.clone()
    };
    let far = Solution {
        ticks: best.ticks + (best.ticks as f32 * (slack + 1.0)) as u64,
        moves: vec!["Move.Jump".into()],
        ..best.clone()
    };
    let plan = Plan {
        solutions: vec![best.clone(), near, far],
        ..Plan::default()
    };
    let m = metrics.measure(&start(), exit(), &plan).unwrap();
    assert_eq!(
        m.flow.lines, 2,
        "the third takes too long to count as a line"
    );
    assert_eq!(m.flow.line_gap, 10);
    let alone = metrics
        .measure(
            &start(),
            exit(),
            &Plan {
                solutions: vec![best],
                ..Plan::default()
            },
        )
        .unwrap();
    assert_eq!(alone.flow.lines, 1);
    assert_eq!(alone.flow.line_gap, 0);
}

#[test]
#[ignore = "W5.4"]
fn a_route_with_no_button_inputs_is_fully_lenient() {
    assert_eq!(
        Metrics::default().leniency(&start(), exit(), &rolling()),
        1.0
    );
}

/// A jump 30 ticks into a roll, and the point Tar passes 30 ticks later.
fn jump_and_where_it_goes() -> (Solution, Vec2) {
    let tape = Tape::new()
        .at(0, Buttons::stick(Vec2::X))
        .at(30, Buttons::stick(Vec2::X).with_expand())
        .at(36, Buttons::stick(Vec2::X));
    let mut sim = start();
    let run = play(&mut sim, &tape, 60);
    let at = run.samples[59].position;
    let solution = Solution {
        tape,
        ticks: 60,
        moves: vec!["Move.Jump".into()],
        pass_rate: 1.0,
    };
    (solution, at)
}

#[test]
#[ignore = "W5.4"]
fn leniency_is_how_many_shifted_inputs_still_get_there() {
    let (solution, at) = jump_and_where_it_goes();
    let metrics = Metrics::default();
    // A box a few centimetres wide: moving the jump a few ticks misses it.
    let tight = Goal::region(at, Vec2::splat(0.02));
    assert!(metrics.leniency(&start(), tight, &solution) < 1.0);
    // A box the size of the hall: any shift gets there.
    let wide = Goal::region(at, Vec2::splat(40.0));
    assert_eq!(metrics.leniency(&start(), wide, &solution), 1.0);
}

#[test]
#[ignore = "W5.4"]
fn leniency_is_measured_without_changing_the_solution() {
    let (solution, at) = jump_and_where_it_goes();
    let before = solution.clone();
    let _ = Metrics::default().leniency(&start(), Goal::region(at, Vec2::splat(0.02)), &solution);
    assert_eq!(solution, before);
}
