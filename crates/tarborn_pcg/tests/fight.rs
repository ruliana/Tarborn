//! Fight or avoid: the pacifist bot never uses an enemy, a Pogo pit can
//! only be crossed by bouncing off its enemy, and going through enemies is
//! measured on every route.

use glam::Vec2;
use tarborn_pcg::grammar::OpeningKind;
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{BeatKind, Goal};
use tarborn_pcg::{
    BeatParams, ChunkParams, GenerateParams, Generator, Grammar, Outcome, Pacifist, Planner,
    PlannerParams, Proposer, ReachModel, RealiseParams, Realiser, Section, Verifier, VerifyParams,
    WeightedProposer,
};
use tarborn_sim::{Enemy, Level, Sim, Solid};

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
        params: GenerateParams::default(),
        chunk_params: ChunkParams::default(),
    }
}

/// One screen, entry and exit at floor level on either side, and only the
/// given section.
fn one_screen(section: Section) -> Grammar {
    let mut g = Grammar::default();
    for s in &mut g.shapes {
        s.weight = if s.name == "1x1" { 1.0 } else { 0.0 };
    }
    for s in &mut g.sockets {
        s.weight = if s.pick == 2 { 1.0 } else { 0.0 };
    }
    for p in &mut g.portals {
        p.weight = if p.pick == OpeningKind::Low { 1.0 } else { 0.0 };
    }
    for s in &mut g.sections {
        s.weight = if s.pick == section { 1.0 } else { 0.0 };
    }
    g.stray_enemy = 0.0;
    g
}

/// A spiked pit `width` metres wide with an enemy on a spiked pillar in its
/// middle, the blob on one side and the goal on the other.
fn pit_with_an_enemy(width: f32) -> (Sim, Planner, Goal) {
    let v = Vec2::new;
    let m = width * 0.5;
    let level = Level {
        solids: vec![
            Solid::rect(v(-30.0, -4.0), v(0.0, 0.0)),
            Solid::rect(v(width, -4.0), v(width + 30.0, 0.0)),
            Solid::rect(v(-1.0, -4.0), v(width + 1.0, -2.0)),
            Solid::rect(v(m - 0.6, -2.0), v(m + 0.6, 0.0)),
            Solid::rect(v(-31.0, -4.0), v(-30.0, 20.0)),
            Solid::rect(v(width + 30.0, -4.0), v(width + 31.0, 20.0)),
        ],
    };
    let mut sim = Sim::new(level, v(-4.0, 1.0));
    sim.hazards = vec![
        Solid::rect(v(0.0, -2.0), v(width, -1.7)),
        Solid::rect(v(m - 0.9, -2.0), v(m - 0.6, -0.3)),
        Solid::rect(v(m + 0.6, -2.0), v(m + 0.9, -0.3)),
    ];
    sim.enemies = vec![Enemy::grub(v(m, 0.4))];
    let planner = Planner::new(PlannerParams::default(), BeatParams::default());
    let start = planner.settle(&sim);
    let goal = planner.goal(v(width + 4.0, 0.6));
    (start, planner, goal)
}

#[test]
fn an_enemy_in_the_middle_of_a_wide_pit_makes_fighting_quicker() {
    // Wider than any jump with today's controls, so the way across is off
    // the enemy; the pacifist has to wait for it to leave its pillar.
    let (start, planner, goal) = pit_with_an_enemy(40.0);
    let beats = planner.beats.clone();
    let verifier = Verifier::new(
        VerifyParams::default(),
        RealiseParams::default(),
        planner,
        Metrics::new(MetricParams::default(), beats),
    );
    let fought = verifier.route(&start, &[goal], 0, 1);
    let m = fought.measured.expect("the bots get across");
    assert!(
        m.easiest.beats.contains(&BeatKind::Lunge),
        "across by the enemy: {:?}",
        m.easiest.beats
    );
    let min_saves = GenerateParams::default().combat_min_saves;
    match verifier.pacifist(&start, &[goal]) {
        None => {}
        Some(ticks) => assert!(
            ticks as f32 - m.scores.length >= min_saves,
            "the pacifist {ticks} ticks vs fighting {}",
            m.scores.length
        ),
    }
}

