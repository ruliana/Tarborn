//! The player's controls: a stick and two buttons, whatever the device.
//!
//! Keyboard and gamepad are both turned into one [`Sample`] each frame: a
//! stick and the two verbs, Shrink (hold) and Expand (press). The
//! [`InputLatch`] keeps a press or release seen between two fixed ticks until
//! a tick consumes it, so no press is ever lost. Pure logic, no Bevy systems;
//! `main.rs` feeds it from the devices.

use bevy::input::gamepad::GamepadButton;
use bevy::math::Vec2;
use bevy::prelude::KeyCode;
use tarborn_sim::{Button, Intent};

/// A pad stick smaller than this is at rest.
pub const STICK_DEADZONE: f32 = 0.2;

/// Keys that push the stick.
const LEFT: [KeyCode; 2] = [KeyCode::ArrowLeft, KeyCode::KeyA];
const RIGHT: [KeyCode; 2] = [KeyCode::ArrowRight, KeyCode::KeyD];
const UP: [KeyCode; 2] = [KeyCode::ArrowUp, KeyCode::KeyW];
const DOWN: [KeyCode; 2] = [KeyCode::ArrowDown, KeyCode::KeyS];
/// Keys for the two verbs.
const EXPAND_KEYS: [KeyCode; 2] = [KeyCode::Space, KeyCode::KeyJ];
const SHRINK_KEYS: [KeyCode; 2] = [KeyCode::KeyK, KeyCode::ShiftLeft];
/// Pad buttons for the two verbs and the d-pad.
const EXPAND_PAD: [GamepadButton; 1] = [GamepadButton::South];
const SHRINK_PAD: [GamepadButton; 5] = [
    GamepadButton::RightTrigger2,
    GamepadButton::RightTrigger,
    GamepadButton::LeftTrigger2,
    GamepadButton::LeftTrigger,
    GamepadButton::West,
];
const DPAD: [(GamepadButton, Vec2); 4] = [
    (GamepadButton::DPadLeft, Vec2::NEG_X),
    (GamepadButton::DPadRight, Vec2::X),
    (GamepadButton::DPadUp, Vec2::Y),
    (GamepadButton::DPadDown, Vec2::NEG_Y),
];

/// What the devices say right now: the stick and which verbs are down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub stick: Vec2,
    pub shrink: bool,
    pub expand: bool,
}

impl Sample {
    /// The keyboard: arrows or WASD for the stick, Space or J to expand,
    /// K or Left Shift to shrink.
    pub fn keys(down: impl Fn(KeyCode) -> bool) -> Self {
        let any = |codes: &[KeyCode]| codes.iter().any(|&k| down(k));
        let axis = |plus: &[KeyCode], minus: &[KeyCode]| {
            f32::from(u8::from(any(plus))) - f32::from(u8::from(any(minus)))
        };
        Self {
            stick: Vec2::new(axis(&RIGHT, &LEFT), axis(&UP, &DOWN)),
            shrink: any(&SHRINK_KEYS),
            expand: any(&EXPAND_KEYS),
        }
    }

    /// One gamepad: the left stick (past the dead zone) and the d-pad for the
    /// stick; South to expand; the triggers, bumpers or West to shrink.
    pub fn pad(left_stick: Vec2, down: impl Fn(GamepadButton) -> bool) -> Self {
        let mut stick = Vec2::ZERO;
        if left_stick.length() > STICK_DEADZONE {
            stick += left_stick;
        }
        for (button, dir) in DPAD {
            if down(button) {
                stick += dir;
            }
        }
        Self {
            stick,
            shrink: SHRINK_PAD.iter().any(|&b| down(b)),
            expand: EXPAND_PAD.iter().any(|&b| down(b)),
        }
    }

    /// Both devices at once: sticks add, a verb is down if either has it.
    pub fn merge(self, other: Self) -> Self {
        Self {
            stick: self.stick + other.stick,
            shrink: self.shrink || other.shrink,
            expand: self.expand || other.expand,
        }
    }
}

/// Input gathered every frame and consumed by the fixed tick. A press is
/// latched until a tick consumes it, so none is lost between ticks.
#[derive(bevy::prelude::Resource, Default)]
pub struct InputLatch {
    pub stick: Vec2,
    /// Hold to get small.
    shrink: Button,
    /// Press to expand.
    expand: Button,
}

impl InputLatch {
    /// Takes this frame's sample: a press or release seen in any frame since
    /// the last tick is kept until a tick consumes it.
    pub fn feed(&mut self, sample: Sample) {
        self.stick = sample.stick.clamp_length_max(1.0);
        Self::button(&mut self.expand, sample.expand);
        Self::button(&mut self.shrink, sample.shrink);
    }

