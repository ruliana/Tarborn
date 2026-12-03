//! Chunk format v2: props, water, situation tags, a required entry and exit.

use glam::Vec2;
use tarborn_pcg::{Chunk, ChunkError, ChunkParams, Gate};
use tarborn_sim::hazard::Hazard;
use tarborn_sim::props::Burn;

/// A chunk 20 m wide with an entry on the left, an exit on the right and
/// `extra` fields added.
fn text_with(sockets: &str, extra: &str) -> String {
    format!(
        r#"(
    format: 2,
    id: "t",
    bounds: ((0.0, 0.0), (20.0, 10.0)),
    features: [Rect((0.0, 0.0), (20.0, 1.0)), Rect((0.0, 9.0), (20.0, 10.0))],
    sockets: [{sockets}],
    spawn: Some((3.0, 2.0)),
    {extra}
)"#
    )
}

const BOTH: &str = "(side: Left, at: 3.0, width: 3.0, kind: Walk, gate: Entry),
    (side: Right, at: 3.0, width: 3.0, kind: Walk, gate: Exit)";

fn chunk(extra: &str) -> Chunk {
    Chunk::from_ron(&text_with(BOTH, extra)).expect("parses")
}

fn problems(c: &Chunk) -> String {
    match c.validate(&ChunkParams::default()) {
        Ok(()) => String::new(),
        Err(ChunkError::Invalid(p)) => p.join("; "),
        Err(e) => e.to_string(),
    }
}

#[test]
fn a_format_2_chunk_with_an_entry_and_an_exit_is_valid() {
    let c = chunk("");
    assert_eq!(problems(&c), "");
    assert_eq!(c.format, 2);
    assert_eq!(c.sockets[0].gate, Gate::Entry);
    assert_eq!(c.sockets[1].gate, Gate::Exit);
}

#[test]
#[ignore = "W4.2"]
fn a_file_without_a_format_is_refused_not_migrated() {
    let old = r#"(id: "old", bounds: ((0.0, 0.0), (20.0, 10.0)), solids: [Rect((0.0, 0.0), (20.0, 1.0))])"#;
    assert!(Chunk::from_ron(old).is_err());
}

#[test]
#[ignore = "W4.2"]
fn a_file_of_another_format_is_refused() {
    let text = text_with(BOTH, "").replace("format: 2", "format: 1");
    let c = Chunk::from_ron(&text);
    let bad = match c {
        Err(_) => true,
        Ok(c) => problems(&c).contains("format"),
    };
    assert!(bad, "a format 1 chunk must not load");
}

#[test]
#[ignore = "W4.2"]
fn a_chunk_needs_an_entry() {
    let c = Chunk::from_ron(&text_with(
        "(side: Right, at: 3.0, width: 3.0, kind: Walk, gate: Exit)",
        "",
    ))
    .unwrap();
    assert!(problems(&c).contains("entry"), "{}", problems(&c));
}

#[test]
#[ignore = "W4.2"]
fn a_chunk_needs_an_exit() {
    let c = Chunk::from_ron(&text_with(
        "(side: Left, at: 3.0, width: 3.0, kind: Walk, gate: Entry)",
        "",
    ))
    .unwrap();
    assert!(problems(&c).contains("exit"), "{}", problems(&c));
}

#[test]
#[ignore = "W4.2"]
fn a_chunk_has_one_way_in_and_one_way_out() {
    let c = Chunk::from_ron(&text_with(
        "(side: Left, at: 3.0, width: 3.0, kind: Walk, gate: Entry),
         (side: Right, at: 3.0, width: 3.0, kind: Walk, gate: Exit),
         (side: Top, at: 10.0, width: 3.0, kind: Drop, gate: Exit)",
        "",
    ))
    .unwrap();
    assert!(problems(&c).contains("exit"), "{}", problems(&c));
}

