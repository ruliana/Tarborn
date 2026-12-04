//! The landing ladder: what a press near the floor is worth, by how close
//! to contact it came. Timing is exact, in ticks from contact.

mod common;

use common::{Landing, param};
use tarborn_sim::moves::MoveKind;

const DROPS: [f32; 3] = [1.5, 3.0, 6.0];

fn kinds(s: &tarborn_sim::testkit::Scenario) -> Vec<MoveKind> {
    s.moves().iter().map(|m| m.kind).collect()
}

fn order_holds(landing: Landing) {
    let (_, held) = landing.clone().held().plain();
    let (timed, timed_top) = landing.press_at(0);
    let (shrink_timed, shrink_top) = landing.clone().shrunk().press_at(0);
    assert_eq!(kinds(&timed), [MoveKind::TimedBounce], "{:?}", timed.log);
    assert_eq!(
        kinds(&shrink_timed),
        [MoveKind::ShrinkBounce],
        "{:?}",
        shrink_timed.log
    );
    assert!(
        held < timed_top,
        "drop {}: held expand tops at {held}, a timed expand at {timed_top}",
        landing.drop
    );
    assert!(
        timed_top < shrink_top,
        "drop {}: a timed expand tops at {timed_top}, a timed shrink-expand at {shrink_top}",
        landing.drop
    );
}

#[test]
fn held_expand_lands_lower_than_timed_which_lands_lower_than_timed_shrink_expand() {
    for drop in DROPS {
        order_holds(Landing::floor(drop));
    }
}

#[test]
fn the_same_order_holds_on_a_slope() {
    for drop in DROPS {
        order_holds(Landing::slope(drop));
    }
}

#[test]
fn sweeping_the_press_height_never_decreases_as_the_offset_nears_contact() {
    let landing = Landing::floor(3.0);
    let tops: Vec<(i32, f32)> = (-12..=12).map(|o| (o, landing.press_at(o).1)).collect();
    let slack = 0.08;
    for pair in tops.windows(2) {
        let ((a, ha), (b, hb)) = (pair[0], pair[1]);
        if b <= 0 {
            assert!(
                hb >= ha - slack,
                "offset {a} tops at {ha} but {b}, nearer contact, at {hb}"
            );
        } else {
            assert!(
                hb <= ha + slack,
                "offset {a} tops at {ha} but {b}, further from contact, at {hb}"
            );
        }
    }
    let at_contact = tops[12].1;
    assert!(
        at_contact > tops[0].1 + 0.5 && at_contact > tops[24].1 + 0.5,
        "a perfect press must beat a 12-tick miss either side: {tops:?}"
    );
}

#[test]
fn a_missed_press_bounces_no_lower_than_a_plain_landing() {
    let landing = Landing::floor(3.0);
    let (_, plain) = landing.plain();
    for offset in [-12, 12] {
        let (s, top) = landing.press_at(offset);
        assert!(
            top >= plain - 0.02,
            "a press at {offset} tops at {top}, below a plain landing's {plain}"
        );
        let rung = s.rung_of(MoveKind::Jump);
        assert!(rung.is_some(), "a miss is a plain jump: {:?}", s.log);
        assert_eq!(
            rung.unwrap().index,
            0,
            "offset {offset} is outside every window"
        );
    }
}

#[test]
fn rungs_follow_the_timing_windows_in_the_file() {
    let landing = Landing::floor(3.0);
    let tick = 1.0 / tarborn_sim::TICKS_PER_SECOND;
    let best = param("skill_ladders.ron", "landing.rungs.0.max_offset");
    let wide = param("skill_ladders.ron", "landing.rungs.1.max_offset");
    let in_best = (best / tick).floor() as i32;
    let beyond_best = in_best + 2;
    assert!(
        (beyond_best as f32) * tick <= wide,
        "the shipped windows leave no tick between the rungs"
    );
    for offset in [-in_best, 0, in_best] {
        let (s, _) = landing.press_at(offset);
        let rung = s.rung_of(MoveKind::TimedBounce);
        assert!(rung.is_some(), "offset {offset}: {:?}", s.log);
        let rung = rung.unwrap();
        assert_eq!(rung.index, rung.of, "offset {offset} is in the best window");
    }
    for offset in [-beyond_best, beyond_best] {
        let (s, _) = landing.press_at(offset);
        let rung = s.rung_of(MoveKind::TimedBounce);
        assert!(rung.is_some(), "offset {offset}: {:?}", s.log);
        assert_eq!(
            rung.unwrap().index,
            1,
            "offset {offset} is only in the wide window"
        );
    }
}

#[test]
fn pinball_gains_speed_on_every_bounce_up_to_terminal_speed() {
    let gain = param("moves.ron", "pinball.gain");
    assert!(gain > 0.0);
    let mut s = Landing::floor(3.0).held().scenario();
    let rest = s.sim.blob.params.radius;
    let terminal = s.sim.blob.terminal_speed();
    let mut apexes: Vec<f32> = Vec::new();
    let mut last_vy = 0.0;
    for _ in 0..3000 {
        s.run(1);
        assert!(s.sim.blob.velocity().length() <= terminal + 1e-3);
        let vy = s.sim.blob.velocity().y;
        if last_vy > 0.0 && vy <= 0.0 {
            apexes.push(s.sim.blob.center().y - rest);
        }
        last_vy = vy;
        if apexes.len() >= 5 {
            break;
        }
    }
    assert!(apexes.len() >= 5, "Tar stopped bouncing: {apexes:?}");
    // The first bounce already beats the plain jump, and each one beats the
    // last until the terminal speed holds it.
    let plain = param("moves.ron", "jump_speed").powi(2) / (2.0 * -s.sim.blob.params.gravity.y);
    assert!(apexes[0] > plain, "pinball under a plain jump: {apexes:?}");
    assert!(
        apexes.windows(2).all(|w| w[1] > w[0] * 1.05),
        "bounces never escalated: {apexes:?}"
    );
    assert!(
        s.moves()
            .iter()
            .filter(|m| m.kind == MoveKind::PinballBounce)
            .count()
            >= 5,
        "each bounce should be a PinballBounce: {:?}",
        s.log
    );
}
