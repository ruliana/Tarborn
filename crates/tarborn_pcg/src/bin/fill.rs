//! Fills a thin role of the chunk library: proposes chunks from a grammar
//! made for the role, verifies them with the same bots as every chunk, and
//! adds the ones that hold the role to the library (nothing is removed).
//!
//! ```sh
//! cargo run --release -p tarborn_pcg --bin fill -- fork Fork 24 frk forks
//!                                       grammar  role  candidates  id prefix  set
//! ```
//!
//! Chunks are written as they are accepted, to `assets/chunks/<set>/`, and
//! the index `assets/pcg/<set>.ron` is rewritten each time. The set keeps
//! them apart from the main library (default `library`): the old builder's
//! numbers don't move when a role library grows.

use std::sync::Mutex;
use std::time::Instant;

use tarborn_pcg::archive::{Archive, ArchiveParams};
use tarborn_pcg::library::{Library, LibraryEntry};
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{
    BeatParams, ChunkParams, GenerateParams, Generator, Grammar, Outcome, Planner, PlannerParams,
    Proposer, ReachModel, ReachParams, RealiseParams, Realiser, Role, RoleParams, Verifier,
    VerifyParams, WeightedProposer, assets_dir, chunk_dir,
};

fn load<T: Default>(what: &str, r: Result<T, tarborn_pcg::ChunkError>) -> T {
    r.unwrap_or_else(|e| {
        eprintln!("{what}: {e}; using the built-in parameters");
        T::default()
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let grammar_name = args.first().expect("a grammar name, such as fork");
    let role = Role::ALL
        .into_iter()
        .find(|r| Some(r.to_string().as_str()) == args.get(1).map(String::as_str))
        .expect("a role, such as Fork");
    let count: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(12);
    let prefix = args.get(3).map_or("fill", String::as_str);
    let set = args.get(4).map_or("library", String::as_str);
    let pcg = assets_dir().join("pcg");
    let grammar = Grammar::load(&pcg.join(format!("grammar/{grammar_name}.ron"))).expect("grammar");
    let params = load(
        "generate.ron",
        GenerateParams::load(&pcg.join("generate.ron")),
    );
    let roles = load("roles.ron", RoleParams::load(&pcg.join("roles.ron")));
    let beats = load("beats.ron", BeatParams::load(&pcg.join("beats.ron")));
    let realise = load("realise.ron", RealiseParams::load(&pcg.join("realise.ron")));
    let archive_params = load("archive.ron", ArchiveParams::load(&pcg.join("archive.ron")));
    let metric_params = load("metrics.ron", MetricParams::load(&pcg.join("metrics.ron")));
    let planner_params = load("planner.ron", PlannerParams::load(&pcg.join("planner.ron")));
    let verify_params = load("verify.ron", VerifyParams::load(&pcg.join("verify.ron")));
    let chunk_params = load("chunk.ron", ChunkParams::load(&pcg.join("chunk.ron")));
    let reach = ReachModel::measure(load("reach.ron", ReachParams::load(&pcg.join("reach.ron"))));

    let index_path = pcg.join(format!("{set}.ron"));
    let mut index = Library::load(&index_path).unwrap_or_else(|_| Library {
        grammar: grammar.name.clone(),
        bands: grammar.bands.iter().map(|b| b.max).collect(),
        chunks: Vec::new(),
    });
    let dir = chunk_dir(set);
    std::fs::create_dir_all(&dir).expect("can create the set's folder");
    // With no candidates, the index is rebuilt from the chunk files in the
    // set's folder (after files were moved or deleted by hand).
    if count == 0 {
        index.chunks.clear();
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .expect("the set's folder")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "ron"))
            .collect();
        names.sort();
        for path in names {
            let chunk = tarborn_pcg::Chunk::load(&path, &chunk_params).expect("a valid chunk");
            let cells = chunk.meta.source.as_ref().map_or(1, |d| d.cells.len());
            let key = Archive::key(&chunk, cells, &grammar, &archive_params);
            index.chunks.push(LibraryEntry::new(&chunk, key, 0.0));
        }
        std::fs::write(&index_path, index.to_ron()).expect("can write the index");
        eprintln!("indexed {} chunks", index.chunks.len());
        return;
    }
    // The seed follows how many of this prefix exist, so a rerun proposes
    // new chunks instead of the same ones.
    let have = index
        .chunks
        .iter()
        .filter(|e| e.id.starts_with(prefix))
        .count();
    let mut proposer = WeightedProposer::new(params.seed + 1000 + have as u64);
    let derivations: Vec<_> = (0..count)
        .filter_map(|_| proposer.propose(&grammar, None))
        .collect();
    let threads = if params.threads == 0 {
        std::thread::available_parallelism().map_or(4, |n| n.get())
    } else {
        params.threads
    };
    eprintln!(
        "fill {role}: {} candidates on {threads} threads",
        derivations.len()
    );
    let clock = Instant::now();
    let next = Mutex::new(0usize);
    let saved = Mutex::new(index);
    let accepted = Mutex::new(0usize);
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
                        *n += 1;
                        *n - 1
                    };
                    let Some(d) = derivations.get(i) else { break };
                    let id = format!("{prefix}-{:04}", have + i);
                    let at = clock.elapsed().as_secs();
                    match generator.generate(d, &id) {
                        Outcome::Accepted(a) if roles.has(&a.chunk, role) => {
                            eprintln!("[{at:>5}s] {id}: accepted ({})", d.shape);
                            let key =
                                Archive::key(&a.chunk, d.cells.len(), &grammar, &archive_params);
                            let mut shared = saved.lock().unwrap();
                            std::fs::write(dir.join(format!("{id}.ron")), a.chunk.to_ron())
                                .expect("can write a chunk");
                            shared.chunks.push(LibraryEntry::new(&a.chunk, key, 0.0));
                            std::fs::write(&index_path, shared.to_ron())
                                .expect("can write the index");
                            *accepted.lock().unwrap() += 1;
                        }
                        Outcome::Accepted(_) => {
                            eprintln!("[{at:>5}s] {id}: passable, not a {role}")
                        }
                        Outcome::Rejected(why) => eprintln!("[{at:>5}s] {id}: rejected, {why}"),
                    }
                }
            });
        }
    });
    eprintln!(
        "accepted {} of {}",
        accepted.into_inner().unwrap(),
        derivations.len()
    );
}
