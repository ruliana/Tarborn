//! Assembles a stage from the chunk library and reports it:
//!
//! ```sh
//! cargo run --release -p tarborn_pcg --bin stage -- level1 7        # one seed, with a map
//! cargo run --release -p tarborn_pcg --bin stage -- level1 0 1000   # seeds 0 to 999, summary
//! cargo run --release -p tarborn_pcg --bin stage -- level1 0 100 --mission   # the mission builder (--random: the old one)
//! ```

use std::time::Instant;

use glam::Vec2;
use tarborn_pcg::assemble::Builder;
use tarborn_pcg::library::Library;
use tarborn_pcg::{Assembler, ChunkParams, RealiseParams, StageParams, assets_dir, chunk_dir};

fn main() {
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with("--"))
        .collect();
    let name = args.first().map_or("level1", |s| s.as_str());
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let count: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let assets = assets_dir();
    let mut stage =
        StageParams::load(&assets.join(format!("stages/{name}.ron"))).expect("stage file");
    if std::env::args().any(|a| a == "--mission") {
        stage.builder = Builder::Mission;
    }
    if std::env::args().any(|a| a == "--random") {
        stage.builder = Builder::Random;
    }
    let realise = RealiseParams::load(&assets.join("pcg/realise.ron")).unwrap_or_default();
    let index = Library::load(&assets.join("pcg/library.ron")).expect("library index");
    let mut chunks = index
        .load_chunks(&chunk_dir("library"), &ChunkParams::default())
        .expect("library chunks");
    // The mission builder tiles loops shut with connectors and splits the way
    // with the forks.
    if stage.builder == Builder::Mission {
        for set in ["connectors", "forks"] {
            chunks.extend(
                Library::load(&assets.join(format!("pcg/{set}.ron")))
                    .and_then(|l| l.load_chunks(&chunk_dir(set), &ChunkParams::default()))
                    .unwrap_or_else(|e| panic!("{set}: {e}")),
            );
        }
    }
    let assembler = Assembler {
        library: &chunks,
        stage: &stage,
        realise: &realise,
    };
    let mut slowest = 0.0f32;
    let mut failed = Vec::new();
    let mut broken: std::collections::BTreeMap<String, usize> = Default::default();
    let mut sizes = Vec::new();
    let mut clean = 0;
    let (mut looped, mut fights) = (0, 0);
    for s in seed..seed + count {
        let clock = Instant::now();
        let built = assembler.build(s);
        let took = clock.elapsed().as_secs_f32();
        slowest = slowest.max(took);
        let Some(built) = built else {
            failed.push(s);
            continue;
        };
        sizes.push(built.report.chunks);
        clean += usize::from(built.report.broken.is_empty());
        looped += usize::from(built.report.loops >= 1);
        fights += usize::from(
            !built
                .report
                .broken
                .iter()
                .any(|b| b.starts_with("fight shortcut") || b.starts_with("no way through")),
        );
        for b in &built.report.broken {
            *broken
                .entry(b.split(':').next().unwrap_or(b).to_string())
                .or_default() += 1;
        }
        if count == 1 {
            println!("{:#?}", built.report);
            println!("placed: {:?}", built.placed);
            print_map(&built.chunk, &built.exits);
        }
    }
    if stage.builder == Builder::Mission {
        println!(
            "embedder gave up at: {:?}",
            tarborn_pcg::assemble::embed_failures()
        );
    }
    println!(
        "{} seeds: {} failed, {} meet every rule, {} with a loop, {} with the fight shortcut, rules broken {:?}, chunks {}..{}, slowest {:.3} s",
        count,
        failed.len(),
        clean,
        looped,
        fights,
        broken,
        sizes.iter().min().unwrap_or(&0),
        sizes.iter().max().unwrap_or(&0),
        slowest
    );
}

fn print_map(chunk: &tarborn_pcg::Chunk, exits: &[tarborn_pcg::StageExit]) {
    let (min, max) = chunk.bounds;
    let step = Vec2::new(1.0, 2.0);
    let level = chunk.level();
    let mut y = max.y - step.y * 0.5;
    while y > min.y {
        let mut line = String::new();
        let mut x = min.x + step.x * 0.5;
        while x < max.x {
            let p = Vec2::new(x, y);
            let c = if (p - chunk.spawn.unwrap_or(Vec2::NAN)).abs().max_element() < 1.0 {
                'S'
            } else if exits.iter().any(|e| {
                let (at, half) = e.region;
                ((p - at).abs() - half).max_element() < 0.0
            }) {
                'X'
            } else if chunk
                .enemies
                .iter()
                .any(|e| (e.at - p).abs().max_element() < 0.8)
            {
                'e'
            } else if level.solids.iter().any(|s| s.penetration(p, 0.0).is_some()) {
                '#'
            } else {
                ' '
            };
            line.push(c);
            x += step.x;
        }
        println!("{line}");
        y -= step.y;
    }
}
