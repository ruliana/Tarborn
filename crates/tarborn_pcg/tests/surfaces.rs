//! Surface properties as features: spikes, oil and cushions are one concept.

use glam::Vec2;
use tarborn_pcg::editor::{Editor, EditorParams};
use tarborn_pcg::{Chunk, ChunkParams, Feature, SurfaceProperty};
use tarborn_sim::SurfaceKind;

const V: fn(f32, f32) -> Vec2 = Vec2::new;

fn blank() -> Editor {
    Editor::blank(
        "t",
        (1, 1),
        V(22.0, 12.0),
        EditorParams::default(),
        ChunkParams::default(),
    )
}

#[test]
fn each_property_lies_on_the_ground_as_its_own_kind_of_thing() {
    let mut e = blank();
    assert!(e.add_surface(SurfaceProperty::Slippery, V(5.0, 1.0), Some(V(9.0, 1.0))));
    assert!(e.add_surface(SurfaceProperty::Bouncy, V(12.0, 1.0), Some(V(16.0, 1.0))));
    assert!(e.add_surface(SurfaceProperty::Spikes, V(17.0, 1.0), Some(V(19.0, 1.0))));
    let kinds: Vec<SurfaceKind> = e.chunk.coats.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [SurfaceKind::Slippery, SurfaceKind::Bouncy]);
    assert_eq!(e.chunk.hazards.len(), 1);
    // Coats are thin slabs on the surface, thicker than the blob's reach
    // into the ground below them.
    let height = ChunkParams::default().coat_height;
    for c in &e.chunk.coats {
        let vs = c.shape.vertices();
        let top = vs.iter().map(|v| v.y).fold(f32::MIN, f32::max);
        assert!((top - (1.0 + height)).abs() < 1e-3, "{top}");
    }
    assert!(e.problems().is_empty(), "{:?}", e.problems());
}

#[test]
fn coats_reach_the_simulation_as_surfaces_of_that_kind() {
    let mut e = blank();
    e.add_surface(SurfaceProperty::Slippery, V(5.0, 1.0), Some(V(9.0, 1.0)));
    let level = e.chunk.level();
    assert_eq!(
        level
            .solids
            .iter()
            .filter(|s| s.surface == SurfaceKind::Slippery)
            .count(),
        1
    );
    assert!(
        level
            .solids
            .iter()
            .filter(|s| s.surface == SurfaceKind::Plain)
            .count()
            > 1
    );
}

#[test]
fn a_coat_goes_with_the_ground_under_it_and_comes_back_with_it() {
    let mut e = blank();
    e.add_surface(SurfaceProperty::Bouncy, V(5.0, 1.0), Some(V(9.0, 1.0)));
    assert_eq!(e.chunk.coats.len(), 1);
    // Cut the ground out from under the middle: the cushion splits round it.
    e.erase_box(V(6.5, 0.0), V(7.5, 1.5));
    let cushions = e
        .chunk
        .features
        .iter()
        .filter(|f| {
            matches!(
                f,
                Feature::Surface {
                    property: SurfaceProperty::Bouncy,
                    ..
                }
            )
        })
        .count();
    assert_eq!(cushions, 2);
}

#[test]
fn coats_survive_saving_and_loading() {
    let mut e = blank();
    e.add_surface(SurfaceProperty::Slippery, V(5.0, 1.0), Some(V(9.0, 1.0)));
    let text = e.chunk.to_ron();
    let loaded = Chunk::from_ron(&text).unwrap();
    assert_eq!(loaded.coats, e.chunk.coats);
    assert_eq!(loaded.features, e.chunk.features);
}

#[test]
fn the_surfaces_room_loads_and_has_every_property() {
    let text = include_str!("../../tarborn/assets/chunks/rooms/surfaces.ron");
    let chunk = Chunk::from_ron(text).unwrap();
    chunk.validate(&ChunkParams::default()).unwrap();
    assert!(chunk.coats.iter().any(|c| c.kind == SurfaceKind::Slippery));
    assert!(chunk.coats.iter().any(|c| c.kind == SurfaceKind::Bouncy));
    assert!(!chunk.hazards.is_empty());
}
