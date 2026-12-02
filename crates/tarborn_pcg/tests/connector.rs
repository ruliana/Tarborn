//! The connector coverage table, and proposals for the pairs it lacks.

use tarborn_pcg::connector::{self, ConnectParams, Pair, propose};
use tarborn_pcg::library::Library;
use tarborn_pcg::{ChunkParams, Grammar, Opening, RoleParams, assets_dir, chunk_dir};

fn load(index: &str, dir: &str) -> Vec<tarborn_pcg::Chunk> {
    Library::load(&assets_dir().join(index))
        .unwrap()
        .load_chunks(&chunk_dir(dir), &ChunkParams::default())
        .unwrap()
}

#[test]
fn every_ordered_pair_of_different_openings_is_in_the_table() {
    assert_eq!(
        Pair::all().len(),
        Opening::ALL.len() * (Opening::ALL.len() - 1)
    );
}

#[test]
fn shipped_connectors_cover_what_the_table_says() {
    let mut all = load("pcg/library.ron", "library");
    all.extend(load("pcg/connectors.ron", "connectors"));
    let params = ConnectParams::default();
    let roles = RoleParams::default();
    let table = connector::table(&all, &roles, &params);
    let missing = table.missing();
    for (pair, ids) in &table.covered {
        assert_eq!(ids.len() < table.wanted, missing.contains(pair));
        for id in ids {
            let chunk = all.iter().find(|c| &c.id == id).unwrap();
            assert!(chunk.enemies.is_empty(), "{id} has enemies");
        }
    }
    assert!(table.covered.values().filter(|v| !v.is_empty()).count() >= 14);
}

#[test]
fn proposals_are_valid_one_screen_derivations() {
    let grammar = Grammar::default();
    let params = ConnectParams::default();
    for pair in Pair::all() {
        let Some(d) = propose(pair, 0, &params.sections, &grammar, params.seed) else {
            continue;
        };
        assert_eq!(d.cells.len(), 1);
        assert!(d.cells[0].enemies.is_empty());
        assert_eq!(d.sockets, vec![(0, pair.entry), (0, pair.exit)]);
        d.check(&grammar).unwrap();
    }
}
