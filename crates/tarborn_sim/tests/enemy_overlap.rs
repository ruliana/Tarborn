//! An out critter is a solid body: Tar can stand on it, it bounces Tar by its
//! foothold gain, and it gets up on time.

use glam::Vec2;
use tarborn_sim::critters::{Condition, Locomotion, Role, RoleBook};
use tarborn_sim::testkit::{Room, Scenario};
use tarborn_sim::{DT, Sim};

fn stander() -> Role {
    let mut role = (*RoleBook::built_in().get("dummy").unwrap().clone()).clone();
    role.name = "stander".into();
    let Locomotion::Walk {
        wall_probe,
        ledge_probe,
        ..
    } = role.locomotion;
    role.locomotion = Locomotion::Walk {
        speed: 0.0,
        wall_probe,
        ledge_probe,
    };
    role
}

fn world(tar_at: Vec2) -> Scenario {
    let mut s = Scenario::new(Room::floor()).tar_at(tar_at);
    s.sim.params.roles.insert(stander());
    s.sim
        .critters
        .spawn(&s.sim.params.roles, "stander", Vec2::ZERO)
        .unwrap();
    s
}

fn first_tick(s: &Scenario, name: &str) -> Option<u64> {
    s.log
        .iter()
        .find(|(_, e)| e.name().0 == name)
        .map(|(t, _)| *t)
}

fn count(s: &Scenario, name: &str) -> usize {
    s.log.iter().filter(|(_, e)| e.name().0 == name).count()
}

fn top(sim: &Sim) -> f32 {
    sim.critters.enemies[0].bounds().1.y
}

#[test]
fn a_critter_gets_up_when_the_pass_out_time_is_over() {
    let mut s = world(Vec2::new(-50.0, 1.0));
    let pass_out = s.sim.critters.enemies[0].role.pass_out;
    s.sim.critters.enemies[0].condition = Condition::Out { left: pass_out };
    let start = s.sim.tick;
    s.run(900);
    let got_up = first_tick(&s, "Critter.GotUp").expect("got up");
    let ticks = got_up - start;
    let expected = (pass_out / DT).round() as u64;
    assert!(
        ticks.abs_diff(expected) <= 1,
        "got up after {ticks} ticks, expected {expected}"
    );
    assert_eq!(count(&s, "Critter.GotUp"), 1);
    assert_eq!(s.sim.critters.enemies[0].condition, Condition::Awake);
}

#[test]
fn tar_can_stand_on_an_out_critter_without_sinking() {
    let mut s = world(Vec2::new(0.0, 0.0));
    s.sim.critters.enemies[0].condition = Condition::Out { left: 5.0 };
    let radius = s.sim.blob.params.radius;
    s.sim.blob = tarborn_sim::Blob::new(
        Vec2::new(0.0, top(&s.sim) + radius + 0.02),
        s.sim.blob.params.clone(),
    );
    s.run(240);
    let y = s.sim.blob.center().y;
    assert!(y > top(&s.sim) + radius * 0.8, "sank to {y}");
    assert!(y < top(&s.sim) + radius * 1.5, "floated to {y}");
    let under = s.sim.critters.foothold_under(s.sim.blob.center(), radius);
    assert!(under.is_some_and(|n| n.y > 0.9), "foothold: {under:?}");
    assert!(
        s.log.is_empty(),
        "standing on it is not an event: {:?}",
        s.log
    );
}

#[test]
fn a_landing_on_it_comes_back_up_with_the_foothold_gain() {
    let mut s = world(Vec2::new(0.0, 6.0));
    s.sim.critters.enemies[0].condition = Condition::Out { left: 5.0 };
    let gain = s.sim.critters.enemies[0].role.foothold.bounce_gain;
    let (mut impact, mut rebound) = (0.0f32, 0.0f32);
    let mut landed = false;
    for _ in 0..240 {
        let before = s.sim.blob.velocity().y;
        s.run(1);
        let after = s.sim.blob.velocity().y;
        if !landed && before < -1.0 && after > 0.0 {
            landed = true;
            impact = -before;
            rebound = after;
        }
    }
    assert!(landed, "never bounced");
    let want = impact * gain;
    assert!(
        (rebound - want).abs() < want * 0.2,
        "impact {impact}, rebound {rebound}, wanted about {want}"
    );
}

#[test]
fn bouncing_on_the_body_again_does_nothing_and_the_clock_runs_on() {
    let mut s = world(Vec2::new(0.0, 6.0));
    let pass_out = s.sim.critters.enemies[0].role.pass_out;
    s.run(300);
    let knocked = first_tick(&s, "Critter.KnockedOut").expect("knocked out by the landing");
    // Keep Tar bouncing on it until it gets up.
    for _ in 0..900 {
        s.run(1);
        if count(&s, "Critter.GotUp") > 0 {
            break;
        }
        if s.sim.blob.center().y < top(&s.sim) + 0.6 && s.sim.blob.velocity().y.abs() < 1.0 {
            s.sim.blob.launch(Vec2::new(0.0, 12.0));
        }
    }
    assert_eq!(count(&s, "Critter.KnockedOut"), 1, "{:?}", s.log);
    assert_eq!(count(&s, "Hit.Landed"), 1);
    let got_up = first_tick(&s, "Critter.GotUp").expect("got up");
    let expected = (pass_out / DT).round() as u64;
    let ticks = got_up - knocked;
    assert!(
        ticks.abs_diff(expected) <= 1,
        "got up {ticks} ticks after the knock-out, expected {expected}"
    );
}
