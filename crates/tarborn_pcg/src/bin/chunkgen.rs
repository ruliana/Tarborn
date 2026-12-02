//! The offline chunk generator: proposes derivations from the stage
//! grammar, realises them, lets the bots verify and score every route, and
//! files the survivors in a MAP-Elites archive. Writes the library:
//!
//! ```sh
//! cargo run --release -p tarborn_pcg --bin chunkgen                 # assets/pcg/generate.ron
//! cargo run --release -p tarborn_pcg --bin chunkgen -- 40           # 40 candidates
//! cargo run --release -p tarborn_pcg --bin chunkgen -- 40 --dry     # report only
//! cargo run --release -p tarborn_pcg --bin chunkgen -- --redo       # the library's own derivations again
//! ```
//!
//! Output: one file per chunk in `assets/chunks/library/`, the index in
//! `assets/pcg/library.ron`, and a report in `assets/pcg/library_report.md`.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

use tarborn_pcg::archive::{Archive, ArchiveParams, Placed};
use tarborn_pcg::library::{Library, LibraryEntry};
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{
    BeatParams, ChunkParams, GenerateParams, Generator, Grammar, Outcome, Planner, PlannerParams,
    Proposer, ReachModel, ReachParams, RealiseParams, Realiser, Verifier, VerifyParams,
    WeightedProposer, assets_dir, chunk_dir,
};

fn load<T: Default>(what: &str, r: Result<T, tarborn_pcg::ChunkError>) -> T {
    r.unwrap_or_else(|e| {
        eprintln!("{what}: {e}; using the built-in parameters");
        T::default()
    })
}

fn main() {
    let pcg = assets_dir().join("pcg");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dry = args.iter().any(|a| a == "--dry");
    let mut params = load(
        "generate.ron",
        GenerateParams::load(&pcg.join("generate.ron")),
    );
    if let Some(n) = args.iter().find_map(|a| a.parse::<usize>().ok()) {
        params.candidates = n;
    }
    let grammar = load(
        "grammar",
        Grammar::load(&pcg.join("grammar/industrial.ron")),
    );
    let beats = load("beats.ron", BeatParams::load(&pcg.join("beats.ron")));
    let realise = load("realise.ron", RealiseParams::load(&pcg.join("realise.ron")));
    let archive_params = load("archive.ron", ArchiveParams::load(&pcg.join("archive.ron")));
    let metric_params = load("metrics.ron", MetricParams::load(&pcg.join("metrics.ron")));
    let planner_params = load("planner.ron", PlannerParams::load(&pcg.join("planner.ron")));
    let verify_params = load("verify.ron", VerifyParams::load(&pcg.join("verify.ron")));
    let chunk_params = load("chunk.ron", ChunkParams::load(&pcg.join("chunk.ron")));
    let reach = ReachModel::measure(load("reach.ron", ReachParams::load(&pcg.join("reach.ron"))));

    // Propose everything first, in order, so a run repeats exactly however
    // many threads share the work.
    let mut proposer = WeightedProposer::new(params.seed);
    // --redo: the derivations of the chunks already in the library, under
    // their own ids, realised and verified again. Used when the realiser
    // changes, so the library keeps what it holds and takes the new geometry.
    let redo = args.iter().any(|a| a == "--redo");
    let mut ids: Vec<String> = Vec::new();
    let derivations: Vec<_> = if redo {
        let index = tarborn_pcg::library::Library::load(&pcg.join("library.ron"))
            .expect("--redo needs the library index");
        let chunks = index
            .load_chunks(&chunk_dir("library"), &chunk_params)
            .expect("--redo needs the library chunks");
        chunks
            .into_iter()
            .filter_map(|c| {
                ids.push(c.id.clone());
                c.meta.source
            })
            .collect()
    } else {
        (0..params.candidates)
            .filter_map(|_| proposer.propose(&grammar, None))
            .collect()
    };
    let threads = if params.threads == 0 {
        std::thread::available_parallelism().map_or(4, |n| n.get())
    } else {
        params.threads
    };
    eprintln!(
        "chunkgen: {} candidates on {threads} threads",
        derivations.len()
    );
    let clock = Instant::now();
    let next = Mutex::new(0usize);
    let results: Mutex<Vec<Option<Outcome>>> = Mutex::new(vec![None; derivations.len()]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let generator = Generator {
                    grammar: grammar.clone(),
                    realiser: Realiser::new(realise.clone(), reach.clone()),
                    verifier: Verifier::new(
                        verify_params.clone(),
                        realise.clone(),
                        Planner::new(planner_params.clone(), beats.clone()),
                        Metrics::new(metric_params.clone(), beats.clone()),
                    ),
                    params: params.clone(),
                    chunk_params: chunk_params.clone(),
                };
                loop {
                    let i = {
                        let mut n = next.lock().unwrap();
                        let i = *n;
                        *n += 1;
                        i
                    };
                    let Some(d) = derivations.get(i) else { break };
                    let id = ids.get(i).cloned().unwrap_or_else(|| {
                        format!("{}-{:04}", &grammar.name[..3.min(grammar.name.len())], i)
                    });
                    let outcome = generator.generate(d, &id);
                    let done = clock.elapsed().as_secs();
                    match &outcome {
                        Outcome::Accepted(_) => {
                            eprintln!("[{done:>5}s] {id}: accepted ({})", d.shape)
                        }
                        Outcome::Rejected(why) => eprintln!("[{done:>5}s] {id}: rejected, {why}"),
                    }
                    results.lock().unwrap()[i] = Some(outcome);
                }
            });
        }
    });

    // File the survivors in candidate order.
    let mut archive = Archive::default();
    let mut rejected: BTreeMap<String, usize> = BTreeMap::new();
    let mut placed: BTreeMap<&str, usize> = BTreeMap::new();
    let mut difficulties = Vec::new();
    for (outcome, d) in results.into_inner().unwrap().into_iter().zip(&derivations) {
        match outcome.expect("every candidate ran") {
            Outcome::Rejected(why) => {
                let reason = why.split(':').next().unwrap_or(&why).to_string();
                *rejected.entry(reason).or_default() += 1;
            }
            Outcome::Accepted(a) => {
                let grams = a
                    .tried
                    .iter()
                    .map(|t| {
                        t.measured
                            .as_ref()
                            .expect("passed routes are measured")
                            .ngrams(metric_params.ngram)
                    })
                    .collect();
                difficulties.extend(
                    a.chunk
                        .routes
                        .iter()
                        .filter_map(|r| r.scores)
                        .map(|s| s.difficulty),
                );
                let key = Archive::key(&a.chunk, d.cells.len(), &grammar, &archive_params);
                let how =
                    archive.insert(a.chunk, grams, key, &archive_params, metric_params.nearest);
                *placed
                    .entry(match how {
                        Placed::New => "new cell or room",
                        Placed::Replaced => "replaced a weaker elite",
                        Placed::Dropped => "dropped (cell full of better)",
                    })
                    .or_default() += 1;
            }
        }
    }

    let library = Library {
        grammar: grammar.name.clone(),
        bands: grammar.bands.iter().map(|b| b.max).collect(),
        chunks: archive
            .cells
            .iter()
            .flat_map(|(key, elites)| {
                elites
                    .iter()
                    .map(move |e| LibraryEntry::new(&e.chunk, *key, e.quality))
            })
            .collect(),
    };
    let report = report(
        &library,
        &archive,
        &rejected,
        &placed,
        &mut difficulties,
        derivations.len(),
        clock.elapsed().as_secs_f32(),
        params.combat_min_saves,
    );
    println!("{report}");
    if dry {
        return;
    }
    let dir = chunk_dir("library");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("can create the library folder");
    for chunk in archive.chunks() {
        std::fs::write(dir.join(format!("{}.ron", chunk.id)), chunk.to_ron())
            .expect("can write a chunk");
    }
    std::fs::write(pcg.join("library.ron"), library.to_ron()).expect("can write the index");
    std::fs::write(pcg.join("library_report.md"), report).expect("can write the report");
    eprintln!("wrote {} chunks to {}", archive.len(), dir.display());
}

