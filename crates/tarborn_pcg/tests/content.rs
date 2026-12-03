//! Content generation (W10): situations, the grammar over them, the
//! realiser, the archive, linear stages and the committed library.
//!
//! Tests tagged `W10.n` are ignored until the code for step n lands; the
//! ones without a tag check the data files and pass from the start.

use std::collections::{BTreeMap, BTreeSet};

use glam::Vec2;
use tarborn_pcg::archive::{Archive, ArchiveParams, Placed, Scores, novelty};
use tarborn_pcg::flow::FlowReport;
use tarborn_pcg::generate::{GenerateParams, Generator, select};
use tarborn_pcg::grammar::{
    Derivation, Grammar, GrammarParams, Mood, Situation, SituationSet, Template,
};
use tarborn_pcg::library::{Library, LibraryEntry};
use tarborn_pcg::realise::{RealiseParams, realise};
use tarborn_pcg::stage::{Beat, Stage, StageParams};
use tarborn_pcg::{Chunk, ChunkParams, Gate, assets_dir};
use tarborn_sim::props::MaterialSet;

mod common;

const EIGHT: [&str; 8] = [
    "bounce run",
    "wall-kick shaft",
    "critter ladder",
    "slam pit",
    "burst gap",
    "ceiling ricochet",
    "slick ramp",
    "hazard threading",
];

fn grammar() -> Grammar {
    Grammar::standard()
}

fn chunk_of(d: &Derivation) -> Chunk {
    realise(
        d,
        &SituationSet::built_in(),
        &RealiseParams::default(),
        &ChunkParams::default(),
    )
    .expect("the derivation realises")
}

fn single(name: &str, difficulty: f32) -> Derivation {
    Derivation {
        seed: 7,
        mood: Mood::Run,
        difficulty,
        situations: vec![name.to_string()],
    }
}

fn problems(c: &Chunk) -> String {
    match c.validate(&ChunkParams::default()) {
        Ok(()) => String::new(),
        Err(e) => e.to_string(),
    }
}

fn width(c: &Chunk) -> f32 {
    c.bounds.1.x - c.bounds.0.x
}

// ---- Situations and parameter files (data: these pass from the start) ----

#[test]
fn there_are_eight_situation_files_with_the_expected_names() {
    let set = SituationSet::built_in();
    let mut names = set.names();
    names.sort();
    let mut want = EIGHT.to_vec();
    want.sort();
    assert_eq!(names, want);
    let templates: BTreeSet<_> = set
        .situations
        .iter()
        .map(|s| format!("{:?}", s.template))
        .collect();
    assert_eq!(templates.len(), 8, "one template each");
    assert_eq!(Template::ALL.len(), 8);
}

#[test]
fn every_situation_gives_exactly_its_templates_numbers() {
    let materials = MaterialSet::built_in();
    for s in &SituationSet::built_in().situations {
        assert_eq!(s.problems(), Vec::<String>::new(), "{}", s.name);
        for (key, (lo, hi)) in &s.numbers {
            assert!(lo.is_finite() && hi.is_finite(), "{}: {key}", s.name);
        }
        assert!(!s.materials.is_empty(), "{} has no props", s.name);
        for m in &s.materials {
            assert!(
                materials.get(m).is_some(),
                "{}: {m} is not a material",
                s.name
            );
        }
    }
}

#[test]
fn a_situation_file_with_an_unknown_key_or_a_missing_number_is_refused() {
    let good = std::fs::read_to_string(assets_dir().join("situations/bounce_run.ron")).unwrap();
    assert!(ron::from_str::<Situation>(&good).is_ok());
    let extra = good.replace("intensity:", "health: 3,\n    intensity:");
    assert!(ron::from_str::<Situation>(&extra).is_err(), "unknown field");
    let foreign = good.replace("\"bumps\"", "\"limbs\"");
    let s: Situation = ron::from_str(&foreign).unwrap();
    let p = s.problems().join("; ");
    assert!(
        p.contains("missing the number bumps") && p.contains("limbs"),
        "{p}"
    );
}

#[test]
fn the_situations_folder_on_disk_is_the_built_in_set() {
    let disk = SituationSet::load_dir(&assets_dir().join("situations")).unwrap();
    let mut a = disk.situations.clone();
    let mut b = SituationSet::built_in().situations;
    a.sort_by(|x, y| x.name.cmp(&y.name));
    b.sort_by(|x, y| x.name.cmp(&y.name));
    assert_eq!(a, b);
}

