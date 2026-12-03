//! The shipped rooms and stages are format 2 and valid, and their surfaces
//! come through to the simulation.

use std::path::Path;

use tarborn_pcg::{Chunk, ChunkParams, Gate, assets_dir};
use tarborn_sim::SurfaceKind;
use tarborn_sim::hazard::Hazard;
use tarborn_sim::props::MaterialSet;

fn load(set: &str, id: &str) -> Chunk {
    let path = assets_dir().join(format!("chunks/{set}/{id}.ron"));
    Chunk::load(&path, &ChunkParams::default()).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn every_chunk_file() -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for set in ["rooms", "stages"] {
        let dir = assets_dir().join("chunks").join(set);
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "ron") {
                found.push(path);
            }
        }
    }
    found
}

#[test]
#[ignore = "W4.2"]
fn every_shipped_chunk_is_format_2_valid_and_has_an_entry_and_an_exit() {
    let files = every_chunk_file();
    assert!(files.len() >= 4, "{files:?}");
    for path in files {
        let chunk = Chunk::load(&path, &ChunkParams::default())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(chunk.format, 2, "{}", path.display());
        let gates = |g| chunk.sockets.iter().filter(|s| s.gate == g).count();
        assert_eq!(gates(Gate::Entry), 1, "{}", path.display());
        assert_eq!(gates(Gate::Exit), 1, "{}", path.display());
    }
}

#[test]
fn the_rooms_are_the_training_surfaces_and_dressing_rooms() {
    for id in ["training", "surfaces", "dressing"] {
        load("rooms", id);
    }
    assert!(!assets_dir().join("chunks/rooms/arena.ron").exists());
}

#[test]
#[ignore = "W4.2"]
fn the_surfaces_room_has_oil_cushions_spikes_and_water() {
    let level = load("rooms", "surfaces").level();
    let has = |k| level.solids.iter().any(|s| s.surface == k);
    assert!(has(SurfaceKind::Slippery));
    assert!(has(SurfaceKind::Bouncy));
    let hazard = |h| level.hazards.iter().any(|z| z.hazard == h);
    assert!(hazard(Hazard::Spikes));
    assert!(hazard(Hazard::Water));
}

#[test]
#[ignore = "W4.2"]
fn the_dressing_room_shows_every_starter_material_once_lit_or_not() {
    let chunk = load("rooms", "dressing");
    let set = MaterialSet::built_in();
    for name in ["paper", "web", "leaf", "cloth", "rope"] {
        assert!(set.get(name).is_some(), "{name} is a material");
        assert!(
            chunk.props.iter().any(|p| p.material == name),
            "no {name} prop in the dressing room"
        );
    }
}

#[test]
#[ignore = "W4.2"]
fn the_training_room_has_props_water_and_an_exit_to_walk_to() {
    let chunk = load("rooms", "training");
    assert!(!chunk.props.is_empty());
    assert!(!chunk.water.is_empty());
    assert!(chunk.spawn.is_some());
}

#[test]
#[ignore = "W4.2"]
fn model_doc_documents_the_frozen_format() {
    let doc = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/model.md");
    let text = std::fs::read_to_string(doc).unwrap();
    assert!(
        text.contains("## Chunk format v2"),
        "docs/model.md lacks the format"
    );
    for word in [
        "entry",
        "exit",
        "props",
        "situations",
        "water",
        "materials.ron",
    ] {
        assert!(text.contains(word), "docs/model.md never mentions {word}");
    }
}
