//! A dressing set: which pieces dress a stage, and every number about them.
//! Each set is a RON file in `assets/dressing/`; the passes are the same for
//! every set. Distances are world pixels (48 px = 1 m), colors sRGB 0..1.

use serde::Deserialize;

use crate::visuals::tuning::Rgb;
use crate::visuals::wfc::Weights;

/// sRGB with alpha.
pub type Rgba = (f32, f32, f32, f32);

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct DressingSet {
    pub name: String,
    /// The music style this set plays, when it is not the one named like the
    /// set. A new look can borrow a band until it has its own.
    #[serde(default)]
    pub music: Option<String>,
    pub background: Rgb,
    pub body: Body,
    pub interior: Interior,
    pub strips: Strips,
    pub corners: Corners,
    pub hanging: Hanging,
    pub skyline: Skyline,
    pub sign: Sign,
    /// The scenery items this set can show, by name (see `items.rs`).
    #[serde(default)]
    pub items: std::collections::BTreeMap<String, super::items::Recipe>,
    /// What a chunk can paint ground with, by name: the dressing itself or a
    /// flat colour.
    #[serde(default)]
    pub palette: std::collections::BTreeMap<String, Swatch>,
}

/// One entry of a set's palette. Ground gets the dressing (texture, trim,
/// clutter) only where its swatch is `Dressed`, which is also what ground
/// nobody painted has; a flat colour gets none of it.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Swatch {
    Dressed,
    Flat(Rgb),
}

/// The sign that marks a way where fighting through is quicker: a board on
/// a post, showing a knocked-out enemy in a burst and an arrow down the way.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Sign {
    /// The post: width, height to the board's middle, color, and lean in
    /// radians (a stake hammered in a little crooked).
    pub post_width: f32,
    pub post_height: f32,
    pub post: Rgb,
    pub lean: f32,
    /// The board: size, color, a darker band round its edge, and how much
    /// its corners are cut (0 square, up to half the shorter side).
    pub board: (f32, f32),
    pub face: Rgb,
    pub rim: Rgb,
    pub rim_width: f32,
    pub cut: f32,
    /// Bolts or nails in the board's corners.
    pub fixings: Dot,
    pub fixing_inset: f32,
    /// The picture: a burst of `burst_points` behind a knocked-out enemy's
    /// head, and its size as a share of the board's height.
    pub burst: Rgb,
    pub burst_points: usize,
    pub head: Rgb,
    pub picture: f32,
    /// The arrow, beside the picture, pointing down the way (snapped to
    /// eight directions): size as a share of the board's height.
    pub arrow: Rgb,
    pub arrow_size: f32,
    /// A tutorial sign's lesson number: digit height as a share of the
    /// board's height.
    pub number_size: f32,
}

/// How a solid is colored by how deep inside it a point is.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Body {
    pub fill: Rgb,
    /// The band along every exposed edge.
    pub trim: Rgb,
    pub trim_depth: f32,
    // The line where the band meets the fill is drawn in the dressing's
    // ink (detail weight), see `visuals::ink`.
    /// Ragged band edge: amplitude and feature size of the noise.
    pub wobble: f32,
    pub wobble_scale: f32,
    /// Panels: size, and how much each one's shade varies.
    pub panel: (f32, f32),
    pub panel_variation: f32,
    /// Fine speckle: amount and grain size.
    pub grain: f32,
    pub grain_scale: f32,
    /// Darker deeper inside: amount, and the depth where it is full.
    pub depth_darken: f32,
    pub depth_range: f32,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum InteriorStyle {
    /// Straight square-ended bars.
    Girders,
    /// Curved strokes of varying width.
    Roots,
}

/// The WFC fill deep inside solids.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Interior {
    pub style: InteriorStyle,
    pub color: Rgb,
    pub width: (f32, f32),
    /// Roots only: how far the middle of a stroke may bend.
    pub bend: f32,
    pub cell: f32,
    /// Cells must sit at least this far beyond the trim band.
    pub margin: f32,
    pub weights: Weights,
    /// Dots in empty cells: bolts or pebbles.
    pub dot_chance: f32,
    pub dot: Dot,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Dot {
    pub radius: (f32, f32),
    /// Width over height; 1 is round.
    pub squash: f32,
    pub color: Rgb,
    /// Drawn offset under the dot; alpha 0 for none.
    pub shadow: Rgba,
}

