//! The offline chunk generator: derive chunks from the grammar over
//! situations, let both bots play them, keep the best in the archive and
//! write the library, its index and its coverage report.
//!
//! ```text
//! cargo run --release -p tarborn_pcg --bin chunkgen -- [--candidates N] [--seed N]
//!     [--threads N] [--size N] [--assets DIR]
//! ```
//!
//! Defaults come from `assets/pcg/generate.ron`; the flags override them for
//! this run only.

use std::path::PathBuf;

use tarborn_pcg::archive::{Archive, ArchiveParams};
use tarborn_pcg::generate::{GenerateParams, Generator, select};
use tarborn_pcg::grammar::{Derivation, Grammar, GrammarParams, SituationSet};
use tarborn_pcg::library::{Library, LibraryEntry};
use tarborn_pcg::realise::RealiseParams;
use tarborn_pcg::{ChunkParams, assets_dir};

fn main() {
    let mut assets = assets_dir();
    let mut over: Vec<(String, String)> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .unwrap_or_else(|| usage(&format!("{flag} needs a value")));
        match flag.as_str() {
            "--assets" => assets = PathBuf::from(value),
            "--candidates" | "--seed" | "--threads" | "--size" => over.push((flag, value)),
            _ => usage(&format!("unknown flag {flag}")),
        }
    }
    let pcg = assets.join("pcg");
    let load = |what: &str, e: tarborn_pcg::ChunkError| -> ! {
        eprintln!("{what}: {e}");
        std::process::exit(1)
    };
    let mut params =
        GenerateParams::load(&pcg.join("generate.ron")).unwrap_or_else(|e| load("generate.ron", e));
    for (flag, value) in over {
        let n: u64 = value
            .parse()
            .unwrap_or_else(|_| usage(&format!("{flag}: {value} is not a number")));
        match flag.as_str() {
            "--candidates" => params.candidates = n as usize,
            "--seed" => params.seed = n,
            "--threads" => params.threads = n as usize,
            _ => params.library_size = n as usize,
        }
    }
    let set = SituationSet::load_dir(&assets.join("situations"))
        .unwrap_or_else(|e| load("situations", e));
    let mut generator = Generator::standard();
    generator.grammar = Grammar::new(
        set.clone(),
        GrammarParams::load(&pcg.join("grammar.ron")).unwrap_or_else(|e| load("grammar.ron", e)),
    );
    generator.realise =
        RealiseParams::load(&pcg.join("realise.ron")).unwrap_or_else(|e| load("realise.ron", e));
    generator.chunk =
        ChunkParams::load(&pcg.join("chunk.ron")).unwrap_or_else(|e| load("chunk.ron", e));
    generator.archive =
        ArchiveParams::load(&pcg.join("archive.ron")).unwrap_or_else(|e| load("archive.ron", e));
    generator.params = params.clone();

    eprintln!(
        "{} candidates, seed {}, library of {}",
        params.candidates, params.seed, params.library_size
    );
    let archive = generator.run_with(|index, chunk, e| {
        let line = match &e.scores {
            Some(s) => format!(
                "proven, safe {} fast {} ticks, gap {}",
                e.safe_ticks.unwrap_or(0),
                e.fast_ticks.map_or("-".into(), |t| t.to_string()),
                s.gap_ticks
            ),
            None => "not proven".to_string(),
        };
        eprintln!("[{index:4}] {} : {line}", chunk.meta.derivation);
    });
    eprintln!("{} chunks in the archive", archive.len());
    let mut chosen = select(&archive, &params);
    chosen.sort_by_key(|e| {
        (
            Archive::key(
                e.chunk.bounds.1.x - e.chunk.bounds.0.x,
                &e.scores,
                &generator.archive,
            ),
            e.chunk.id.clone(),
        )
    });

    let dir = assets.join("chunks").join(&params.set);
    std::fs::create_dir_all(&dir).expect("the library folder can be made");
    for old in std::fs::read_dir(&dir)
        .expect("the library folder reads")
        .flatten()
    {
        if old.path().extension().is_some_and(|x| x == "ron") {
            std::fs::remove_file(old.path()).expect("an old chunk can be removed");
        }
    }
    let mut entries = Vec::new();
    for (i, elite) in chosen.iter().enumerate() {
        let mut chunk = elite.chunk.clone();
        chunk.id = format!("{}-{i:02}", params.id_prefix);
        let d = Derivation::of_chunk(&chunk).expect("a generated chunk carries its derivation");
        let key = Archive::key(
            chunk.bounds.1.x - chunk.bounds.0.x,
            &elite.scores,
            &generator.archive,
        );
        std::fs::write(dir.join(format!("{}.ron", chunk.id)), chunk.to_ron())
            .expect("a chunk can be written");
        entries.push(LibraryEntry::new(
            &chunk,
            key,
            elite.quality,
            &elite.scores,
            d.mood,
            d.intensity(&set),
        ));
    }
    let library = Library {
        generator: generator.realise.generator.clone(),
        chunks: entries,
    };
    std::fs::write(pcg.join("library.ron"), library.to_ron()).expect("the index can be written");
    let report = library.report(&set);
    std::fs::write(pcg.join("library_report.md"), report.to_markdown())
        .expect("the report can be written");
    eprintln!("{}", report.to_markdown());
}

fn usage(why: &str) -> ! {
    eprintln!(
        "{why}\nusage: chunkgen [--candidates N] [--seed N] [--threads N] [--size N] [--assets DIR]"
    );
    std::process::exit(2)
}
