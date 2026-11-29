//! Bakes the generated chunk library and the stage files into the game, so
//! the web build (which can't read files) assembles stages too. The desktop
//! game reads the files from disk when they're there, so edits still show.

use std::fmt::Write;
use std::path::Path;

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let assets = Path::new(&manifest).join("assets");
    let mut out = String::new();
    let list = |dir: &Path| -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "ron"))
            .map(|p| {
                let id = p.file_stem().unwrap().to_string_lossy().into_owned();
                (id, p.to_string_lossy().replace('\\', "/"))
            })
            .collect();
        files.sort();
        files
    };
    let library = assets.join("chunks/library");
    let stages = assets.join("stages");
    println!("cargo:rerun-if-changed={}", library.display());
    println!("cargo:rerun-if-changed={}", stages.display());
    let index = assets.join("pcg/library.ron");
    println!("cargo:rerun-if-changed={}", index.display());
    let _ = writeln!(out, "/// The library index, if one has been generated.");
    if index.exists() {
        let _ = writeln!(
            out,
            "pub const LIBRARY_INDEX: Option<&str> = Some(include_str!({:?}));",
            index.to_string_lossy().replace('\\', "/")
        );
    } else {
        let _ = writeln!(out, "pub const LIBRARY_INDEX: Option<&str> = None;");
    }
    for (name, dir) in [("LIBRARY", &library), ("STAGES", &stages)] {
        let _ = writeln!(out, "pub const {name}: &[(&str, &str)] = &[");
        for (id, path) in list(dir) {
            println!("cargo:rerun-if-changed={path}");
            let _ = writeln!(out, "    ({id:?}, include_str!({path:?})),");
        }
        let _ = writeln!(out, "];");
    }
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("baked.rs");
    std::fs::write(dest, out).unwrap();
}