#[test]
#[ignore = "W4.2"]
fn props_load_into_the_level_unlit() {
    let c = chunk(
        r#"props: [(shape: Rect((4.0, 1.0), (5.0, 2.0)), material: "paper"),
                  (shape: Rect((8.0, 1.0), (9.0, 2.0)), material: "web")]"#,
    );
    assert_eq!(problems(&c), "");
    let level = c.level();
    assert_eq!(level.props.len(), 2);
    assert_eq!(level.props[1].material, "web");
    assert!(level.props.iter().all(|p| p.burn == Burn::Unlit));
    assert_eq!(level.props[0].id, 0);
    assert_eq!(level.props[1].id, 1);
}

#[test]
#[ignore = "W4.2"]
fn a_prop_of_an_unknown_material_is_invalid() {
    let c = chunk(r#"props: [(shape: Rect((4.0, 1.0), (5.0, 2.0)), material: "unobtainium")]"#);
    assert!(problems(&c).contains("unobtainium"), "{}", problems(&c));
}

#[test]
#[ignore = "W4.2"]
fn a_prop_outside_the_chunk_is_invalid() {
    let c = chunk(r#"props: [(shape: Rect((30.0, 1.0), (31.0, 2.0)), material: "paper")]"#);
    assert!(problems(&c).contains("prop 0"), "{}", problems(&c));
}

#[test]
fn props_survive_a_round_trip_through_ron() {
    let c = chunk(r#"props: [(shape: Rect((4.0, 1.0), (5.0, 2.0)), material: "cloth")]"#);
    let back = Chunk::from_ron(&c.to_ron()).unwrap();
    assert_eq!(back.props, c.props);
    assert_eq!(back.sockets, c.sockets);
}

#[test]
#[ignore = "W4.2"]
fn situation_tags_must_be_named_and_unique() {
    assert_eq!(
        problems(&chunk(r#"situations: ["bounce run", "slam pit"]"#)),
        ""
    );
    assert!(problems(&chunk(r#"situations: [""]"#)).contains("situation"));
    let twice = chunk(r#"situations: ["slam pit", "slam pit"]"#);
    assert!(
        problems(&twice).contains("slam pit"),
        "{}",
        problems(&twice)
    );
}

#[test]
fn situation_tags_survive_a_round_trip() {
    let c = chunk(r#"situations: ["bounce run"]"#);
    let back = Chunk::from_ron(&c.to_ron()).unwrap();
    assert_eq!(back.situations, ["bounce run"]);
}

#[test]
#[ignore = "W4.2"]
fn a_water_feature_becomes_a_water_hazard_in_the_level() {
    let mut c = chunk("");
    c.features.push(tarborn_pcg::Feature::Water(vec![
        Vec2::new(5.0, 1.0),
        Vec2::new(8.0, 1.0),
        Vec2::new(8.0, 3.0),
        Vec2::new(5.0, 3.0),
    ]));
    c.compile(&ChunkParams::default());
    assert_eq!(c.water.len(), 1);
    let level = c.level();
    assert_eq!(level.hazards.len(), 1);
    assert_eq!(level.hazards[0].hazard, Hazard::Water);
}

#[test]
#[ignore = "W4.2"]
fn spikes_are_hazards_in_the_level_too() {
    let mut c = chunk("");
    c.features.push(tarborn_pcg::Feature::Surface {
        property: tarborn_pcg::SurfaceProperty::Spikes,
        path: vec![Vec2::new(12.0, 1.0), Vec2::new(8.0, 1.0)],
        bulges: vec![],
    });
    c.compile(&ChunkParams::default());
    let level = c.level();
    assert!(!level.hazards.is_empty());
    assert!(level.hazards.iter().all(|h| h.hazard == Hazard::Spikes));
}

#[test]
#[ignore = "W4.2"]
fn a_chunk_played_on_its_own_resets_to_its_spawn() {
    let sim = chunk("").sim();
    assert_eq!(sim.level.start, Vec2::new(3.0, 2.0));
}

#[test]
#[ignore = "W4.2"]
fn standalone_closes_the_entry_and_the_exit() {
    let c = chunk("");
    let params = ChunkParams::default();
    let closed = c.standalone(&params);
    assert_eq!(closed.solids.len(), c.solids.len() + 2);
    assert!(closed.solids.len() > c.solids.len());
}