#[test]
fn the_parameter_files_on_disk_are_the_built_in_ones() {
    let pcg = assets_dir().join("pcg");
    assert_eq!(
        GrammarParams::load(&pcg.join("grammar.ron")).unwrap(),
        GrammarParams::default()
    );
    assert_eq!(
        RealiseParams::load(&pcg.join("realise.ron")).unwrap(),
        RealiseParams::default()
    );
    assert_eq!(
        ArchiveParams::load(&pcg.join("archive.ron")).unwrap(),
        ArchiveParams::default()
    );
    assert_eq!(
        GenerateParams::load(&pcg.join("generate.ron")).unwrap(),
        GenerateParams::default()
    );
    assert_eq!(
        StageParams::load(&pcg.join("stage.ron")).unwrap(),
        StageParams::default()
    );
}

#[test]
fn the_edges_are_in_order_and_the_moods_have_room() {
    let a = ArchiveParams::default();
    for edges in [&a.size_edges, &a.chain_edges, &a.stops_edges, &a.gap_edges] {
        assert!(edges.windows(2).all(|w| w[0] < w[1]), "{edges:?}");
    }
    let g = GrammarParams::default();
    assert!(g.min_situations >= 3 && g.max_situations <= 6 && g.min_situations <= g.max_situations);
    for m in [&g.run, &g.breather] {
        assert!(m.difficulty.0 <= m.difficulty.1 && m.spread > 0.0);
    }
}

// ---- Grammar ----

#[test]
#[ignore = "W10.2"]
fn a_derivation_holds_three_to_six_known_situations() {
    let g = grammar();
    for seed in 0..200 {
        let d = g.derive(seed);
        assert!((3..=6).contains(&d.situations.len()), "{d:?}");
        assert!(
            d.situations.iter().all(|s| EIGHT.contains(&s.as_str())),
            "{d:?}"
        );
        assert_eq!(g.validate(&d), Ok(()), "{d:?}");
    }
}

#[test]
#[ignore = "W10.2"]
fn a_seed_gives_the_same_derivation_and_seeds_vary() {
    let g = grammar();
    assert_eq!(g.derive(42), g.derive(42));
    let orders: BTreeSet<_> = (0..100).map(|s| g.derive(s).situations).collect();
    assert!(
        orders.len() >= 30,
        "only {} different orders in 100 seeds",
        orders.len()
    );
}

#[test]
#[ignore = "W10.2"]
fn the_mood_steers_the_intensity() {
    let g = grammar();
    let mean = |mood: Mood| {
        let all: Vec<f32> = (0..300)
            .map(|s| g.derive(s))
            .filter(|d| d.mood == mood)
            .map(|d| d.intensity(&g.set))
            .collect();
        assert!(
            all.len() >= 30,
            "{mood:?} came up {} times in 300",
            all.len()
        );
        all.iter().sum::<f32>() / all.len() as f32
    };
    let (run, breather) = (mean(Mood::Run), mean(Mood::Breather));
    assert!(run > breather + 0.15, "run {run} vs breather {breather}");
}

#[test]
#[ignore = "W10.2"]
fn the_difficulty_stays_in_its_moods_range() {
    let g = grammar();
    for seed in 0..200 {
        let d = g.derive(seed);
        let (lo, hi) = g.params.mood(d.mood).difficulty;
        assert!(
            d.difficulty >= lo - 1e-4 && d.difficulty <= hi + 1e-4,
            "{d:?}"
        );
    }
}

#[test]
#[ignore = "W10.2"]
fn validate_refuses_what_the_grammar_would_not_derive() {
    let g = grammar();
    let good = g.derive(3);
    let mut unknown = good.clone();
    unknown.situations[0] = "tightrope".into();
    let mut few = good.clone();
    few.situations.truncate(2);
    let mut many = good.clone();
    many.situations = (0..7).map(|i| EIGHT[i].to_string()).collect();
    let mut off = good.clone();
    off.difficulty = 2.0;
    for (what, d) in [
        ("unknown", unknown),
        ("few", few),
        ("many", many),
        ("difficulty", off),
    ] {
        assert!(g.validate(&d).is_err(), "{what}");
    }
}

