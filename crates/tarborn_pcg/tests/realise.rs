//! Realised chunks are valid, repeatable, merge their raster exactly, and
//! the bots get through nearly all single-path ones.

use glam::Vec2;
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{
    BeatParams, ChunkParams, Derivation, Grammar, Planner, PlannerParams, Proposer, Raster,
    ReachModel, RealiseParams, Realiser, Shape, Verifier, VerifyParams, WeightedProposer,
};

fn realiser() -> Realiser {
    Realiser::new(RealiseParams::default(), ReachModel::standard())
}

fn derivations(grammar: &Grammar, seed: u64, n: usize, sockets: Option<usize>) -> Vec<Derivation> {
    let mut proposer = WeightedProposer::new(seed);
    (0..n)
        .map(|_| proposer.propose(grammar, sockets).unwrap())
        .collect()
}

#[test]
fn realised_chunks_are_valid_and_repeat() {
    let grammar = Grammar::default();
    let r = realiser();
    let params = ChunkParams::default();
    for (i, d) in derivations(&grammar, 11, 120, None).iter().enumerate() {
        let a = r.realise(d, &format!("c{i}"));
        a.chunk
            .validate(&params)
            .unwrap_or_else(|e| panic!("{d}: {e}"));
        assert_eq!(a.chunk.sockets.len(), d.sockets.len());
        assert_eq!(a.chunk.bounds.1, r.size(d));
        // Same derivation, same chunk.
        assert_eq!(a.chunk, r.realise(d, &format!("c{i}")).chunk);
    }
}

#[test]
fn merged_solids_cover_the_raster_exactly() {
    let grammar = Grammar::default();
    let r = realiser();
    let p = RealiseParams::default();
    for d in derivations(&grammar, 12, 40, None) {
        let out = r.realise(&d, "m");
        let raster: &Raster = out.raster.as_ref().unwrap();
        let rects: Vec<(Vec2, Vec2)> = out
            .chunk
            .solids
            .iter()
            .filter_map(|s| match s {
                Shape::Rect(a, b) => Some((*a, *b)),
                // Inclined and curved solids sit on the boxes, not in them.
                Shape::Poly(_) | Shape::Curved(..) => None,
            })
            .collect();
        for y in 0..raster.height {
            for x in 0..raster.width {
                let c = raster.origin + (Vec2::new(x as f32, y as f32) + 0.5) * raster.cell;
                let covered = rects
                    .iter()
                    .any(|(a, b)| c.x > a.x && c.x < b.x && c.y > a.y && c.y < b.y);
                assert_eq!(covered, raster.get(x, y), "{d}: cell ({x}, {y})");
            }
        }
        // Overlaps grow only into solid, never into the air.
        assert!(
            rects
                .iter()
                .all(|(a, b)| a.x >= -p.overlap && b.y <= out.chunk.bounds.1.y + p.overlap)
        );
    }
}

#[test]
fn bots_pass_nearly_all_single_path_chunks() {
    // Small chunks keep the test quick; the generator's report measures
    // every shape.
    let mut grammar = Grammar::default();
    for s in &mut grammar.shapes {
        if s.cells.len() > 2 {
            s.weight = 0.0;
        }
    }
    let r = realiser();
    let vp = VerifyParams {
        all_pairs: false,
        ..VerifyParams::default()
    };
    let target = vp.pass_target;
    let beats = BeatParams::default();
    let v = Verifier::new(
        vp,
        RealiseParams::default(),
        Planner::new(PlannerParams::default(), beats.clone()),
        Metrics::new(MetricParams::default(), beats),
    );
    let pass_share = v.planner.params.pass_share;
    let ds = derivations(&grammar, 21, 6, Some(2));
    let mut passed = 0;
    let mut report = Vec::new();
    for d in &ds {
        let out = r.realise(d, "v");
        let tried = v.verify(d, &out, &|c| r.origin(d, c));
        let ok = tried.iter().all(|t| t.passed(pass_share));
        passed += ok as usize;
        report.push(format!(
            "{ok}: {d} {:?}",
            tried.iter().map(|t| t.failed_leg).collect::<Vec<_>>()
        ));
        // A passed route really replays: its stored score is from a real run.
        for t in tried.iter().filter(|t| t.passed(pass_share)) {
            let m = t.measured.as_ref().unwrap();
            assert!(m.scores.length > 0.0 && m.scores.complexity >= 1.0);
        }
    }
    let share = passed as f32 / ds.len() as f32;
    assert!(
        share >= target - 1e-6,
        "{passed}/{}:\n{}",
        ds.len(),
        report.join("\n")
    );
}

/// A grammar that proposes one section everywhere.
fn only(section: tarborn_pcg::Section) -> Grammar {
    let mut grammar = Grammar {
        round_chance: 0.0,
        ..Grammar::default()
    };
    for rule in &mut grammar.sections {
        rule.weight = if rule.pick == section { 1.0 } else { 0.0 };
    }
    grammar
}

fn slanted(chunk: &tarborn_pcg::Chunk) -> usize {
    chunk
        .features
        .iter()
        .filter(|f| {
            matches!(
                f,
                tarborn_pcg::Feature::Poly(_)
                    | tarborn_pcg::Feature::Ramp { .. }
                    | tarborn_pcg::Feature::Arc { .. }
            )
        })
        .count()
}

