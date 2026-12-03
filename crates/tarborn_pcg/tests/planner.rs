//! The planner bot and its macro library: generated from the move
//! vocabulary, deterministic, and it reaches listed points without using a
//! hazard or (for the cautious bot) an enemy.

use glam::Vec2;
use tarborn_pcg::bots::Bot;
use tarborn_pcg::planner::{
    Macro, Planner, PlannerParams, library, met_enemy, vary_enemies, was_reset,
};
use tarborn_pcg::tape::play_until;
use tarborn_sim::critters::CritterEvent;
use tarborn_sim::fuel::FuelEvent;
use tarborn_sim::hazard::Hazard;
use tarborn_sim::hit::HitEvent;
use tarborn_sim::moves::MoveKind;
use tarborn_sim::props::WorldEvent;
use tarborn_sim::{Event, Sim};

mod common;
use common::room;

/// Every move there is. The match is exhaustive on purpose: adding a
/// `MoveKind` stops this file compiling until the library is taught it.
const ALL: [MoveKind; 13] = [
    MoveKind::Roll,
    MoveKind::Hop,
    MoveKind::Jump,
    MoveKind::HighJump,
    MoveKind::PinballBounce,
    MoveKind::TimedBounce,
    MoveKind::ShrinkBounce,
    MoveKind::Cling,
    MoveKind::WallKick,
    MoveKind::CeilingKick,
    MoveKind::ShrinkKick,
    MoveKind::Lunge,
    MoveKind::Slam,
];

#[allow(dead_code)]
fn every_kind_is_in_all(kind: MoveKind) {
    match kind {
        MoveKind::Roll
        | MoveKind::Hop
        | MoveKind::Jump
        | MoveKind::HighJump
        | MoveKind::PinballBounce
        | MoveKind::TimedBounce
        | MoveKind::ShrinkBounce
        | MoveKind::Cling
        | MoveKind::WallKick
        | MoveKind::CeilingKick
        | MoveKind::ShrinkKick
        | MoveKind::Lunge
        | MoveKind::Slam => {}
    }
}

fn lib() -> tarborn_pcg::planner::LibraryParams {
    PlannerParams::default().library
}

fn planner(kinds: &[MoveKind]) -> Planner {
    let params = PlannerParams {
        solutions: 1,
        ..PlannerParams::default()
    };
    Planner::new(params, kinds)
}

/// Moves that come down to the same buttons as another move, and the move
/// whose macros they share: a cling is a roll pushed into a wall, a wall
/// kick is a timed press on a wall, a shrink-kick a shrink-press on one, a
/// lunge an Expand press in the air.
const SHARED: [(MoveKind, MoveKind); 4] = [
    (MoveKind::Cling, MoveKind::Roll),
    (MoveKind::WallKick, MoveKind::TimedBounce),
    (MoveKind::ShrinkKick, MoveKind::ShrinkBounce),
    (MoveKind::Lunge, MoveKind::Jump),
];

#[test]
#[ignore = "W5.2"]
fn every_move_has_a_macro() {
    let p = lib();
    for kind in ALL {
        let macros = library(&[kind], &p);
        assert!(!macros.is_empty(), "{kind:?} has no macro");
        assert!(
            macros.iter().all(|m| m.kind == kind),
            "{kind:?}: {macros:?}"
        );
    }
}

#[test]
#[ignore = "W5.2"]
fn moves_with_the_same_buttons_share_one_macro_instead_of_being_searched_twice() {
    let p = lib();
    for (shared, owner) in SHARED {
        let own = library(&[owner], &p).len();
        assert!(own > 0);
        assert_eq!(
            library(&[owner, shared], &p).len(),
            own,
            "{shared:?} adds nothing to {owner:?}"
        );
    }
    // A move with buttons of its own does add macros.
    assert!(
        library(&[MoveKind::Roll, MoveKind::Slam], &p).len() > library(&[MoveKind::Roll], &p).len()
    );
}

#[test]
#[ignore = "W5.2"]
fn a_timed_move_is_a_family_of_macros_that_differ_in_the_press_offset() {
    let p = lib();
    assert!(p.press_offsets.len() > 1);
    for kind in [
        MoveKind::TimedBounce,
        MoveKind::ShrinkBounce,
        MoveKind::WallKick,
        MoveKind::ShrinkKick,
    ] {
        let macros = library(&[kind], &p);
        let mut offsets: Vec<u64> = macros
            .iter()
            .map(|m| m.expand.first().expect("a timed move presses Expand").from)
            .collect();
        offsets.sort_unstable();
        offsets.dedup();
        assert_eq!(offsets, p.press_offsets, "{kind:?}");
    }
}

