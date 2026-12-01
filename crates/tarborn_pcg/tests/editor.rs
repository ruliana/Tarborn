//! The chunk editor's document: edits snap, undo, and stay valid chunks.

use glam::Vec2;
use tarborn_pcg::editor::{Editor, EditorParams, Hang, Picked};
use tarborn_pcg::{ChunkParams, Route, Shape, Side, SocketKind};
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

#[test]
fn erasing_cuts_boxes_and_drops_slivers() {
    let mut e = blank();
    // Cut a pit out of the floor (a 22 x 1 box at y 0..1).
    assert!(e.erase_box(V(8.0, 0.0), V(11.0, 1.0)));
    let floor: Vec<_> = e
        .chunk
        .solids
        .iter()
        .filter(|s| matches!(s, Shape::Rect(a, b) if b.y <= 1.0 && a.y == 0.0))
        .collect();
    assert_eq!(floor.len(), 2);
    // A cut that leaves a sliver thinner than min_extent keeps no sliver.
    let mut e = blank();
    e.erase_box(V(0.0, 0.5), V(22.0, 1.0));
    assert!(e.chunk.solids.iter().all(|s| match s {
        Shape::Rect(a, b) => b.y - a.y >= e.params.min_extent,
        _ => true,
    }));
    // A slope the box touches goes whole.
    let mut e = blank();
    e.add_slope(V(6.0, 1.0), V(10.0, 3.0), Hang::Floor);
    let n = e.chunk.solids.len();
    assert!(e.erase_box(V(9.0, 1.0), V(10.0, 2.0)));
    assert_eq!(e.chunk.solids.len(), n - 1);
}

#[test]
fn slopes_are_convex_triangles_either_way_up() {
    let mut e = blank();
    assert!(e.add_slope(V(6.0, 1.0), V(10.0, 3.0), Hang::Floor));
    assert!(e.add_slope(V(14.0, 3.0), V(12.0, 1.0), Hang::Floor));
    assert!(e.add_slope(V(6.0, 11.0), V(9.0, 9.0), Hang::Ceiling));
    assert!(!e.add_slope(V(6.0, 1.0), V(10.0, 1.0), Hang::Floor));
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    let Shape::Poly(up) = &e.chunk.solids[4] else {
        panic!()
    };
    assert_eq!(up, &vec![V(6.0, 1.0), V(10.0, 1.0), V(10.0, 3.0)]);
}

#[test]
fn arcs_are_fans_of_convex_pieces() {
    let mut e = blank();
    let n = e.chunk.solids.len();
    // A quarter-circle hill and a curved strip.
    assert!(e.add_arc(V(10.0, 1.0), 0.0, 4.0, 0.0, 180.0));
    let hill = e.chunk.solids.len() - n;
    assert_eq!(hill, 12); // 180 / 15
    assert!(e.add_arc(V(16.0, 6.0), 3.0, 4.0, 180.0, 270.0));
    assert_eq!(e.chunk.solids.len() - n, hill + 6);
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    // Nonsense arcs change nothing.
    assert!(!e.add_arc(V(10.0, 5.0), 4.0, 3.0, 0.0, 90.0));
    assert!(!e.add_arc(V(10.0, 5.0), 0.0, 3.0, 0.0, 0.0));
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
    // Flipped it goes the long way round, clockwise.
    let (_, _, from, to) = e
        .arc_points(V(10.0, 1.0), V(14.0, 1.0), V(10.0, 5.0), true)
        .unwrap();
    assert_eq!((from, to), (0.0, -270.0));
    // Two squares thick is one metre on a half-metre grid.
    assert!(e.add_arc_points(V(10.0, 1.0), V(14.0, 1.0), V(10.0, 5.0), 2, false));
    assert_eq!(e.chunk.solids.len() - n, 6);
    let Shape::Poly(p) = &e.chunk.solids[n] else {
        panic!()
    };
    let inner = p
        .iter()
        .map(|v| v.distance(V(10.0, 1.0)))
        .fold(f32::MAX, f32::min);
    assert!((inner - 3.0).abs() < 1e-3, "{inner}");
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
    assert!(e.add_spikes(V(6.0, 1.0), None));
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
    assert!(e.add_spikes(V(5.0, 1.0), Some(V(9.0, 1.0))));
    let (lo, hi) = hazard_span(&e);
    assert!(
        (lo.x - 5.0).abs() < 1e-3 && (hi.x - 9.0).abs() < 1e-3,
        "{lo} {hi}"
    );
    // Nothing near: nothing placed.
    assert!(!e.add_spikes(V(10.0, 8.0), None));
}

#[test]
fn spikes_follow_an_arc_as_one_surface_and_the_top_of_a_wall_too() {
    let mut e = blank();
    assert!(e.add_arc(V(10.0, 1.0), 0.0, 4.0, 0.0, 180.0));
    assert!(e.add_spikes(V(10.0, 5.0), None));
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
    assert_eq!(e.pick(V(11.5, 2.5)), Some(Picked::Solid(4)));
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
    e.add_arc(V(14.0, 1.0), 0.0, 2.0, 0.0, 180.0);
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
