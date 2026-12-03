//! The flame: what the Fuel meter looks like. Pure maths; `mod.rs` draws it.
//!
//! Tar's body stays black and its size never depends on Fuel. The level only
//! sets how hot the cracks burn, how strong the glow is and how tall the
//! tongues of flame are.

// W9: stub API; PR B draws with it and removes this allow.
#![allow(dead_code)]

use serde::Deserialize;

use super::tuning::Rgb;

/// `flame` in `visuals.ron`. Pairs are (empty, full).
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct FlameTuning {
    /// Bends the way between empty and full: 1 is straight.
    pub curve: f32,
    pub glow: (f32, f32),
    pub crack: (f32, f32),
    /// Height of the tallest tongue, px.
    pub tongue: (f32, f32),
    pub tongues: usize,
    pub flicker_hz: f32,
    pub flicker: f32,
    pub ember: Rgb,
    pub hot: Rgb,
    /// Crack pattern cell size and line width, px.
    pub crack_cell: f32,
    pub crack_width: f32,
    /// Halo radius in body radii and its strongest alpha.
    pub halo_radius: f32,
    pub halo_alpha: f32,
}

/// What a Fuel level looks like. There is no size here on purpose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlameLook {
    /// Glow in the cracks and the halo, 0..1.
    pub glow: f32,
    /// How bright the cracks burn, 0..1.
    pub crack: f32,
    /// Height of the tallest tongue, px.
    pub tongue: f32,
}

/// The look at a Fuel `level` (0 empty, 1 full; values outside are clamped).
pub fn flame_look(_level: f32, _tuning: &FlameTuning) -> FlameLook {
    FlameLook {
        glow: f32::NAN,
        crack: f32::NAN,
        tongue: f32::NAN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::tuning::VisualTuning;

    fn tuning() -> FlameTuning {
        VisualTuning::default().flame
    }

    fn levels() -> Vec<f32> {
        (0..=100).map(|k| k as f32 / 100.0).collect()
    }

    #[test]
    #[ignore = "W9.1"]
    fn glow_cracks_and_tongues_never_fall_as_fuel_rises() {
        let t = tuning();
        let looks: Vec<FlameLook> = levels().iter().map(|l| flame_look(*l, &t)).collect();
        for pair in looks.windows(2) {
            assert!(pair[1].glow >= pair[0].glow, "glow fell: {pair:?}");
            assert!(pair[1].crack >= pair[0].crack, "crack fell: {pair:?}");
            assert!(pair[1].tongue >= pair[0].tongue, "tongue fell: {pair:?}");
        }
    }

    #[test]
    #[ignore = "W9.1"]
    fn full_is_brighter_and_taller_than_empty() {
        let t = tuning();
        let (empty, full) = (flame_look(0.0, &t), flame_look(1.0, &t));
        assert!(full.glow > empty.glow);
        assert!(full.crack > empty.crack);
        assert!(full.tongue > empty.tongue);
    }

    #[test]
    #[ignore = "W9.1"]
    fn the_ends_are_the_file_values_and_outside_is_clamped() {
        let t = tuning();
        let (empty, full) = (flame_look(0.0, &t), flame_look(1.0, &t));
        assert_eq!(empty.glow, t.glow.0);
        assert_eq!(empty.crack, t.crack.0);
        assert_eq!(empty.tongue, t.tongue.0);
        assert_eq!(full.glow, t.glow.1);
        assert_eq!(full.crack, t.crack.1);
        assert_eq!(full.tongue, t.tongue.1);
        assert_eq!(flame_look(-3.0, &t), empty);
        assert_eq!(flame_look(7.0, &t), full);
    }

    #[test]
    #[ignore = "W9.1"]
    fn a_higher_curve_keeps_the_flame_lower_in_the_middle() {
        let mut t = tuning();
        t.curve = 1.0;
        let straight = flame_look(0.5, &t);
        t.curve = 3.0;
        let bent = flame_look(0.5, &t);
        assert!(bent.tongue < straight.tongue);
    }

    #[test]
    #[ignore = "W9.1"]
    fn the_shipped_flame_stays_in_range() {
        let t = tuning();
        for l in levels() {
            let look = flame_look(l, &t);
            assert!((0.0..=1.0).contains(&look.glow), "{look:?}");
            assert!((0.0..=1.0).contains(&look.crack), "{look:?}");
            assert!(look.tongue >= 0.0, "{look:?}");
        }
    }
}
