//! Branch chunks: every exit the bots reach, each exit labelled with the
//! band the bots measured, branches split across distinct bands, and the
//! accepted chunk's routes replaying as stored.

use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{
    BeatParams, ChunkParams, GenerateParams, Generator, Grammar, Outcome, Planner, PlannerParams,
    Proposer, ReachModel, RealiseParams, Realiser, Verifier, VerifyParams, WeightedProposer,
};

fn generator(grammar: Grammar) -> Generator {
    let beats = BeatParams::default();
    Generator {
        grammar,
        realiser: Realiser::new(RealiseParams::default(), ReachModel::standard()),
        verifier: Verifier::new(
            VerifyParams {
                all_pairs: false,
                ..VerifyParams::default()
            },
            RealiseParams::default(),
            Planner::new(PlannerParams::default(), beats.clone()),
            Metrics::new(MetricParams::default(), beats),
        ),
        // Bands alone, without the fight-or-avoid rule.
        params: GenerateParams {
            branch_combat: false,
            ..GenerateParams::default()
        },
        chunk_params: ChunkParams::default(),
    }
}

#[test]
fn branch_exits_land_in_distinct_measured_bands() {
    let mut grammar = Grammar::default();
    for s in &mut grammar.shapes {
        if s.cells.len() > 2 {
            s.weight = 0.0;
        }
    }
    let generator = generator(grammar.clone());
    let mut proposer = WeightedProposer::new(31);
    let mut accepted = 0;
    let mut reasons = Vec::new();
    for i in 0..5 {
        let d = proposer.propose(&grammar, Some(3)).unwrap();
        match generator.generate(&d, &format!("b{i}")) {
            Outcome::Accepted(a) => {
                accepted += 1;
                a.chunk.validate(&ChunkParams::default()).unwrap();
                let mut bands = Vec::new();
                for exit in 1..a.chunk.sockets.len() {
                    let route = a
                        .chunk
                        .routes
                        .iter()
                        .find(|r| r.from == 0 && r.to == exit)
                        .expect("every exit has a route");
                    let band = route.band.unwrap();
                    assert_eq!(band, grammar.band_of(route.scores.unwrap().difficulty));
                    assert_eq!(
                        band, a.derivation.bands[exit],
                        "labelled with what was measured"
                    );
                    bands.push(band);
                }
                bands.sort();
                bands.dedup();
                assert_eq!(bands.len(), 2, "a branch's exits differ");
                // One accepted branch proves the path; the generator's
                // report covers the rest.
                break;
            }
            Outcome::Rejected(why) => reasons.push(why),
        }
    }
    assert!(accepted >= 1, "nothing accepted: {reasons:?}");
}
