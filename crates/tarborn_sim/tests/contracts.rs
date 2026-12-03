//! The frozen contracts, checked as plain facts.

use glam::Vec2;
use tarborn_sim::critters::CritterEvent;
use tarborn_sim::event::Event;
use tarborn_sim::fuel::{FuelBonus, FuelEvent, FuelParams};
use tarborn_sim::intent::{Button, Intent};
use tarborn_sim::ladder::{Rung, SkillLadderSet};
use tarborn_sim::level::Level;
use tarborn_sim::moves::{Launch, MoveEvent, MoveKind, resolve_launch};
use tarborn_sim::props::WorldEvent;
use tarborn_sim::sim::{Sim, Stage};

fn jump_event() -> MoveEvent {
    let rung = Rung { index: 0, of: 2 };
    MoveEvent {
        kind: MoveKind::Jump,
        rung,
        launch: Launch {
            velocity: Vec2::new(0.0, 12.0),
            kind: MoveKind::Jump,
            rung,
        },
    }
}

#[test]
fn the_default_intent_presses_nothing() {
    let i = Intent::default();
    assert_eq!(i.stick, Vec2::ZERO);
    assert_eq!(i.shrink, Button::default());
    assert_eq!(i.expand, Button::default());
    assert!(!i.shrink.held && !i.shrink.pressed && !i.shrink.released);
}

#[test]
fn the_built_in_parameter_files_load() {
    let sim = Sim::new(Level::default(), Vec2::ZERO);
    assert!(sim.params.moves.jump_speed > 0.0);
    assert!(!sim.params.ladders.landing.rungs.is_empty());
    assert!(sim.params.cling.hold_time > 0.0);
    assert!(!sim.params.fuel.links.is_empty());
}

#[test]
fn every_fuel_link_names_a_real_event_category() {
    let categories = ["Move", "Hit", "Critter", "World", "Fuel"];
    for name in FuelParams::built_in().links.keys() {
        let (category, rest) = name.split_once('.').expect("Category.Name");
        assert!(categories.contains(&category), "{name}");
        assert!(!rest.is_empty(), "{name}");
    }
}

#[test]
fn a_tick_runs_the_stages_in_the_declared_order() {
    let mut sim = Sim::new(Level::default(), Vec2::ZERO);
    sim.tracing = true;
    sim.step(&Intent::default());
    assert_eq!(sim.trace, Stage::ORDER);
    assert_eq!(
        Stage::ORDER,
        [
            Stage::Input,
            Stage::Form,
            Stage::Moves,
            Stage::Blob,
            Stage::Hits,
            Stage::Critters,
            Stage::World,
            Stage::Chain,
            Stage::Fuel
        ]
    );
}

#[test]
fn a_step_advances_the_tick_by_one() {
    let mut sim = Sim::new(Level::default(), Vec2::ZERO);
    sim.step(&Intent::default());
    sim.step(&Intent::default());
    assert_eq!(sim.tick, 2);
}

#[test]
fn events_are_named_category_dot_name() {
    let cases = [
        (Event::Move(jump_event()), "Move.Jump"),
        (
            Event::Critter(CritterEvent::KnockedOut {
                id: 0,
                at: Vec2::ZERO,
            }),
            "Critter.KnockedOut",
        ),
        (
            Event::World(WorldEvent::Ignited {
                prop: 3,
                material: "paper".into(),
            }),
            "World.Ignited",
        ),
        (Event::Fuel(FuelEvent::Full), "Fuel.Full"),
    ];
    for (event, name) in cases {
        assert_eq!(event.name().0, name);
    }
}

#[test]
fn events_round_trip_through_ron() {
    let events = vec![
        Event::Move(jump_event()),
        Event::Critter(CritterEvent::GotUp {
            id: 0,
            at: Vec2::new(1.0, 2.0),
        }),
        Event::World(WorldEvent::Ignited {
            prop: 1,
            material: "web".into(),
        }),
        Event::Fuel(FuelEvent::Full),
    ];
    let text = ron::to_string(&events).unwrap();
    let back: Vec<Event> = ron::from_str(&text).unwrap();
    assert_eq!(back, events);
}

#[test]
fn the_ladder_maps_timing_to_rungs() {
    let ladder = &SkillLadderSet::built_in().landing;
    let best = ladder.rungs.len();
    assert_eq!(
        ladder.rung_for(0.0),
        Rung {
            index: best,
            of: best
        }
    );
    assert_eq!(
        ladder.rung_for(-0.0001).index,
        best,
        "early by a hair is still the best rung"
    );
    let miss = ladder.rung_for(10.0);
    assert_eq!(miss, Rung { index: 0, of: best });
    let widest = ladder.rungs.last().unwrap().max_offset;
    assert_eq!(ladder.rung_for(widest).index, 1);
    // Closer timing never gives a lower rung.
    let mut last = 0;
    for step in (0..=100).rev() {
        let rung = ladder.rung_for(step as f32 * widest / 50.0).index;
        assert!(rung >= last, "step {step}: {rung} < {last}");
        last = rung;
    }
}

#[test]
fn a_launch_takes_the_ladder_gain_then_the_fuel_bonus() {
    let ladder = &SkillLadderSet::built_in().landing;
    let best = Rung {
        index: ladder.rungs.len(),
        of: ladder.rungs.len(),
    };
    let base = Launch {
        velocity: Vec2::new(0.0, 10.0),
        kind: MoveKind::TimedBounce,
        rung: best,
    };
    let plain = resolve_launch(base, ladder, FuelBonus::NONE);
    assert!(plain.velocity.y > 0.0, "a best-rung launch has speed");
    assert_eq!(plain.velocity.y, 10.0 * ladder.gain(best));
    let boosted = resolve_launch(
        base,
        ladder,
        FuelBonus {
            hang: 1.0,
            jump: 2.0,
        },
    );
    assert_eq!(boosted.velocity.y, plain.velocity.y * 2.0);
    assert_eq!(boosted.kind, MoveKind::TimedBounce);
}

#[test]
fn an_empty_meter_gives_no_bonus_and_a_full_one_gives_more() {
    let params = FuelParams::built_in();
    assert_eq!(params.bonus(0.0), FuelBonus::NONE);
    let full = params.bonus(1.0);
    assert!(full.hang > 1.0 && full.jump > 1.0, "{full:?}");
}
