//! The mission builder: plans written first, loops closed on purpose.

use tarborn_pcg::assemble::Builder;
use tarborn_pcg::library::Library;
use tarborn_pcg::{Assembler, ChunkParams, RealiseParams, StageParams, assets_dir, chunk_dir};

#[test]
fn the_mission_builder_closes_a_loop_with_one_exit() {
    let assets = assets_dir();
    let params = ChunkParams::default();
    let mut chunks = Library::load(&assets.join("pcg/library.ron"))
        .unwrap()
        .load_chunks(&chunk_dir("library"), &params)
        .unwrap();
    for set in ["connectors", "forks"] {
        chunks.extend(
            Library::load(&assets.join(format!("pcg/{set}.ron")))
                .unwrap()
                .load_chunks(&chunk_dir(set), &params)
                .unwrap(),
        );
    }
    let mut stage = StageParams::load(&assets.join("stages/level1.ron")).unwrap();
    stage.builder = Builder::Mission;
    let realise = RealiseParams::default();
    let assembler = Assembler {
        library: &chunks,
        stage: &stage,
        realise: &realise,
    };
    let mut built = 0;
    for seed in 0..24 {
        let Some(s) = assembler.build(seed) else {
            continue;
        };
        built += 1;
        assert_eq!(s.exits.len(), 1, "seed {seed}: one exit");
        assert!(s.report.loops >= 1, "seed {seed}: a loop by construction");
        s.chunk
            .validate(&params)
            .unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert!(s.chunk.sockets.is_empty(), "seed {seed}: walled in");
        assert!(s.chunk.spawn.is_some());
        let again = assembler.build(seed).unwrap();
        assert_eq!(again.placed, s.placed, "seed {seed}: repeatable");
    }
    assert!(built >= 18, "only {built} of 24 seeds built a stage");
}
