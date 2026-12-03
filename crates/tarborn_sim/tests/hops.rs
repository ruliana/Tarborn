//! Hop, jump and high jump: the ground vocabulary of shrink and expand.

mod common;

use common::{param, v, vx};
use tarborn_sim::moves::MoveKind;
use tarborn_sim::testkit::{Room, Scenario, Verb};

fn on_the_floor() -> Scenario {
    Scenario::new(Room::floor()).tar_at(v(0.0, 3.0)).settle()
}

fn kinds(s: &Scenario) -> Vec<MoveKind> {
    s.moves().iter().map(|m| m.kind).collect()
}

/// Taps Shrink (down one tick, up the next) once Tar is on the ground, and
/// returns the horizontal speed the hop gave Tar: the speed it had going in
/// plus what the hop launched with.
fn tap(s: &mut Scenario) -> f32 {
    for _ in 0..300 {
        if s.grounded() {
            break;
        }
        s.run(1);
    }
    s.hold(Verb::Shrink, 1).run(1);
    let before = vx(s);
    s.run(1);
    let hops: Vec<_> = s
        .moves()
        .into_iter()
        .filter(|m| m.kind == MoveKind::Hop)
        .collect();
    let launch = hops.last().expect("the tap should have hopped");
    before + launch.launch.velocity.x
}

fn chain(stick: f32, hops: usize) -> (Scenario, Vec<f32>) {
    let mut s = on_the_floor();
    s.push(stick, 0.0, 100_000);
    let speeds = (0..hops).map(|_| tap(&mut s)).collect();
    (s, speeds)
}

fn jump_top(shrunk_for: Option<u32>) -> (Scenario, f32) {
    let mut s = on_the_floor();
    match shrunk_for {
        None => {
            s.press(Verb::Expand).run(1);
        }
        Some(ticks) => {
            s.hold(Verb::Shrink, ticks + 30);
            let at = s.sim.tick + 1 + u64::from(ticks);
            s.press(Verb::Expand).at_tick(at);
            s.run(ticks + 1);
        }
    }
    s.run(400);
    let top = s.peak_height();
    (s, top)
}

#[test]
fn shrink_then_release_hops_less_than_a_jump() {
    let mut s = on_the_floor();
    s.hold(Verb::Shrink, 1).run(300);
    assert_eq!(kinds(&s), [MoveKind::Hop], "{:?}", s.log);
    let (_, jump) = jump_top(None);
    let hop = s.peak_height();
    assert!(hop > 0.1, "a hop should leave the ground: {hop}");
    assert!(hop < jump * 0.6, "hop {hop} against jump {jump}");
}

#[test]
fn each_hop_adds_speed_until_the_limit_and_never_passes_it() {
    let limit = param("moves.ron", "hop.limit");
    let (_, speeds) = chain(1.0, 10);
    assert!(
        speeds.iter().all(|&s| s <= limit + 0.01),
        "a hop passed the limit {limit}: {speeds:?}"
    );
    assert!(speeds[0] > 1.0, "the first hop moves Tar: {speeds:?}");
    let reached = speeds
        .iter()
        .position(|&s| s >= limit - 0.05)
        .unwrap_or_else(|| panic!("never reached the limit {limit}: {speeds:?}"));
    for i in 1..=reached {
        assert!(
            speeds[i] > speeds[i - 1] + 0.1,
            "hop {i} added nothing before the limit: {speeds:?}"
        );
    }
    assert!(
        speeds[reached..].iter().all(|&s| s >= limit - 0.05),
        "speed fell back once at the limit: {speeds:?}"
    );
}

#[test]
fn a_hop_after_a_pause_starts_again_from_the_base_gain() {
    let window = param("moves.ron", "hop.chain_window");
    let (mut s, speeds) = chain(1.0, 5);
    assert!(speeds[4] > speeds[0] + 1.0, "no chain to break: {speeds:?}");
    s.release_stick();
    let wait = ((window + 1.0) * tarborn_sim::TICKS_PER_SECOND) as u32;
    s.run(wait);
    s.push(1.0, 0.0, 100_000);
    let again = tap(&mut s);
    assert!(
        (again - speeds[0]).abs() < 0.3,
        "after a pause the first hop was {} and the new one {again}",
        speeds[0]
    );
}

#[test]
fn hopping_against_the_facing_direction_loses_the_gain() {
    let (mut s, speeds) = chain(1.0, 5);
    assert!(speeds[4] > speeds[0] + 1.0, "no chain to lose: {speeds:?}");
    s.push(-1.0, 0.0, 100_000);
    let turned = tap(&mut s);
    assert!(turned < 0.0, "the hop should go the new way: {turned}");
    assert!(
        turned.abs() <= speeds[0] + 0.5,
        "turning kept the gain: {} then {}",
        speeds[4],
        turned.abs()
    );
}

#[test]
fn shrink_then_expand_jumps_higher_than_expand_alone() {
    let (_, plain) = jump_top(None);
    let (s, high) = jump_top(Some(12));
    assert!(kinds(&s).contains(&MoveKind::HighJump), "{:?}", s.log);
    assert!(high > plain + 0.2, "high jump {high} against jump {plain}");
}

#[test]
fn holding_shrink_longer_never_lowers_the_high_jump_and_it_stops_at_a_cap() {
    let tops: Vec<f32> = [12, 36, 72, 144, 300]
        .iter()
        .map(|&t| jump_top(Some(t)).1)
        .collect();
    for pair in tops.windows(2) {
        assert!(
            pair[1] >= pair[0] - 0.02,
            "a longer hold lowered it: {tops:?}"
        );
    }
    assert!(
        tops[4] > tops[0] + 0.2,
        "holding longer gained nothing: {tops:?}"
    );
    assert!(
        (tops[4] - tops[3]).abs() < 0.05,
        "the high jump has no cap: {tops:?}"
    );
}
