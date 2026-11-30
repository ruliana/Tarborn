//! What the simulation's events mean to everything that reacts to them.
//!
//! Sounds, camera shake and the player's drum hits all react to the same
//! moments. This is the one place an [`Event`] becomes a named moment with
//! its numbers; each listener says in its own tuning file what it does for
//! each name (`sfx.ron` `moments`, `camera.ron` `trauma.moments`,
//! `music.ron` `moves`).

use bevy::prelude::Vec2;
use serde::Deserialize;
use tarborn_sim::{Attacker, Event, HitKind, Sim};

/// One thing that happened, by name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub name: &'static str,
    /// Where it happened, metres, when it happened somewhere in particular.
    pub at: Option<Vec2>,
    /// 0..1 charge, such as a launch's.
    pub power: f32,
    /// Metres per second, when the event says (a slam, a throw).
    pub speed: Option<f32>,
    pub damage: f32,
}

impl Moment {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            at: None,
            power: 0.0,
            speed: None,
            damage: 0.0,
        }
    }

    pub fn at(self, at: Vec2) -> Self {
        Self {
            at: Some(at),
            ..self
        }
    }
}

/// The name of a hit, by who dealt it and how.
fn hit_name(by: Attacker, kind: HitKind) -> &'static str {
    match (by, kind) {
        (Attacker::Player, HitKind::Lunge) => "hit_lunge",
        (Attacker::Player, HitKind::Slam) => "hit_slam",
        (Attacker::Player, HitKind::Shockwave) => "hit_shockwave",
        (Attacker::Player, HitKind::Pogo) => "hit_pogo",
        (Attacker::Player, HitKind::Impact) => "hit_impact",
        // Enemies hurting each other, or a wall hurting a thrown body.
        _ => "struck",
    }
}

/// The moment an event is.
pub fn moment(event: &Event, sim: &Sim) -> Moment {
    let m = Moment::new;
    match *event {
        Event::Jumped { .. } => m("jump"),
        Event::Lunged { .. } => m("lunge"),
        Event::SlamStarted => m("slam_start"),
        Event::Shrank => m("shrink"),
        Event::Launched { power, .. } => Moment {
            power,
            ..m("launch")
        },
        Event::Slammed { at, speed } => Moment {
            speed: Some(speed),
            ..m("slam").at(at)
        },
        Event::Bounced { .. } => m("bounce"),
        Event::Hit {
            by,
            kind,
            damage,
            at,
            ..
        } => Moment {
            damage,
            ..m(hit_name(by, kind)).at(at)
        },
        // Passing out and dying in a hazard are both a knockout to hear.
        Event::PassedOut { at, .. } | Event::Killed { at, .. } => m("kill").at(at),
        Event::WokeUp { at, .. } => m("wake").at(at),
        Event::Grabbed { .. } => m("grab"),
        Event::Thrown { speed, .. } => Moment {
            speed: Some(speed),
            ..m("throw")
        },
        Event::Dropped { .. } => m("drop"),
        Event::Dodged { at } => m("dodge").at(at),
        Event::Evaded { at, .. } => m("evade").at(at),
        Event::Quake { at, .. } => m("quake").at(at),
        Event::Eaten { enemy, .. } => {
            let eaten = m("eaten");
            match sim.enemies.get(enemy) {
                Some(e) => eaten.at(e.position),
                None => eaten,
            }
        }
        Event::WaveStarted { .. } => m("wave"),
        Event::ArenaCleared => m("cleared"),
        Event::PortalOpening { at, .. } => m("portal_charge").at(at),
        Event::PortalSpat { at, .. } => m("portal_spit").at(at),
        Event::Blocked { at, .. } => m("block").at(at),
        Event::PlayerHurt { .. } => m("hurt"),
        Event::PlayerDied => m("death"),
        Event::Healed { .. } => m("heal"),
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

/// Every name [`moment`] gives.
#[cfg(test)]
pub const NAMES: &[&str] = &[
    "jump",
    "lunge",
    "slam_start",
    "shrink",
    "launch",
    "slam",
    "bounce",
    "hit_lunge",
    "hit_slam",
    "hit_shockwave",
    "hit_pogo",
    "hit_impact",
    "struck",
    "kill",
    "wake",
    "grab",
    "throw",
    "drop",
    "dodge",
    "evade",
    "quake",
    "eaten",
    "wave",
    "cleared",
    "portal_charge",
    "portal_spit",
    "block",
    "hurt",
    "death",
    "heal",
];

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