#[test]
fn a_derivation_round_trips_through_ron() {
    let d = Derivation {
        seed: 9,
        mood: Mood::Breather,
        difficulty: 0.25,
        situations: vec!["slick ramp".into(), "burst gap".into(), "slam pit".into()],
    };
    assert_eq!(Derivation::from_ron(&d.to_ron()).unwrap(), d);
}

// ---- Realise ----

#[test]
#[ignore = "W10.1"]
fn a_realised_chunk_is_valid_with_one_entry_and_one_exit_and_carries_its_tags() {
    let g = grammar();
    for seed in 0..60 {
        let d = g.derive(seed);
        let c = chunk_of(&d);
        assert_eq!(problems(&c), "", "{d:?}");
        let entries = c.sockets.iter().filter(|s| s.gate == Gate::Entry).count();
        let exits = c.sockets.iter().filter(|s| s.gate == Gate::Exit).count();
        assert_eq!((entries, exits, c.sockets.len()), (1, 1, 2), "{d:?}");
        let mut tags = Vec::new();
        for s in &d.situations {
            if !tags.contains(s) {
                tags.push(s.clone());
            }
        }
        assert_eq!(c.situations, tags);
        assert_eq!(c.meta.set.as_deref(), Some("desk"));
        assert_eq!(
            Derivation::from_ron(c.meta.source.as_deref().unwrap()).unwrap(),
            d
        );
    }
}

#[test]
#[ignore = "W10.1"]
fn the_same_derivation_always_makes_the_same_chunk() {
    let d = grammar().derive(11);
    assert_eq!(chunk_of(&d).to_ron(), chunk_of(&d).to_ron());
    let mut other = d.clone();
    other.seed += 1;
    assert_ne!(chunk_of(&d).to_ron(), chunk_of(&other).to_ron());
}

#[test]
#[ignore = "W10.1"]
fn every_situation_realises_alone_at_every_difficulty() {
    for name in EIGHT {
        for difficulty in [0.0, 0.5, 1.0] {
            let c = chunk_of(&single(name, difficulty));
            assert_eq!(problems(&c), "", "{name} at {difficulty}");
            assert_eq!(c.situations, vec![name.to_string()]);
        }
    }
}

#[test]
#[ignore = "W10.1"]
fn realise_refuses_an_unknown_situation() {
    let r = realise(
        &single("tightrope", 0.5),
        &SituationSet::built_in(),
        &RealiseParams::default(),
        &ChunkParams::default(),
    );
    assert!(r.is_err());
}

#[test]
#[ignore = "W10.1"]
fn entry_and_exit_are_level_so_any_chunk_can_follow_any_other() {
    let g = grammar();
    for seed in 0..30 {
        let c = chunk_of(&g.derive(seed));
        let at = |gate| c.sockets.iter().find(|s| s.gate == gate).unwrap().at;
        assert_eq!(at(Gate::Entry), at(Gate::Exit));
        let spawn = c.spawn.expect("a spawn");
        assert!(spawn.x < 4.0 && spawn.y > 0.0, "{spawn}");
    }
}

#[test]
#[ignore = "W10.1"]
fn props_are_made_of_the_situations_materials() {
    let set = SituationSet::built_in();
    let g = grammar();
    for seed in 0..30 {
        let d = g.derive(seed);
        let allowed: BTreeSet<_> = d
            .situations
            .iter()
            .flat_map(|n| set.get(n).unwrap().materials.clone())
            .collect();
        for p in &chunk_of(&d).props {
            assert!(allowed.contains(&p.material), "{} in {d:?}", p.material);
        }
    }
}

#[test]
#[ignore = "W10.1"]
fn the_critter_ladder_has_dummies_and_the_rest_have_none() {
    for name in EIGHT {
        let c = chunk_of(&single(name, 0.7));
        assert_eq!(!c.enemies.is_empty(), name == "critter ladder", "{name}");
    }
}

#[test]
#[ignore = "W10.1"]
fn a_harder_bounce_run_is_longer() {
    let easy = width(&chunk_of(&single("bounce run", 0.0)));
    let hard = width(&chunk_of(&single("bounce run", 1.0)));
    assert!(hard > easy, "{easy} m then {hard} m");
}

