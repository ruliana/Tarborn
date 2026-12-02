//! Stage assembly from the generated library: every seed gives a stage
//! whose exit is reachable the easy way, that is one valid walled-in
//! chunk, that starts the blob in open air, and that is the same stage
//! every time for the same seed.

use std::time::Instant;

use glam::Vec2;
use tarborn_pcg::library::Library;
use tarborn_pcg::{
    Assembler, Chunk, ChunkParams, Pacifist, RealiseParams, Shape, StageParams, assets_dir,
};

fn setup() -> (Vec<Chunk>, StageParams) {
    let index = Library::load(&assets_dir().join("pcg/library.ron")).unwrap();
    let chunks = index
        .load_chunks(
            &assets_dir().join("chunks/library"),
            &ChunkParams::default(),
        )
        .unwrap();
    // These test the random-growth builder, which the mission builder
    // sits beside (see tests/embed.rs), whatever level1.ron picks.
    let mut stage = StageParams::load(&assets_dir().join("stages/level1.ron")).unwrap();
    stage.builder = tarborn_pcg::assemble::Builder::Random;
    stage.min_loops = 0;
    (chunks, stage)
}

#[test]
fn every_seed_gives_a_playable_first_level() {
    let (chunks, stage) = setup();
    let realise = RealiseParams::default();
    let assembler = Assembler {
        library: &chunks,
        stage: &stage,
        realise: &realise,
    };
    let params = ChunkParams::default();
    let mut slowest = 0.0f32;
    for seed in 0..24 {
        let clock = Instant::now();
        let built = assembler
            .build(seed)
            .unwrap_or_else(|| panic!("seed {seed}: no stage"));
        slowest = slowest.max(clock.elapsed().as_secs_f32());
        let r = &built.report;
        assert!(r.chunks >= stage.chunks.0, "seed {seed}: {r:?}");
        assert!(r.easy_band <= stage.max_easy_band, "seed {seed}: {r:?}");
        assert!(r.paths >= 1, "seed {seed}: {r:?}");
        assert!(
            !r.broken.iter().any(|b| b.contains("can't be reached")),
            "seed {seed}: {r:?}"
        );
        let chunk = &built.chunk;
        chunk
            .validate(&params)
            .unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert!(
            chunk.sockets.is_empty(),
            "seed {seed}: the stage is walled in"
        );
        // Validation puts the spawn in open air; the exit must be too.
        assert!(chunk.spawn.is_some(), "seed {seed}: a stage has a spawn");
        assert!(
            (1..=2).contains(&built.exits.len()),
            "seed {seed}: {} exits",
            built.exits.len()
        );
        for exit in &built.exits {
            let (at, half) = exit.region;
            assert!(half.min_element() > 0.0, "seed {seed}: exit region {half}");
            let inside = |s: &Shape| match s {
                Shape::Rect(a, b) => at.cmpgt(*a).all() && at.cmplt(*b).all(),
                Shape::Poly(_) | Shape::Curved(..) => false,
            };
            assert!(
                !chunk.solids.iter().any(inside),
                "seed {seed}: exit {at} inside a solid"
            );
        }
        // The same seed builds the same stage.
        let again = assembler.build(seed).unwrap();
        assert_eq!(again.placed, built.placed, "seed {seed}");
    }
    assert!(slowest < 5.0, "assembly took {slowest} s");
}

#[test]
fn signs_stand_where_fighting_is_the_quick_way() {
    let (mut chunks, stage) = setup();
    let realise = RealiseParams::default();
    // Unmeasured routes never get a sign.
    let mut unmeasured = chunks.clone();
    for route in unmeasured.iter_mut().flat_map(|c| &mut c.routes) {
        route.pacifist = None;
    }
    let plain = Assembler {
        library: &unmeasured,
        stage: &stage,
        realise: &realise,
    }
    .build(3)
    .unwrap();
    assert!(plain.signs.is_empty(), "{:?}", plain.signs);
    // Every route needs enemies: every fork gets signs.
    for chunk in &mut chunks {
        for route in &mut chunk.routes {
            route.pacifist = Some(Pacifist::Blocked);
        }
    }
    let assembler = Assembler {
        library: &chunks,
        stage: &stage,
        realise: &realise,
    };
    let mut total = 0;
    for seed in 0..8 {
        let built = assembler.build(seed).unwrap();
        let solid = |p: Vec2| {
            built.chunk.solids.iter().any(|s| match s {
                Shape::Rect(a, b) => p.cmpgt(*a).all() && p.cmplt(*b).all(),
                Shape::Poly(_) | Shape::Curved(..) => false,
            })
        };
        for sign in &built.signs {
            assert!(
                !solid(sign.at),
                "seed {seed}: sign inside a solid at {}",
                sign.at
            );
            assert!(
                solid(sign.at - Vec2::Y * realise.grid),
                "seed {seed}: sign at {} floats",
                sign.at
            );
            assert!((sign.points.length() - 1.0).abs() < 1e-3);
        }
        total += built.signs.len();
    }
    assert!(total > 0, "forks with fighting routes get signs");
}

#[test]
fn fighting_is_the_short_way_counted_in_chunks() {
    let (chunks, stage) = setup();
    let realise = RealiseParams::default();
    let assembler = Assembler {
        library: &chunks,
        stage: &stage,
        realise: &realise,
    };
    let rule = &stage.fight_shortcut;
    for seed in 0..8 {
        let r = assembler.build(seed).expect("a stage").report;
        if let Some(q) = r.pacifist_chunks {
            assert!(r.fight_chunks <= q, "seed {seed}: {r:?}");
        }
        let breaks = r
            .broken
            .iter()
            .any(|b| b.starts_with("fight shortcut") || b.contains("without fighting"));
        let met = r
            .pacifist_chunks
            .is_some_and(|q| rule.met(r.fight_chunks, q));
        assert_eq!(breaks, !met, "seed {seed}: {r:?}");
    }
    // Off, it never breaks; and a short way is one that saves enough.
    let mut off = stage.clone();
    off.fight_shortcut.min_chunks_saved = 0;
    let assembler = Assembler {
        library: &chunks,
        stage: &off,
        realise: &realise,
    };
    let r = assembler.build(0).expect("a stage").report;
    assert!(
        !r.broken.iter().any(|b| b.starts_with("fight shortcut")),
        "{r:?}"
    );
    assert!(rule.met(2, 8) && !rule.met(4, 6) && !rule.met(5, 9));
}

#[test]
fn a_stage_keeps_every_placed_chunks_inclined_and_curved_solids() {
    let (chunks, stage) = setup();
    let realise = RealiseParams::default();
    let assembler = Assembler {
        library: &chunks,
        stage: &stage,
        realise: &realise,
    };
    let slanted = |c: &Chunk| {
        c.solids
            .iter()
            .filter(|s| matches!(s, Shape::Poly(_) | Shape::Curved(..)))
            .count()
    };
    for seed in 0..8 {
        let built = assembler.build(seed).expect("a stage");
        let expected: usize = built
            .placed
            .iter()
            .map(|(id, _)| slanted(chunks.iter().find(|c| &c.id == id).unwrap()))
            .sum();
        assert_eq!(slanted(&built.chunk), expected, "seed {seed}");
    }
}
