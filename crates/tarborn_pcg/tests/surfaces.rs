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

/// A half-round hill of radius 4 on the floor at x = 10, solid inside.
fn dome(e: &mut Editor) {
    assert!(e.add_arc_points(V(10.0, 1.0), V(14.0, 1.0), V(6.0, 1.0), 0, false));
}

#[test]
fn spikes_and_coats_follow_an_arc_exactly() {
    let mut e = blank();
    dome(&mut e);
    // The whole curved surface, from the top of the hill.
    assert!(e.add_surface(SurfaceProperty::Spikes, V(10.0, 5.0), None));
    assert!(e.add_surface(SurfaceProperty::Bouncy, V(10.0, 5.0), Some(V(11.0, 4.9))));
    let spikes = ChunkParams::default().spike_height;
    assert!(!e.chunk.hazards.is_empty() && !e.chunk.coats.is_empty());
    // Every spike slab is two exact arcs, 4 m and 4 m + the spike height
    // round the hill's centre; none is a polygon.
    for shape in &e.chunk.hazards {
        let solid = shape.solid();
        let mut radii: Vec<f32> = solid
            .edges()
            .filter_map(|edge| match edge {
                tarborn_sim::level::Edge::Arc { radius, center, .. } => {
                    assert!(center.distance(V(10.0, 1.0)) < 1e-3, "{center}");
                    Some(radius)
                }
                _ => None,
            })
            .collect();
        radii.sort_by(f32::total_cmp);
        assert_eq!(radii.len(), 2, "{shape:?}");
        assert!((radii[0] - 4.0).abs() < 1e-3 && (radii[1] - 4.0 - spikes).abs() < 1e-3);
    }
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    // The spikes are in the simulation, and standing on the surface hurts.
    let sim = e.chunk.sim();
    // (Off the seam between two pieces, which a point of no size can miss.)
    let on_top = V(10.0, 1.0) + Vec2::from_angle(80f32.to_radians()) * (4.0 + 0.5 * spikes);
    assert!(
        sim.hazards
            .iter()
            .any(|h| h.penetration(on_top, 0.0).is_some())
    );
    assert!(
        !sim.hazards
            .iter()
            .any(|h| h.penetration(V(10.0, 4.5), 0.0).is_some())
    );
}

#[test]
fn arc_surfaces_survive_saving_and_loading_and_the_ground_going() {
    let mut e = blank();
    dome(&mut e);
    assert!(e.add_surface(SurfaceProperty::Slippery, V(10.0, 5.0), None));
    let loaded = Chunk::from_ron(&e.chunk.to_ron()).unwrap();
    assert_eq!(loaded.features, e.chunk.features);
    assert_eq!(loaded.coats, e.chunk.coats);
    // Take the hill away: the oil goes with the ground it lay on.
    assert!(e.delete_at(V(10.0, 4.0)));
    assert!(e.chunk.coats.is_empty());
    assert!(
        !e.chunk
            .features
            .iter()
            .any(|f| matches!(f, Feature::Surface { .. }))
    );
    assert!(e.problems().is_empty(), "{:?}", e.problems());
}

#[test]
fn an_arcs_underside_takes_coats_too() {
    let mut e = blank();
    // The bottom half of a round band round (10, 8), solid inside: its
    // outside faces down, and the air is below it.
    assert!(e.add_arc_points(V(10.0, 8.0), V(6.0, 8.0), V(14.0, 8.0), 2, false));
    assert!(e.add_surface(SurfaceProperty::Slippery, V(10.0, 4.0), None));
    assert!(!e.chunk.coats.is_empty());
    let coat = ChunkParams::default().coat_height;
    for c in &e.chunk.coats {
        let solid = c.shape.solid();
        let mut radii: Vec<f32> = solid
            .edges()
            .filter_map(|edge| match edge {
                tarborn_sim::level::Edge::Arc { radius, .. } => Some(radius),
                _ => None,
            })
            .collect();
        radii.sort_by(f32::total_cmp);
        assert!((radii[0] - 4.0).abs() < 1e-3 && (radii[1] - 4.0 - coat).abs() < 1e-3);
    }
    // The coat hangs just below the lowest point.
    let sim = e.chunk.sim();
    let below = V(10.0, 8.0) + Vec2::from_angle(260f32.to_radians()) * (4.0 + 0.5 * coat);
    assert!(
        sim.level
            .solids
            .iter()
            .any(|s| { s.surface == SurfaceKind::Slippery && s.penetration(below, 0.0).is_some() })
    );
}

#[test]
fn a_coat_lies_in_a_bowl_on_its_concave_surface() {
    use tarborn_sim::level::Edge;
    let mut e = blank();
    // A bowl: the bottom half of a band outside radius 4 round (10, 8).
    // Its surface runs right to left, so the air is on the right.
    e.chunk.features.push(Feature::Arc {
        center: V(10.0, 8.0),
        radius: 4.0,
        from: 180.0,
        to: 360.0,
        thickness: 1.0,
    });
    let bowl = Edge::arc(V(10.0, 8.0), 4.0, 0.0, -std::f32::consts::PI);
    e.chunk.features.push(Feature::Surface {
        property: SurfaceProperty::Slippery,
        path: vec![bowl.from(), bowl.to()],
        bulges: vec![bowl.bulge()],
    });
    e.chunk.compile(&ChunkParams::default());
    assert!(!e.chunk.coats.is_empty());
    let coat = ChunkParams::default().coat_height;
    for c in &e.chunk.coats {
        let mut radii: Vec<f32> = c
            .shape
            .solid()
            .edges()
            .filter_map(|edge| match edge {
                Edge::Arc { radius, .. } => Some(radius),
                _ => None,
            })
            .collect();
        radii.sort_by(f32::total_cmp);
        // Between the surface and the air above it: 4 m and 4 m less the coat.
        assert!((radii[1] - 4.0).abs() < 1e-3 && (radii[0] - 4.0 + coat).abs() < 1e-3);
    }
    let sim = e.chunk.sim();
    let in_the_coat = V(10.0, 8.0) + Vec2::from_angle(260f32.to_radians()) * (4.0 - 0.5 * coat);
    assert!(sim.level.solids.iter().any(|s| {
        s.surface == SurfaceKind::Slippery && s.penetration(in_the_coat, 0.0).is_some()
    }));
}

#[test]
fn the_smallest_arc_is_never_tighter_than_tar_can_follow() {
    // The corner rule in feel.ron must let Tar round every arc the chunk
    // parameters allow; retuning either number keeps this true or fails here.
    let feel = tarborn_sim::FeelParams::built_in();
    assert!(
        ChunkParams::default().min_arc_radius >= feel.tightest_cling_radius(),
        "min_arc_radius must be at least {}",
        feel.tightest_cling_radius()
    );
}
