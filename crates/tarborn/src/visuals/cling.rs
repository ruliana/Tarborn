//! Tar's body against a surface it clings to: squashed flat against it and
//! spread along it. Pure maths on the outline; `mod.rs` calls it before it
//! draws the body or places the eyes.

use bevy::prelude::Vec2;
use serde::Deserialize;
use tarborn_sim::cling::Cling;

/// `cling` in `visuals.ron`.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct ClingTuning {
    /// How much of its depth the body loses at full deform.
    pub flatten: f32,
    /// The most it spreads along the surface, as a multiple of its width.
    pub max_spread: f32,
}

/// The outline (any unit) squashed against the surface `cling` holds.
/// `None` is no cling: the outline comes back unchanged.
pub fn clung_outline(outline: &[Vec2], cling: Option<&Cling>, tuning: &ClingTuning) -> Vec<Vec2> {
    let Some(cling) = cling else {
        return outline.to_vec();
    };
    let deform = cling.deform.clamp(0.0, 1.0);
    let normal = cling.normal.normalize_or_zero();
    if deform <= 0.0 || normal == Vec2::ZERO || outline.is_empty() {
        return outline.to_vec();
    }
    let along = normal.perp();
    // The surface is the lowest point of the body along the normal; the
    // body is pressed toward it and spread along it to keep its area.
    let contact = outline
        .iter()
        .map(|p| p.dot(normal))
        .fold(f32::MAX, f32::min);
    let centre = outline.iter().copied().sum::<Vec2>() / outline.len() as f32;
    let middle = centre.dot(along);
    let depth = (1.0 - tuning.flatten * deform).max(f32::EPSILON);
    let spread = (1.0 / depth).min(tuning.max_spread.max(1.0));
    outline
        .iter()
        .map(|p| {
            let height = (p.dot(normal) - contact) * depth;
            let side = middle + (p.dot(along) - middle) * spread;
            normal * (contact + height) + along * side
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::tuning::VisualTuning;
    use tarborn_sim::cling::ClingPhase;

    fn tuning() -> ClingTuning {
        VisualTuning::default().cling
    }

    /// A disc of radius `r` around `c`.
    fn disc(c: Vec2, r: f32) -> Vec<Vec2> {
        (0..32)
            .map(|k| c + Vec2::from_angle(k as f32 / 32.0 * std::f32::consts::TAU) * r)
            .collect()
    }

    fn cling(normal: Vec2, deform: f32) -> Cling {
        Cling {
            normal,
            material: "stone".into(),
            elapsed: 0.0,
            deform,
            phase: ClingPhase::Hold,
        }
    }

    fn area(points: &[Vec2]) -> f32 {
        points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(a, b)| a.perp_dot(*b))
            .sum::<f32>()
            .abs()
            * 0.5
    }

    /// Depth along `n`: highest minus lowest.
    fn depth(points: &[Vec2], n: Vec2) -> f32 {
        let d: Vec<f32> = points.iter().map(|p| p.dot(n)).collect();
        d.iter().cloned().fold(f32::MIN, f32::max) - d.iter().cloned().fold(f32::MAX, f32::min)
    }

    #[test]
    fn no_cling_and_no_deform_change_nothing() {
        let t = tuning();
        let body = disc(Vec2::new(3.0, 4.0), 24.0);
        assert_eq!(clung_outline(&body, None, &t), body);
        let loose = cling(Vec2::X, 0.0);
        assert_eq!(clung_outline(&body, Some(&loose), &t), body);
    }

    #[test]
    fn full_deform_flattens_by_the_file_share() {
        let t = tuning();
        let body = disc(Vec2::ZERO, 24.0);
        let squashed = clung_outline(&body, Some(&cling(Vec2::X, 1.0)), &t);
        let want = depth(&body, Vec2::X) * (1.0 - t.flatten);
        assert!((depth(&squashed, Vec2::X) - want).abs() < 0.01, "{want}");
    }

    #[test]
    fn the_body_stays_on_the_surface_it_clings_to() {
        let t = tuning();
        let body = disc(Vec2::new(10.0, -5.0), 24.0);
        for normal in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            let squashed = clung_outline(&body, Some(&cling(normal, 1.0)), &t);
            let contact = |pts: &[Vec2]| pts.iter().map(|p| p.dot(normal)).fold(f32::MAX, f32::min);
            assert!(
                (contact(&squashed) - contact(&body)).abs() < 1e-3,
                "{normal}: moved off the surface"
            );
        }
    }

    #[test]
    fn the_body_keeps_its_area_within_the_spread_limit() {
        let t = tuning();
        let body = disc(Vec2::ZERO, 24.0);
        let squashed = clung_outline(&body, Some(&cling(Vec2::Y, 1.0)), &t);
        let (before, after) = (area(&body), area(&squashed));
        assert!(
            (after - before).abs() / before < 0.02,
            "{before} -> {after}"
        );
    }

    #[test]
    fn more_deform_is_never_less_flat() {
        let t = tuning();
        let body = disc(Vec2::ZERO, 24.0);
        let mut last = f32::MAX;
        for k in 0..=10 {
            let out = clung_outline(&body, Some(&cling(Vec2::X, k as f32 / 10.0)), &t);
            let d = depth(&out, Vec2::X);
            assert!(d <= last + 1e-4, "{k}: {d} after {last}");
            last = d;
        }
        assert!(
            last < depth(&body, Vec2::X) - 1.0,
            "full deform did not flatten"
        );
    }

    #[test]
    fn spread_never_passes_the_limit() {
        let mut t = tuning();
        t.max_spread = 1.1;
        let body = disc(Vec2::ZERO, 24.0);
        let squashed = clung_outline(&body, Some(&cling(Vec2::X, 1.0)), &t);
        assert!(depth(&squashed, Vec2::Y) <= depth(&body, Vec2::Y) * 1.1 + 1e-3);
    }

    #[test]
    fn fuel_never_changes_the_outline() {
        use tarborn_sim::level::{Level, Solid};
        use tarborn_sim::sim::Sim;
        let level = || {
            let mut level = Level::default();
            level
                .solids
                .push(Solid::rect(Vec2::new(-10.0, -1.0), Vec2::new(10.0, 0.0)));
            level
        };
        let (mut empty, mut full) = (
            Sim::new(level(), Vec2::new(0.0, 1.0)),
            Sim::new(level(), Vec2::new(0.0, 1.0)),
        );
        full.fuel.level = 1.0;
        let outline =
            |sim: &Sim| clung_outline(&sim.blob.positions, sim.movement.cling.as_ref(), &tuning());
        assert_eq!(outline(&empty), outline(&full));
        assert_eq!(outline(&empty), empty.blob.positions, "no cling, no change");
        let none = Default::default();
        empty.step(&none);
        full.step(&none);
        assert_eq!(area(&outline(&empty)), area(&outline(&full)));
    }
}
