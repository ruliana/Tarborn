//! Painted ground: flat colour shapes a chunk carries for the look only.

use glam::Vec2;
use tarborn_pcg::{Chunk, ChunkError, ChunkParams};

fn text(extra: &str) -> String {
    format!(
        r#"(
    format: 2,
    id: "t",
    bounds: ((0.0, 0.0), (20.0, 10.0)),
    features: [Rect((0.0, 0.0), (20.0, 1.0)), Rect((0.0, 9.0), (20.0, 10.0))],
    sockets: [(side: Left, at: 3.0, width: 3.0, kind: Walk, gate: Entry),
              (side: Right, at: 3.0, width: 3.0, kind: Walk, gate: Exit)],
    spawn: Some((3.0, 2.0)),
    {extra}
)"#
    )
}

fn chunk(extra: &str) -> Chunk {
    Chunk::from_ron(&text(extra)).expect("parses")
}

fn problems(c: &Chunk) -> String {
    match c.validate(&ChunkParams::default()) {
        Ok(()) => String::new(),
        Err(ChunkError::Invalid(p)) => p.join("; "),
        Err(e) => e.to_string(),
    }
}

const TWO: &str = r#"paints: [(shape: Rect((4.0, 1.0), (8.0, 2.0)), color: "case"),
                       (shape: Poly([(9.0, 1.0), (11.0, 1.0), (10.0, 3.0)]), color: "yellow")]"#;

#[test]
#[ignore = "W9.7"]
fn paints_reach_the_level_in_order_with_their_color_names() {
    let c = chunk(TWO);
    assert_eq!(problems(&c), "");
    let level = c.level();
    assert_eq!(level.paints.len(), 2);
    assert_eq!(level.paints[0].color, "case");
    assert_eq!(level.paints[1].color, "yellow");
    assert_eq!(level.paints[1].shape.vertices.len(), 3);
}

#[test]
#[ignore = "W9.7"]
fn paint_does_not_collide() {
    let plain = chunk("").level();
    let painted = chunk(TWO).level();
    assert_eq!(painted.solids, plain.solids);
    assert!(painted.contacts(Vec2::new(6.0, 1.5), 0.2).next().is_none());
}

#[test]
fn a_chunk_without_paints_loads_with_none() {
    let c = chunk("");
    assert!(c.paints.is_empty());
    assert!(c.level().paints.is_empty());
}

#[test]
fn paints_survive_a_round_trip_through_ron() {
    let c = chunk(TWO);
    let back = Chunk::from_ron(&c.to_ron()).unwrap();
    assert_eq!(back.paints, c.paints);
    assert_eq!(c.paints.len(), 2);
}

#[test]
#[ignore = "W9.7"]
fn a_paint_with_no_color_name_is_invalid() {
    let c = chunk(r#"paints: [(shape: Rect((4.0, 1.0), (8.0, 2.0)), color: " ")]"#);
    assert!(problems(&c).contains("paint 0"), "{}", problems(&c));
}

#[test]
#[ignore = "W9.7"]
fn a_paint_outside_the_chunk_is_invalid() {
    let c = chunk(r#"paints: [(shape: Rect((30.0, 1.0), (31.0, 2.0)), color: "case")]"#);
    assert!(problems(&c).contains("paint 0"), "{}", problems(&c));
}

#[test]
#[ignore = "W9.7"]
fn an_arc_can_be_painted() {
    let c =
        chunk(r#"paints: [(shape: Curved([(4.0, 3.0), (8.0, 3.0)], [1.0, 0.0]), color: "mug")]"#);
    assert_eq!(problems(&c), "");
    assert!(!c.level().paints[0].shape.bulges.is_empty());
}
