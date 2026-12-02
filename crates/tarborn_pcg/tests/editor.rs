//! The chunk editor's document: edits snap, undo, and stay valid chunks.

use glam::Vec2;
use tarborn_pcg::editor::{Editor, EditorParams, Hang, Picked};
use tarborn_pcg::{ChunkParams, Feature, Route, Shape, Side, SocketKind, SurfaceProperty};
use tarborn_sim::EnemyKind;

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
fn a_blank_chunk_is_a_valid_room_with_two_sockets() {
    let e = blank();
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    assert_eq!(e.chunk.sockets.len(), 2);
    assert_eq!(e.chunk.bounds.1, V(22.0, 12.0));
    assert!(!e.dirty);
}

#[test]
fn painting_snaps_and_undo_redo_walk_the_history() {
    let mut e = blank();
    let before = e.chunk.solids.len();
    assert!(e.paint_box(V(5.1, 1.9), V(8.4, 3.2)));
    assert_eq!(
        e.chunk.solids.last(),
        Some(&Shape::Rect(V(5.0, 2.0), V(8.5, 3.0)))
    );
    assert!(e.dirty);
    assert!(e.undo());
    assert_eq!(e.chunk.solids.len(), before);
    assert!(e.redo());
    assert_eq!(e.chunk.solids.len(), before + 1);
    // A change after an undo drops the redo branch.
    e.undo();
    e.paint_box(V(1.0, 1.0), V(2.0, 2.0));
    assert!(!e.can_redo());
    // A box with no area changes nothing and records nothing.
    let depth = e.undo_depth();
    assert!(!e.paint_box(V(3.0, 3.0), V(3.0, 5.0)));
    assert_eq!(e.undo_depth(), depth);
}

/// The boxes of ground that make the floor (0..1 high).
fn floor_boxes(e: &Editor) -> Vec<(Vec2, Vec2)> {
    e.chunk
        .features
        .iter()
        .filter_map(|f| match f {
            Feature::Rect(a, b) if a.y == 0.0 && b.y == 1.0 => Some((*a, *b)),
            _ => None,
        })
        .collect()
}

#[test]
fn erasing_cuts_boxes_exactly_and_leaves_curves_alone() {
    let mut e = blank();
    // Cut a pit out of the floor (a 22 x 1 box at y 0..1).
    assert!(e.erase_box(V(8.0, 0.0), V(11.0, 1.0)));
    assert_eq!(
        floor_boxes(&e),
        vec![(V(0.0, 0.0), V(8.0, 1.0)), (V(11.0, 0.0), V(22.0, 1.0))]
    );
    // A cut that takes only the top half leaves the bottom half, exactly.
    let mut e = blank();
    assert!(e.erase_box(V(0.0, 0.5), V(22.0, 1.0)));
    assert_eq!(floor_boxes(&e), vec![]);
    assert!(
        e.chunk
            .features
            .contains(&Feature::Rect(V(0.0, 0.0), V(22.0, 0.5)))
    );
    // A slope the box touches is not cut, nor removed: delete takes it whole.
    let mut e = blank();
    e.add_slope(V(6.0, 1.0), V(10.0, 3.0), Hang::Floor);
    let n = e.chunk.features.len();
    e.erase_box(V(9.0, 1.0), V(10.0, 2.0));
    assert_eq!(e.chunk.features.len(), n);
    assert!(e.delete_at(V(9.5, 1.2)));
    assert_eq!(e.chunk.features.len(), n - 1);
}

#[test]
fn slopes_are_one_ramp_either_way_up() {
    let mut e = blank();
    assert!(e.add_slope(V(6.0, 1.0), V(10.0, 3.0), Hang::Floor));
    assert!(e.add_slope(V(14.0, 3.0), V(12.0, 1.0), Hang::Floor));
    assert!(e.add_slope(V(6.0, 11.0), V(9.0, 9.0), Hang::Ceiling));
    assert!(!e.add_slope(V(6.0, 1.0), V(10.0, 1.0), Hang::Floor));
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    assert_eq!(
        e.chunk.features[4],
        Feature::Ramp {
            from: V(6.0, 1.0),
            to: V(10.0, 3.0),
            base: 1.0
        }
    );
    // Compiled, it is the right triangle (corners counter-clockwise).
    let Shape::Poly(up) = &e.chunk.solids[4] else {
        panic!()
    };
    assert_eq!(up, &vec![V(10.0, 1.0), V(10.0, 3.0), V(6.0, 1.0)]);
}

/// A half-round hill of radius 4 on the floor at x = 10.
fn dome(e: &mut Editor) -> bool {
    e.add_arc_points(V(10.0, 1.0), V(14.0, 1.0), V(6.0, 1.0), 0, false)
}

