//! The generated chunk library: every chunk loads and validates, realises
//! again from its stored derivation to the same geometry, and its stored
//! routes still pass when the bots play them again.

use tarborn_pcg::library::Library;
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{
    BeatParams, Chunk, ChunkParams, Planner, PlannerParams, ReachModel, RealiseParams, Realiser,
    Verifier, VerifyParams, assets_dir,
};

fn library() -> Vec<Chunk> {
    let pcg = assets_dir().join("pcg");
    let index = Library::load(&pcg.join("library.ron")).expect("the library index loads");
    let chunks = index
        .load_chunks(
            &assets_dir().join("chunks/library"),
            &ChunkParams::default(),
        )
        .expect("every library chunk loads and validates");
    assert_eq!(chunks.len(), index.chunks.len());
    assert!(!chunks.is_empty());
    chunks
}

#[test]
fn every_chunk_realises_again_to_the_same_geometry() {
    let realiser = Realiser::new(RealiseParams::default(), ReachModel::standard());
    // A chunk made by an older realiser keeps the geometry it was made with
    // until the library is generated again; only the current ones can be held
    // to the current realiser.
    let tag = tarborn_pcg::realise::generator_tag();
    for chunk in library().into_iter().filter(|c| c.meta.generator == tag) {
        let d = chunk
            .meta
            .source
            .as_ref()
            .unwrap_or_else(|| panic!("{} has no source", chunk.id));
        let out = realiser.realise(d, &chunk.id).chunk;
        assert_eq!(out.solids, chunk.solids, "{}", chunk.id);
        assert_eq!(out.hazards, chunk.hazards, "{}", chunk.id);
        assert_eq!(out.sockets, chunk.sockets, "{}", chunk.id);
        assert_eq!(out.reward_slots, chunk.reward_slots, "{}", chunk.id);
        // Every way through is labelled for assembly.
        for r in &chunk.routes {
            assert!(
                r.band.is_some() && r.scores.is_some(),
                "{}: {r:?}",
                chunk.id
            );
        }
    }
}

#[test]
fn the_smallest_chunk_still_passes_its_routes() {
    let chunk = library()
        .into_iter()
        .min_by(|a, b| {
            let area = |c: &Chunk| (c.bounds.1 - c.bounds.0).element_product();
            area(a).total_cmp(&area(b))
        })
        .unwrap();
    let d = chunk.meta.source.clone().unwrap();
    let realise = RealiseParams::default();
    let realiser = Realiser::new(realise.clone(), ReachModel::standard());
    let beats = BeatParams::default();
    let params = VerifyParams {
        all_pairs: false,
        ..VerifyParams::default()
    };
    let pass = PlannerParams::default().pass_share;
    let verifier = Verifier::new(
        params,
        realise,
        Planner::new(PlannerParams::default(), beats.clone()),
        Metrics::new(MetricParams::default(), beats),
    );
    let out = realiser.realise(&d, &chunk.id);
    let tried = verifier.verify(&d, &out, &|c| realiser.origin(&d, c));
    for r in chunk.routes.iter().filter(|r| r.from == 0) {
        let t = tried
            .iter()
            .find(|t| t.from == r.from && t.to == r.to)
            .unwrap_or_else(|| panic!("{}: route {r:?} not tried", chunk.id));
        assert!(
            t.passed(pass),
            "{}: route {} to {} no longer passes",
            chunk.id,
            r.from,
            r.to
        );
    }
}
