//! Stick-driven rolling has a speed cap, below the slowest bounce.

mod common;

use common::{param, v};
use tarborn_sim::testkit::{Room, Scenario};

#[test]
fn full_stick_for_ten_seconds_on_flat_ground_never_exceeds_the_cap() {
    let cap = param("moves.ron", "steer.roll_cap");
    let mut s = Scenario::new(Room::floor()).tar_at(v(0.0, 3.0)).settle();
    s.push(1.0, 0.0, 1200);
    let mut fastest = 0.0_f32;
    for _ in 0..1200 {
        s.run(1);
        fastest = fastest.max(s.sim.blob.velocity().x.abs());
    }
    assert!(fastest <= cap + 0.05, "reached {fastest}, cap {cap}");
    assert!(fastest > cap * 0.9, "Tar should reach the cap: {fastest}");
}

#[test]
fn down_a_slope_the_stick_adds_no_more_than_the_cap() {
    // Gravity may carry Tar past the cap (the default, to confirm with
    // Ronie); the stick's own share may not. Horizontal speed, which is
    // what the stick steers.
    let cap = param("moves.ron", "steer.roll_cap");
    let slope = Room::floor().with_slope(v(0.0, 0.0), 12.0, 12.0);
    let fastest = |stick: f32| {
        let mut s = Scenario::new(slope.clone()).tar_at(v(6.0, 7.0));
        s.push(stick, 0.0, 240);
        let mut fastest = 0.0_f32;
        for _ in 0..240 {
            s.run(1);
            fastest = fastest.max(s.sim.blob.velocity().x.abs());
        }
        fastest
    };
    let by_gravity = fastest(0.0);
    let with_stick = fastest(-1.0);
    assert!(
        with_stick <= by_gravity + cap + 0.5,
        "gravity alone {by_gravity}, with the stick {with_stick}, cap {cap}"
    );
    assert!(
        by_gravity > 0.0 && with_stick > 0.0,
        "Tar should roll down the slope"
    );
}