#[test]
#[ignore = "W10.1"]
fn the_no_chain_bot_finishes_every_situation_at_the_easiest_and_the_hardest() {
    let verifier = tarborn_pcg::verify::Verifier::standard();
    for name in EIGHT {
        for difficulty in [0.0, 1.0] {
            let c = chunk_of(&single(name, difficulty));
            let finish = verifier.finish(
                &verifier.no_chain,
                &c.sim(),
                tarborn_pcg::verify::exit_goal(&c, verifier.params.exit_depth),
            );
            assert!(
                finish.finished(),
                "{name} at {difficulty}: got within {} m",
                finish.closest
            );
        }
    }
}

// ---- Archive ----

fn scores(chain: f32, stops: f32, gap: u64) -> Scores {
    Scores {
        flow: FlowReport {
            chain_potential: chain,
            stops_per_min: stops,
            variety: 0.5,
            leniency: 0.5,
            ..FlowReport::default()
        },
        gap_ticks: gap,
        two_lines: gap >= GenerateParams::default().min_gap_ticks,
    }
}

fn named(id: &str, situations: &[&str]) -> Chunk {
    let mut c = common::flat();
    c.id = id.to_string();
    c.situations = situations.iter().map(|s| s.to_string()).collect();
    c
}

#[test]
#[ignore = "W10.3"]
fn the_cell_is_read_off_size_and_what_the_bots_measured() {
    let p = ArchiveParams::default();
    let key = |w, s: &Scores| Archive::key(w, s, &p);
    let base = key(30.0, &scores(0.1, 0.0, 0));
    assert_eq!(base, (0, 0, 0, 0));
    assert_eq!(key(100.0, &scores(0.1, 0.0, 0)).0, p.size_edges.len());
    assert_eq!(key(30.0, &scores(0.9, 0.0, 0)).1, p.chain_edges.len());
    assert_eq!(key(30.0, &scores(0.1, 9.0, 0)).2, p.stops_edges.len());
    assert_eq!(key(30.0, &scores(0.1, 0.0, 99_999)).3, p.gap_edges.len());
    // An edge belongs to the bin below it.
    assert_eq!(key(p.size_edges[0], &scores(0.1, 0.0, 0)).0, 0);
}

#[test]
#[ignore = "W10.3"]
fn a_full_cell_keeps_its_best_and_a_worse_chunk_is_dropped() {
    let p = ArchiveParams {
        per_cell: 2,
        ..ArchiveParams::default()
    };
    let mut a = Archive::default();
    let s = |gap| scores(0.1, 0.0, gap);
    assert_eq!(
        a.insert(named("a", &["slick ramp"]), s(10), &p, 2),
        Placed::New
    );
    assert_eq!(
        a.insert(named("b", &["burst gap"]), s(20), &p, 2),
        Placed::New
    );
    // Same cell, better than the worst: replaces it.
    assert_eq!(
        a.insert(named("c", &["slam pit"]), s(50), &p, 2),
        Placed::Replaced
    );
    // Same cell, worse than both: dropped.
    let weak = Scores {
        flow: FlowReport {
            variety: 0.0,
            leniency: 0.0,
            ..FlowReport::default()
        },
        ..s(0)
    };
    assert_eq!(
        a.insert(named("d", &["slam pit"]), weak, &p, 2),
        Placed::Dropped
    );
    assert_eq!(a.len(), 2);
    let ids: BTreeSet<_> = a.elites().iter().map(|e| e.chunk.id.clone()).collect();
    assert!(ids.contains("c") && !ids.contains("d"));
}

#[test]
#[ignore = "W10.3"]
fn novelty_is_zero_for_a_seen_order_and_one_for_a_new_one() {
    let o = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let seen = vec![o(&["a", "b", "c"])];
    assert_eq!(novelty(&o(&["a", "b", "c"]), &seen, 2), 0.0);
    assert_eq!(novelty(&o(&["x", "y", "z"]), &seen, 2), 1.0);
    let part = novelty(&o(&["a", "b", "z"]), &seen, 2);
    assert!(part > 0.0 && part < 1.0, "{part}");
    assert_eq!(
        novelty(&o(&["a", "b"]), &[], 2),
        1.0,
        "nothing to compare with"
    );
}