#[test]
fn an_arc_is_one_feature_made_of_exact_arcs() {
    let mut e = blank();
    let (n, f) = (e.chunk.solids.len(), e.chunk.features.len());
    assert!(dome(&mut e));
    assert_eq!(e.chunk.features.len(), f + 1);
    // Half a turn in pieces of at most `arc_piece_degrees`, every one an
    // exact arc of the circle.
    let p = ChunkParams::default();
    let pieces = e.chunk.solids.len() - n;
    assert_eq!(pieces as f32, (180.0 / p.arc_piece_degrees).ceil());
    for shape in &e.chunk.solids[n..] {
        assert!(matches!(shape, Shape::Curved(..)), "{shape:?}");
        let radius = shape.solid().min_arc_radius().unwrap();
        assert!((radius - 4.0).abs() < 1e-4, "{radius}");
    }
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    // Deleting it takes every piece.
    assert!(e.delete_at(V(10.0, 4.0)));
    assert_eq!(e.chunk.solids.len(), n);
    // Nonsense arcs change nothing.
    assert!(!e.add_arc_points(V(10.0, 5.0), V(10.0, 5.0), V(12.0, 5.0), 1, false));
}

#[test]
fn arcs_follow_three_points_and_a_thickness_in_squares() {
    let mut e = blank();
    let n = e.chunk.solids.len();
    // Centre, start on the right, end straight above: a quarter, the short way.
    let (c, r, from, to) = e
        .arc_points(V(10.0, 1.0), V(14.0, 1.0), V(10.0, 5.0), false)
        .unwrap();
    assert_eq!((c, r, from, to), (V(10.0, 1.0), 4.0, 0.0, 90.0));
    // The end angle snaps to the angle step.
    let (_, _, _, to) = e
        .arc_points(V(10.0, 1.0), V(14.0, 1.0), V(14.0, 5.9), false)
        .unwrap();
    assert_eq!(to, 45.0);
    // Flipped it goes the long way round, clockwise.
    let (_, _, from, to) = e
        .arc_points(V(10.0, 1.0), V(14.0, 1.0), V(10.0, 5.0), true)
        .unwrap();
    assert_eq!((from, to), (0.0, -270.0));
    // Two squares thick is one metre on a half-metre grid.
    assert!(e.add_arc_points(V(10.0, 1.0), V(14.0, 1.0), V(10.0, 5.0), 2, false));
    let inner = e.chunk.solids[n].solid().min_arc_radius().unwrap();
    assert!((inner - 3.0).abs() < 1e-3, "{inner}");
    // An arc tighter than the minimum radius is refused, and a strip that
    // would leave one on its inside is filled to the centre instead.
    let min = ChunkParams::default().min_arc_radius;
    assert!(
        e.arc_points(V(10.0, 1.0), V(10.0 + min * 0.5, 1.0), V(10.0, 5.0), false)
            .is_none()
    );
    let Some(Feature::Arc { thickness, .. }) =
        e.arc_feature(V(10.0, 1.0), V(14.0, 1.0), V(10.0, 5.0), 7, false)
    else {
        panic!()
    };
    assert_eq!(thickness, -4.0);
    // Zero squares fills it.
    assert!(e.add_arc_points(V(10.0, 1.0), V(14.0, 1.0), V(10.0, 5.0), 0, false));
    // Nonsense: no radius, or no sweep.
    assert!(!e.add_arc_points(V(10.0, 1.0), V(10.0, 1.0), V(10.0, 5.0), 1, false));
    assert!(!e.add_arc_points(V(10.0, 1.0), V(14.0, 1.0), V(15.0, 1.0), 1, false));
}

