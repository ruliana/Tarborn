//! Tapes: levels in, press and release edges out, a runner that records what
//! the simulation said, and a stable text form.

use glam::Vec2;
use tarborn_pcg::tape::{Buttons, Tape, intent, play, play_until};
use tarborn_pcg::verify::delayed;
use tarborn_sim::{Level, Sim, Solid};

fn floor() -> Sim {
    let v = Vec2::new;
    let level = Level {
        solids: vec![Solid::rect(v(-100.0, -2.0), v(100.0, 0.0))],
        ..Level::default()
    };
    Sim::new(level, v(0.0, 1.0))
}

fn rest() -> Sim {
    let mut sim = floor();
    play(&mut sim, &Tape::new(), 120);
    sim
}

#[test]
#[ignore = "W5.1"]
fn a_button_is_pressed_on_the_tick_it_goes_down_and_released_on_the_tick_it_comes_up() {
    let tape = Tape::new()
        .at(5, Buttons::NONE.with_shrink())
        .at(9, Buttons::NONE);
    assert!(!tape.intent(4).shrink.held);
    let down = tape.intent(5).shrink;
    assert!(down.held && down.pressed && !down.released, "{down:?}");
    let held = tape.intent(6).shrink;
    assert!(held.held && !held.pressed && !held.released, "{held:?}");
    let up = tape.intent(9).shrink;
    assert!(!up.held && !up.pressed && up.released, "{up:?}");
    let after = tape.intent(10).shrink;
    assert!(!after.held && !after.released, "{after:?}");
}

#[test]
#[ignore = "W5.1"]
fn the_two_buttons_are_independent() {
    let tape = Tape::new().at(2, Buttons::NONE.with_expand());
    let i = tape.intent(2);
    assert!(i.expand.pressed && i.expand.held);
    assert!(!i.shrink.held && !i.shrink.pressed);
}

#[test]
#[ignore = "W5.1"]
fn the_stick_is_clamped_to_length_one() {
    let tape = Tape::new().at(0, Buttons::stick(Vec2::new(3.0, 0.0)));
    assert_eq!(tape.intent(0).stick, Vec2::new(1.0, 0.0));
}

#[test]
#[ignore = "W5.1"]
fn a_tape_that_carries_on_does_not_press_what_was_already_down() {
    let held = Buttons::NONE.with_expand();
    let tape = Tape::new().at(0, held);
    assert!(tape.intent(0).expand.pressed);
    assert!(!tape.intent_after(0, held).expand.pressed);
    assert!(tape.intent_after(0, held).expand.held);
    assert_eq!(
        intent(held, Buttons::NONE),
        tape.intent(0),
        "intent() is what the tape uses"
    );
}

#[test]
#[ignore = "W5.1"]
fn a_tape_round_trips_through_ron() {
    let tape = Tape::new()
        .at(0, Buttons::stick(Vec2::X))
        .at(30, Buttons::stick(Vec2::X).with_expand())
        .at(36, Buttons::stick(Vec2::new(1.0, -0.5)).with_shrink());
    let text = tape.to_ron();
    assert!(!text.is_empty());
    assert_eq!(Tape::from_ron(&text).unwrap(), tape);
}

#[test]
#[ignore = "W5.1"]
fn a_tape_with_changes_out_of_order_is_refused() {
    let tape = Tape::new()
        .at(10, Buttons::NONE.with_expand())
        .at(20, Buttons::NONE);
    let text = tape.to_ron();
    let swapped = text.replacen("tick: 10", "tick: 30", 1);
    assert_ne!(swapped, text, "the test edits a tick it can find");
    assert!(Tape::from_ron(&swapped).is_err());
    assert!(Tape::from_ron("not a tape").is_err());
}

#[test]
#[ignore = "W5.1"]
fn playing_records_a_sample_per_tick_and_the_moves_by_name() {
    let mut sim = rest();
    let tape = Tape::new()
        .at(0, Buttons::NONE.with_expand())
        .at(6, Buttons::NONE);
    let start_y = sim.blob.center().y;
    let run = play(&mut sim, &tape, 90);
    assert_eq!(run.ticks, 90);
    assert_eq!(run.samples.len(), 90, "one sample per tick");
    assert!(run.samples.windows(2).all(|w| w[0].tick + 1 == w[1].tick));
    let names: Vec<String> = run.moves().iter().map(|n| n.0.clone()).collect();
    assert_eq!(names, ["Move.Jump"]);
    let peak = run
        .samples
        .iter()
        .map(|s| s.position.y)
        .fold(f32::MIN, f32::max);
    assert!(
        peak > start_y + 1.0,
        "the jump lifted Tar: {peak} from {start_y}"
    );
}

#[test]
#[ignore = "W5.1"]
fn playing_stops_early_when_done_says_so() {
    let mut sim = rest();
    let tape = Tape::new().at(0, Buttons::stick(Vec2::X));
    let x0 = sim.blob.center().x;
    let run = play_until(&mut sim, &tape, 600, |s| s.blob.center().x > x0 + 3.0);
    assert!(run.ticks > 0 && run.ticks < 600, "{} ticks", run.ticks);
    assert_eq!(run.samples.len() as u64, run.ticks);
}

#[test]
#[ignore = "W5.1"]
fn the_same_tape_plays_the_same_way_twice() {
    let tape = Tape::new()
        .at(0, Buttons::stick(Vec2::X))
        .at(20, Buttons::stick(Vec2::X).with_expand())
        .at(26, Buttons::stick(Vec2::X));
    let a = play(&mut rest(), &tape, 200);
    let b = play(&mut rest(), &tape, 200);
    assert!(!a.samples.is_empty());
    assert_eq!(a, b);
}

#[test]
#[ignore = "W5.1"]
fn a_delayed_tape_idles_first_then_plays_the_same() {
    let tape = Tape::new()
        .at(0, Buttons::stick(Vec2::X))
        .at(20, Buttons::stick(Vec2::X).with_expand())
        .at(26, Buttons::stick(Vec2::X));
    let late = delayed(&tape, 15);
    assert_eq!(late.changes.len(), tape.changes.len());
    assert!(
        late.changes
            .iter()
            .zip(&tape.changes)
            .all(|(l, t)| l.tick == t.tick + 15)
    );
    // Idling at rest changes next to nothing (the soft body wobbles a hair),
    // so the end state is the same to within a centimetre.
    let mut a = rest();
    let mut b = rest();
    play(&mut a, &tape, 120);
    play(&mut b, &late, 135);
    let off = a.blob.center().distance(b.blob.center());
    assert!(off < 0.01, "ends {off} m apart");
}