#[test]
#[ignore = "W5.2"]
fn a_macro_says_what_is_held_at_each_tick() {
    let p = lib();
    let hold = p.shrink_holds[0];
    let high = library(&[MoveKind::HighJump], &p);
    let m: &Macro = high
        .iter()
        .find(|m| m.stick.x > 0.0)
        .expect("a high jump to the right");
    assert!(m.buttons(0).shrink && !m.buttons(0).expand, "shrinks first");
    assert!(
        m.buttons(hold).shrink && m.buttons(hold).expand,
        "then Expand with Shrink still held"
    );
    assert_eq!(m.len(), hold + p.tap_ticks);
    assert!(
        !m.buttons(m.len()).expand && !m.buttons(m.len()).shrink,
        "and lets go"
    );
    assert_eq!(m.buttons(0).stick, Vec2::X);

    let hops = library(&[MoveKind::Hop], &p);
    let hop = hops.iter().find(|m| m.stick.x > 0.0).unwrap();
    assert!(hop.buttons(0).shrink && !hop.buttons(0).expand);
    assert!(!hop.buttons(hop.len()).shrink, "a hop is Shrink let go");
}

#[test]
#[ignore = "W5.2"]
fn the_no_chain_bot_only_rolls_jumps_and_hops_with_plain_presses() {
    let bot = Bot::no_chain();
    assert!(bot.planner.avoid_enemies);
    assert!(!bot.planner.macros.is_empty());
    for m in &bot.planner.macros {
        assert!(
            matches!(m.kind, MoveKind::Roll | MoveKind::Hop | MoveKind::Jump),
            "{}",
            m.name
        );
        assert!(m.expand.iter().all(|s| s.from == 0), "{} is timed", m.name);
    }
    for kind in [MoveKind::Roll, MoveKind::Hop, MoveKind::Jump] {
        assert!(
            bot.planner.macros.iter().any(|m| m.kind == kind),
            "{kind:?}"
        );
    }
}

#[test]
#[ignore = "W5.2"]
fn the_chain_bot_plays_every_move_with_timed_presses() {
    let bot = Bot::chain();
    assert!(!bot.planner.avoid_enemies);
    let shared: Vec<MoveKind> = SHARED.iter().map(|(k, _)| *k).collect();
    for kind in ALL {
        if !shared.contains(&kind) {
            assert!(
                bot.planner.macros.iter().any(|m| m.kind == kind),
                "{kind:?}"
            );
        }
    }
    assert!(
        bot.planner
            .macros
            .iter()
            .any(|m| m.expand.iter().any(|s| s.from > 0))
    );
    assert!(bot.planner.macros.len() > Bot::no_chain().planner.macros.len());
}

#[test]
#[ignore = "W5.2"]
fn meeting_an_enemy_is_a_hit_a_knockout_or_a_lunge() {
    assert!(met_enemy(&[Event::Hit(HitEvent::Bumped)]));
    assert!(met_enemy(&[Event::Hit(HitEvent::Landed)]));
    assert!(met_enemy(&[Event::Critter(CritterEvent::KnockedOut)]));
    assert!(!met_enemy(&[Event::Critter(CritterEvent::GotUp)]));
    assert!(!met_enemy(&[Event::Fuel(FuelEvent::Full)]));
    assert!(!met_enemy(&[]));
}

#[test]
#[ignore = "W5.2"]
fn a_hazard_reset_is_noticed() {
    assert!(was_reset(&[Event::World(WorldEvent::Reset {
        hazard: Hazard::Spikes
    })]));
    assert!(!was_reset(&[Event::World(WorldEvent::BurnedOut {
        prop: 0
    })]));
}

/// Plans to `goal` in the training room and checks the quickest solution is
/// within budget, and that replaying its tape from the start really gets
/// there.
fn reaches(goal: Vec2) {
    let planner = planner(&ALL);
    let start = planner.settle(&room("training").sim());
    let g = planner.goal(goal);
    let plan = planner.plan(&start, g);
    let best = plan.quickest();
    assert!(best.is_some(), "{goal}: closest {:.2} m", plan.closest);
    let best = best.unwrap();
    assert!(
        best.ticks <= planner.params.tick_budget,
        "{goal}: {} ticks",
        best.ticks
    );
    let mut sim = start.clone();
    play_until(&mut sim, &best.tape, best.ticks, |_| false);
    assert!(
        g.reached(&sim),
        "{goal}: replay ends {:.2} m away",
        sim.blob.center().distance(goal)
    );
    assert!(!best.moves.is_empty(), "{goal}: no moves");
}

