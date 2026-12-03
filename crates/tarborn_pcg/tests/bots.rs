//! The bots on the proving rooms: the no-chain bot finishes each of them
//! and the chain bot finishes faster, with more flow.

use tarborn_pcg::bots::{Bot, BotParams};
use tarborn_pcg::planner::{PlannerParams, met_enemy};
use tarborn_pcg::tape::play_until;
use tarborn_pcg::verify::{Verifier, exit_goal};
use tarborn_sim::Event;

mod common;
use common::room;

/// Both bots on one proving room, and every claim about them.
fn proves(id: &str) {
    let chunk = room(id);
    let v = Verifier::standard();
    let verdict = v.verify(&chunk);
    let goal = exit_goal(&chunk, v.params.exit_depth).expect("a proving room has an exit");

    let safe = &verdict.safe;
    assert!(
        safe.finished(),
        "{id}: the no-chain bot got within {:.2} m of the exit",
        safe.closest
    );
    let fast = &verdict.fast;
    assert!(
        fast.finished(),
        "{id}: the chain bot got within {:.2} m of the exit",
        fast.closest
    );
    assert!(verdict.proven(&v.params), "{id}");

    // Both tapes replay from the room's own start and leave through the exit.
    for (name, finish) in [("no-chain", safe), ("chain", fast)] {
        let tape = finish
            .tape
            .as_ref()
            .unwrap_or_else(|| panic!("{id}: {name} kept no tape"));
        let ticks = finish.ticks().unwrap() + v.no_chain.planner.params.settle_ticks;
        let mut sim = chunk.sim();
        let run = play_until(&mut sim, tape, ticks + 5, |s| goal.reached(s));
        assert!(
            goal.reached(&sim),
            "{id}: the {name} tape ends {:.2} m from the exit",
            goal.distance(&sim)
        );
        if name == "no-chain" {
            let events: Vec<Event> = run.events.iter().map(|(_, e)| e.clone()).collect();
            assert!(!met_enemy(&events), "{id}: the no-chain bot met an enemy");
        }
    }

    // The chain bot is faster and flows better.
    let (s, f) = (
        safe.measured.as_ref().unwrap(),
        fast.measured.as_ref().unwrap(),
    );
    assert!(
        f.best.ticks < s.best.ticks,
        "{id}: chain {} ticks, no-chain {}",
        f.best.ticks,
        s.best.ticks
    );
    assert!(
        f.flow.speed_kept > s.flow.speed_kept,
        "{id}: speed kept {} (chain) vs {} (no-chain)",
        f.flow.speed_kept,
        s.flow.speed_kept
    );
}

macro_rules! proving {
    ($($name:ident: $room:literal;)*) => {$(
        #[test]
        #[ignore = "W5.5"]
        fn $name() {
            proves($room);
        }
    )*};
}

proving! {
    both_bots_finish_the_training_room: "training";
    both_bots_finish_the_surfaces_room: "surfaces";
    both_bots_finish_the_dressing_room: "dressing";
}

#[test]
fn the_bots_file_matches_the_built_in_one() {
    let from_file = BotParams::load(&tarborn_pcg::assets_dir().join("pcg/bots.ron")).unwrap();
    assert_eq!(from_file, BotParams::default());
    assert!(from_file.no_chain.avoid_enemies && !from_file.chain.avoid_enemies);
    assert_eq!(from_file.no_chain.press_offsets, [0], "no timed rungs");
}

#[test]
fn a_bot_takes_its_press_offsets_from_its_own_spec() {
    let bots = BotParams::default();
    let planner = PlannerParams::default();
    let no = Bot::no_chain_with(&bots, &planner);
    assert_eq!(
        no.planner.params.library.press_offsets,
        bots.no_chain.press_offsets
    );
    let chain = Bot::chain_with(&bots, &planner);
    assert_eq!(
        chain.planner.params.library.press_offsets,
        bots.chain.press_offsets
    );
    assert_eq!(no.name, "no-chain");
    assert_eq!(chain.name, "chain");
}