#[test]
fn hills_and_bowls_are_inclined_and_curved_solids() {
    let r = realiser();
    let params = ChunkParams::default();
    for section in [tarborn_pcg::Section::Hill, tarborn_pcg::Section::Bowl] {
        let grammar = only(section);
        let mut built = 0;
        for (i, d) in derivations(&grammar, 21, 60, None).iter().enumerate() {
            let out = r.realise(d, &format!("s{i}"));
            out.chunk
                .validate(&params)
                .unwrap_or_else(|e| panic!("{d}: {e}"));
            let asked = d.cells.iter().filter(|c| c.section == section).count();
            let fell_back = out
                .fallbacks
                .iter()
                .filter(|f| f.contains("didn't fit, traverse"))
                .count();
            built += asked - fell_back.min(asked);
            assert!(slanted(&out.chunk) >= asked - fell_back.min(asked), "{d}");
        }
        assert!(built > 20, "{section:?} built only {built} times");
    }
}

#[test]
fn rounded_corners_and_ramps_come_from_the_grammar() {
    let r = realiser();
    let mut grammar = Grammar {
        round_chance: 1.0,
        ..Grammar::default()
    };
    for rule in &mut grammar.sections {
        rule.weight = if rule.pick == tarborn_pcg::Section::Traverse {
            1.0
        } else {
            0.0
        };
    }
    for rule in &mut grammar.access {
        rule.weight = match rule.pick {
            tarborn_pcg::Access::Ramp => 5.0,
            tarborn_pcg::Access::Steps => 1.0,
            _ => 0.0,
        };
    }
    let (mut round, mut ramps) = (0, 0);
    for (i, d) in derivations(&grammar, 22, 80, None).iter().enumerate() {
        assert!(d.cells.iter().all(|c| c.round));
        let out = r.realise(d, &format!("r{i}"));
        out.chunk
            .validate(&ChunkParams::default())
            .unwrap_or_else(|e| panic!("{d}: {e}"));
        round += (slanted(&out.chunk) > 0) as usize;
        ramps += d
            .cells
            .iter()
            .flat_map(|c| &c.access)
            .filter(|(_, a, _)| *a == tarborn_pcg::Access::Ramp)
            .count();
    }
    assert!(round > 40 && ramps > 20, "{round} rounded, {ramps} ramps");
}

#[test]
fn zero_round_chance_leaves_every_corner_square() {
    let grammar = Grammar {
        round_chance: 0.0,
        ..Grammar::default()
    };
    assert!(
        derivations(&grammar, 23, 60, None)
            .iter()
            .all(|d| d.cells.iter().all(|c| !c.round))
    );
}

#[test]
fn ice_lays_oil_and_spring_a_cushion_in_the_pit() {
    use tarborn_pcg::Section;
    use tarborn_sim::SurfaceKind;
    let r = realiser();
    let params = ChunkParams::default();
    for (section, kind, spikes) in [
        (Section::Ice, SurfaceKind::Slippery, true),
        (Section::Spring, SurfaceKind::Bouncy, false),
    ] {
        let grammar = only(section);
        let mut built = 0;
        for (i, d) in derivations(&grammar, 31, 60, None).iter().enumerate() {
            let out = r.realise(d, &format!("s{i}"));
            out.chunk
                .validate(&params)
                .unwrap_or_else(|e| panic!("{d}: {e}"));
            let asked = d.cells.iter().filter(|c| c.section == section).count();
            let fell_back = out
                .fallbacks
                .iter()
                .filter(|f| f.contains("didn't fit, traverse"))
                .count();
            let made = asked - fell_back.min(asked);
            built += made;
            let coats = out.chunk.coats.iter().filter(|c| c.kind == kind).count();
            assert!(
                made == 0 || coats > 0,
                "{section:?} has no {kind:?} coat: {d}"
            );
            if made > 0 {
                assert_eq!(!out.chunk.hazards.is_empty(), spikes, "{section:?}: {d}");
            }
        }
        assert!(built > 10, "{section:?} built only {built} times");
    }
}

#[test]
fn a_bowl_or_rounded_corner_is_one_exact_arc_for_the_editor() {
    let r = realiser();
    let mut grammar = only(tarborn_pcg::Section::Bowl);
    grammar.round_chance = 1.0;
    let (mut bowls, mut arcs) = (0, 0);
    for (i, d) in derivations(&grammar, 31, 40, None).iter().enumerate() {
        let out = r.realise(d, &format!("a{i}"));
        let fell_back = out
            .fallbacks
            .iter()
            .filter(|f| f.contains("bowl didn't fit"))
            .count();
        bowls += d.cells.len() - fell_back;
        arcs += out
            .chunk
            .features
            .iter()
            .filter(|f| matches!(f, tarborn_pcg::Feature::Arc { .. }))
            .count();
        // No pile of triangles: nothing but boxes, arcs, ramps and hills.
        assert!(
            out.chunk
                .features
                .iter()
                .all(|f| !matches!(f, tarborn_pcg::Feature::Curved(..))),
            "{d}"
        );
        // And the compiled solids are exact arcs.
        assert!(
            out.chunk
                .solids
                .iter()
                .any(|s| matches!(s, Shape::Curved(..)))
                || out
                    .chunk
                    .features
                    .iter()
                    .all(|f| !matches!(f, tarborn_pcg::Feature::Arc { .. }))
        );
    }
    assert!(arcs >= bowls && bowls > 10, "{arcs} arcs, {bowls} bowls");
}
