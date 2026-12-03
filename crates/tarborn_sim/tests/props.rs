//! Flammable props: materials, contact ignition, burning, ash.

use glam::Vec2;
use tarborn_sim::event::Event;
use tarborn_sim::props::{Burn, MaterialSet, Prop, WorldEvent};
use tarborn_sim::testkit::{Room, Scenario};
use tarborn_sim::{DT, Solid};

const STARTERS: [&str; 5] = ["paper", "web", "leaf", "cloth", "rope"];

fn on_the_floor() -> Scenario {
    Scenario::new(Room::floor())
        .tar_at(Vec2::new(0.0, 3.0))
        .settle()
}

/// A prop of `material` right where Tar rests.
fn prop_under_tar(s: &mut Scenario, material: &str) {
    let c = s.sim.blob.center();
    let shape = Solid::rect(c - Vec2::splat(0.3), c + Vec2::splat(0.3));
    s.sim.level.props.push(Prop::new(7, shape, material));
}

fn ignitions(s: &Scenario) -> Vec<&WorldEvent> {
    s.log
        .iter()
        .filter_map(|(_, e)| match e {
            Event::World(w @ WorldEvent::Ignited { .. }) => Some(w),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "W4.1"]
fn the_starter_materials_exist_and_burn() {
    let set = MaterialSet::built_in();
    for name in STARTERS {
        let m = set
            .get(name)
            .unwrap_or_else(|| panic!("no material {name}"));
        assert!(m.flammable, "{name} should be flammable");
        assert!(m.burn_time > 0.0, "{name} needs a burn time");
        assert!(m.fuel_gain > 0.0, "{name} should feed the fuel");
    }
}

#[test]
fn unknown_keys_in_a_material_file_are_refused() {
    let text = r#"(
        materials: { "stone": (flammable: false, burn_time: 0.0, fuel_gain: 0.0, cling_gain: 1.0, shiny: true) },
        surfaces: (plain: "stone", slippery: "stone", bouncy: "stone"),
    )"#;
    assert!(MaterialSet::parse(text).is_err());
}

#[test]
fn a_surface_naming_a_missing_material_is_refused() {
    let text = r#"(
        materials: { "stone": (flammable: false, burn_time: 0.0, fuel_gain: 0.0, cling_gain: 1.0) },
        surfaces: (plain: "stone", slippery: "oil", bouncy: "stone"),
    )"#;
    assert!(MaterialSet::parse(text).is_err());
}

#[test]
#[ignore = "W4.1"]
fn every_surface_kind_has_a_material_with_a_cling_gain() {
    use tarborn_sim::SurfaceKind;
    let set = MaterialSet::built_in();
    let gain = |k| set.surface(k).cling_gain;
    assert_eq!(gain(SurfaceKind::Plain), 1.0);
    assert_eq!(gain(SurfaceKind::Slippery), 0.0, "oil does not hold");
    assert!(gain(SurfaceKind::Bouncy) < gain(SurfaceKind::Plain));
}

#[test]
#[ignore = "W4.1"]
fn touching_a_prop_ignites_it_exactly_once() {
    let mut s = on_the_floor();
    prop_under_tar(&mut s, "paper");
    s.run(1);
    let found = ignitions(&s);
    assert_eq!(found.len(), 1, "{:?}", s.log);
    assert_eq!(
        found[0],
        &WorldEvent::Ignited {
            prop: 0,
            material: "paper".into()
        }
    );
    assert!(matches!(s.sim.level.props[0].burn, Burn::Burning { .. }));
    s.run(30);
    assert_eq!(ignitions(&s).len(), 1, "a burning prop ignites once");
}

#[test]
#[ignore = "W4.1"]
fn the_event_is_named_for_the_shared_key() {
    let mut s = on_the_floor();
    prop_under_tar(&mut s, "leaf");
    s.run(1);
    let names: Vec<String> = s.log.iter().map(|(_, e)| e.name().0).collect();
    assert!(names.contains(&"World.Ignited".to_string()), "{names:?}");
}

#[test]
fn a_prop_nobody_touches_stays_unlit() {
    let mut s = on_the_floor();
    let far = Solid::rect(Vec2::new(10.0, 0.0), Vec2::new(11.0, 1.0));
    s.sim.level.props.push(Prop::new(1, far, "paper"));
    s.run(240);
    assert_eq!(s.sim.level.props[0].burn, Burn::Unlit);
    assert!(ignitions(&s).is_empty());
}

#[test]
#[ignore = "W4.1"]
fn a_prop_does_not_block_tar() {
    let mut s = Scenario::new(Room::floor()).tar_at(Vec2::new(4.0, 3.0));
    let shape = Solid::rect(Vec2::new(3.0, 1.0), Vec2::new(5.0, 2.0));
    s.sim.level.props.push(Prop::new(0, shape, "cloth"));
    s.run(240);
    assert!(s.sim.blob.center().y < 1.0, "fell through to the floor");
    assert_eq!(ignitions(&s).len(), 1, "and set it alight on the way");
}

#[test]
#[ignore = "W4.1"]
fn a_prop_burns_for_its_burn_time_then_is_ash() {
    let mut s = on_the_floor();
    prop_under_tar(&mut s, "paper");
    let burn_time = MaterialSet::built_in().get("paper").unwrap().burn_time;
    let ticks = (burn_time / DT).round() as u32;
    s.run(ticks / 2);
    assert!(matches!(s.sim.level.props[0].burn, Burn::Burning { .. }));
    s.run(ticks / 2 + 4);
    assert_eq!(s.sim.level.props[0].burn, Burn::Ash);
    let burned: Vec<_> = s
        .log
        .iter()
        .filter(|(_, e)| matches!(e, Event::World(WorldEvent::BurnedOut { .. })))
        .collect();
    assert_eq!(burned.len(), 1);
    let lit = s.log.iter().find(|(_, e)| e.name().0 == "World.Ignited");
    let lit_at = lit.expect("ignited").0;
    let out_at = burned[0].0;
    assert!(
        out_at.abs_diff(lit_at + u64::from(ticks)) <= 2,
        "burned {} ticks, wanted {ticks}",
        out_at - lit_at
    );
}

#[test]
#[ignore = "W4.1"]
fn ash_never_catches_again() {
    let mut s = on_the_floor();
    prop_under_tar(&mut s, "web");
    let burn_time = MaterialSet::built_in().get("web").unwrap().burn_time;
    s.run((burn_time / DT) as u32 + 60);
    assert_eq!(s.sim.level.props[0].burn, Burn::Ash);
    s.run(240);
    assert_eq!(ignitions(&s).len(), 1, "Tar still touches the ash");
}

#[test]
#[ignore = "W4.1"]
fn a_material_that_is_not_flammable_never_ignites() {
    let mut s = on_the_floor();
    prop_under_tar(&mut s, "stone");
    s.run(120);
    assert_eq!(s.sim.level.props[0].burn, Burn::Unlit);
    assert!(ignitions(&s).is_empty());
}
