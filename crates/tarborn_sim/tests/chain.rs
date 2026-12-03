//! The chain: a trail of event names that feeds the fuel. Synthetic events
//! in, fuel worth out; no physics.

use glam::Vec2;
use tarborn_sim::TICKS_PER_SECOND;
use tarborn_sim::chain::Chain;
use tarborn_sim::critters::CritterEvent;
use tarborn_sim::event::Event;
use tarborn_sim::fuel::{FuelEvent, FuelParams};
use tarborn_sim::ladder::Rung;
use tarborn_sim::moves::{Launch, MoveEvent, MoveKind};
use tarborn_sim::props::WorldEvent;

fn mv(kind: MoveKind) -> Event {
    let rung = Rung { index: 0, of: 2 };
    Event::Move(MoveEvent {
        kind,
        rung,
        launch: Launch {
            velocity: Vec2::ZERO,
            kind,
            rung,
        },
    })
}

fn knockout() -> Event {
    Event::Critter(CritterEvent::KnockedOut)
}

fn params() -> FuelParams {
    FuelParams::built_in().clone()
}

/// A parameter set where two names are worth exactly the same.
fn equal_worth() -> FuelParams {
    let mut p = params();
    p.links.insert("Move.TimedBounce".into(), 0.1);
    p.links.insert("Move.ShrinkBounce".into(), 0.1);
    p
}

fn window_ticks(p: &FuelParams) -> u64 {
    (p.window * TICKS_PER_SECOND).round() as u64
}

#[test]
#[ignore = "W2.1"]
fn a_first_link_is_worth_what_fuel_ron_says() {
    let p = params();
    for (name, event) in [
        ("Move.TimedBounce", mv(MoveKind::TimedBounce)),
        ("Move.ShrinkBounce", mv(MoveKind::ShrinkBounce)),
        ("Critter.KnockedOut", knockout()),
    ] {
        let mut chain = Chain::default();
        let gain = chain.push(1, &[event], &p);
        assert_eq!(gain, p.links[name], "{name}");
        assert_eq!(chain.len(), 1, "{name}");
    }
}

#[test]
#[ignore = "W2.2"]
fn an_event_not_listed_adds_nothing() {
    let p = params();
    let mut chain = Chain::default();
    let unlisted = [
        mv(MoveKind::Jump),
        mv(MoveKind::Roll),
        Event::Fuel(FuelEvent::Full),
    ];
    for tick in 1..=5 {
        assert_eq!(chain.push(tick, &unlisted, &p), 0.0);
    }
    assert!(chain.is_empty());
    assert_eq!(chain.variety(), 0);
    // Mixed with a listed one, only the listed one counts.
    let mut mixed = unlisted.to_vec();
    mixed.push(mv(MoveKind::TimedBounce));
    let gain = chain.push(6, &mixed, &p);
    assert_eq!(gain, p.links["Move.TimedBounce"]);
    assert_eq!(chain.len(), 1);
}

#[test]
#[ignore = "W2.3"]
fn a_knockout_and_a_move_both_count() {
    let p = params();
    let mut chain = Chain::default();
    chain.push(1, &[mv(MoveKind::TimedBounce)], &p);
    let gain = chain.push(2, &[knockout()], &p);
    assert!(gain >= p.links["Critter.KnockedOut"], "{gain}");
    assert_eq!(chain.len(), 2);
    assert_eq!(chain.variety(), 2);
    let names: Vec<&str> = chain.trail.iter().map(|(_, n)| n.0.as_str()).collect();
    assert_eq!(names, ["Move.TimedBounce", "Critter.KnockedOut"]);
    let ticks: Vec<u64> = chain.trail.iter().map(|(t, _)| *t).collect();
    assert_eq!(ticks, [1, 2], "oldest first, stamped with their tick");
}

#[test]
#[ignore = "W2.4"]
fn two_listed_events_in_one_tick_are_two_links() {
    let p = params();
    let mut chain = Chain::default();
    chain.push(7, &[mv(MoveKind::TimedBounce), knockout()], &p);
    assert_eq!(chain.len(), 2);
}

