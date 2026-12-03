//! Flow: how a route feels, measured from the event stream and Motion.

use tarborn_pcg::flow::{FlowParams, FlowReport, Grade, GradeTable, stops, variety};
use tarborn_pcg::tape::{Buttons, Run, Sample, Tape, play};
use tarborn_sim::hazard::Hazard;
use tarborn_sim::ladder::Rung;
use tarborn_sim::motion::Motion;
use tarborn_sim::moves::{Launch, MoveEvent, MoveKind};
use tarborn_sim::props::WorldEvent;
use tarborn_sim::{Event, TICKS_PER_SECOND};

use glam::Vec2;

mod common;

fn params() -> FlowParams {
    FlowParams {
        speed_ref: 10.0,
        stop_min_ticks: 5,
        variety_kinds: 4,
    }
}

fn sample(tick: u64, motion: Motion, speed: f32, fuel: f32) -> Sample {
    Sample {
        tick,
        motion,
        position: Vec2::ZERO,
        speed,
        fuel,
        chain: 0,
    }
}

/// A run of `(motion, ticks)` stretches at `speed`.
fn run(stretches: &[(Motion, u64)], speed: f32) -> Run {
    let mut samples = Vec::new();
    for &(motion, n) in stretches {
        for _ in 0..n {
            let tick = samples.len() as u64 + 1;
            samples.push(sample(tick, motion, speed, 0.0));
        }
    }
    Run {
        ticks: samples.len() as u64,
        events: Vec::new(),
        samples,
    }
}

fn mv(kind: MoveKind) -> Event {
    let launch = Launch {
        velocity: Vec2::ZERO,
        kind,
        rung: Rung { index: 0, of: 2 },
    };
    Event::Move(MoveEvent {
        kind,
        rung: launch.rung,
        launch,
    })
}

#[test]
#[ignore = "W5.3"]
fn speed_kept_is_the_mean_speed_as_a_share_of_full_speed() {
    let half = FlowReport::of(&run(&[(Motion::Rolling, 100)], 5.0), &params());
    assert!((half.speed_kept - 0.5).abs() < 1e-4, "{}", half.speed_kept);
    assert!((half.mean_speed - 5.0).abs() < 1e-4);
    let fast = FlowReport::of(&run(&[(Motion::Rolling, 100)], 25.0), &params());
    assert!(
        (fast.speed_kept - 1.0).abs() < 1e-4,
        "each tick is capped at full speed"
    );
    assert!(
        (fast.mean_speed - 25.0).abs() < 1e-4,
        "mean speed is not capped"
    );
}

#[test]
#[ignore = "W5.3"]
fn the_run_reports_its_length_in_seconds() {
    let r = FlowReport::of(&run(&[(Motion::Rolling, 240)], 5.0), &params());
    assert!(
        (r.seconds - 240.0 / TICKS_PER_SECOND).abs() < 1e-4,
        "{}",
        r.seconds
    );
}

#[test]
#[ignore = "W5.3"]
fn a_stop_is_standing_still_after_moving_for_long_enough() {
    use Motion::*;
    // The rest at the start and at the end are not stops; the short pause
    // (3 ticks, under the minimum of 5) is not either.
    let r = run(
        &[
            (Stopped, 10),
            (Rolling, 10),
            (Stopped, 10),
            (Rolling, 10),
            (Stopped, 3),
            (Rolling, 5),
            (Stopped, 10),
        ],
        1.0,
    );
    assert_eq!(stops(&r, &params()), 1);
}

#[test]
#[ignore = "W5.3"]
fn stops_are_counted_per_minute_of_play() {
    use Motion::*;
    let r = run(
        &[(Rolling, 60), (Stopped, 10), (Rolling, 60 * 120 - 70)],
        1.0,
    );
    let report = FlowReport::of(&r, &params());
    assert!((report.seconds - 60.0).abs() < 1e-3);
    assert!(
        (report.stops_per_min - 1.0).abs() < 1e-3,
        "{}",
        report.stops_per_min
    );
}

#[test]
#[ignore = "W5.3"]
fn being_sent_back_by_a_hazard_is_a_stop() {
    let mut r = run(&[(Motion::Rolling, 100)], 5.0);
    r.events.push((
        50,
        Event::World(WorldEvent::Reset {
            hazard: Hazard::Water,
        }),
    ));
    assert_eq!(stops(&r, &params()), 1);
}

#[test]
#[ignore = "W5.3"]
fn chain_potential_is_the_most_fuel_the_run_reached() {
    let mut r = run(&[(Motion::Rolling, 4)], 5.0);
    for (s, fuel) in r.samples.iter_mut().zip([0.1, 0.6, 0.3, 0.2]) {
        s.fuel = fuel;
    }
    assert!((FlowReport::of(&r, &params()).chain_potential - 0.6).abs() < 1e-6);
}

