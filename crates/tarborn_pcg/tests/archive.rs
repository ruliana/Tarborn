//! The MAP-Elites archive: a cell keeps at most `per_cell` chunks, a better
//! chunk replaces the worst in a full cell, and a worse one is dropped.

use std::collections::BTreeSet;

use tarborn_pcg::archive::{Archive, ArchiveParams, Placed};
use tarborn_pcg::beats::BeatKind;
use tarborn_pcg::{Chunk, assets_dir};

fn sample(diversity: f32) -> Chunk {
    let dir = assets_dir().join("chunks/library");
    let path = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "ron"))
        .min()
        .unwrap();
    let mut chunk = Chunk::from_ron(&std::fs::read_to_string(path).unwrap()).unwrap();
    for r in &mut chunk.routes {
        if let Some(s) = &mut r.scores {
            s.diversity = diversity;
        }
    }
    chunk
}

fn grams(chunk: &Chunk) -> Vec<BTreeSet<Vec<BeatKind>>> {
    vec![BTreeSet::new(); chunk.routes.len()]
}

#[test]
fn cells_keep_their_best_chunks() {
    let params = ArchiveParams {
        per_cell: 2,
        // Novelty against the archive depends on insert order; leave it out.
        novelty_weight: 0.0,
        ..ArchiveParams::default()
    };
    let key = (2, 1, 0, 0);
    let mut archive = Archive::default();
    for d in [0.4, 0.6] {
        let c = sample(d);
        assert_eq!(
            archive.insert(c.clone(), grams(&c), key, &params, 3),
            Placed::New
        );
    }
    let worse = sample(0.1);
    assert_eq!(
        archive.insert(worse.clone(), grams(&worse), key, &params, 3),
        Placed::Dropped
    );
    let better = sample(0.9);
    assert_eq!(
        archive.insert(better.clone(), grams(&better), key, &params, 3),
        Placed::Replaced
    );
    assert_eq!(archive.len(), 2);
    // The 0.4 chunk was the worst, so it is the one replaced.
    let mut kept: Vec<f32> = archive.cells[&key]
        .iter()
        .map(|e| e.chunk.routes[0].scores.unwrap().diversity)
        .collect();
    kept.sort_by(f32::total_cmp);
    assert_eq!(kept, vec![0.6, 0.9]);
    // Another cell has its own room.
    let other = sample(0.1);
    assert_eq!(
        archive.insert(other.clone(), grams(&other), (3, 1, 0, 0), &params, 3),
        Placed::New
    );
}

#[test]
fn a_chunk_is_keyed_by_sockets_size_and_band() {
    let c = sample(0.5);
    let grammar = tarborn_pcg::Grammar::default();
    let key = Archive::key(&c, 2, &grammar, &ArchiveParams::default());
    assert_eq!(key.0, c.sockets.len());
    assert_eq!(key.1, 2);
    assert!(key.3 < grammar.bands.len());
}
