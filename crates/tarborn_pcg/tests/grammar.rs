//! Sampled derivations are valid for the grammar, cover its rules, and
//! repeat exactly from a seed.

use std::collections::BTreeSet;

use tarborn_pcg::{Derivation, Grammar, Proposer, Section, WeightedProposer};

fn sample(seed: u64, n: usize, sockets: Option<usize>) -> Vec<Derivation> {
    let grammar = Grammar::default();
    let mut proposer = WeightedProposer::new(seed);
    (0..n)
        .map(|_| proposer.propose(&grammar, sockets).expect("a derivation"))
        .collect()
}

#[test]
fn sampled_derivations_are_valid() {
    let grammar = Grammar::default();
    for d in sample(1, 400, None) {
        d.check(&grammar).unwrap_or_else(|e| panic!("{d}: {e}"));
        // Every exit is reachable from the entry along the links.
        for exit in 1..d.sockets.len() {
            let path = d.path(0, exit);
            assert_eq!(path.first().unwrap().0, d.sockets[0].0, "{d}");
            assert_eq!(path.last().unwrap().0, d.sockets[exit].0, "{d}");
            assert!(!d.intended_beats(exit).is_empty());
        }
    }
}

#[test]
fn every_rule_gets_used() {
    let all = sample(2, 600, None);
    let shapes: BTreeSet<String> = all.iter().map(|d| d.shape.clone()).collect();
    let grammar = Grammar::default();
    assert_eq!(shapes.len(), grammar.shapes.len(), "{shapes:?}");
    let sections: BTreeSet<Section> = all
        .iter()
        .flat_map(|d| d.cells.iter().map(|c| c.section))
        .collect();
    assert_eq!(sections.len(), Section::ALL.len());
    let counts: BTreeSet<usize> = all.iter().map(|d| d.sockets.len()).collect();
    assert_eq!(counts, BTreeSet::from([2, 3, 4]));
}

#[test]
fn branches_aim_exits_at_distinct_bands() {
    for d in sample(3, 100, Some(3)) {
        assert_eq!(d.sockets.len(), 3);
        assert_ne!(d.bands[1], d.bands[2], "{d}");
    }
}

#[test]
fn a_seed_repeats_its_derivations() {
    assert_eq!(sample(9, 50, None), sample(9, 50, None));
}

#[test]
fn a_rule_weighted_zero_is_never_used() {
    let mut grammar = Grammar::default();
    for w in &mut grammar.sections {
        if w.pick == Section::Ceiling {
            w.weight = 0.0;
        }
    }
    let mut proposer = WeightedProposer::new(4);
    for _ in 0..200 {
        let d = proposer.propose(&grammar, None).unwrap();
        assert!(d.cells.iter().all(|c| c.section != Section::Ceiling));
        d.check(&grammar).unwrap();
    }
}
