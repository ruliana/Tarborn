//! Shared helpers for the W1 movement tests. Not every test file uses all
//! of them.
#![allow(dead_code)]

use std::path::PathBuf;

use glam::Vec2;
use tarborn_sim::testkit::{Room, Scenario, Verb};

pub fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// A number from a parameter file, by dotted path (`hop.limit`). Read
/// untyped, so a test names the key it needs and fails with that name when
/// the file lacks it.
pub fn param(file: &str, path: &str) -> f32 {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tarborn/assets");
    let text = std::fs::read_to_string(dir.join(file)).unwrap();
    let mut value: ron::Value = ron::from_str(&text).unwrap();
    for key in path.split('.') {
        let found = match &value {
            ron::Value::Map(map) => map.get(&ron::Value::String(key.to_string())).cloned(),
            ron::Value::Seq(items) => key
                .parse::<usize>()
                .ok()
                .and_then(|i| items.get(i))
                .cloned(),
            _ => None,
        };
        assert!(found.is_some(), "{file} must define `{path}` (no `{key}`)");
        value = found.unwrap();
    }
    let ron::Value::Number(n) = value else {
        panic!("{file}: `{path}` is not a number: {value:?}");
    };
    n.into_f64() as f32
}

/// Where Tar and the world start for a landing test.
#[derive(Clone)]
pub struct Landing {
    pub room: Room,
    pub start: Vec2,
    pub drop: f32,
    /// Shrink is held from the first tick of the fall.
    pub shrink: bool,
    /// Expand is held from the first tick of the fall (pinball).
    pub held: bool,
}

impl Landing {
    pub fn floor(drop: f32) -> Self {
        Self {
            room: Room::floor(),
            start: v(0.0, 3.0),
            drop,
            shrink: false,
            held: false,
        }
    }

    /// A gentle slope (about 8.5 degrees) with Tar resting on it.
    pub fn slope(drop: f32) -> Self {
        Self {
            room: Room::floor().with_slope(v(-10.0, 0.0), 20.0, 3.0),
            start: v(0.0, 2.5),
            drop,
            shrink: false,
            held: false,
        }
    }

    pub fn shrunk(mut self) -> Self {
        self.shrink = true;
        self
    }

    pub fn held(mut self) -> Self {
        self.held = true;
        self
    }

    pub fn scenario(&self) -> Scenario {
        let mut s = Scenario::new(self.room.clone())
            .tar_at(self.start)
            .settle()
            .drop_from(self.drop);
        if self.shrink {
            s.hold(Verb::Shrink, 900);
        }
        if self.held {
            // Not at once: a press just after a teleport would still count
            // as a jump off the floor Tar was last on (coyote time).
            let from = s.sim.tick + 20;
            s.hold(Verb::Expand, 5000).at_tick(from);
        }
        s
    }

    /// The tick Tar lands on, with nothing but the standing inputs.
    pub fn contact(&self) -> u64 {
        let mut s = self.scenario();
        for _ in 0..600 {
            if s.contact_tick().is_some() {
                break;
            }
            s.run(1);
        }
        s.contact_tick().expect("Tar never landed")
    }

    /// Lands with an Expand press `offset` ticks from contact (negative is
    /// early) and runs on to the top of the bounce; returns the scenario and
    /// that top, as the height of Tar's centre.
    pub fn press_at(&self, offset: i32) -> (Scenario, f32) {
        let at = self.contact().saturating_add_signed(i64::from(offset));
        let mut s = self.scenario();
        s.press(Verb::Expand).at_tick(at);
        let top = top_of_first_bounce(&mut s);
        (s, top)
    }

    /// Lands with no press at all (or only the standing inputs).
    pub fn plain(&self) -> (Scenario, f32) {
        let mut s = self.scenario();
        let top = top_of_first_bounce(&mut s);
        (s, top)
    }
}

/// Runs to the first landing, then on to where the bounce peaks: the
/// centre has risen well above its lowest and fallen 0.3 m from its highest.
/// A landing with no bounce just runs out. Returns that highest centre
/// height.
pub fn top_of_first_bounce(s: &mut Scenario) -> f32 {
    for _ in 0..600 {
        if s.contact_tick().is_some() {
            break;
        }
        s.run(1);
    }
    assert!(s.contact_tick().is_some(), "Tar never landed");
    let mut top = s.sim.blob.center().y;
    let mut low = top;
    for _ in 0..900 {
        s.run(1);
        let y = s.sim.blob.center().y;
        top = top.max(y);
        low = low.min(y);
        if top - low > 0.6 && y < top - 0.3 {
            break;
        }
    }
    top
}

/// Tar's horizontal speed now.
pub fn vx(s: &Scenario) -> f32 {
    s.sim.blob.velocity().x
}