/// One test per target, so the runner plans them on separate threads.
macro_rules! reaches {
    ($($name:ident: $x:expr, $y:expr;)*) => {$(
        #[test]
        #[ignore = "W5.2"]
        fn $name() {
            reaches(Vec2::new($x, $y));
        }
    )*};
}

reaches! {
    reaches_the_top_of_the_step: -4.0, 2.2;
    reaches_the_high_ledge: -11.0, 6.3;
    reaches_the_floor_past_the_pit: 16.0, 1.0;
}

#[test]
#[ignore = "W5.2"]
fn planning_is_deterministic() {
    let planner = planner(&ALL);
    let start = planner.settle(&room("training").sim());
    let goal = planner.goal(Vec2::new(-4.0, 2.2));
    let (a, b) = (planner.plan(&start, goal), planner.plan(&start, goal));
    assert!(a.reached(), "the plan reaches the goal");
    assert_eq!(a, b);
}

#[test]
#[ignore = "W5.2"]
fn gives_up_on_a_goal_inside_a_wall() {
    let params = PlannerParams {
        iterations: 5,
        ..PlannerParams::default()
    };
    let planner = Planner::new(params, &ALL);
    let start = planner.settle(&room("training").sim());
    let plan = planner.plan(&start, planner.goal(Vec2::new(0.0, -1.0)));
    assert!(!plan.reached());
    assert_eq!(plan.iterations, 5);
}

#[test]
#[ignore = "W5.2"]
fn keeps_distinct_solutions_quickest_first() {
    let bot = Bot::chain();
    let start = bot.start(&room("training").sim());
    let plan = bot.plan(&start, bot.goal(Vec2::new(-11.0, 6.3)));
    assert!(
        plan.solutions.len() >= 2,
        "{} solutions",
        plan.solutions.len()
    );
    for (i, a) in plan.solutions.iter().enumerate() {
        assert!(
            plan.solutions[i + 1..].iter().all(|b| a.moves != b.moves),
            "the same moves twice: {:?}",
            a.moves
        );
    }
    assert!(plan.solutions.windows(2).all(|w| w[0].ticks <= w[1].ticks));
}

#[test]
#[ignore = "W5.2"]
fn a_plan_never_goes_through_a_hazard() {
    let chunk = common::pit(8.0);
    let planner = planner(&ALL);
    let start = planner.settle(&chunk.sim());
    let goal = planner.goal(Vec2::new(25.0, 2.0));
    let plan = planner.plan(&start, goal);
    let best = plan.quickest().expect("a way across the pit");
    let mut sim = start.clone();
    let run = play_until(&mut sim, &best.tape, best.ticks, |_| false);
    let events: Vec<Event> = run.events.iter().map(|(_, e)| e.clone()).collect();
    assert!(!was_reset(&events), "the plan fell in the water");
}

#[test]
#[ignore = "W5.2"]
fn the_cautious_bot_never_meets_the_dummy() {
    let chunk = room("training");
    let bot = Bot::no_chain();
    let start = bot.start(&chunk.sim());
    assert!(!start.critters.enemies.is_empty(), "the room has a dummy");
    let plan = bot.plan(&start, bot.goal(Vec2::new(16.0, 1.0)));
    let best = plan.quickest().expect("a way past the dummy");
    let mut sim = start.clone();
    let run = play_until(&mut sim, &best.tape, best.ticks, |_| false);
    let events: Vec<Event> = run.events.iter().map(|(_, e)| e.clone()).collect();
    assert!(!met_enemy(&events));
}

#[test]
#[ignore = "W5.2"]
fn enemy_variations_move_critters_a_little() {
    let base = room("training").sim();
    let mut same = base.clone();
    vary_enemies(&mut same, 0, 0.6);
    let positions = |s: &Sim| {
        s.critters
            .enemies
            .iter()
            .map(|e| (e.pos, e.facing))
            .collect::<Vec<_>>()
    };
    assert!(!positions(&base).is_empty());
    assert_eq!(
        positions(&same),
        positions(&base),
        "seed 0 leaves them alone"
    );
    let mut varied = base.clone();
    vary_enemies(&mut varied, 3, 0.6);
    assert_ne!(positions(&varied), positions(&base));
    for (a, b) in varied.critters.enemies.iter().zip(&base.critters.enemies) {
        assert!((a.pos.x - b.pos.x).abs() <= 0.6);
        assert_eq!(a.pos.y, b.pos.y);
    }
}

#[test]
fn the_planner_file_matches_the_built_in_one() {
    let from_file =
        PlannerParams::load(&tarborn_pcg::assets_dir().join("pcg/planner.ron")).unwrap();
    assert_eq!(from_file, PlannerParams::default());
}
