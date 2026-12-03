//! Builds a stage from the generated library: a line of chunks with runs and
//! breathers alternating, written to `assets/chunks/stages/<id>.stage.ron`.
//!
//! ```text
//! cargo run -p tarborn_pcg --bin stage -- [--id desk-1] [--seed N] [--assets DIR]
//! ```
//!
//! Prints the chunk paths as `assets/run.ron` lists them under `stages`.

use std::path::PathBuf;

use tarborn_pcg::assets_dir;
use tarborn_pcg::library::Library;
use tarborn_pcg::stage::{Stage, StageParams};

fn main() {
    let mut assets = assets_dir();
    let (mut id, mut seed) = ("desk-1".to_string(), 1u64);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .unwrap_or_else(|| usage(&format!("{flag} needs a value")));
        match flag.as_str() {
            "--assets" => assets = PathBuf::from(value),
            "--id" => id = value,
            "--seed" => {
                seed = value
                    .parse()
                    .unwrap_or_else(|_| usage("--seed needs a number"));
            }
            _ => usage(&format!("unknown flag {flag}")),
        }
    }
    let pcg = assets.join("pcg");
    let library = Library::load(&pcg.join("library.ron")).unwrap_or_else(|e| fail(&e.to_string()));
    let params = StageParams::load(&pcg.join("stage.ron")).unwrap_or_else(|e| fail(&e.to_string()));
    // The library's chunks live in the folder named by generate.ron.
    let folder = tarborn_pcg::generate::GenerateParams::load(&pcg.join("generate.ron"))
        .unwrap_or_else(|e| fail(&e.to_string()))
        .set;
    let stage = Stage::build(&id, &library, &params, &folder, seed).unwrap_or_else(|e| fail(&e));
    if let Err(problems) = stage.validate(&library, &params, &folder) {
        fail(&problems.join("; "));
    }
    let dir = assets.join("chunks").join(&params.folder);
    std::fs::create_dir_all(&dir).expect("the stages folder can be made");
    std::fs::write(dir.join(format!("{id}.stage.ron")), stage.to_ron())
        .expect("the stage can be written");
    let paths: Vec<String> = stage.chunks.iter().map(|c| format!("{c:?}")).collect();
    println!("stage {id} (seed {seed}), pace {:?}", stage.pace);
    println!("[{}]", paths.join(", "));
}

fn fail(why: &str) -> ! {
    eprintln!("{why}");
    std::process::exit(1)
}

fn usage(why: &str) -> ! {
    eprintln!("{why}\nusage: stage [--id ID] [--seed N] [--assets DIR]");
    std::process::exit(2)
}
