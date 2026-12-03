//! What the simulation's events mean to everything that reacts to them.
//!
//! Sounds, camera shake and the player's drum hits all react to the same
//! moments. This is the one place an [`Event`] becomes a named moment with
//! its numbers; each listener says in its own tuning file what it does for
//! each name (`sfx.ron` `moments`, `camera.ron` `trauma.moments`,
//! `music.ron` `moves`).

use bevy::prelude::Vec2;
use serde::Deserialize;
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
/// launch speed. Events nobody listens for yet fall through unnamed in the
/// listeners' files, so they are simply silent.
pub fn moment(event: &Event, _sim: &Sim) -> Moment {
    let named = Moment::new(&event.name().0);
    match event {
        Event::Move(m) => Moment {
            speed: Some(m.launch.velocity.length()),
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

/// Every name a listener's file may use: the events with a row so far (W7
/// extends the list as the other workstreams add theirs) and the game's own.
#[cfg(test)]
pub const NAMES: &[&str] = &["Move.Jump", "death"];

#[cfg(test)]
mod tests {
    use super::NAMES;

    fn known<'a>(file: &str, names: impl IntoIterator<Item = &'a String>) {
        for name in names {
            assert!(
                NAMES.contains(&name.as_str()),
                "{file}: no moment is called {name:?}"
            );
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
    fn every_moment_makes_a_sound() {
        let sfx = crate::audio::CueParams::from_ron(crate::audio::BUILT_IN).unwrap();
        for name in NAMES {
            assert!(sfx.moments.contains_key(*name), "sfx.ron: {name} is silent");
        }
    }

    #[test]
    fn the_camera_file_matches_the_built_in_camera() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../camera.ron");
        let text = std::fs::read_to_string(path).unwrap();
        let file: crate::camera::CameraParams = ron::from_str(&text).unwrap();
        assert_eq!(file.trauma, crate::camera::CameraParams::default().trauma);
    }
}