#[test]
#[ignore = "W10.3"]
fn a_chunk_that_repeats_what_the_archive_has_scores_lower() {
    let p = ArchiveParams {
        per_cell: 9,
        ..ArchiveParams::default()
    };
    let mut a = Archive::default();
    a.insert(
        named("a", &["slick ramp", "burst gap"]),
        scores(0.1, 0.0, 10),
        &p,
        2,
    );
    a.insert(
        named("same", &["slick ramp", "burst gap"]),
        scores(0.1, 0.0, 10),
        &p,
        2,
    );
    a.insert(
        named("fresh", &["slam pit", "bounce run"]),
        scores(0.1, 0.0, 10),
        &p,
        2,
    );
    let q = |id: &str| {
        a.elites()
            .iter()
            .find(|e| e.chunk.id == id)
            .unwrap()
            .quality
    };
    assert!(q("fresh") > q("same"), "{} vs {}", q("fresh"), q("same"));
}

#[test]
#[ignore = "W10.3"]
fn the_library_covers_every_situation_and_keeps_some_breathers() {
    let p = GenerateParams {
        library_size: 6,
        per_situation_min: 1,
        breather_share: 0.34,
        ..GenerateParams::default()
    };
    let ap = ArchiveParams {
        per_cell: 9,
        ..ArchiveParams::default()
    };
    let g = grammar();
    let mut a = Archive::default();
    for seed in 0..80 {
        let d = g.derive(seed);
        let mut c = named(&format!("c{seed}"), &[]);
        c.situations = d.situations.clone();
        c.meta.source = Some(d.to_ron());
        a.insert(
            c,
            scores(0.1 * (seed % 7) as f32, (seed % 5) as f32, seed * 13),
            &ap,
            2,
        );
    }
    let chosen = select(&a, &p);
    assert_eq!(chosen.len(), 6);
    let covered: BTreeSet<_> = chosen
        .iter()
        .flat_map(|e| e.chunk.situations.clone())
        .collect();
    assert_eq!(covered.len(), 8, "{covered:?}");
    let again = select(&a, &p);
    assert_eq!(
        chosen
            .iter()
            .map(|e| e.chunk.id.clone())
            .collect::<Vec<_>>(),
        again.iter().map(|e| e.chunk.id.clone()).collect::<Vec<_>>()
    );
    let breathers = chosen
        .iter()
        .filter(|e| {
            Derivation::from_ron(e.chunk.meta.source.as_deref().unwrap())
                .unwrap()
                .mood
                == Mood::Breather
        })
        .count();
    assert!(breathers >= 2, "{breathers} breathers of 6");
}

#[test]
#[ignore = "W10.3"]
fn a_candidate_is_the_same_whenever_it_is_proposed() {
    let g = Generator::standard();
    let (da, a) = g.propose(5).unwrap();
    let (db, b) = g.propose(5).unwrap();
    assert_eq!((da, a.to_ron()), (db, b.to_ron()));
    let (_, other) = g.propose(6).unwrap();
    assert_ne!(a.to_ron(), other.to_ron());
}

#[test]
#[ignore = "W10.3"]
fn the_bots_prove_a_flat_hall_and_do_not_prove_a_blocked_one() {
    let g = Generator::standard();
    let flat = g.evaluate(&common::flat());
    assert!(flat.proven && flat.scores.is_some());
    let blocked = g.evaluate(&common::blocked());
    assert!(!blocked.proven && blocked.scores.is_none());
}

#[test]
#[ignore = "W10.3"]
fn a_generator_run_is_repeatable_and_files_only_proven_chunks() {
    let mut g = Generator::standard();
    g.params.candidates = 4;
    g.params.threads = 2;
    let ids = |a: &Archive| {
        a.elites()
            .iter()
            .map(|e| (e.chunk.id.clone(), e.quality.to_bits()))
            .collect::<Vec<_>>()
    };
    let (a, b) = (g.run(), g.run());
    assert_eq!(ids(&a), ids(&b));
    for e in a.elites() {
        assert!(e.chunk.validate(&ChunkParams::default()).is_ok());
    }
}

// ---- Stages ----

/// A library of `n` entries without files: alternating intensities.
fn fake_library(n: usize) -> Library {
    let chunks = (0..n)
        .map(|i| {
            let breather = i % 3 == 2;
            LibraryEntry {
                id: format!("desk-{i:02}"),
                cell: (0, 0, 0, 0),
                quality: 1.0,
                size: Vec2::new(40.0, 16.0),
                situations: vec![EIGHT[i % 8].to_string()],
                mood: if breather { Mood::Breather } else { Mood::Run },
                intensity: if breather { 0.2 } else { 0.7 },
                two_lines: i % 2 == 0,
                gap_ticks: 200,
            }
        })
        .collect();
    Library {
        generator: "test".into(),
        chunks,
    }
}

