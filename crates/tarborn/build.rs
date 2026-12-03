//! Stamps the build: the commit and its date, for the version label in the
//! corner (`TARBORN_GIT_SHA`, `TARBORN_BUILD_DATE`).

use std::path::Path;

fn main() {
    stamp_build();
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
