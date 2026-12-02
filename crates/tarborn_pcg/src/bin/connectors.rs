//! Fills the connector library: for every pair of openings a stage's loop
//! may have to join (the side the way comes in at, the side it leaves by),
//! at least one small empty chunk the bots proved passable.
//!
//! ```sh
//! cargo run --release -p tarborn_pcg --bin connectors            # fill the gaps
//! cargo run --release -p tarborn_pcg --bin connectors -- --dry   # coverage table only
//! ```
//!
//! Output: one file per connector in `assets/chunks/connectors/`, the index
//! in `assets/pcg/connectors.ron`, and the coverage table in
//! `assets/pcg/connectors_report.md`.

use std::sync::Mutex;
use std::time::Instant;

use tarborn_pcg::archive::{Archive, ArchiveParams};
use tarborn_pcg::connector::{self, ConnectParams, Pair};
use tarborn_pcg::library::{Library, LibraryEntry};
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{
    BeatParams, Chunk, ChunkParams, GenerateParams, Generator, Grammar, Outcome, Planner,
    PlannerParams, ReachModel, ReachParams, RealiseParams, Realiser, RoleParams, Verifier,
    VerifyParams, assets_dir, chunk_dir,
};

fn load<T: Default>(what: &str, r: Result<T, tarborn_pcg::ChunkError>) -> T {
    r.unwrap_or_else(|e| {
        eprintln!("{what}: {e}; using the built-in parameters");
        T::default()
    })
}

fn main() {
    let pcg = assets_dir().join("pcg");
    let dry = std::env::args().any(|a| a == "--dry");
    let params = load("connect.ron", ConnectParams::load(&pcg.join("connect.ron")));
    let roles = load("roles.ron", RoleParams::load(&pcg.join("roles.ron")));
    let generate = load(
        "generate.ron",
        GenerateParams::load(&pcg.join("generate.ron")),
    );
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

    // What exists already: the main library and the connectors so far.
    let main: Vec<Chunk> = Library::load(&pcg.join("library.ron"))
        .and_then(|l| l.load_chunks(&chunk_dir("library"), &chunk_params))
        .unwrap_or_default();
    let index_path = pcg.join("connectors.ron");
    let index = Library::load(&index_path).unwrap_or_else(|_| Library {
        grammar: grammar.name.clone(),
        bands: grammar.bands.iter().map(|b| b.max).collect(),
        chunks: Vec::new(),
    });
    let dir = chunk_dir("connectors");
    let mut have = index.load_chunks(&dir, &chunk_params).unwrap_or_default();
    let mut all = main.clone();
    all.extend(have.iter().cloned());
    let before = connector::table(&all, &roles, &params);
    let missing = before.missing();
    eprintln!("connectors: {} pairs missing", missing.len());

    let clock = Instant::now();
    let saved = Mutex::new(index);
    let found: Mutex<Vec<(Pair, Chunk)>> = Mutex::new(Vec::new());
    let failures: Mutex<Vec<(Pair, String)>> = Mutex::new(Vec::new());
    if !dry && !missing.is_empty() {
        let threads = if params.threads == 0 {
            std::thread::available_parallelism().map_or(4, |n| n.get())
        } else {
            params.threads
        };
        let next = Mutex::new(0usize);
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
                        params: generate.clone(),
                        chunk_params: chunk_params.clone(),
                    };
                    loop {
                        let i = {
                            let mut n = next.lock().unwrap();
                            *n += 1;
                            *n - 1
                        };
                        let Some(&pair) = missing.get(i) else { break };
                        let slot = Pair::all().iter().position(|p| *p == pair).unwrap_or(0);
                        let id = format!("con-{slot:03}");
                        let mut why = String::from("no proposal the grammar allows");
                        for attempt in 0..params.attempts {
                            let Some(d) = connector::propose(
                                pair,
                                attempt,
                                &params.sections,
                                &grammar,
                                params.seed,
                            ) else {
                                continue;
                            };
                            match generator.generate(&d, &id) {
                                Outcome::Accepted(a)
                                    if roles.has(&a.chunk, tarborn_pcg::Role::Connector) =>
                                {
                                    eprintln!(
                                        "[{:>5}s] {:?} -> {:?}: {id} accepted (attempt {attempt})",
                                        clock.elapsed().as_secs(),
                                        pair.entry,
                                        pair.exit
                                    );
                                    // Saved as soon as it is found, so a long run
                                    // that is stopped keeps what it has.
                                    let key = Archive::key(&a.chunk, 1, &grammar, &archive_params);
                                    let mut shared = saved.lock().unwrap();
                                    std::fs::create_dir_all(&dir)
                                        .expect("can create the connectors folder");
                                    std::fs::write(
                                        dir.join(format!("{}.ron", a.chunk.id)),
                                        a.chunk.to_ron(),
                                    )
                                    .expect("can write a chunk");
                                    shared.chunks.push(LibraryEntry::new(&a.chunk, key, 0.0));
                                    shared.chunks.sort_by(|x, y| x.id.cmp(&y.id));
                                    std::fs::write(&index_path, shared.to_ron())
                                        .expect("can write the index");
                                    drop(shared);
                                    found.lock().unwrap().push((pair, a.chunk));
                                    why.clear();
                                    break;
                                }
                                Outcome::Accepted(_) => {
                                    why = "passable, but not an easy empty connector".into()
                                }
                                Outcome::Rejected(w) => why = w,
                            }
                        }
                        if !why.is_empty() {
                            eprintln!(
                                "[{:>5}s] {:?} -> {:?}: failed, {why}",
                                clock.elapsed().as_secs(),
                                pair.entry,
                                pair.exit
                            );
                            failures.lock().unwrap().push((pair, why));
                        }
                    }
                });
            }
        });
    }

    let mut found = found.into_inner().unwrap();
    found.sort_by(|a, b| a.1.id.cmp(&b.1.id));
    for (_, chunk) in &found {
        have.push(chunk.clone());
    }
    all = main;
    all.extend(have);
    let after = connector::table(&all, &roles, &params);
    let mut report = after.report();
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    if !failures.is_empty() {
        report.push_str("\nFailed this run (add to `skip` in connect.ron to stop trying):\n");
        for (pair, why) in &failures {
            report.push_str(&format!("{:?} -> {:?}: {why}\n", pair.entry, pair.exit));
        }
    }
    println!("{report}");
    if !dry {
        std::fs::write(pcg.join("connectors_report.md"), &report).expect("can write the report");
    }
}