#[test]
fn a_tunnel_is_walled_to_the_ceiling_and_held_by_enemies() {
    let grammar = one_screen(Section::Tunnel);
    let params = RealiseParams::default();
    let realiser = Realiser::new(params.clone(), ReachModel::standard());
    let mut proposer = WeightedProposer::new(7);
    for i in 0..6 {
        let d = proposer.propose(&grammar, Some(2)).unwrap();
        assert!(
            d.cells[0]
                .enemies
                .iter()
                .all(|k| grammar.tunnel_enemies.iter().any(|t| t.pick == *k))
        );
        let out = realiser.realise(&d, &format!("t{i}"));
        assert!(out.fallbacks.is_empty(), "{:?}", out.fallbacks);
        let raster = out.raster.as_ref().unwrap();
        let top = params.module.y - params.wall - params.grid;
        // Somewhere along the floor there's room to stand, and above it
        // solid all the way to the ceiling: no way over.
        let rows = ((top - params.floor_low - 3.0) / params.grid) as usize;
        let walled = (0..(params.module.x / params.grid) as usize).any(|k| {
            let x = (k as f32 + 0.5) * params.grid;
            let open_below = !raster.solid_at(Vec2::new(x, params.floor_low + 0.25));
            let solid_above = (0..=rows).all(|j| {
                raster.solid_at(Vec2::new(
                    x,
                    params.floor_low + 3.0 + j as f32 * params.grid,
                ))
            });
            open_below && solid_above
        });
        assert!(walled, "{d}");
        assert_eq!(
            out.chunk.enemies.len(),
            d.cells[0].enemies.len(),
            "every holder placed"
        );
    }
}

#[test]
fn a_pogo_pit_is_wider_than_any_move_or_not_built() {
    let grammar = one_screen(Section::Pogo);
    let reach = ReachModel::standard();
    let params = RealiseParams::default();
    let furthest = reach.furthest(0.0);
    let realiser = Realiser::new(params.clone(), reach);
    let mut proposer = WeightedProposer::new(5);
    for i in 0..8 {
        let d = proposer.propose(&grammar, Some(2)).unwrap();
        let out = realiser.realise(&d, &format!("p{i}"));
        let band = d.cells[0].band.min(params.pogo_gap_share.len() - 1);
        match out.pits[0] {
            Some((a, b)) => {
                assert!(
                    b - a > furthest,
                    "pit {:.1} m vs reach {furthest:.1} m",
                    b - a
                );
                assert!(params.pogo_gap_share[band] > 1.0);
                assert_eq!(out.chunk.enemies.len(), 1, "the enemy on the pillar");
            }
            None => assert!(
                out.fallbacks.iter().any(|f| f.contains("Pogo")),
                "a Pogo pit that isn't built says so: {:?}",
                out.fallbacks
            ),
        }
    }
}

#[test]
fn the_pacifist_walks_a_plain_floor() {
    let grammar = one_screen(Section::Traverse);
    let generator = generator(grammar.clone());
    let mut proposer = WeightedProposer::new(3);
    let d = proposer.propose(&grammar, Some(2)).unwrap();
    let Outcome::Accepted(a) = generator.generate(&d, "t") else {
        panic!("a plain floor is accepted");
    };
    let route = a.chunk.routes.iter().find(|r| r.from == 0).unwrap();
    let Some(Pacifist::Through { length }) = route.pacifist else {
        panic!("the pacifist gets through: {:?}", route.pacifist);
    };
    let fought = route.scores.unwrap().length;
    assert!(
        !route.combat_wins(GenerateParams::default().combat_min_saves),
        "nothing to fight: pacifist {length} vs {fought}"
    );
}