fn hazard_span(e: &Editor) -> (Vec2, Vec2) {
    let mut lo = Vec2::splat(f32::MAX);
    let mut hi = Vec2::splat(f32::MIN);
    for h in &e.chunk.hazards {
        let Shape::Poly(v) = h else { panic!("{h:?}") };
        for p in v {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    (lo, hi)
}

#[test]
fn spikes_cover_a_surface_up_to_the_next_angle() {
    let mut e = blank();
    // A block on the floor makes square corners either side of the open floor.
    e.paint_box(V(12.0, 1.0), V(15.0, 4.0));
    assert!(e.add_surface(SurfaceProperty::Spikes, V(6.0, 1.0), None));
    let (lo, hi) = hazard_span(&e);
    // Small: a fraction of a square deep, and only the floor up to the block.
    assert!(
        (hi.y - 1.3).abs() < 1e-3 && (lo.y - 1.0).abs() < 1e-3,
        "{lo} {hi}"
    );
    assert!((hi.x - 12.0).abs() < 0.1, "{hi}");
    assert!(lo.x < 2.0, "{lo}");
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    // Dragging covers only the stretch between the two points.
    let mut e = blank();
    assert!(e.add_surface(SurfaceProperty::Spikes, V(5.0, 1.0), Some(V(9.0, 1.0))));
    let (lo, hi) = hazard_span(&e);
    assert!(
        (lo.x - 5.0).abs() < 1e-3 && (hi.x - 9.0).abs() < 1e-3,
        "{lo} {hi}"
    );
    // Nothing near: nothing placed.
    assert!(!e.add_surface(SurfaceProperty::Spikes, V(10.0, 8.0), None));
}

#[test]
fn spikes_follow_an_arc_as_one_surface_and_the_top_of_a_wall_too() {
    let mut e = blank();
    assert!(dome(&mut e));
    assert!(e.add_surface(SurfaceProperty::Spikes, V(10.0, 5.0), None));
    let (lo, hi) = hazard_span(&e);
    // The whole dome is covered (x from 6 to 14), and it ends where the dome meets the floor.
    assert!(lo.x < 6.2 && hi.x > 13.8, "{lo} {hi}");
    assert!(hi.y < 5.31 + 1e-3, "{hi}");
    assert!(e.problems().is_empty(), "{:?}", e.problems());
}

#[test]
fn signs_are_placed_edited_picked_and_saved_with_the_chunk() {
    let mut e = blank();
    let i = e.add_notice(V(5.2, 1.0), "Once", "upon a time").unwrap();
    assert_eq!(e.chunk.notices[i].at, V(5.0, 1.0));
    assert_eq!(e.pick(V(5.1, 1.2)), Some(Picked::Notice(i)));
    assert!(e.set_notice(i, "Twice", "again"));
    assert!(!e.set_notice(i, "Twice", "again"));
    assert!(e.flip_notice(i));
    assert_eq!(e.chunk.notices[i].points, V(-1.0, 0.0));
    // They survive RON and undo.
    let text = ron::to_string(&e.chunk).unwrap();
    assert!(tarborn_pcg::Chunk::from_ron(&text).unwrap().notices[0].text == "again");
    e.undo();
    e.undo();
    assert_eq!(e.chunk.notices[0].title, "Once");
    assert!(e.delete(Picked::Notice(0)));
    assert!(e.chunk.notices.is_empty());
}

#[test]
fn sockets_snap_to_a_border_and_deleting_one_renumbers_the_routes() {
    let mut e = blank();
    // Drag along the top border: a drop socket.
    assert!(e.add_socket(V(5.2, 11.8), V(8.1, 11.9), SocketKind::Drop));
    let s = e.chunk.sockets[2];
    assert_eq!(s.side, Side::Top);
    assert_eq!((s.at, s.width), (6.5, 3.0));
    e.chunk.routes = vec![
        Route {
            from: 0,
            to: 2,
            scores: None,
            band: None,
            shortcut: false,
            sticky: false,
            pacifist: None,
        },
        Route {
            from: 2,
            to: 1,
            scores: None,
            band: None,
            shortcut: false,
            sticky: false,
            pacifist: None,
        },
    ];
    e.add_via(2, 1, V(14.0, 2.0));
    assert!(e.delete(Picked::Socket(0)));
    assert_eq!(e.chunk.sockets.len(), 2);
    assert!(e.chunk.routes.is_empty());
    assert_eq!(e.chunk.via[0].from, 1);
}

#[test]
fn picking_prefers_things_over_ground_and_the_topmost_solid() {
    let mut e = blank();
    e.add_enemy(EnemyKind::Guard, V(10.0, 1.4), -1.0);
    e.paint_box(V(9.0, 1.0), V(12.0, 3.0));
    assert_eq!(e.pick(V(10.2, 1.5)), Some(Picked::Enemy(0)));
    assert_eq!(e.pick(V(11.5, 2.5)), Some(Picked::Feature(4)));
    assert_eq!(e.pick(V(15.0, 6.0)), None);
    assert_eq!(e.pick(e.chunk.spawn.unwrap()), Some(Picked::Spawn));
    assert!(e.delete_at(V(10.2, 1.5)));
    assert!(e.chunk.enemies.is_empty());
    assert!(!e.delete_at(V(15.0, 6.0)));
}

#[test]
fn the_chunk_round_trips_through_ron_as_the_generator_writes_it() {
    let mut e = blank();
    e.add_slope(V(6.0, 1.0), V(10.0, 3.0), Hang::Floor);
    e.add_enemy(EnemyKind::Grub, V(12.0, 2.0), 1.0);
    let text = e.chunk.to_ron();
    assert_eq!(tarborn_pcg::Chunk::from_ron(&text).unwrap(), e.chunk);
}

#[test]
fn an_edited_room_with_a_slope_and_a_hill_is_proven_by_the_bots() {
    use tarborn_pcg::check::{CheckParams, Checker};
    use tarborn_pcg::metrics::{MetricParams, Metrics};
    use tarborn_pcg::{BeatParams, Planner, PlannerParams, RealiseParams, Verifier, VerifyParams};
    let mut e = blank();
    e.add_slope(V(6.0, 1.0), V(9.0, 2.5), Hang::Floor);
    e.add_arc_points(V(14.0, 1.0), V(16.0, 1.0), V(12.0, 1.0), 0, false);
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    let beats = BeatParams::default();
    let checker = Checker::new(
        CheckParams::default(),
        ChunkParams::default(),
        Verifier::new(
            VerifyParams::default(),
            RealiseParams::default(),
            Planner::new(PlannerParams::default(), beats.clone()),
            Metrics::new(MetricParams::default(), beats),
        ),
    );
    let prepared = checker.prepare(&e.chunk).unwrap();
    let route = checker.check_route(&prepared, 0, 1);
    assert!(route.passed(), "{route:?}");
}

#[test]
fn spikes_stand_on_their_ground_and_go_when_it_does() {
    let mut e = blank();
    assert!(e.add_surface(SurfaceProperty::Spikes, V(5.0, 1.0), Some(V(9.0, 1.0))));
    assert!(matches!(
        e.chunk.features.last(),
        Some(Feature::Surface {
            property: SurfaceProperty::Spikes,
            ..
        })
    ));
    assert_eq!(e.chunk.hazards.len(), 1);
    // Cut the ground out from under the middle: the spikes split round the gap.
    assert!(e.erase_box(V(6.5, 0.0), V(7.5, 1.0)));
    let spikes = e
        .chunk
        .features
        .iter()
        .filter(|f| {
            matches!(
                f,
                Feature::Surface {
                    property: SurfaceProperty::Spikes,
                    ..
                }
            )
        })
        .count();
    assert_eq!(spikes, 2);
    // Cut all of it: they are gone, with no hazard left floating.
    assert!(e.erase_box(V(0.0, 0.0), V(22.0, 1.0)));
    assert!(e.chunk.hazards.is_empty());
    // And an undo brings it all back.
    assert!(e.undo());
    assert_eq!(e.chunk.hazards.len(), 2);
}

#[test]
fn only_features_are_saved_and_the_polygons_are_compiled_from_them() {
    let mut e = blank();
    dome(&mut e);
    e.add_surface(SurfaceProperty::Spikes, V(10.0, 5.0), None);
    let text = e.chunk.to_ron();
    let solids = text.lines().filter(|l| l.contains("solids:")).count();
    assert_eq!(solids, 0, "{text}");
    assert!(text.contains("Arc"));
    let loaded = tarborn_pcg::Chunk::from_ron(&text).unwrap();
    assert_eq!(loaded.solids, e.chunk.solids);
    assert_eq!(loaded.hazards, e.chunk.hazards);
}

#[test]
fn a_generated_chunk_is_adopted_into_features_without_changing_what_it_is() {
    let mut chunk = blank().chunk;
    chunk.features.clear();
    let before = chunk.solids.clone();
    let e = Editor::new(chunk, EditorParams::default(), ChunkParams::default());
    assert_eq!(e.chunk.solids, before);
    assert_eq!(e.chunk.features.len(), before.len());
}

#[test]
fn the_rules_that_must_agree_do_agree() {
    let (chunk, editor) = (ChunkParams::default(), EditorParams::default());
    // The edges the editor lays spikes along are an arc drawn as chords. At
    // the tightest arc no chord turns more than the spike corner limit, so a
    // curve is one surface for the spikes.
    let step = 2.0 * (1.0 - chunk.arc_tolerance / chunk.min_arc_radius).acos();
    assert!(editor.surface_corner_degrees > step.to_degrees());
    // The generator's spikes stand as deep as the editor's.
    let realise = tarborn_pcg::RealiseParams::default();
    assert_eq!(realise.spike_height, chunk.spike_height);
    assert_eq!(realise.coat_height, chunk.coat_height);
}

#[test]
fn one_click_on_the_top_of_a_box_covers_it_with_spikes() {
    let mut e = blank();
    assert!(e.paint_box(V(8.0, 1.0), V(12.0, 2.0)));
    // A click a little above the box's top edge, as a mouse lands.
    assert!(
        e.add_surface(SurfaceProperty::Spikes, V(10.1, 2.25), None),
        "no surface found"
    );
    assert!(!e.chunk.hazards.is_empty());
    let (lo, hi) = hazard_span(&e);
    assert!(
        (lo.x - 8.0).abs() < 0.1 && (hi.x - 12.0).abs() < 0.1,
        "{lo} {hi}"
    );
}