fn pace_of(l: &Library, s: &Stage, p: &StageParams) -> Vec<Beat> {
    s.chunks
        .iter()
        .map(|path| {
            let e = l.chunks.iter().find(|e| path.ends_with(&e.id)).unwrap();
            if e.intensity >= p.run_min_intensity {
                Beat::Run
            } else {
                Beat::Breather
            }
        })
        .collect()
}

#[test]
#[ignore = "W10.4"]
fn a_stage_is_a_line_with_runs_and_breathers_alternating() {
    let (l, p) = (fake_library(20), StageParams::default());
    let s = Stage::build("desk-1", &l, &p, "library", 3).expect("a stage");
    assert_eq!(s.chunks.len(), p.length);
    assert_eq!(s.pace.len(), p.length);
    let unique: BTreeSet<_> = s.chunks.iter().collect();
    assert_eq!(unique.len(), s.chunks.len(), "no chunk twice: no cycle");
    assert_eq!(
        s.pace,
        pace_of(&l, &s, &p),
        "each chunk paces as its intensity says"
    );
    assert_eq!(s.validate(&l, &p, "library"), Ok(()));
    // Runs and breathers come in turns of the allowed lengths (the last
    // turn may be cut short by the stage's length).
    let mut turns: Vec<(Beat, usize)> = Vec::new();
    for b in &s.pace {
        match turns.last_mut() {
            Some((last, n)) if last == b => *n += 1,
            _ => turns.push((*b, 1)),
        }
    }
    for (i, (beat, n)) in turns.iter().enumerate() {
        let (_, max) = if *beat == Beat::Run {
            p.run_len
        } else {
            p.breather_len
        };
        assert!(*n <= max, "turn {i} of {beat:?} lasts {n}");
    }
    assert!(turns.iter().any(|(b, _)| *b == Beat::Breather), "{turns:?}");
}

#[test]
#[ignore = "W10.4"]
fn a_seed_gives_the_same_stage_and_seeds_vary() {
    let (l, p) = (fake_library(30), StageParams::default());
    let build = |seed| Stage::build("s", &l, &p, "library", seed).unwrap();
    assert_eq!(build(1), build(1));
    let orders: BTreeSet<_> = (0..10).map(|s| build(s).chunks).collect();
    assert!(orders.len() > 1);
}

#[test]
#[ignore = "W10.4"]
fn a_stage_without_enough_breathers_cannot_be_built() {
    let mut l = fake_library(20);
    for e in &mut l.chunks {
        e.intensity = 0.9;
        e.mood = Mood::Run;
    }
    assert!(Stage::build("s", &l, &StageParams::default(), "library", 1).is_err());
    assert!(Stage::build("s", &fake_library(3), &StageParams::default(), "library", 1).is_err());
}

#[test]
#[ignore = "W10.4"]
fn validate_refuses_a_chunk_twice_an_unknown_chunk_and_a_wrong_pace() {
    let (l, p) = (fake_library(20), StageParams::default());
    let good = Stage::build("s", &l, &p, "library", 3).unwrap();
    let mut twice = good.clone();
    twice.chunks[3] = twice.chunks[0].clone();
    let mut unknown = good.clone();
    unknown.chunks[1] = "library/nowhere".into();
    let mut wrong = good.clone();
    wrong.pace[0] = if good.pace[0] == Beat::Run {
        Beat::Breather
    } else {
        Beat::Run
    };
    let mut short = good.clone();
    short.pace.pop();
    for (what, s) in [
        ("twice", twice),
        ("unknown", unknown),
        ("pace", wrong),
        ("short", short),
    ] {
        assert!(s.validate(&l, &p, "library").is_err(), "{what}");
    }
}

#[test]
fn a_stage_round_trips_through_ron() {
    let s = Stage {
        id: "desk-1".into(),
        seed: 4,
        chunks: vec!["library/desk-00".into(), "library/desk-01".into()],
        pace: vec![Beat::Run, Beat::Breather],
    };
    assert_eq!(Stage::from_ron(&s.to_ron()).unwrap(), s);
}

// ---- The committed library (pilot: 10 chunks, one stage) ----

