//! Bakes the generated chunk library and the stage files into the game, so
//! the web build (which can't read files) assembles stages too. The desktop
//! game reads the files from disk when they're there, so edits still show.
//!
//! It also stamps the build: the commit and its date, for the version label
//! in the corner (`TARBORN_GIT_SHA`, `TARBORN_BUILD_DATE`).

use std::fmt::Write;
use std::path::Path;

fn main() {
    stamp_build();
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
    let tutorial = assets.join("tutorial");
    println!("cargo:rerun-if-changed={}", library.display());
    println!("cargo:rerun-if-changed={}", stages.display());
    println!("cargo:rerun-if-changed={}", tutorial.display());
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
    // The role libraries the mission builder places besides the main one:
    // their chunks join LIBRARY (ids are unique across sets), and their
    // indexes are listed by set name.
    let sets = ["connectors", "forks"];
    let _ = writeln!(out, "pub const SET_INDEXES: &[(&str, &str)] = &[");
    for set in sets {
        let index = assets.join(format!("pcg/{set}.ron"));
        println!("cargo:rerun-if-changed={}", index.display());
        println!(
            "cargo:rerun-if-changed={}",
            assets.join(format!("chunks/{set}")).display()
        );
        if index.exists() {
            let _ = writeln!(
                out,
                "    ({set:?}, include_str!({:?})),",
                index.to_string_lossy().replace('\\', "/")
            );
        }
    }
    let _ = writeln!(out, "];");
    let mut library_files = list(&library);
    for set in sets {
        library_files.extend(list(&assets.join(format!("chunks/{set}"))));
    }
    for (name, files) in [
        ("LIBRARY", library_files),
        ("STAGES", list(&stages)),
        ("TUTORIAL", list(&tutorial)),
    ] {
        let _ = writeln!(out, "pub const {name}: &[(&str, &str)] = &[");
        for (id, path) in files {
            println!("cargo:rerun-if-changed={path}");
            let _ = writeln!(out, "    ({id:?}, include_str!({path:?})),");
        }
        let _ = writeln!(out, "];");
    }
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("baked.rs");
    std::fs::write(dest, out).unwrap();
}

/// Sets `TARBORN_GIT_SHA` (the short commit) and `TARBORN_BUILD_DATE` (the
/// commit's date, YYYY-MM-DD) for the game to read with `env!`. Either can
/// be given from outside instead, say by CI; without git they read "unknown".
fn stamp_build() {
    let git = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new("git").args(args).output().ok()?;
        let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
        (out.status.success() && !text.is_empty()).then_some(text)
    };
    let sha = std::env::var("TARBORN_GIT_SHA")
        .ok()
        .or_else(|| git(&["rev-parse", "--short=7", "HEAD"]))
        .or_else(|| {
            std::env::var("GITHUB_SHA")
                .ok()
                .map(|s| s.chars().take(7).collect())
        })
        .unwrap_or_else(|| "unknown".into());
    let date = std::env::var("TARBORN_BUILD_DATE")
        .ok()
        .or_else(|| git(&["log", "-1", "--format=%cs"]))
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=TARBORN_GIT_SHA={sha}");
    println!("cargo:rustc-env=TARBORN_BUILD_DATE={date}");
    println!("cargo:rerun-if-env-changed=TARBORN_GIT_SHA");
    println!("cargo:rerun-if-env-changed=TARBORN_BUILD_DATE");
    // Stamp again when HEAD moves: a commit, checkout or pull writes these.
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        for file in ["HEAD", "logs/HEAD"] {
            let path = Path::new(&dir).join(file);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
}
