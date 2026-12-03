//! The chunk editor's document: edits snap, undo, and stay valid chunks.

use glam::Vec2;
use tarborn_pcg::EnemyKind;
use tarborn_pcg::editor::{Editor, EditorParams, Hang, Picked};
use tarborn_pcg::{ChunkParams, Feature, Shape, Side, SocketKind, SurfaceProperty};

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
        let (a, b) = h.solid().bounds();
        lo = lo.min(a);
        hi = hi.max(b);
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
fn a_placed_gate_snaps_to_a_border_and_keeps_its_width_on_the_grid() {
    let mut e = blank();
    e.erase_box(V(4.0, 11.0), V(10.0, 12.0));
    // Drag along the top border: a drop exit, snapped to the grid.
    assert!(e.place_gate(Gate::Exit, V(5.2, 11.8), V(8.1, 11.9), SocketKind::Drop));
    let s = e
        .chunk
        .sockets
        .iter()
        .find(|s| s.gate == Gate::Exit)
        .unwrap();
    assert_eq!(s.side, Side::Top);
    assert_eq!((s.at, s.width), (6.5, 3.0));
    assert_eq!(e.chunk.sockets.len(), 2);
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

// ----- W6: props, water, gates, situation tags -----

use tarborn_pcg::Gate;
use tarborn_sim::event::Event;
use tarborn_sim::hazard::Hazard;
use tarborn_sim::props::{Burn, WorldEvent};

#[test]
fn only_flammable_materials_are_offered_for_props() {
    let names = Editor::prop_materials();
    assert!(names.iter().any(|n| n == "paper"), "{names:?}");
    assert!(
        names.iter().all(|n| n != "stone" && n != "oil"),
        "{names:?}"
    );
}

#[test]
fn a_prop_is_a_snapped_box_of_a_flammable_material_that_undo_takes_back() {
    let mut e = blank();
    assert!(e.add_prop("paper", V(5.1, 1.9), V(6.4, 3.2)));
    assert_eq!(e.chunk.props.len(), 1);
    assert_eq!(
        e.chunk.props[0].shape,
        Shape::Rect(V(5.0, 2.0), V(6.5, 3.0))
    );
    assert_eq!(e.chunk.props[0].material, "paper");
    assert!(e.dirty);
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    assert!(e.undo());
    assert!(e.chunk.props.is_empty());
    assert!(e.redo());
    assert_eq!(e.chunk.props.len(), 1);
}

#[test]
fn a_bad_prop_changes_nothing_and_records_nothing() {
    let mut e = blank();
    assert!(e.add_prop("paper", V(2.0, 2.0), V(3.0, 3.0)));
    let depth = e.undo_depth();
    for (material, a, b) in [
        ("stone", V(5.0, 2.0), V(6.0, 3.0)),
        ("unobtainium", V(5.0, 2.0), V(6.0, 3.0)),
        ("paper", V(5.0, 2.0), V(5.0, 3.0)),
        ("paper", V(30.0, 2.0), V(31.0, 3.0)),
    ] {
        assert!(!e.add_prop(material, a, b), "{material} {a} {b}");
    }
    assert_eq!(e.chunk.props.len(), 1);
    assert_eq!(e.undo_depth(), depth);
}

#[test]
fn a_prop_is_picked_before_the_ground_and_deleted_whole() {
    let mut e = blank();
    e.add_prop("web", V(5.0, 1.0), V(7.0, 3.0));
    assert_eq!(e.pick(V(6.0, 2.0)), Some(Picked::Prop(0)));
    assert!(e.delete_at(V(6.0, 2.0)));
    assert!(e.chunk.props.is_empty());
    assert_eq!(e.pick(V(6.0, 2.0)), None);
}

#[test]
fn water_is_one_feature_that_compiles_to_a_pool_and_a_hazard() {
    let mut e = blank();
    assert!(e.add_water(V(5.2, 1.1), V(9.4, 1.9)));
    let pool = e
        .chunk
        .features
        .iter()
        .find_map(|f| match f {
            Feature::Water(points) => Some(points.clone()),
            _ => None,
        })
        .expect("a water feature");
    assert_eq!(pool.len(), 4);
    assert!(
        pool.contains(&V(5.0, 1.0)) && pool.contains(&V(9.5, 2.0)),
        "{pool:?}"
    );
    assert_eq!(e.chunk.water.len(), 1);
    assert_eq!(e.chunk.level().hazards.len(), 1);
    assert_eq!(e.chunk.level().hazards[0].hazard, Hazard::Water);
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    assert!(e.undo());
    assert!(e.chunk.water.is_empty());
}

#[test]
fn water_is_picked_and_deleted_like_any_feature_and_no_area_adds_none() {
    let mut e = blank();
    assert!(!e.add_water(V(5.0, 1.0), V(5.0, 2.0)));
    assert!(!e.add_water(V(30.0, 1.0), V(32.0, 2.0)));
    e.add_water(V(5.0, 1.0), V(9.0, 2.0));
    let at = V(7.0, 1.5);
    assert!(matches!(e.pick(at), Some(Picked::Feature(_))));
    assert!(e.delete_at(at));
    assert!(e.chunk.water.is_empty());
}

#[test]
fn situation_tags_toggle_stay_unique_and_undo() {
    let mut e = blank();
    assert!(e.toggle_situation("bounce run"));
    assert!(e.toggle_situation("  slam pit "));
    assert_eq!(e.chunk.situations, ["bounce run", "slam pit"]);
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    assert!(e.toggle_situation("bounce run"));
    assert_eq!(e.chunk.situations, ["slam pit"]);
    let depth = e.undo_depth();
    assert!(!e.toggle_situation("   "));
    assert_eq!(e.undo_depth(), depth);
    assert!(e.undo());
    assert_eq!(e.chunk.situations, ["bounce run", "slam pit"]);
}

/// A chunk made only by editing: ground, a pit of water, a paper prop, two
/// tags, the entry on the left and the exit on the right.
#[cfg(test)]
fn built_by_hand() -> Editor {
    let mut e = blank();
    e.erase_box(V(8.0, 0.0), V(12.0, 1.0));
    e.add_water(V(8.0, 0.0), V(12.0, 0.5));
    e.add_prop("paper", V(4.0, 1.0), V(5.0, 2.0));
    e.toggle_situation("bounce run");
    e.toggle_situation("slam pit");
    e
}

#[test]
fn a_hand_made_chunk_round_trips_and_validates() {
    let e = built_by_hand();
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    let back = tarborn_pcg::Chunk::from_ron(&e.chunk.to_ron()).unwrap();
    assert_eq!(back, e.chunk);
    assert_eq!(back.props.len(), 1);
    assert_eq!(back.water.len(), 1);
    assert_eq!(back.situations, ["bounce run", "slam pit"]);
    // The editor opens what it saved.
    let again = Editor::new(back, EditorParams::default(), ChunkParams::default());
    assert_eq!(again.chunk, e.chunk);
    assert!(again.problems().is_empty());
}

#[test]
fn a_hand_made_chunk_plays_props_unlit_and_water_resets_tar() {
    let e = built_by_hand();
    let played = e.chunk.standalone(&ChunkParams::default());
    let mut sim = played.sim_at(V(10.0, 4.0));
    assert!(sim.level.props.iter().all(|p| p.burn == Burn::Unlit));
    assert_eq!(sim.level.props.len(), 1);
    let mut reset = false;
    for _ in 0..600 {
        reset |= sim.step(&Default::default()).iter().any(|ev| {
            matches!(
                ev,
                Event::World(WorldEvent::Reset {
                    hazard: Hazard::Water
                })
            )
        });
    }
    assert!(reset, "Tar dropped into the pool and was not reset");
}

// ----- W6 follow-up: the bots' check, and only an entry and an exit -----

#[test]
fn the_check_proves_a_flat_room_and_its_tapes_replay_to_the_exit() {
    let e = blank();
    let check = e.check();
    assert!(check.problems.is_empty(), "{:?}", check.problems);
    assert!(check.proven(), "the no-chain bot should cross a flat room");
    let verdict = check.verdict.as_ref().expect("a verdict");
    let tape = verdict.safe.tape.as_ref().expect("the safe line's tape");
    // The tape replays from the chunk's own sim and gets Tar to the exit.
    let mut sim = e.chunk.sim();
    let ticks = verdict.safe.ticks().expect("ticks") + 60;
    tarborn_pcg::tape::play(&mut sim, tape, ticks);
    assert!(
        sim.blob.center().x > e.chunk.bounds.1.x - 5.0,
        "Tar ended at {}",
        sim.blob.center()
    );
}

#[test]
fn the_check_reports_a_chunk_with_no_exit_and_does_not_play_it() {
    let mut e = blank();
    e.chunk.sockets.retain(|s| s.gate != Gate::Exit);
    let check = e.check();
    assert!(check.problems.iter().any(|p| p.contains("exit")));
    assert!(check.verdict.is_none());
    assert!(!check.proven());
}

#[test]
fn a_chunk_has_only_an_entry_and_an_exit() {
    let text = blank().chunk.to_ron().replacen(
        "sockets: [",
        "sockets: [(side: Top, at: 10.5, width: 3.0, kind: Drop, gate: Open),",
        1,
    );
    match tarborn_pcg::Chunk::from_ron(&text) {
        Err(_) => {}
        Ok(c) => {
            let problems = match c.validate(&ChunkParams::default()) {
                Err(tarborn_pcg::ChunkError::Invalid(p)) => p.join("; "),
                other => format!("{other:?}"),
            };
            assert!(problems.contains("only an entry and an exit"), "{problems}");
        }
    }
}

#[test]
fn placing_the_entry_or_exit_moves_it_to_the_border_where_it_lands() {
    let mut e = blank();
    // A hole in the roof, and the exit moved over it.
    assert!(e.erase_box(V(9.0, 11.0), V(12.0, 12.0)));
    assert!(e.place_gate(Gate::Exit, V(5.2, 11.8), V(8.1, 11.9), SocketKind::Drop));
    // (the roof hole is at x 9..12, so this one is blocked)
    assert!(e.problems().iter().any(|p| p.contains("blocked")));
    assert!(e.place_gate(Gate::Exit, V(9.0, 11.9), V(12.0, 11.9), SocketKind::Drop));
    assert_eq!(e.chunk.sockets.len(), 2, "{:?}", e.chunk.sockets);
    let exit = e
        .chunk
        .sockets
        .iter()
        .find(|s| s.gate == Gate::Exit)
        .unwrap();
    assert_eq!((exit.side, exit.kind), (Side::Top, SocketKind::Drop));
    let entry = e
        .chunk
        .sockets
        .iter()
        .find(|s| s.gate == Gate::Entry)
        .unwrap();
    assert_eq!(entry.side, Side::Left);
    assert!(e.problems().is_empty(), "{:?}", e.problems());
    // One undo step puts the exit back.
    assert!(e.undo());
    assert!(e.undo());
    let exit = e
        .chunk
        .sockets
        .iter()
        .find(|s| s.gate == Gate::Exit)
        .unwrap();
    assert_eq!(exit.side, Side::Right);
}

#[test]
fn the_entry_and_exit_cannot_be_deleted_only_moved() {
    let mut e = blank();
    let before = e.chunk.sockets.clone();
    assert!(!e.delete(Picked::Socket(0)));
    assert!(!e.delete_at(V(0.0, 2.5)));
    assert_eq!(e.chunk.sockets, before);
}

// ----- paint -----

#[test]
#[ignore = "W9.8"]
fn painting_ground_gives_it_a_paint_of_the_same_shape() {
    let mut e = blank();
    e.paint_box(V(5.0, 2.0), V(8.5, 3.0));
    assert!(e.paint_solid(V(6.0, 2.5), "case"));
    assert_eq!(e.chunk.paints.len(), 1);
    assert_eq!(
        e.chunk.paints[0].shape,
        Shape::Rect(V(5.0, 2.0), V(8.5, 3.0))
    );
    assert_eq!(e.chunk.paints[0].color, "case");
    assert!(e.problems().is_empty(), "{:?}", e.problems());
}

#[test]
#[ignore = "W9.8"]
fn painting_again_changes_the_colour_and_undo_brings_it_back() {
    let mut e = blank();
    e.paint_box(V(5.0, 2.0), V(8.5, 3.0));
    e.paint_solid(V(6.0, 2.5), "case");
    assert!(e.paint_solid(V(6.0, 2.5), "key"));
    assert_eq!(e.chunk.paints.len(), 1);
    assert_eq!(e.chunk.paints[0].color, "key");
    assert!(e.undo());
    assert_eq!(e.chunk.paints[0].color, "case");
}

#[test]
#[ignore = "W9.8"]
fn painting_air_or_with_a_blank_name_does_nothing() {
    let mut e = blank();
    e.paint_box(V(5.0, 2.0), V(8.5, 3.0));
    assert!(!e.paint_solid(V(12.0, 6.0), "case"));
    assert!(!e.paint_solid(V(6.0, 2.5), "  "));
    assert!(e.chunk.paints.is_empty());
}

#[test]
#[ignore = "W9.8"]
fn a_slope_is_painted_as_the_triangle_it_is() {
    let mut e = blank();
    assert!(e.add_slope(V(6.0, 1.0), V(10.0, 3.0), Hang::Floor));
    assert!(e.paint_solid(V(9.0, 1.6), "paper"));
    assert!(matches!(e.chunk.paints[0].shape, Shape::Poly(_)));
}

#[test]
#[ignore = "W9.8"]
fn a_free_paint_box_snaps_stays_inside_and_is_not_ground() {
    let mut e = blank();
    let ground = e.chunk.solids.len();
    assert!(e.add_paint_box("key", V(5.1, 4.9), V(6.4, 6.2)));
    assert_eq!(
        e.chunk.paints[0].shape,
        Shape::Rect(V(5.0, 5.0), V(6.5, 6.0))
    );
    assert_eq!(e.chunk.solids.len(), ground);
    assert!(!e.add_paint_box("key", V(30.0, 5.0), V(31.0, 6.0)));
    assert!(!e.add_paint_box("", V(5.0, 5.0), V(6.0, 6.0)));
    assert_eq!(e.chunk.paints.len(), 1);
}

#[test]
#[ignore = "W9.8"]
fn paint_is_picked_before_its_ground_and_deleted_first() {
    let mut e = blank();
    e.paint_box(V(5.0, 2.0), V(8.5, 3.0));
    e.paint_solid(V(6.0, 2.5), "case");
    assert_eq!(e.pick(V(6.0, 2.5)), Some(Picked::Paint(0)));
    let ground = e.chunk.solids.len();
    assert!(e.delete_at(V(6.0, 2.5)));
    assert!(e.chunk.paints.is_empty());
    assert_eq!(e.chunk.solids.len(), ground);
    assert!(matches!(e.pick(V(6.0, 2.5)), Some(Picked::Feature(_))));
}

#[test]
#[ignore = "W9.8"]
fn unpainting_ground_takes_every_paint_of_its_shape_off_and_leaves_free_boxes() {
    let mut e = blank();
    e.paint_box(V(5.0, 2.0), V(8.5, 3.0));
    e.paint_solid(V(6.0, 2.5), "case");
    e.add_paint_box("key", V(6.0, 3.0), V(7.0, 4.0));
    assert!(e.unpaint_solid(V(6.0, 2.5)));
    assert_eq!(e.chunk.paints.len(), 1);
    assert_eq!(e.chunk.paints[0].color, "key");
    assert!(!e.unpaint_solid(V(6.0, 2.5)), "nothing left to take off");
    assert!(!e.unpaint_solid(V(12.0, 6.0)), "no ground there");
}

// ----- depth -----

/// The ground boxes in depth order, back to front.
fn boxes(e: &Editor) -> Vec<Shape> {
    e.chunk.solids.iter().skip(2).cloned().collect()
}

fn two_overlapping() -> (Editor, Shape, Shape) {
    let mut e = blank();
    e.paint_box(V(5.0, 2.0), V(9.0, 4.0));
    e.paint_box(V(7.0, 3.0), V(11.0, 5.0));
    let (a, b) = (
        Shape::Rect(V(5.0, 2.0), V(9.0, 4.0)),
        Shape::Rect(V(7.0, 3.0), V(11.0, 5.0)),
    );
    assert_eq!(boxes(&e), vec![a.clone(), b.clone()]);
    (e, a, b)
}

#[test]
#[ignore = "W9.9"]
fn the_front_solid_can_be_sent_back_and_brought_forward_again() {
    let (mut e, a, b) = two_overlapping();
    // Where they overlap the front one is picked.
    assert!(e.move_solid(V(8.0, 3.5), -1));
    assert_eq!(boxes(&e), vec![b.clone(), a.clone()]);
    assert!(e.move_solid(V(8.0, 3.5), 1));
    assert_eq!(boxes(&e), vec![a, b]);
}

#[test]
#[ignore = "W9.9"]
fn a_solid_cannot_go_past_the_ends_and_undo_puts_it_back() {
    let (mut e, a, b) = two_overlapping();
    assert!(!e.move_solid(V(8.0, 3.5), 1), "already in front");
    assert!(e.move_solid(V(8.0, 3.5), -1));
    assert!(e.undo());
    assert_eq!(boxes(&e), vec![a, b]);
}

#[test]
#[ignore = "W9.9"]
fn depth_ignores_what_is_not_ground_and_air_moves_nothing() {
    let mut e = blank();
    e.paint_box(V(5.0, 2.0), V(9.0, 4.0));
    e.add_water(V(14.0, 2.0), V(16.0, 3.0));
    e.paint_box(V(7.0, 3.0), V(11.0, 5.0));
    assert!(e.move_solid(V(8.0, 3.5), -1));
    assert_eq!(
        boxes(&e),
        vec![
            Shape::Rect(V(7.0, 3.0), V(11.0, 5.0)),
            Shape::Rect(V(5.0, 2.0), V(9.0, 4.0)),
        ]
    );
    assert!(!e.move_solid(V(20.0, 8.0), 1), "no ground there");
}