#[test]
#[ignore = "W5.3"]
fn variety_is_the_entropy_of_the_moves_over_the_most_it_could_be() {
    let mut r = run(&[(Motion::Rolling, 10)], 5.0);
    assert_eq!(variety(&r, &params()), 0.0, "no moves, no variety");
    r.events = (0..4).map(|i| (i, mv(MoveKind::Hop))).collect();
    assert_eq!(variety(&r, &params()), 0.0, "one move over and over");
    let p = FlowParams {
        variety_kinds: 2,
        ..params()
    };
    r.events = vec![
        (0, mv(MoveKind::Hop)),
        (1, mv(MoveKind::Jump)),
        (2, mv(MoveKind::Hop)),
        (3, mv(MoveKind::Jump)),
    ];
    assert!(
        (variety(&r, &p) - 1.0).abs() < 1e-5,
        "two moves equally: {}",
        variety(&r, &p)
    );
    r.events.push((4, mv(MoveKind::Hop)));
    let lopsided = variety(&r, &p);
    assert!(lopsided > 0.0 && lopsided < 1.0, "{lopsided}");
}

#[test]
#[ignore = "W5.3"]
fn a_bounce_run_has_no_stops_and_a_pit_adds_them() {
    // The same tape on two halls: roll right, jump every 40 ticks.
    let mut tape = Tape::new().at(0, Buttons::stick(Vec2::X));
    for k in 1..8 {
        tape.set(40 * k, Buttons::stick(Vec2::X).with_expand());
        tape.set(40 * k + 6, Buttons::stick(Vec2::X));
    }
    let play_on = |chunk: tarborn_pcg::Chunk| {
        let mut sim = chunk.sim();
        play(&mut sim, &Tape::new(), 60);
        let run = play(&mut sim, &tape, 300);
        FlowReport::of(&run, &params())
    };
    let straight = play_on(common::flat());
    let pit = play_on(common::pit(14.0));
    assert_eq!(straight.stops_per_min, 0.0, "{straight:?}");
    assert!(
        pit.stops_per_min > 0.0,
        "falling in the water is a stop: {pit:?}"
    );
}

#[test]
fn the_grade_file_is_well_formed() {
    let g = GradeTable::default();
    assert!(
        g.flow_share > 0.5 && g.flow_share <= 1.0,
        "flow comes first"
    );
    assert!(
        g.thresholds.windows(2).all(|w| w[0].1 > w[1].1),
        "best grade needs the most"
    );
    assert_eq!(
        g.thresholds.last().map(|t| t.1),
        Some(0.0),
        "everything gets a grade"
    );
    let from_file = GradeTable::load(&tarborn_pcg::assets_dir().join("grades.ron")).unwrap();
    assert_eq!(from_file, g);
}

fn report(
    speed_kept: f32,
    stops_per_min: f32,
    chain: f32,
    variety: f32,
    mean_speed: f32,
) -> FlowReport {
    FlowReport {
        speed_kept,
        stops_per_min,
        chain_potential: chain,
        variety,
        mean_speed,
        ..FlowReport::default()
    }
}

#[test]
#[ignore = "W5.3"]
fn a_perfect_run_is_top_grade_and_an_empty_one_the_bottom() {
    let g = GradeTable::default();
    let best = report(1.0, 0.0, 1.0, 1.0, g.par_speed);
    let worst = report(0.0, g.flow.stops_limit * 2.0, 0.0, 0.0, 0.0);
    assert_eq!(g.grade(&best), Grade::S);
    assert_eq!(g.grade(&worst), Grade::D);
    assert!(g.score(&best) > g.score(&worst));
}

#[test]
#[ignore = "W5.3"]
fn grades_are_flow_first_and_speed_second() {
    let g = GradeTable::default();
    // Smooth but unhurried against hurried but jerky.
    let flowing = report(0.9, 0.0, 0.9, 0.9, g.par_speed * 0.4);
    let jerky = report(0.3, g.flow.stops_limit, 0.0, 0.1, g.par_speed);
    assert!(g.flow_score(&flowing) > g.flow_score(&jerky));
    assert!(g.speed_score(&jerky) > g.speed_score(&flowing));
    assert!(g.score(&flowing) > g.score(&jerky), "flow outweighs speed");
    assert!(
        g.grade(&flowing) < g.grade(&jerky),
        "a better grade sorts first"
    );
    // With flow equal, the faster run wins.
    let slow = report(0.8, 1.0, 0.5, 0.5, g.par_speed * 0.3);
    let fast = report(0.8, 1.0, 0.5, 0.5, g.par_speed * 0.9);
    assert!(g.score(&fast) > g.score(&slow));
}

#[test]
#[ignore = "W5.3"]
fn more_stops_never_help_the_flow_score() {
    let g = GradeTable::default();
    let mut last = g.flow_score(&report(0.8, 0.0, 0.5, 0.5, 8.0));
    assert!(last > 0.0, "a smooth run scores something");
    for stops in [0.0, 1.0, 3.0, g.flow.stops_limit, g.flow.stops_limit * 3.0] {
        let s = g.flow_score(&report(0.8, stops, 0.5, 0.5, 8.0));
        assert!(s <= last, "{stops} stops/min scored {s}, after {last}");
        last = s;
    }
}