#[test]
#[ignore = "W2.5"]
fn a_longer_chain_feeds_more_per_link() {
    let p = equal_worth();
    let mut chain = Chain::default();
    let mut gains = Vec::new();
    // The same name each time, so only the chain's length differs.
    for tick in 1..=6 {
        gains.push(chain.push(tick, &[mv(MoveKind::TimedBounce)], &p));
    }
    for pair in gains.windows(2) {
        assert!(pair[1] > pair[0], "{gains:?}");
    }
}

#[test]
#[ignore = "W2.6"]
fn repeating_one_move_pays_less_than_alternating_two() {
    let p = equal_worth();
    let total = |kinds: &[MoveKind]| {
        let mut chain = Chain::default();
        let mut sum = 0.0;
        for (i, kind) in kinds.iter().enumerate() {
            sum += chain.push(i as u64 + 1, &[mv(*kind)], &p);
        }
        sum
    };
    let repeated = total(&[MoveKind::TimedBounce; 6]);
    let alternated = total(&[
        MoveKind::TimedBounce,
        MoveKind::ShrinkBounce,
        MoveKind::TimedBounce,
        MoveKind::ShrinkBounce,
        MoveKind::TimedBounce,
        MoveKind::ShrinkBounce,
    ]);
    assert!(
        alternated > repeated,
        "alternated {alternated} <= repeated {repeated}"
    );
}

#[test]
#[ignore = "W2.7"]
fn a_link_drops_after_the_window() {
    let p = params();
    let window = window_ticks(&p);
    let mut chain = Chain::default();
    chain.push(1, &[mv(MoveKind::TimedBounce)], &p);
    chain.push(window, &[], &p);
    assert_eq!(chain.len(), 1, "still inside the window");
    chain.push(1 + window + 1, &[], &p);
    assert!(chain.is_empty(), "past the window: {:?}", chain.trail);
}

#[test]
#[ignore = "W2.8"]
fn only_the_old_links_drop() {
    let p = params();
    let window = window_ticks(&p);
    let mut chain = Chain::default();
    chain.push(1, &[mv(MoveKind::TimedBounce)], &p);
    chain.push(window, &[knockout()], &p);
    chain.push(window + 2, &[], &p);
    let names: Vec<&str> = chain.trail.iter().map(|(_, n)| n.0.as_str()).collect();
    assert_eq!(names, ["Critter.KnockedOut"]);
}

#[test]
#[ignore = "W2.9"]
fn the_trail_never_exceeds_its_max_length() {
    let mut p = params();
    p.max_len = 3;
    let mut chain = Chain::default();
    for tick in 1..=10 {
        chain.push(tick, &[mv(MoveKind::TimedBounce)], &p);
        assert!(chain.len() <= 3, "tick {tick}: {}", chain.len());
    }
    assert_eq!(chain.len(), 3);
    let ticks: Vec<u64> = chain.trail.iter().map(|(t, _)| *t).collect();
    assert_eq!(ticks, [8, 9, 10], "the newest links are kept");
}

#[test]
#[ignore = "W2.10"]
fn a_link_added_to_the_file_counts_with_no_code_change() {
    // Not a link in the shipped file.
    assert!(!params().links.contains_key("Move.Lunge"));
    let text = ron::to_string(&params()).unwrap();
    let mut edited: FuelParams = ron::from_str(&text).unwrap();
    edited.links.insert("Move.Lunge".into(), 0.7);
    let text = ron::to_string(&edited).unwrap();
    let reloaded: FuelParams = ron::from_str(&text).unwrap();

    let mut chain = Chain::default();
    assert_eq!(chain.push(1, &[mv(MoveKind::Lunge)], &params()), 0.0);
    let mut chain = Chain::default();
    assert_eq!(chain.push(1, &[mv(MoveKind::Lunge)], &reloaded), 0.7);
}

#[test]
#[ignore = "W2.11"]
fn a_world_event_counts_when_listed() {
    let p = params();
    let mut chain = Chain::default();
    let gain = chain.push(
        1,
        &[Event::World(WorldEvent::Ignited {
            prop: 1,
            material: "paper".into(),
        })],
        &p,
    );
    assert_eq!(gain, p.links["World.Ignited"]);
}
