//! The editor's toolbar art: small icons drawn from shapes in
//! `assets/editor_icons.ron` and rasterised once at start-up, so there are no
//! image files to keep and every icon is plain data.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use serde::Deserialize;

type P = (f32, f32);

/// One stroke of an icon, in a unit square with the origin at the top left.
/// Shapes are applied in order: `Cut` takes away what is under it.
#[derive(Clone, Debug, Deserialize)]
pub enum Shape {
    /// A filled polygon.
    Fill(Vec<P>),
    /// A line through the points, `width` wide.
    Line { points: Vec<P>, width: f32 },
    /// A filled disc.
    Disc { at: P, radius: f32 },
    /// A disc taken away from what is drawn so far.
    Cut { at: P, radius: f32 },
}

/// Every icon, by name.
#[derive(Clone, Debug, Deserialize)]
pub struct Icons(pub HashMap<String, Vec<Shape>>);

fn distance_to_segment(p: P, a: P, b: P) -> f32 {
    let (ab, ap) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
    let len2 = (ab.0 * ab.0 + ab.1 * ab.1).max(1e-9);
    let t = ((ap.0 * ab.0 + ap.1 * ab.1) / len2).clamp(0.0, 1.0);
    ((p.0 - a.0 - ab.0 * t).powi(2) + (p.1 - a.1 - ab.1 * t).powi(2)).sqrt()
}

/// Even-odd point in polygon.
fn inside(p: P, v: &[P]) -> bool {
    let mut odd = false;
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
    }
    odd
}

fn covers(shape: &Shape, p: P) -> bool {
    match shape {
        Shape::Fill(v) => inside(p, v),
        Shape::Line { points, width } => points
            .windows(2)
            .any(|w| distance_to_segment(p, w[0], w[1]) <= width * 0.5),
        Shape::Disc { at, radius } | Shape::Cut { at, radius } => {
            (p.0 - at.0).hypot(p.1 - at.1) <= *radius
        }
    }
}

/// White pixels whose alpha is how much of the pixel the icon covers, from
/// `samples` x `samples` points per pixel.
pub fn raster(shapes: &[Shape], size: u32, samples: u32) -> Vec<u8> {
    let samples = samples.max(1);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut hit = 0;
            for sy in 0..samples {
                for sx in 0..samples {
                    let p = (
                        (x as f32 + (sx as f32 + 0.5) / samples as f32) / size as f32,
                        (y as f32 + (sy as f32 + 0.5) / samples as f32) / size as f32,
                    );
                    let mut on = false;
                    for shape in shapes {
                        match shape {
                            Shape::Cut { .. } => {
                                if covers(shape, p) {
                                    on = false;
                                }
                            }
                            _ => on |= covers(shape, p),
                        }
                    }
                    hit += on as u32;
                }
            }
            let alpha = (hit as f32 / (samples * samples) as f32 * 255.0).round() as u8;
            out.extend([255, 255, 255, alpha]);
        }
    }
    out
}

/// The icon as a texture.
pub fn image(shapes: &[Shape], size: u32, samples: u32) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        raster(shapes, size, samples),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filled_square_covers_its_middle_and_not_its_corner() {
        let shapes = [Shape::Fill(vec![
            (0.25, 0.25),
            (0.75, 0.25),
            (0.75, 0.75),
            (0.25, 0.75),
        ])];
        let px = raster(&shapes, 8, 2);
        let alpha = |x: usize, y: usize| px[(y * 8 + x) * 4 + 3];
        assert_eq!(alpha(4, 4), 255);
        assert_eq!(alpha(0, 0), 0);
    }

    #[test]
    fn a_cut_takes_away_what_was_drawn() {
        let shapes = [
            Shape::Disc {
                at: (0.5, 0.5),
                radius: 0.4,
            },
            Shape::Cut {
                at: (0.5, 0.5),
                radius: 0.2,
            },
        ];
        let px = raster(&shapes, 8, 2);
        assert_eq!(px[(4 * 8 + 4) * 4 + 3], 0);
        assert_eq!(px[(4 * 8 + 1) * 4 + 3], 255);
    }

    #[test]
    fn every_icon_the_editor_names_is_drawn() {
        let icons: Icons = ron::from_str(include_str!("../assets/editor_icons.ron")).unwrap();
        let ui = include_str!("../assets/editor.ron");
        for line in ui.lines().filter(|l| l.contains("icon: \"")) {
            let name = line
                .split("icon: \"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap();
            let shapes = icons
                .0
                .get(name)
                .unwrap_or_else(|| panic!("no icon {name}"));
            let px = raster(shapes, 16, 2);
            assert!(px.chunks(4).any(|p| p[3] > 0), "{name} draws nothing");
        }
    }
}
