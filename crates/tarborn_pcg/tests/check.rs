//! Checking hand-made chunks: no derivation, the same bots and scores.

use glam::Vec2;
use tarborn_pcg::check::{CheckParams, Checker, RouteResult};
use tarborn_pcg::metrics::{MetricParams, Metrics};
use tarborn_pcg::{
    BeatParams, Chunk, ChunkParams, Planner, PlannerParams, RealiseParams, Shape, Side, Socket,
    SocketKind, Verifier, VerifyParams, Via, chunk_dir,
};

fn checker() -> Checker {
    let beats = BeatParams::default();
    Checker::new(
        CheckParams::default(),
        ChunkParams::default(),
        Verifier::new(
            VerifyParams::default(),
            RealiseParams::default(),
            Planner::new(PlannerParams::default(), beats.clone()),
            Metrics::new(MetricParams::default(), beats),
        ),
    )
}

fn walk(side: Side, at: f32) -> Socket {
    Socket {
        side,
        at,
        width: 3.0,
        kind: SocketKind::Walk,
    }
}

/// A 16 x 8 m hall, open left and right at the floor, with `wall` metres
/// of wall standing in the middle.
fn hall(wall: f32) -> Chunk {
    let v = Vec2::new;
    let mut solids = vec![
        Shape::Rect(v(0.0, 0.0), v(16.0, 1.0)),
        Shape::Rect(v(0.0, 6.0), v(16.0, 8.0)),
        Shape::Rect(v(0.0, 4.5), v(1.0, 6.0)),
        Shape::Rect(v(15.0, 4.5), v(16.0, 6.0)),
    ];
    if wall > 0.0 {
        solids.push(Shape::Rect(v(7.5, 1.0), v(8.5, 1.0 + wall)));
    }
    Chunk {
        id: "hall".into(),
        meta: Default::default(),
        bounds: (v(0.0, 0.0), v(16.0, 8.0)),
        solids,
        hazards: vec![],
        pickups: vec![],
        overheal: vec![],
        enemies: vec![],
        sockets: vec![walk(Side::Left, 3.0), walk(Side::Right, 3.0)],
        reward_slots: vec![],
        routes: vec![],
        via: vec![],
        spawn: None,
        view: None,
        waves: vec![],
        notices: vec![],
    }
}

#[test]
fn an_open_hall_is_proven_and_scored() {
    let c = checker();
    let check = c.check(&hall(0.0), true);
    assert!(check.problems.is_empty(), "{:?}", check.problems);
    assert_eq!(check.routes.len(), 2);
    assert!(check.proven(), "{:?}", check.routes);
    let RouteResult::Passed(p) = &check.routes[0].result else {
        unreachable!()
    };
    assert!(p.scores.length > 0.0);
    assert!(p.tape.last_tick() < p.scores.length as u64 + 1);
    // Nothing in the way: the pacifist is as quick as the bot.
    assert!(!p.combat_wins);
}

#[test]
fn a_wall_nobody_can_cross_is_reported_with_how_close_the_bots_got() {
    // Wall up to the ceiling, with a small search so the test stays quick.
    let mut c = checker();
    c.verifier.params.leg_iterations = 20;
    c.verifier.params.leg_budget = 400;
    c.verifier.params.leg_iterations_per_metre = 0.0;
    c.verifier.params.leg_ticks_per_metre = 0.0;
    let check = c.check(&hall(5.0), false);
    assert!(!check.proven());
    assert_eq!(check.routes.len(), 1);
    assert!(check.routes.iter().all(|r| !r.passed()));
    let RouteResult::Failed { closest, .. } = check.routes[0].result else {
        unreachable!()
    };
    assert!(closest > 0.0);
}

#[test]
fn bad_data_is_listed_before_any_bot_runs() {
    let c = checker();
    let mut chunk = hall(0.0);
    chunk.via.push(Via {
        from: 0,
        to: 9,
        at: Vec2::new(2.0, 2.0),
    });
    let check = c.check(&chunk, true);
    assert!(check.routes.is_empty());
    assert!(check.problems.iter().any(|p| p.contains("checkpoint")));
    assert!(!check.proven());
}

#[test]
fn a_generated_chunk_checked_without_its_derivation_still_passes() {
    let c = checker();
    // Any generated chunk: a regenerated library renumbers its files.
    let index =
        tarborn_pcg::library::Library::load(&tarborn_pcg::assets_dir().join("pcg/library.ron"))
            .unwrap();
    let path = chunk_dir("library").join(format!("{}.ron", index.chunks[0].id));
    let mut chunk = Chunk::load(&path, &ChunkParams::default()).unwrap();
    let stored = chunk.routes.clone();
    chunk.meta.source = None;
    chunk.routes.clear();
    // One route is enough to show the derivation isn't needed.
    let route = stored.iter().find(|r| r.from == 0).unwrap();
    let prepared = c.prepare(&chunk).unwrap();
    let found = c.check_route(&prepared, route.from, route.to);
    assert!(
        found.passed(),
        "route {}->{} failed: {found:?}",
        route.from,
        route.to
    );
    let check = tarborn_pcg::check::Check {
        problems: vec![],
        routes: vec![found],
    };
    let saved = c.with_routes(&chunk, &check);
    assert_eq!(saved.routes.len(), 1);
    assert!(saved.routes[0].scores.is_some());
}

#[test]
fn a_proven_route_replays_from_the_start_the_checker_gives() {
    // What the editor shows when it lets Tar watch: the settled start, then
    // the stored tape, one intent per tick, and Tar leaves through the exit.
    let c = checker();
    let chunk = hall(0.0);
    let prepared = c.prepare(&chunk).unwrap();
    let route = c.check_route(&prepared, 0, 1);
    let RouteResult::Passed(p) = &route.result else {
        panic!("{route:?}")
    };
    let mut sim = c.start(&prepared, 0);
    for tick in 0..p.scores.length as u64 {
        sim.step(p.tape.intent(tick));
    }
    assert!(!sim.dead);
    assert!(
        sim.blob.center().x > chunk.bounds.1.x,
        "Tar ended at {}, short of the exit at {}",
        sim.blob.center().x,
        chunk.bounds.1.x
    );
}
