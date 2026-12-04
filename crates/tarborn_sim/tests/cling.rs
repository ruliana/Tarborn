//! The slime cling and the kick: touching a wall or ceiling holds Tar for a
//! moment, and a kick is worth more the earlier it comes.

mod common;

use common::{param, v};
use tarborn_sim::TICKS_PER_SECOND;
use tarborn_sim::event::Event;
use tarborn_sim::level::SurfaceKind;
use tarborn_sim::motion::Motion;
use tarborn_sim::moves::{MoveEvent, MoveKind};
use tarborn_sim::testkit::{Room, Scenario, Verb};

fn ticks(seconds: f32) -> u32 {
    (seconds * TICKS_PER_SECOND).round() as u32
}

fn cling_ticks(s: &Scenario) -> Vec<u64> {
    s.log
        .iter()
        .filter_map(|(t, e)| match e {
            Event::Move(m) if m.kind == MoveKind::Cling => Some(*t),
            _ => None,
        })
        .collect()
}

/// Runs until the first Cling event; returns the tick it came on.
fn run_to_cling(s: &mut Scenario) -> u64 {
    for _ in 0..600 {
        if !cling_ticks(s).is_empty() {
            break;
        }
        s.run(1);
    }
    let found = cling_ticks(s);
    assert!(!found.is_empty(), "Tar never clung: {:?}", s.log);
    found[0]
}

/// Tar flies into a wall on its right, pushing against it.
fn at_wall() -> (Scenario, u64) {
    let mut s = Scenario::new(Room::floor().with_wall(3.0, 20.0)).tar_at(v(0.0, 6.0));
    s.push(1.0, 0.0, 100_000);
    let c = run_to_cling(&mut s);
    (s, c)
}

/// Tar jumps into a ceiling overhead.
fn at_ceiling() -> (Scenario, u64) {
    let mut s = Scenario::new(Room::floor().with_ceiling(3.0))
        .tar_at(v(0.0, 1.0))
        .settle();
    s.press(Verb::Expand).run(1);
    let c = run_to_cling(&mut s);
    (s, c)
}

fn kicks(s: &Scenario) -> Vec<MoveEvent> {
    s.moves()
        .into_iter()
        .filter(|m| {
            matches!(
                m.kind,
                MoveKind::WallKick | MoveKind::CeilingKick | MoveKind::ShrinkKick
            )
        })
        .collect()
}

/// Kicks `after` ticks after the cling began, with Shrink held first or not.
fn kick(base: &(Scenario, u64), after: u32, shrink: bool) -> MoveEvent {
    let (mut s, c) = base.clone();
    let at = c + u64::from(after);
    if shrink {
        s.hold(Verb::Shrink, 600).at_tick(at);
    }
    s.press(Verb::Expand).at_tick(at);
    s.run(after + 10);
    let all = kicks(&s);
    assert_eq!(
        all.len(),
        1,
        "a kick {after} ticks in (shrink {shrink}) should be exactly one kick: {:?}",
        s.log
    );
    all[0]
}

fn strength(m: &MoveEvent) -> f32 {
    m.launch.velocity.length()
}

fn steepness(m: &MoveEvent) -> f32 {
    m.launch.velocity.y.abs().atan2(m.launch.velocity.x.abs())
}

#[test]
fn touching_a_wall_makes_a_cling_and_tar_slides_down_it() {
    let hold = param("cling.ron", "hold_time");
    let (mut s, c) = at_wall();
    let start = s.sim.blob.center();
    s.run(ticks(hold) - 4);
    let held = s.sim.blob.center();
    assert!(
        (held.y - start.y).abs() < 0.1 && s.sim.motion == Motion::Clinging,
        "should hold still at first: {start} then {held} ({:?})",
        s.sim.motion
    );
    s.run(ticks(0.25) + 4);
    let slid = s.sim.blob.center();
    assert!(
        slid.y < start.y - 0.1,
        "should slide after the hold: {start} then {slid}"
    );
    assert!(slid.x > 2.3, "should stay on the wall, at {slid}");
    assert_eq!(s.sim.motion, Motion::Clinging);
    assert_eq!(cling_ticks(&s), [c], "one Cling event only");
}