    fn button(button: &mut Button, held: bool) {
        button.pressed |= held && !button.held;
        button.released |= !held && button.held;
        button.held = held;
    }

    /// The intent for one tick, and clears what it consumed.
    pub fn take(&mut self) -> Intent {
        let intent = Intent {
            stick: self.stick,
            shrink: self.shrink,
            expand: self.expand,
        };
        for button in [&mut self.shrink, &mut self.expand] {
            button.pressed = false;
            button.released = false;
        }
        intent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(held: &[KeyCode]) -> Sample {
        Sample::keys(|k| held.contains(&k))
    }

    fn pad(stick: Vec2, held: &[GamepadButton]) -> Sample {
        Sample::pad(stick, |b| held.contains(&b))
    }

    #[test]
    fn arrows_and_wasd_both_steer() {
        assert_eq!(keys(&[KeyCode::ArrowLeft]).stick, Vec2::NEG_X);
        assert_eq!(keys(&[KeyCode::KeyD]).stick, Vec2::X);
        assert_eq!(keys(&[KeyCode::KeyW]).stick, Vec2::Y);
        assert_eq!(keys(&[KeyCode::ArrowDown]).stick, Vec2::NEG_Y);
        assert_eq!(keys(&[KeyCode::KeyA, KeyCode::KeyD]).stick, Vec2::ZERO);
    }

    #[test]
    fn the_keyboard_has_two_verbs_and_nothing_else_acts() {
        let verbs = |s: Sample| (s.shrink, s.expand);
        assert_eq!(verbs(keys(&[KeyCode::Space])), (false, true));
        assert_eq!(verbs(keys(&[KeyCode::KeyJ])), (false, true));
        assert_eq!(verbs(keys(&[KeyCode::KeyK])), (true, false));
        assert_eq!(verbs(keys(&[KeyCode::ShiftLeft])), (true, false));
        // The old third and fourth buttons are gone.
        for key in [KeyCode::KeyL, KeyCode::KeyE, KeyCode::KeyF, KeyCode::KeyX] {
            assert_eq!(keys(&[key]), Sample::default(), "{key:?}");
        }
    }

    #[test]
    fn the_pad_maps_to_the_same_two_verbs_and_a_stick() {
        let s = pad(Vec2::ZERO, &[GamepadButton::South]);
        assert_eq!((s.shrink, s.expand), (false, true));
        for button in [
            GamepadButton::RightTrigger2,
            GamepadButton::LeftTrigger,
            GamepadButton::West,
        ] {
            let s = pad(Vec2::ZERO, &[button]);
            assert_eq!((s.shrink, s.expand), (true, false), "{button:?}");
        }
        assert_eq!(
            pad(Vec2::ZERO, &[GamepadButton::DPadLeft]).stick,
            Vec2::NEG_X
        );
    }

    #[test]
    fn a_pad_stick_at_rest_is_ignored_and_a_pushed_one_counts() {
        let rest = Vec2::new(STICK_DEADZONE * 0.9, 0.0);
        assert_eq!(pad(rest, &[]).stick, Vec2::ZERO);
        let push = Vec2::new(0.0, 0.7);
        assert_eq!(pad(push, &[]).stick, push);
    }

    #[test]
    fn two_devices_merge_and_the_stick_stays_within_one() {
        let both = keys(&[KeyCode::ArrowRight, KeyCode::ArrowUp])
            .merge(pad(Vec2::new(1.0, 1.0), &[GamepadButton::South]));
        assert!(both.expand && !both.shrink);
        let mut latch = InputLatch::default();
        latch.feed(both);
        assert!(latch.take().stick.length() <= 1.0 + 1e-6);
    }

    #[test]
    fn a_tap_between_two_ticks_is_not_lost() {
        let mut latch = InputLatch::default();
        let down = Sample {
            expand: true,
            ..Sample::default()
        };
        latch.feed(down);
        latch.feed(Sample::default());
        let intent = latch.take();
        assert!(intent.expand.pressed && intent.expand.released);
        assert!(!intent.expand.held);
        let next = latch.take();
        assert!(!next.expand.pressed && !next.expand.released);
    }

    #[test]
    fn a_held_button_presses_once_and_stays_held() {
        let mut latch = InputLatch::default();
        let held = Sample {
            shrink: true,
            ..Sample::default()
        };
        latch.feed(held);
        assert!(latch.take().shrink.pressed);
        latch.feed(held);
        let again = latch.take();
        assert!(again.shrink.held && !again.shrink.pressed);
    }
}