fn library() -> Library {
    Library::load(&assets_dir().join("pcg/library.ron")).expect("assets/pcg/library.ron loads")
}

fn library_dir() -> std::path::PathBuf {
    tarborn_pcg::chunk_dir("library")
}

#[test]
#[ignore = "W10.5"]
fn every_committed_chunk_loads_validates_and_matches_its_index_entry() {
    let (l, params) = (library(), ChunkParams::default());
    assert_eq!(l.chunks.len(), GenerateParams::default().library_size);
    let ids: BTreeSet<_> = l.chunks.iter().map(|e| e.id.clone()).collect();
    assert_eq!(ids.len(), l.chunks.len(), "ids are unique");
    let chunks = l
        .load_chunks(&library_dir(), &params)
        .expect("every chunk loads and validates");
    for (e, c) in l.chunks.iter().zip(&chunks) {
        assert_eq!(e.id, c.id);
        assert_eq!(e.situations, c.situations);
        assert_eq!(e.size, c.bounds.1 - c.bounds.0);
        assert!(!e.situations.is_empty() && e.situations.len() <= 6);
    }
    // No chunk file the index does not name.
    let on_disk: BTreeSet<_> = std::fs::read_dir(library_dir())
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|f| {
            f.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".ron"))
                .map(String::from)
        })
        .collect();
    assert_eq!(on_disk, ids);
}

#[test]
#[ignore = "W10.5"]
fn the_no_chain_bot_finishes_every_committed_chunk_and_enough_have_two_lines() {
    let (l, g) = (library(), Generator::standard());
    let chunks = l.load_chunks(&library_dir(), &g.chunk).unwrap();
    let mut two = 0;
    for (e, c) in l.chunks.iter().zip(&chunks) {
        let ev = g.evaluate(c);
        assert!(ev.proven, "{} is not finished by the no-chain bot", e.id);
        let honest = match (ev.safe_ticks, ev.fast_ticks) {
            (Some(s), Some(f)) => s.saturating_sub(f) >= g.params.min_gap_ticks,
            _ => false,
        };
        assert_eq!(
            e.two_lines, honest,
            "{}: the index says two_lines {}",
            e.id, e.two_lines
        );
        two += usize::from(honest);
    }
    let share = two as f32 / chunks.len() as f32;
    assert!(
        share >= g.params.min_two_line_share,
        "{two} of {} have two lines",
        chunks.len()
    );
}

#[test]
#[ignore = "W10.5"]
fn the_library_covers_every_situation_and_its_report_is_committed() {
    let (l, set) = (library(), SituationSet::built_in());
    let report = l.report(&set);
    let min = GenerateParams::default().per_situation_min;
    assert_eq!(report.per_situation.len(), 8);
    for (name, (n, _)) in &report.per_situation {
        assert!(*n >= min, "{name} is in {n} chunks");
    }
    assert_eq!(report.chunks, l.chunks.len());
    let md = report.to_markdown();
    for name in EIGHT {
        assert!(md.contains(name), "{name} missing from the report");
    }
    let committed = std::fs::read_to_string(assets_dir().join("pcg/library_report.md")).unwrap();
    assert_eq!(committed, md, "regenerate assets/pcg/library_report.md");
}

#[test]
#[ignore = "W10.5"]
fn the_committed_stage_is_a_line_through_the_library() {
    let (l, p) = (library(), StageParams::default());
    let path = tarborn_pcg::chunk_dir(&p.folder).join("desk-1.stage.ron");
    let s = Stage::load(&path).expect("the pilot stage loads");
    assert_eq!(s.validate(&l, &p, "library"), Ok(()));
    let params = ChunkParams::default();
    for c in &s.chunks {
        Chunk::load(&assets_dir().join(format!("chunks/{c}.ron")), &params)
            .unwrap_or_else(|e| panic!("{c}: {e}"));
    }
}

#[test]
#[ignore = "W10.7"]
fn the_swept_library_has_enough_chunks_for_every_situation() {
    let report = library().report(&SituationSet::built_in());
    let want = GenerateParams::default().sweep_per_situation;
    let counts: BTreeMap<_, _> = report
        .per_situation
        .iter()
        .map(|(k, v)| (k.clone(), v.0))
        .collect();
    for (name, n) in counts {
        assert!(n >= want, "{name} is in {n} chunks, the sweep wants {want}");
    }
}