#[test]
fn a_ceiling_holds_then_sags_and_drops_at_its_time() {
    let hold = param("cling.ron", "hold_time");
    let droop = param("cling.ron", "droop_time");
    let (mut s, _) = at_ceiling();
    // The soft body squashes against the ceiling for a moment first.
    s.run(ticks(0.1));
    let start = s.sim.blob.center();
    s.run(ticks(hold) - ticks(0.1) - 4);
    assert!(
        (s.sim.blob.center().y - start.y).abs() < 0.1 && s.sim.motion == Motion::Clinging,
        "the ceiling should hold at first ({:?})",
        s.sim.motion
    );
    s.run(4 + ticks(droop / 2.0));
    assert_eq!(s.sim.motion, Motion::Clinging, "still hanging mid-sag");
    assert!(
        s.sim.blob.center().y < start.y - 0.02,
        "it should sag: {start} then {}",
        s.sim.blob.center()
    );
    s.run(ticks(droop / 2.0) + ticks(0.15));
    assert_ne!(s.sim.motion, Motion::Clinging, "it should have dropped");
    assert!(s.sim.blob.velocity().y < 0.0, "Tar should be falling");
}

#[test]
fn input_along_a_wall_or_ceiling_never_moves_tar_along_it() {
    // Same run with and without the stick: the cling holds Tar the same.
    let (mut s, _) = at_wall();
    let (mut quiet, _) = at_wall();
    quiet.release_stick();
    s.push(1.0, 1.0, 100_000).run(ticks(0.25));
    quiet.push(1.0, 0.0, 100_000).run(ticks(0.25));
    assert!(
        (s.sim.blob.center().y - quiet.sim.blob.center().y).abs() < 0.01,
        "up must not climb: {} vs {}",
        s.sim.blob.center(),
        quiet.sim.blob.center()
    );
    let (mut s, _) = at_ceiling();
    let (mut quiet, _) = at_ceiling();
    s.push(1.0, 0.0, 100_000).run(ticks(0.25));
    quiet.push(0.0, 0.0, 100_000).run(ticks(0.25));
    assert!(
        (s.sim.blob.center().x - quiet.sim.blob.center().x).abs() < 0.01,
        "sideways must not crawl: {} vs {}",
        s.sim.blob.center(),
        quiet.sim.blob.center()
    );
}

#[test]
fn an_earlier_kick_is_stronger_and_steeper() {
    let hold = param("cling.ron", "hold_time");
    let wall = at_wall();
    let instant = kick(&wall, 1, false);
    let mid = kick(&wall, ticks(hold * 0.6), false);
    let slide = kick(&wall, ticks(hold) + 6, false);
    assert!(
        strength(&instant) > strength(&mid) && strength(&mid) > strength(&slide),
        "strengths {} {} {}",
        strength(&instant),
        strength(&mid),
        strength(&slide)
    );
    assert!(
        steepness(&instant) > steepness(&mid) && steepness(&mid) > steepness(&slide),
        "angles {} {} {}",
        steepness(&instant),
        steepness(&mid),
        steepness(&slide)
    );
}

fn five_rungs(base: &(Scenario, u64), plain: MoveKind) {
    let hold = param("cling.ron", "hold_time");
    let late = ticks(hold * 0.8);
    let slide = kick(base, ticks(hold) + 6, false);
    let late_kick = kick(base, late, false);
    let late_shrink = kick(base, late, true);
    let instant = kick(base, 1, false);
    let instant_shrink = kick(base, 1, true);
    for m in [&slide, &late_kick, &instant] {
        assert_eq!(m.kind, plain);
    }
    for m in [&late_shrink, &instant_shrink] {
        assert_eq!(m.kind, MoveKind::ShrinkKick);
    }
    let order = [
        strength(&slide),
        strength(&late_kick),
        strength(&late_shrink),
        strength(&instant),
        strength(&instant_shrink),
    ];
    assert!(
        order.windows(2).all(|p| p[0] < p[1]),
        "slide < late < late shrink < instant < instant shrink, got {order:?}"
    );
}

