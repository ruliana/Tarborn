//! The hand-made tutorial stage joins into one valid stage chunk.

use glam::Vec2;
use tarborn_pcg::{ChunkParams, Feature, Tutorial, assets_dir};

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
fn ramps_and_arcs_make_convex_pieces() {
    let params = ChunkParams::default();
    let ramp = Feature::Ramp {
        from: Vec2::new(0.0, 2.0),
        to: Vec2::new(4.0, 4.0),
        base: 1.0,
    };
    assert_eq!(ramp.ground(&params).len(), 1);
    let arc = Feature::Arc {
        center: Vec2::ZERO,
        radius: 10.0,
        from: 200.0,
        to: 340.0,
        thickness: 2.0,
    };
    // 140 degrees in pieces of at most `arc_piece_degrees`, all exact arcs.
    let pieces = arc.ground(&params);
    assert_eq!(
        pieces.len() as f32,
        (140.0 / params.arc_piece_degrees).ceil()
    );
    assert!(pieces.iter().all(|s| s.min_arc_radius().is_some()));
}

#[test]
fn a_piece_edited_in_the_editor_keeps_its_lesson_and_its_untouched_parts() {
    use tarborn_pcg::Piece;
    let params = ChunkParams::default();
    let dir = assets_dir().join("tutorial");
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == "tutorial.ron") {
            continue;
        }
        let piece = Piece::from_ron(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // Opened and saved unchanged: the same piece, ramps and all.
        assert_eq!(
            piece.with_chunk(&piece.to_chunk(&params)),
            piece,
            "{path:?}"
        );
        // A new sign changes the signs and nothing else.
        let mut chunk = piece.to_chunk(&params);
        chunk.notices.push(piece.notices[0].clone());
        let edited = piece.with_chunk(&chunk);
        assert_eq!(edited.notices.len(), piece.notices.len() + 1);
        assert_eq!(edited.features, piece.features);
        assert_eq!(edited.skills, piece.skills);
        // It writes out and reads back.
        assert_eq!(Piece::from_ron(&edited.to_ron()).unwrap(), edited);
    }
}
