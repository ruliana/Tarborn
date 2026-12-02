//! Mission graphs: hand-written files load, the grammar writes valid plans,
//! and every plan means what its rules say.

use tarborn_pcg::mission::{Edge, NodeKind, Way};
use tarborn_pcg::{Mission, StageParams, assets_dir};

fn level1() -> StageParams {
    StageParams::load(&assets_dir().join("stages/level1.ron")).unwrap()
}

#[test]
fn a_hand_written_mission_loads() {
    let m = Mission::load(&assets_dir().join("missions/fight-or-avoid.ron")).unwrap();
    assert_eq!(m.loops(), 1);
    assert_eq!(m.paths().len(), 2);
    // Only the loop differs: the gated way is 1 chunk, the pacifist's at
    // least 4, each plus the fork it arrives at.
    assert_eq!(m.fight_saves(), Some(3));
    let again = Mission::from_ron(&m.to_ron()).unwrap();
    assert_eq!(again, m);
}

#[test]
fn bad_missions_are_refused() {
    let mut m = Mission::straight(3);
    m.edges[0].chunks = (4, 2);
    assert!(m.validate().is_err());
    let mut m = Mission::straight(3);
    m.nodes.push(("lonely".into(), NodeKind::Fork));
    assert!(m.validate().is_err());
    let mut m = Mission::straight(3);
    m.edges.push(Edge {
        from: "start".into(),
        to: "nowhere".into(),
        chunks: (1, 1),
        way: Way::Any,
        sticky: false,
        band: None,
    });
    assert!(m.validate().is_err());
}

#[test]
fn the_grammar_writes_valid_plans_that_keep_its_rules() {
    let stage = level1();
    let grammar = stage.mission.expect("level1 has a mission grammar");
    let mut loops = 0;
    for seed in 0..500 {
        let m = grammar.generate(seed);
        m.validate().unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(m, grammar.generate(seed), "same seed, same plan");
        assert!(
            m.nodes.iter().filter(|n| n.1 == NodeKind::Exit).count() == 1,
            "one exit"
        );
        let fewest = m.fewest();
        assert!(fewest <= grammar.max_chunks, "seed {seed}: {fewest} chunks");
        loops += m.loops();
        // Wherever there is a gated way, it is shorter by the rule's margin.
        if let Some(saves) = m.fight_saves() {
            assert!(saves >= 3, "seed {seed}: fight saves {saves}");
        }
        // Every pacifist-needing edge sits on a way without a gate.
        let calm = m.shortest(|p| !m.crosses(p, Way::Fight));
        assert!(calm.is_some(), "seed {seed}: no way without a gate");
    }
    assert!(loops > 0);
}