#[test]
fn the_five_rungs_are_ordered_on_a_wall() {
    five_rungs(&at_wall(), MoveKind::WallKick);
}

#[test]
fn the_five_rungs_are_ordered_on_a_ceiling() {
    let mut base = at_ceiling();
    base.0.push(1.0, 0.0, 100_000);
    five_rungs(&base, MoveKind::CeilingKick);
}

#[test]
fn a_kick_off_a_ceiling_goes_down_and_out() {
    for side in [1.0, -1.0] {
        let mut base = at_ceiling();
        base.0.push(side, 0.0, 100_000);
        let m = kick(&base, 1, false);
        assert!(m.launch.velocity.y < 0.0, "down: {}", m.launch.velocity);
        assert!(
            m.launch.velocity.x * side > 0.0,
            "out toward {side}: {}",
            m.launch.velocity
        );
    }
}

#[test]
fn a_surface_that_does_not_cling_gives_no_cling() {
    // Control: the same wall made of plain stuff does cling.
    let mut plain = Scenario::new(Room::floor().with_wall(3.0, 20.0)).tar_at(v(0.0, 6.0));
    plain.push(1.0, 0.0, 100_000);
    run_to_cling(&mut plain);

    let mut room = Room::floor().with_wall(3.0, 20.0);
    for solid in &mut room.level.solids {
        if solid.vertices.iter().any(|p| (p.x - 3.0).abs() < 1e-3) {
            solid.surface = SurfaceKind::Slippery;
        }
    }
    let mut s = Scenario::new(room).tar_at(v(0.0, 6.0));
    s.push(1.0, 0.0, 100_000).run(ticks(1.0));
    assert!(cling_ticks(&s).is_empty(), "{:?}", s.log);
    assert_ne!(s.sim.motion, Motion::Clinging);
}

/// The cushion material holds a little (`cling_gain` 0.3 in
/// `materials.ron`), so a cushion wall clings where oil does not.
#[test]
fn a_cushion_wall_clings_because_its_material_does() {
    let mut room = Room::floor().with_wall(3.0, 20.0);
    for solid in &mut room.level.solids {
        if solid.vertices.iter().any(|p| (p.x - 3.0).abs() < 1e-3) {
            solid.surface = SurfaceKind::Bouncy;
        }
    }
    let mut s = Scenario::new(room).tar_at(v(0.0, 6.0));
    s.push(1.0, 0.0, 100_000);
    run_to_cling(&mut s);
    assert_eq!(s.sim.motion, Motion::Clinging);
}

#[test]
fn no_kick_is_available_once_tar_has_left_the_surface() {
    let hold = param("cling.ron", "hold_time");
    let (mut s, c) = at_wall();
    s.press(Verb::Expand).at_tick(c + 1);
    s.run(10);
    assert_eq!(kicks(&s).len(), 1, "{:?}", s.log);
    s.press(Verb::Expand);
    s.run(10);
    assert_eq!(kicks(&s).len(), 1, "a second kick in the air: {:?}", s.log);

    // The slide never lets go: Tar is still on the wall long after the
    // hold, and leaves it only at the floor, where Expand is a jump.
    let (mut s, _) = at_wall();
    s.run(ticks(hold) + 240);
    assert_eq!(s.sim.motion, Motion::Clinging, "let go of a wall mid-slide");
    s.run(1200);
    assert!(s.sim.blob.center().y < 1.0, "never reached the floor");
    s.release_stick().run(60);
    assert!(s.grounded());
    s.press(Verb::Expand).run(6);
    assert!(kicks(&s).is_empty(), "kick off the floor: {:?}", s.log);
}
