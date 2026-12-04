//! What the simulation's events mean to everything that reacts to them.
//!
//! Sounds, camera shake and the player's drum hits all react to the same
//! moments. This is the one place an [`Event`] becomes a named moment with
//! its numbers; each listener says in its own tuning file what it does for
//! each name (`sfx.ron` `moments`, `camera.ron` `trauma.moments`,
//! `music.ron` `moves`).

use bevy::prelude::Vec2;
use serde::Deserialize;
use tarborn_sim::critters::CritterEvent;
use tarborn_sim::motion::MotionEvent;
use tarborn_sim::{Event, Sim};

/// One thing that happened, by name. The name is `Event::name()` for
/// anything the simulation announced (`Move.Jump`), or the game's own word
/// for what only the game knows (`death`).
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub name: String,
    /// Where it happened, metres, when it happened somewhere in particular.
    pub at: Option<Vec2>,
    /// 0..1 charge, such as a launch's.
    pub power: f32,
    /// Metres per second, when the event says (a launch's speed).
    pub speed: Option<f32>,
    pub damage: f32,
}

impl Moment {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            at: None,
            power: 0.0,
            speed: None,
            damage: 0.0,
        }
    }

    #[cfg(test)]
    pub fn at(self, at: Vec2) -> Self {
        Self {
            at: Some(at),
            ..self
        }
    }
}

/// The moment an event is: named by `Event::name()`. A move carries its
/// launch speed, and its rung as `power` (0 for a miss, 1 for the best rung
/// of its ladder), so a listener can make a better timed move stronger. A
/// critter's event carries where the critter was. Events a listener has no
/// row for are simply silent there.
pub fn moment(event: &Event, _sim: &Sim) -> Moment {
    let named = Moment::new(&event.name().0);
    match event {
        Event::Move(m) => Moment {
            speed: Some(m.launch.velocity.length()),
            power: if m.rung.of == 0 {
                0.0
            } else {
                m.rung.index as f32 / m.rung.of as f32
            },
            ..named
        },
        Event::Motion(MotionEvent::Landed { speed }) => Moment {
            speed: Some(*speed),
            ..named
        },
        Event::Critter(
            CritterEvent::KnockedOut { at, .. }
            | CritterEvent::GotUp { at, .. }
            | CritterEvent::Died { at, .. },
        ) => Moment {
            at: Some(*at),
            ..named
        },
        _ => named,
    }
}

/// How strong a moment is, as a listener reads it: `base`, plus so much per
/// unit of charge, speed and damage.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Amount {
    pub base: f32,
    pub per_power: f32,
    pub per_speed: f32,
    pub per_damage: f32,
}

impl Amount {
    /// `speed` stands in when the moment doesn't report one (a bounce: the
    /// listener knows how fast the blob was going).
    pub fn of(&self, moment: &Moment, speed: f32) -> f32 {
        self.base
            + self.per_power * moment.power
            + self.per_speed * moment.speed.unwrap_or(speed)
            + self.per_damage * moment.damage
    }
}

/// One event of every kind, for tests that must cover the whole vocabulary.
#[cfg(test)]
pub mod samples {
    use bevy::prelude::Vec2;
    use tarborn_sim::Event;
    use tarborn_sim::critters::CritterEvent;
    use tarborn_sim::motion::MotionEvent;
    use tarborn_sim::fuel::FuelEvent;
    use tarborn_sim::hazard::Hazard;
    use tarborn_sim::hit::HitEvent;
    use tarborn_sim::ladder::Rung;
    use tarborn_sim::moves::{Launch, MoveEvent, MoveKind};
    use tarborn_sim::props::WorldEvent;

    /// Every move there is. `position` is exhaustive, so a new move makes
    /// this list fail to compile until it is added.
    pub const KINDS: [MoveKind; 13] = [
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

    pub fn position(kind: MoveKind) -> usize {
        match kind {
            MoveKind::Roll => 0,
            MoveKind::Hop => 1,
            MoveKind::Jump => 2,
            MoveKind::HighJump => 3,
            MoveKind::PinballBounce => 4,
            MoveKind::TimedBounce => 5,
            MoveKind::ShrinkBounce => 6,
            MoveKind::Cling => 7,
            MoveKind::WallKick => 8,
            MoveKind::CeilingKick => 9,
            MoveKind::ShrinkKick => 10,
            MoveKind::Lunge => 11,
            MoveKind::Slam => 12,
        }
    }

    pub fn a_move(kind: MoveKind, rung: Rung) -> Event {
        Event::Move(MoveEvent {
            kind,
            rung,
            launch: Launch {
                velocity: Vec2::new(0.0, 8.0),
                kind,
                rung,
            },
        })
    }

    /// Every event the simulation can announce, one of each.
    pub fn every_event() -> Vec<Event> {
        let (id, at) = (0, Vec2::new(3.0, 1.0));
        let mut events: Vec<Event> = KINDS
            .iter()
            .map(|&kind| a_move(kind, Rung { index: 0, of: 2 }))
            .collect();
        events.extend([
            Event::Motion(MotionEvent::Landed { speed: 8.0 }),
            Event::Hit(HitEvent::Landed),
            Event::Hit(HitEvent::Shrugged),
            Event::Hit(HitEvent::Bumped),
            Event::Critter(CritterEvent::KnockedOut { id, at }),
            Event::Critter(CritterEvent::GotUp { id, at }),
            Event::Critter(CritterEvent::Died { id, at }),
            Event::World(WorldEvent::Ignited {
                prop: 0,
                material: "paper".into(),
            }),
            Event::World(WorldEvent::BurnedOut { prop: 0 }),
            Event::World(WorldEvent::Reset {
                hazard: Hazard::Spikes,
            }),
            Event::Fuel(FuelEvent::Full),
        ]);
        events
    }
}

#[cfg(test)]
mod tests {
    use super::samples::every_event;