#[allow(clippy::too_many_arguments)]
fn report(
    library: &Library,
    archive: &Archive,
    rejected: &BTreeMap<String, usize>,
    placed: &BTreeMap<&str, usize>,
    difficulties: &mut [f32],
    candidates: usize,
    seconds: f32,
    min_saves: f32,
) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(out, "# Chunk library report\n");
    let _ = writeln!(
        out,
        "{} chunks in {} archive cells, from {candidates} candidates in {:.0} s.\n",
        archive.len(),
        archive.cells.len(),
        seconds
    );
    let _ = writeln!(out, "## Rejections\n");
    for (why, n) in rejected {
        let _ = writeln!(out, "- {why}: {n}");
    }
    let _ = writeln!(out, "\n## Accepted chunks\n");
    for (how, n) in placed {
        let _ = writeln!(out, "- {how}: {n}");
    }
    let _ = writeln!(out, "\n## Fight or avoid\n");
    let routes: Vec<_> = archive
        .chunks()
        .into_iter()
        .flat_map(|c| c.routes.iter().copied())
        .collect();
    let saves: Vec<f32> = routes.iter().filter_map(|r| r.combat_saves()).collect();
    let blocked = saves.iter().filter(|s| s.is_infinite()).count();
    let wins = saves.iter().filter(|&&s| s >= min_saves).count();
    let finite: Vec<f32> = saves.iter().copied().filter(|s| s.is_finite()).collect();
    let mean = finite.iter().sum::<f32>() / finite.len().max(1) as f32;
    let _ = writeln!(
        out,
        "{} routes measured by the pacifist bot. Enemies needed: {blocked}. \
         Fighting at least {min_saves:.0} ticks quicker: {}. \
         Mean ticks fighting saves where the pacifist gets through: {mean:.0}.",
        saves.len(),
        wins - blocked,
    );
    let _ = writeln!(
        out,
        "\n## Chunks per cell (sockets, screens, complexity bin, band)\n"
    );
    for (key, elites) in &archive.cells {
        let _ = writeln!(out, "- {key:?}: {}", elites.len());
    }
    difficulties.sort_by(f32::total_cmp);
    let _ = writeln!(out, "\n## Route difficulty\n");
    if !difficulties.is_empty() {
        let q = |f: f32| difficulties[((difficulties.len() - 1) as f32 * f) as usize];
        let _ = writeln!(
            out,
            "{} routes. Min {:.2}, tertiles {:.2} and {:.2}, max {:.2}. Bands in use: {:?}.",
            difficulties.len(),
            q(0.0),
            q(1.0 / 3.0),
            q(2.0 / 3.0),
            q(1.0),
            library.bands
        );
        let mut hist = [0usize; 10];
        for d in difficulties.iter() {
            hist[((d * 10.0) as usize).min(9)] += 1;
        }
        let _ = writeln!(out);
        for (i, n) in hist.iter().enumerate() {
            let _ = writeln!(
                out,
                "    {:.1}-{:.1} {}",
                i as f32 / 10.0,
                (i + 1) as f32 / 10.0,
                "#".repeat(*n)
            );
        }
    }
    out
}
