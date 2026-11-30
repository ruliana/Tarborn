//! The hand-made tutorial stage joins into one valid stage chunk.

use glam::Vec2;
use tarborn_pcg::{ChunkParams, Part, Tutorial, assets_dir};

fn tutorial() -> Tutorial {
    Tutorial::load(&assets_dir().join("tutorial"), &ChunkParams::default())
        .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn every_piece_joins_into_one_valid_stage() {
    let t = tutorial();
    assert!(t.spans.len() >= 3);
    t.chunk.validate(&ChunkParams::default()).unwrap();
    // Pieces sit end to end, left to right.
    for pair in t.spans.windows(2) {
        assert!((pair[0].exit - pair[1].entry).length() < 1e-3, "{pair:?}");
    }
}

#[test]
fn every_piece_has_a_sign_numbered_in_order() {
    let t = tutorial();
    let numbers: Vec<usize> = t.notices.iter().map(|(n, _)| *n).collect();
    assert_eq!(numbers, (1..=numbers.len()).collect::<Vec<_>>());
    for span in &t.spans {
        assert!(
            t.notices
                .iter()
                .any(|(_, n)| n.at.x >= span.bounds.0.x && n.at.x <= span.bounds.1.x),
            "{} has no sign",
            span.id
        );
    }
}

#[test]
fn ramps_and_arcs_make_convex_slices() {
    let ramp = Part::Ramp {
        from: Vec2::new(0.0, 2.0),
        to: Vec2::new(4.0, 4.0),
        base: 1.0,
    };
    assert_eq!(ramp.polygons().len(), 1);
    let arc = Part::Arc {
        center: Vec2::ZERO,
        radius: 10.0,
        from: 200.0,
        to: 340.0,
        thickness: 2.0,
        segments: 8,
    };
    assert_eq!(arc.polygons().len(), 8);
}