    /// Every name a listener's file may use: the simulation's events and
    /// the game's own.
    fn names() -> Vec<String> {
        let sim = Sim::new(Level::default(), bevy::prelude::Vec2::ZERO);
        let mut names: Vec<String> = every_event().iter().map(|e| moment(e, &sim).name).collect();
        names.push("death".into());
        names
    }

    fn known<'a>(file: &str, rows: impl IntoIterator<Item = &'a String>) {
        let names = names();
        for name in rows {
            assert!(names.contains(name), "{file}: no moment is called {name:?}");
        }
    }

    #[test]
    fn listeners_only_name_moments_that_exist() {
        let sfx = crate::audio::CueParams::from_ron(crate::audio::BUILT_IN).unwrap();
        known("sfx.ron", sfx.moments.keys());
        let music =
            tarborn_music::from_ron::<tarborn_music::MusicFile>(crate::music::BUILT_IN).unwrap();
        known("music.ron", music.player_moves.keys());
        known(
            "camera defaults",
            crate::camera::CameraParams::default().trauma.moments.keys(),
        );
    }

    #[test]
    fn the_camera_file_matches_the_built_in_camera() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../camera.ron");
        let text = std::fs::read_to_string(path).unwrap();
        let file: crate::camera::CameraParams = ron::from_str(&text).unwrap();
        assert_eq!(file.trauma, crate::camera::CameraParams::default().trauma);
    }

    // ---- W7: every event is a moment with a sound, or an explicit silence ----

    use super::samples::{KINDS, a_move, position};
    use super::{Moment, moment};
    use tarborn_sfx::Library;
    use tarborn_sim::ladder::Rung;
    use tarborn_sim::moves::MoveKind;
    use tarborn_sim::{Level, Sim};

    fn the_sim() -> Sim {
        Sim::new(Level::default(), bevy::prelude::Vec2::ZERO)
    }

    #[test]
    fn the_move_list_in_the_tests_is_every_move() {
        let mut seen: Vec<usize> = KINDS.iter().map(|&k| position(k)).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..KINDS.len()).collect::<Vec<_>>());
    }

    #[test]
    fn every_event_has_a_sound_or_an_explicit_silence() {
        let sfx = crate::audio::CueParams::from_ron(crate::audio::BUILT_IN).unwrap();
        let library = Library::from_ron(crate::audio::BUILT_IN).unwrap();
        let sim = the_sim();
        let mut names: Vec<String> = every_event().iter().map(|e| moment(e, &sim).name).collect();
        names.push("death".into());
        for name in names {
            let row = sfx
                .moments
                .get(&name)
                .unwrap_or_else(|| panic!("sfx.ron has no row for {name}: say a sound or \"\""));
            assert!(
                row.sound.is_empty() || library.sounds.contains_key(&row.sound),
                "{name} names a sound that does not exist: {}",
                row.sound
            );
        }
    }

    #[test]
    fn a_better_rung_is_a_stronger_moment() {
        let sim = the_sim();
        for kind in [
            MoveKind::TimedBounce,
            MoveKind::WallKick,
            MoveKind::ShrinkKick,
        ] {
            let of = 3;
            let power: Vec<f32> = (0..=of)
                .map(|index| moment(&a_move(kind, Rung { index, of }), &sim).power)
                .collect();
            assert!(
                power.windows(2).all(|w| w[1] > w[0]),
                "{kind:?}: power must rise with the rung, got {power:?}"
            );
            assert!(power.iter().all(|p| (0.0..=1.0).contains(p)), "{power:?}");
        }
    }

    #[test]
    fn ignite_knockout_cling_and_kick_make_a_sound() {
        let sfx = crate::audio::CueParams::from_ron(crate::audio::BUILT_IN).unwrap();
        for name in [
            "World.Ignited",
            "Critter.KnockedOut",
            "Move.Cling",
            "Move.WallKick",
            "Move.CeilingKick",
            "Move.ShrinkKick",
        ] {
            let row = sfx.moments.get(name);
            assert!(
                row.is_some_and(|r| !r.sound.is_empty()),
                "{name} should make a sound: {row:?}"
            );
        }
    }

    #[test]
    fn a_critter_moment_knows_where_it_happened() {
        let sim = the_sim();
        let events = every_event();
        let knocked = events
            .iter()
            .find(|e| e.name().0 == "Critter.KnockedOut")
            .unwrap();
        let m: Moment = moment(knocked, &sim);
        assert_eq!(m.at, Some(bevy::prelude::Vec2::new(3.0, 1.0)));
    }
}
