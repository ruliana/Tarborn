//! Writes missions from a stage's grammar, or reads a hand-written one:
//!
//! ```sh
//! cargo run --release -p tarborn_pcg --bin mission -- level1 7        # one seed, as RON
//! cargo run --release -p tarborn_pcg --bin mission -- level1 0 1000   # seeds 0 to 999, summary
//! cargo run --release -p tarborn_pcg --bin mission -- file missions/fight-or-avoid.ron
//! ```

use tarborn_pcg::{Mission, StageParams, assets_dir};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args.first().map_or("level1", |s| s.as_str());
    let assets = assets_dir();
    if name == "file" {
        let path = args.get(1).expect("a mission file under assets/");
        let m = Mission::load(&assets.join(path)).expect("a valid mission");
        summarise(&m);
        print!("{}", m.to_ron());
        return;
    }
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let count: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let stage = StageParams::load(&assets.join(format!("stages/{name}.ron"))).expect("stage file");
    let grammar = stage.mission.expect("the stage has a mission grammar");
    let (mut bad, mut loops, mut fights, mut saves) = (0, 0, 0, Vec::new());
    for s in seed..seed + count {
        let m = grammar.generate(s);
        if let Err(e) = m.validate() {
            bad += 1;
            println!("seed {s}: {e}");
        }
        loops += m.loops();
        if let Some(n) = m.fight_saves() {
            fights += 1;
            saves.push(n);
        }
        if count == 1 {
            summarise(&m);
            print!("{}", m.to_ron());
        }
    }
    println!(
        "{count} seeds: {bad} invalid, {loops} loops, {fights} with a fight shortcut saving {}..{} chunks",
        saves.iter().min().unwrap_or(&0),
        saves.iter().max().unwrap_or(&0)
    );
}

fn summarise(m: &Mission) {
    println!(
        "{} nodes, {} edges, {} loops, up to {} chunks",
        m.nodes.len(),
        m.edges.len(),
        m.loops(),
        m.max_chunks()
    );
    for p in m.paths() {
        println!(
            "  way of {}..{} chunks over edges {:?}",
            p.chunks.0, p.chunks.1, p.edges
        );
    }
}
