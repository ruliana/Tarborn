//! Checks a chunk file with the generator's own bots and scores, headless:
//!
//! ```sh
//! cargo run --release -p tarborn_pcg --bin chunkcheck -- path/to/chunk.ron
//! cargo run --release -p tarborn_pcg --bin chunkcheck -- path/to/chunk.ron --write
//! ```
//!
//! Prints the problems with the chunk's data, then one line per route.
//! `--write` stores the routes that passed back in the file, as the
//! generator does. The exit code is 0 only when the chunk is proven.

use std::path::PathBuf;

use tarborn_pcg::check::{CheckParams, Checker, RouteResult};
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{
    BeatParams, Chunk, ChunkParams, Planner, PlannerParams, RealiseParams, Verifier, VerifyParams,
    assets_dir,
};

fn load<T: Default>(what: &str, r: Result<T, tarborn_pcg::ChunkError>) -> T {
    r.unwrap_or_else(|e| {
        eprintln!("{what}: {e}; using the built-in parameters");
        T::default()
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(PathBuf::from)
    else {
        eprintln!("usage: chunkcheck <chunk.ron> [--write]");
        std::process::exit(2);
    };
    let write = args.iter().any(|a| a == "--write");
    let pcg = assets_dir().join("pcg");
    let beats = load("beats.ron", BeatParams::load(&pcg.join("beats.ron")));
    let chunk_params = load("chunk.ron", ChunkParams::load(&pcg.join("chunk.ron")));
    let checker = Checker::new(
        load("check.ron", CheckParams::load(&pcg.join("check.ron"))),
        chunk_params.clone(),
        Verifier::new(
            load("verify.ron", VerifyParams::load(&pcg.join("verify.ron"))),
            load("realise.ron", RealiseParams::load(&pcg.join("realise.ron"))),
            Planner::new(
                load("planner.ron", PlannerParams::load(&pcg.join("planner.ron"))),
                beats.clone(),
            ),
            Metrics::new(
                load("metrics.ron", MetricParams::load(&pcg.join("metrics.ron"))),
                beats,
            ),
        ),
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("{}: {e}", path.display());
        std::process::exit(2);
    });
    let chunk = Chunk::from_ron(&text).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    let check = checker.check(&chunk, true);
    for problem in &check.problems {
        println!("problem: {problem}");
    }
    for r in &check.routes {
        match &r.result {
            RouteResult::Passed(p) => println!(
                "route {}->{}: passed, band {}, {:.1} s, diversity {:.2}, complexity {}, \
                 difficulty {:.2}, novelty {:.2}{}{}",
                r.from,
                r.to,
                p.band,
                p.scores.length / tarborn_sim::TICKS_PER_SECOND,
                p.scores.diversity,
                p.scores.complexity,
                p.scores.difficulty,
                p.scores.novelty,
                if p.sticky { ", sticky" } else { "" },
                match p.pacifist {
                    tarborn_pcg::Pacifist::Blocked => ", needs combat".to_string(),
                    tarborn_pcg::Pacifist::Through { length } => format!(
                        ", pacifist {:.1} s{}",
                        length / tarborn_sim::TICKS_PER_SECOND,
                        if p.combat_wins { " (combat wins)" } else { "" }
                    ),
                },
            ),
            RouteResult::Failed { leg, closest } => println!(
                "route {}->{}: FAILED at leg {leg}, closest {closest:.1} m",
                r.from, r.to
            ),
        }
    }
    println!(
        "{}",
        if check.proven() {
            "proven"
        } else {
            "not proven"
        }
    );
    if write && check.problems.is_empty() {
        std::fs::write(&path, checker.with_routes(&chunk, &check).to_ron())
            .expect("can write the chunk");
    }
    std::process::exit(if check.proven() { 0 } else { 1 });
}