/// What dresses each kind of edge. Every piece listed is laid along it.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Strips {
    pub floor: Vec<Piece>,
    pub slope: Vec<Piece>,
    pub wall: Vec<Piece>,
    pub ceiling: Vec<Piece>,
    pub arc_concave: Vec<Piece>,
    pub arc_convex: Vec<Piece>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum Piece {
    /// Plates of random length with a seam between, a bolt near each end,
    /// and sometimes a vent instead (never two vents in a row).
    Plates {
        length: (f32, f32),
        vent_chance: f32,
        vent_length: f32,
        slit_spacing: f32,
        slit: Rgb,
        slit_width: f32,
        bolt_inset: f32,
        bolt: Dot,
    },
    /// Dots along the middle of the band.
    Bolts { spacing: f32, depth: f32, dot: Dot },
    /// Short ticks across the band (anti-slip ribs, radial ribs).
    Ribs {
        spacing: f32,
        from: f32,
        to: f32,
        slant: f32,
        width: f32,
        color: Rgb,
    },
    /// Lines that follow the edge at fixed depths.
    Hoops {
        depths: Vec<f32>,
        width: f32,
        color: Rgb,
    },
    /// Blades growing out of the edge.
    Grass {
        spacing: f32,
        length: (f32, f32),
        lean: f32,
        width: f32,
        colors: Vec<Rgb>,
        /// Only where the edge faces up at least this much (normal y).
        min_up: f32,
    },
    /// Small mushrooms standing on the edge.
    Mushrooms {
        spacing: (f32, f32),
        chance: f32,
        size: (f32, f32),
        stem: Rgb,
        cap: Rgb,
        spot: Rgb,
    },
    /// Strands hanging from the edge.
    Fringe {
        spacing: f32,
        length: (f32, f32),
        width: f32,
        sway: f32,
        color: Rgb,
        min_down: f32,
    },
    /// Leaf dabs on the edge.
    Leaves {
        spacing: f32,
        chance: f32,
        size: (f32, f32),
        colors: Vec<Rgb>,
    },
    /// Cracks reaching into the solid.
    Cracks {
        spacing: f32,
        depth: (f32, f32),
        width: f32,
        color: Rgb,
    },
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Corners {
    pub outer: Vec<CornerPiece>,
    pub inner: Vec<CornerPiece>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum CornerPiece {
    /// A square cap turned to sit on the corner, clipped to the solid.
    Cap {
        size: f32,
        inset: f32,
        color: Rgb,
        bolt_depth: f32,
        bolt: Dot,
    },
    /// A quarter-round bracket welded into the corner, clipped to the solid.
    Bracket {
        radius: f32,
        spread: f32,
        color: Rgb,
        bolts: usize,
        bolt: Dot,
    },
    /// A fan of blades out of the corner, into the open.
    Tuft {
        blades: usize,
        spread: f32,
        length: (f32, f32),
        width: f32,
        colors: Vec<Rgb>,
    },
    /// Fern fronds out of the corner, into the open.
    Fern {
        fronds: Vec<(f32, f32)>,
        width: f32,
        leaflet: f32,
        color: Rgb,
    },
    /// A few mushrooms at the foot of an inner corner.
    Mushrooms {
        count: usize,
        size: (f32, f32),
        stem: Rgb,
        cap: Rgb,
        spot: Rgb,
    },
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Hanging {
    /// Distance between anchors along ceilings.
    pub spacing: (f32, f32),
    /// Anchors only where the edge faces down at least this much.
    pub min_down: f32,
    /// Keep this much clear above the floor below.
    pub floor_gap: f32,
    pub kinds: Vec<(Hang, f32)>,
    /// Sway: angle (radians) and speed.
    pub sway: f32,
    pub sway_speed: f32,
    pub motes: Motes,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum Hang {
    Chain {
        length: (f32, f32),
        link: f32,
        width: f32,
        color: Rgb,
        hook: f32,
    },
    /// A cord with leaves along it.
    Vine {
        length: (f32, f32),
        width: f32,
        color: Rgb,
        leaves: LeafRow,
    },
    /// A cord ending in a light: a shade with a cone of light, or a pod with a halo.
    Light {
        length: (f32, f32),
        cord: Rgb,
        cord_width: f32,
        shade: Option<(f32, Rgb)>,
        bulb: (f32, f32, Rgb),
        glow: Rgba,
        glow_size: f32,
        /// Cone of light below (lamps) instead of a round halo (pods).
        cone: bool,
        pulse: f32,
    },
    /// A sagging line to the next anchor along the ceiling.
    Span {
        reach: f32,
        sag: (f32, f32),
        width: f32,
        color: Rgb,
        leaves: Option<LeafRow>,
    },
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct LeafRow {
    pub spacing: f32,
    pub size: (f32, f32),
    pub colors: Vec<Rgb>,
}

/// Small glowing specks drifting in the open (fireflies, dust).
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Motes {
    pub count: usize,
    pub radius: f32,
    pub color: Rgba,
    pub drift: f32,
    pub twinkle: f32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Skyline {
    /// Painted back to front.
    pub layers: Vec<SkyLayer>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct SkyLayer {
    pub color: Rgb,
    /// How far the colours of items fade toward `color`: 0 keeps them, 1
    /// draws plain silhouettes.
    #[serde(default)]
    pub haze: f32,
    /// Items on this layer are drawn at this share of their size: far
    /// things look smaller.
    #[serde(default = "one")]
    pub scale: f32,
    /// 0 = fixed to the level, 1 = fixed to the screen.
    pub parallax: f32,
    /// Lot width and gap between lots.
    pub lot: (f32, f32),
    pub gap: (f32, f32),
    pub structures: Vec<(Structure, f32)>,
    /// Chance to bridge two neighbouring towers.
    pub bridge_chance: f32,
    pub bridge: Span2,
    /// Long spans across the room, held by columns.
    pub spans: (u32, u32),
    pub span_height: (f32, f32),
    pub span_length: (f32, f32),
    pub span: Span2,
    pub column: Column,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum Structure {
    Tank {
        height: (f32, f32),
        width: (f32, f32),
        hoop_spacing: f32,
        hoop_width: f32,
        hoop: Rgb,
    },
    Stack {
        height: (f32, f32),
        width: (f32, f32),
        lip: f32,
    },
    Tower {
        height: (f32, f32),
        width: (f32, f32),
        line: f32,
    },
    Pine {
        height: (f32, f32),
        width: (f32, f32),
        tiers: usize,
    },
    Tree {
        height: (f32, f32),
        width: (f32, f32),
        blobs: usize,
    },
    Snag {
        height: (f32, f32),
        width: (f32, f32),
        branches: usize,
        line: f32,
    },
    /// A scenery item from the set's `items`, by name.
    Item {
        name: String,
    },
    Gap,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum Span2 {
    Truss {
        depth: f32,
        line: f32,
    },
    Branch {
        width: f32,
        sag: f32,
        leaf_radius: (f32, f32),
        leaf_spacing: f32,
    },
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum Column {
    Lattice { width: f32, line: f32 },
    Trunk { width: f32, flare: f32 },
}

impl DressingSet {
    /// Checks what parsing cannot: every item is drawable and every item a
    /// skyline names exists.
    pub fn validate(&self) -> Result<(), String> {
        for (name, recipe) in &self.items {
            recipe.validate().map_err(|e| format!("item {name}: {e}"))?;
        }
        for layer in &self.skyline.layers {
            for (structure, _) in &layer.structures {
                if let Structure::Item { name } = structure
                    && !self.items.contains_key(name)
                {
                    return Err(format!(
                        "the skyline names item {name}, which is not defined"
                    ));
                }
            }
        }
        Ok(())
    }

    /// What a chunk's paint names: the palette's entry, or the body fill as
    /// a flat colour when the set has no such name (a chunk written for
    /// another set), so a mistake shows.
    pub fn swatch(&self, name: &str) -> Swatch {
        self.palette
            .get(name)
            .copied()
            .unwrap_or(Swatch::Flat(self.body.fill))
    }

    /// The name of the music style for this set.
    pub fn music_style(&self) -> String {
        self.music
            .clone()
            .unwrap_or_else(|| self.name.trim().to_lowercase())
    }
}

fn one() -> f32 {
    1.0
}

pub const BUILT_IN: [(&str, &str); 3] = [
    ("desk", include_str!("../../../assets/dressing/desk.ron")),
    (
        "industrial",
        include_str!("../../../assets/dressing/industrial.ron"),
    ),
    (
        "forest",
        include_str!("../../../assets/dressing/forest.ron"),
    ),
];

#[cfg(test)]
mod tests {
    #[test]
    fn built_in_sets_parse() {
        for (name, text) in super::BUILT_IN {
            if let Err(err) = ron::from_str::<super::DressingSet>(text) {
                panic!("{name}: {err}");
            }
        }
    }
}
