//! Chunks: self-contained pieces of level stored as data.
//!
//! A chunk holds convex solids, hazards, enemy spawn slots, reward slots and
//! typed sockets on its border, plus a score card for every route between
//! two sockets that the bots proved passable. It is one RON file in
//! `assets/chunks/<set>/<id>.ron`. Hand-made rooms (the training room, the
//! arena) are chunks too: they just have a spawn point and no sockets.

use std::fmt;
use std::path::Path;

use crate::feature::{self, Feature};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::hazard::{Hazard, HazardRegion};
use tarborn_sim::level::Edge;
use tarborn_sim::props::{MaterialSet, Prop};
use tarborn_sim::{Level, Sim, Solid, SurfaceKind};

/// The built-in chunk parameters, used when the file on disk can't be read.
const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/chunk.ron");

/// Tunables for chunk geometry, from `assets/pcg/chunk.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkParams {
    /// Grid cell size in metres. Chunk bounds and socket centres snap to it
    /// so assembly can line chunks up.
    pub cell: f32,
    /// The narrowest socket, in metres. The blob has to fit through at full
    /// size, since there is no squeeze form.
    pub min_socket_width: f32,
    /// How far a value may sit off the grid and still count as snapped.
    pub snap_epsilon: f32,
    /// How many points along a socket's opening are checked to be free of solids.
    pub socket_clear_samples: usize,
    /// How far inside the chunk the socket opening is checked, in metres.
    pub socket_clear_inset: f32,
    /// The smallest radius any arc may have, in metres. Tar is half a metre
    /// across and the rules for what it sticks to are about corners, so a
    /// tighter circle is a corner in disguise; the editor refuses it and
    /// validation reports it.
    pub min_arc_radius: f32,
    /// A curve is made of exact arcs, each spanning at most this many
    /// degrees (never more than 180, where one arc stops being one convex
    /// piece).
    pub arc_piece_degrees: f32,
    /// How far a drawn polygon may stray from the true arc it stands for, in
    /// metres. For drawing and meshes only; the simulation uses the arcs.
    pub arc_tolerance: f32,
    /// Spikes stand this deep on the surface they cover, in metres.
    pub spike_height: f32,
    /// Slippery and bouncy coats lie this thick on the surface they cover.
    /// More than the blob's contact slop, so a coated point touches only the
    /// coat, not the ground under it.
    pub coat_height: f32,
    /// How far behind a surface to look to tell ground from open air.
    pub surface_probe: f32,
    /// How thick the walls are that close a chunk played on its own.
    pub plug: f32,
}

impl Default for ChunkParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/chunk.ron is valid")
    }
}

impl ChunkParams {
    /// Reads the parameters from a RON file.
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// A patch of surface with a property: a thin slab on top of the ground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Coat {
    pub kind: SurfaceKind,
    pub shape: Shape,
}

/// A convex piece of ground, written as an axis-aligned box, as vertices or
/// as an outline with curved edges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    /// Minimum and maximum corners.
    Rect(Vec2, Vec2),
    /// Vertices in either winding; the polygon must be convex.
    Poly(Vec<Vec2>),
    /// Counter-clockwise corners whose edges bow by `bulges` (one per edge;
    /// see `tarborn_sim::level::Edge::new`): exact circular arcs.
    Curved(Vec<Vec2>, Vec<f32>),
}

impl Shape {
    /// The simulation solid. Panics on a degenerate polygon; run
    /// [`Chunk::validate`] first on untrusted data.
    pub fn solid(&self) -> Solid {
        match self {
            Shape::Rect(min, max) => Solid::rect(*min, *max),
            Shape::Poly(vertices) => Solid::convex(vertices.clone()),
            Shape::Curved(vertices, bulges) => Solid::with_bulges(vertices.clone(), bulges.clone()),
        }
    }

    /// The most compact shape that builds exactly `solid`.
    pub fn from_solid(solid: &Solid) -> Self {
        let v = &solid.vertices;
        if !solid.bulges.is_empty() {
            return Shape::Curved(v.clone(), solid.bulges.clone());
        }
        if v.len() == 4 {
            let (min, max) = (v[0], v[2]);
            if min.x < max.x && min.y < max.y && Solid::rect(min, max) == *solid {
                return Shape::Rect(min, max);
            }
        }
        Shape::Poly(v.clone())
    }

    pub fn vertices(&self) -> Vec<Vec2> {
        match self {
            Shape::Rect(min, max) => Solid::rect(*min, *max).vertices,
            Shape::Poly(vertices) | Shape::Curved(vertices, _) => vertices.clone(),
        }
    }
}

/// Which border of the chunk a socket sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// How the blob passes through a socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SocketKind {
    /// Rolling along a floor.
    Walk,
    /// Falling through an opening.
    Drop,
    /// Stuck to a wall or ceiling.
    Climb,
}

/// What a socket is for. A stage is linear: every chunk has exactly one
/// way in and one way out, and any other opening is just open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Gate {
    #[default]
    Open,
    /// Where Tar comes in.
    Entry,
    /// Where Tar goes on.
    Exit,
}

/// An opening on the chunk's border.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Socket {
    pub side: Side,
    /// The opening's centre along its side: y on the left and right, x on
    /// the top and bottom.
    pub at: f32,
    pub width: f32,
    pub kind: SocketKind,
    /// Entry, exit or neither. Format v2 needs exactly one of each.
    #[serde(default)]
    pub gate: Gate,
}

impl Socket {
    /// The two ends of the opening, on the chunk border.
    pub fn ends(&self, bounds: (Vec2, Vec2)) -> (Vec2, Vec2) {
        let (min, max) = bounds;
        let half = self.width * 0.5;
        let v = Vec2::new;
        match self.side {
            Side::Left => (v(min.x, self.at - half), v(min.x, self.at + half)),
            Side::Right => (v(max.x, self.at - half), v(max.x, self.at + half)),
            Side::Bottom => (v(self.at - half, min.y), v(self.at + half, min.y)),
            Side::Top => (v(self.at - half, max.y), v(self.at + half, max.y)),
        }
    }

    /// The region just inside the opening, `depth` metres deep: the blob's
    /// centre in it has passed through the socket.
    pub fn region(&self, bounds: (Vec2, Vec2), depth: f32) -> (Vec2, Vec2) {
        let (a, b) = self.ends(bounds);
        let mid = (a + b) * 0.5 + self.inward() * depth * 0.5;
        let along = (b - a).abs() * 0.5;
        let across = self.inward().abs() * depth * 0.5;
        (mid, along + across)
    }

    /// A wall just outside the opening that closes it, `thickness` metres
    /// thick and overlapping the border that far at each end. A stage seals
    /// the sockets nothing joins onto, so the blob can't leave the level.
    pub fn plug(&self, bounds: (Vec2, Vec2), thickness: f32) -> Shape {
        let (a, b) = self.ends(bounds);
        let along = (b - a).normalize_or_zero() * thickness;
        let out = -self.inward() * thickness;
        let (p, q) = (a - along, b + along + out);
        Shape::Rect(p.min(q), p.max(q))
    }

    /// Unit vector pointing from the border into the chunk.
    pub fn inward(&self) -> Vec2 {
        match self.side {
            Side::Left => Vec2::X,
            Side::Right => Vec2::NEG_X,
            Side::Bottom => Vec2::Y,
            Side::Top => Vec2::NEG_Y,
        }
    }
}

/// A point where assembly may place a reward: just inside `socket`, so a
/// way that comes in through that socket passes it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RewardSlot {
    pub at: Vec2,
    pub socket: usize,
}

/// What kind of enemy a slot holds. A data-only placeholder: the sticky-era
/// roster stays here so existing room files and the editor keep working, and
/// W3 replaces it with role names from `roles/*.ron` (W4 migrates the files).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EnemyKind {
    Dummy,
    Grub,
    Guard,
    Spitter,
    Skitter,
    Brute,
}

impl EnemyKind {
    /// Every kind, in a fixed order.
    pub const ALL: [EnemyKind; 6] = [
        EnemyKind::Dummy,
        EnemyKind::Grub,
        EnemyKind::Guard,
        EnemyKind::Spitter,
        EnemyKind::Skitter,
        EnemyKind::Brute,
    ];
}

/// The state an enemy starts in. A data-only placeholder like [`EnemyKind`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    #[default]
    Unaware,
    Surprised,
    Searching,
    Chasing,
    Defending,
    Dizzy,
    Prone,
    Fleeing,
    Dodging,
}

/// An enemy placed in a chunk.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnemySlot {
    pub kind: EnemyKind,
    pub at: Vec2,
    /// 1 faces right, -1 faces left.
    #[serde(default = "right")]
    pub facing: f32,
    /// The state it starts in.
    #[serde(default = "unaware")]
    pub state: State,
}

fn right() -> f32 {
    1.0
}

fn unaware() -> State {
    State::Unaware
}

/// What the bots measured on one route. Filled in by the metrics step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scores {
    pub diversity: f32,
    pub complexity: f32,
    pub difficulty: f32,
    pub novelty: f32,
    /// Ticks taken by the easiest solution.
    pub length: f32,
}

/// A route the bots proved passable, from one socket to another. Routes are
/// directional: a climb can be hard upward and trivial downward.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    /// Index into the chunk's sockets.
    pub from: usize,
    pub to: usize,
    #[serde(default)]
    pub scores: Option<Scores>,
    /// The difficulty band the bots' measurement puts it in.
    #[serde(default)]
    pub band: Option<usize>,
    /// A sticky route much easier than the grammar meant: an intended
    /// shortcut.
    #[serde(default)]
    pub shortcut: bool,
    /// Its easiest way sticks to a wall or ceiling.
    #[serde(default)]
    pub sticky: bool,
    /// How the pacifist bot, which never uses an enemy, fared on it.
    /// `None` when it wasn't measured.
    #[serde(default)]
    pub pacifist: Option<Pacifist>,
}

/// How a route goes for the pacifist bot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pacifist {
    /// It can't get through: enemies are part of the way.
    Blocked,
    /// It gets through in this many ticks.
    Through { length: f32 },
}

impl Route {
    /// Ticks that using enemies saves over avoiding them: infinite when the
    /// route needs them, `None` when unmeasured.
    pub fn combat_saves(&self) -> Option<f32> {
        match self.pacifist? {
            Pacifist::Blocked => Some(f32::INFINITY),
            Pacifist::Through { length } => Some(length - self.scores?.length),
        }
    }

    /// Whether the way through enemies wins: the pacifist can't get through,
    /// or is at least `min_saves` ticks slower.
    pub fn combat_wins(&self, min_saves: f32) -> bool {
        self.combat_saves().is_some_and(|s| s >= min_saves)
    }
}

/// A checkpoint the bots pass on the way along one route, placed by whoever
/// made the chunk. Generated chunks know their own way (the derivation names
/// every opening); a hand-made one can say where a long route should go so
/// the bots search it leg by leg instead of all at once.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Via {
    /// The route it belongs to, as socket indices.
    pub from: usize,
    pub to: usize,
    pub at: Vec2,
}

/// Where a chunk came from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    #[serde(default)]
    pub seed: u64,
    /// The grammar derivation it was realised from, if generated.
    #[serde(default)]
    pub derivation: String,
    /// Which generator, and which version of it, wrote the chunk.
    #[serde(default)]
    pub generator: String,
    /// The dressing set it suits, such as `industrial` or `forest`.
    #[serde(default)]
    pub set: Option<String>,
    /// The whole derivation, so the chunk can be realised and verified
    /// again from it.
    #[serde(default)]
    pub source: Option<String>,
}

/// The chunk format this code reads and writes. Version 2 added props,
/// water, situation tags and the required entry and exit; version 1 files
/// are deleted, not migrated.
pub const CHUNK_FORMAT: u32 = 2;

/// A flammable prop placed in a chunk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropSlot {
    pub shape: Shape,
    /// By name in `materials.ron`.
    pub material: String,
}

/// A self-contained piece of level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chunk {
    /// The format version: [`CHUNK_FORMAT`]. A file without it is refused.
    pub format: u32,
    pub id: String,
    #[serde(default)]
    pub meta: Meta,
    /// The chunk's extent: minimum and maximum corners.
    pub bounds: (Vec2, Vec2),
    /// The authored geometry. When there is any, it is the only source of
    /// `solids` and `hazards` (they are compiled from it and not saved);
    /// generated chunks have none and their polygons are the source.
    #[serde(default)]
    pub features: Vec<Feature>,
    /// The ground as convex polygons, compiled from `features`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solids: Vec<Shape>,
    /// Regions that hurt on touch, such as spikes, compiled the same way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hazards: Vec<Shape>,
    /// Patches of ground with a surface property (slippery, bouncy), thin
    /// slabs lying on the ground they coat, compiled the same way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coats: Vec<Coat>,
    /// Pools of water: a hazard like spikes, compiled from `features`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub water: Vec<Shape>,
    /// Things Tar can set alight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<PropSlot>,
    /// What the chunk is about, by name in `situations/*.ron`: its tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub situations: Vec<String>,
    #[serde(default)]
    pub enemies: Vec<EnemySlot>,
    #[serde(default)]
    pub sockets: Vec<Socket>,
    /// Points where assembly may place a reward.
    #[serde(default)]
    pub reward_slots: Vec<RewardSlot>,
    #[serde(default)]
    pub routes: Vec<Route>,
    /// Checkpoints for the bots, in the order a route passes them.
    #[serde(default)]
    pub via: Vec<Via>,
    /// Where the blob starts, for a room played on its own.
    #[serde(default)]
    pub spawn: Option<Vec2>,
    /// Half the screen around the player, in metres, if not the default.
    #[serde(default)]
    pub view: Option<Vec2>,
    /// Waves of enemies dropping in, for an arena. Facing and state are
    /// ignored: wave enemies face the middle and start unaware.
    #[serde(default)]
    pub waves: Vec<Vec<EnemySlot>>,
    /// Signs with words on them, read when the player stands near.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<Notice>,
}

/// A sign with words on it, read when the player stands near. W4 reworks
/// signs with the chunk format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    /// Where its foot stands.
    pub at: Vec2,
    /// The lesson, a few words.
    pub title: String,
    /// What to say, in a sentence or two. `\n` starts a new line.
    pub text: String,
    /// Which way the arrow on the board points.
    #[serde(default = "arrow_right")]
    pub points: Vec2,
    /// How near (metres) the blob's centre must be for the words to show.
    pub reach: f32,
}

fn arrow_right() -> Vec2 {
    Vec2::X
}

/// Why a chunk could not be loaded or used.
#[derive(Clone, Debug, PartialEq)]
pub enum ChunkError {
    Io(String),
    Parse(String),
    Invalid(Vec<String>),
}

impl fmt::Display for ChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChunkError::Io(e) => write!(f, "can't read chunk: {e}"),
            ChunkError::Parse(e) => write!(f, "can't parse chunk: {e}"),
            ChunkError::Invalid(problems) => write!(f, "invalid chunk: {}", problems.join("; ")),
        }
    }
}

impl std::error::Error for ChunkError {}

impl Chunk {
    /// Parses a chunk from RON, without validating it.
    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        let mut chunk: Chunk = ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))?;
        chunk.compile(&ChunkParams::default());
        Ok(chunk)
    }

    /// Makes `solids` and `hazards` what `features` say. Chunks without
    /// features are left as they are.
    pub fn compile(&mut self, params: &ChunkParams) {
        if self.features.is_empty() {
            return;
        }
        let built = feature::compile(&self.features, params);
        self.solids = built.solids.into_iter().map(|(_, s)| s).collect();
        self.hazards = built.hazards.into_iter().map(|(_, s)| s).collect();
        self.water = built.water.into_iter().map(|(_, s)| s).collect();
        self.coats = built
            .coats
            .into_iter()
            .map(|(_, kind, shape)| Coat { kind, shape })
            .collect();
    }

    /// Gives a chunk of plain polygons features, one per polygon, so it can
    /// be edited. A chunk that has features already is left alone.
    pub fn adopt(&mut self) {
        if !self.features.is_empty() {
            return;
        }
        let ground = self.solids.iter().map(|s| match s {
            Shape::Rect(a, b) => Feature::Rect(*a, *b),
            Shape::Poly(v) => Feature::Poly(v.clone()),
            Shape::Curved(v, b) => Feature::Curved(v.clone(), b.clone()),
        });
        let hazards = self.hazards.iter().map(|s| Feature::Hazard(s.vertices()));
        let water = self.water.iter().map(|s| Feature::Water(s.vertices()));
        let coats = self
            .coats
            .iter()
            .map(|c| Feature::Patch(c.kind, c.shape.vertices()));
        self.features = ground.chain(hazards).chain(water).chain(coats).collect();
    }

    /// Reads, parses and validates a chunk file.
    pub fn load(path: &Path, params: &ChunkParams) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ChunkError::Io(format!("{}: {e}", path.display())))?;
        let chunk = Self::from_ron(&text)?;
        chunk.validate(params)?;
        Ok(chunk)
    }

    /// Pretty RON, as written to `assets/chunks/`.
    pub fn to_ron(&self) -> String {
        let config = ron::ser::PrettyConfig::new()
            .depth_limit(3)
            .separate_tuple_members(false)
            .struct_names(false);
        // What is compiled from features is not saved: the features are.
        let mut written = self.clone();
        if !written.features.is_empty() {
            written.solids.clear();
            written.hazards.clear();
            written.water.clear();
            written.coats.clear();
        }
        let mut text = ron::ser::to_string_pretty(&written, config).expect("chunks serialise");
        text.push('\n');
        text
    }

    /// Checks everything the loader and assembly rely on, and lists every
    /// problem found.
    pub fn validate(&self, params: &ChunkParams) -> Result<(), ChunkError> {
        let mut problems = Vec::new();
        if self.format != CHUNK_FORMAT {
            problems.push(format!(
                "format {} is not {CHUNK_FORMAT}; old chunk files are not migrated",
                self.format
            ));
        }
        let (min, max) = self.bounds;
        if !(min.x < max.x && min.y < max.y) {
            problems.push(format!("bounds {min} to {max} are empty"));
        }
        let coats: Vec<Shape> = self.coats.iter().map(|c| c.shape.clone()).collect();
        for (what, shapes) in [
            ("solid", &self.solids),
            ("hazard", &self.hazards),
            ("water", &self.water),
            ("coat", &coats),
        ] {
            for (i, shape) in shapes.iter().enumerate() {
                if let Err(e) = check_shape(shape, params) {
                    problems.push(format!("{what} {i}: {e}"));
                }
            }
        }
        // Only the solids that are valid can be used for the checks below.
        let solids: Vec<Solid> = self
            .solids
            .iter()
            .filter(|s| check_shape(s, params).is_ok())
            .map(Shape::solid)
            .collect();
        let inside_solid = |p: Vec2| solids.iter().any(|s| s.penetration(p, 0.0).is_some());
        let in_bounds = |p: Vec2| p.x >= min.x && p.x <= max.x && p.y >= min.y && p.y <= max.y;

        // Spawn and reward slots must be in open space. Enemies only
        // need to be inside the chunk: their bodies settle onto the ground
        // themselves (the training room's dummy starts in the slope).
        let mut points: Vec<(String, Vec2, bool)> = Vec::new();
        points.extend(self.spawn.map(|p| ("spawn".to_string(), p, true)));
        points.extend(
            self.reward_slots
                .iter()
                .enumerate()
                .map(|(i, r)| (format!("reward slot {i}"), r.at, true)),
        );
        points.extend(
            self.enemies
                .iter()
                .enumerate()
                .map(|(i, e)| (format!("enemy {i}"), e.at, false)),
        );
        for (w, wave) in self.waves.iter().enumerate() {
            points.extend(
                wave.iter()
                    .enumerate()
                    .map(|(i, e)| (format!("wave {w} enemy {i}"), e.at, false)),
            );
        }
        for (what, p, open) in points {
            if !in_bounds(p) {
                problems.push(format!("{what} at {p} is outside the bounds"));
            } else if open && inside_solid(p) {
                problems.push(format!("{what} at {p} is inside a solid"));
            }
        }

        let snapped = |x: f32| {
            let cells = x / params.cell;
            (cells - cells.round()).abs() * params.cell <= params.snap_epsilon
        };
        if !self.sockets.is_empty() && ![min.x, min.y, max.x, max.y].into_iter().all(snapped) {
            problems.push(format!(
                "bounds {min} to {max} are off the {} m grid",
                params.cell
            ));
        }
        for (i, socket) in self.sockets.iter().enumerate() {
            if socket.width < params.min_socket_width {
                problems.push(format!(
                    "socket {i} is {} m wide, narrower than {} m",
                    socket.width, params.min_socket_width
                ));
            }
            if !snapped(socket.at) {
                problems.push(format!("socket {i} at {} is off the grid", socket.at));
            }
            let (a, b) = socket.ends(self.bounds);
            if !in_bounds(a) || !in_bounds(b) {
                problems.push(format!("socket {i} runs past the chunk's corner"));
                continue;
            }
            let samples = params.socket_clear_samples.max(2);
            let blocked = (0..samples).any(|k| {
                let t = k as f32 / (samples - 1) as f32;
                inside_solid(a.lerp(b, t) + socket.inward() * params.socket_clear_inset)
            });
            if blocked {
                problems.push(format!("socket {i} is blocked by a solid"));
            }
        }
        for (gate, name) in [(Gate::Entry, "entry"), (Gate::Exit, "exit")] {
            let n = self.sockets.iter().filter(|s| s.gate == gate).count();
            if n != 1 {
                problems.push(format!("needs exactly one {name} socket, has {n}"));
            }
        }
        let materials = MaterialSet::built_in();
        for (i, prop) in self.props.iter().enumerate() {
            if materials.get(&prop.material).is_none() {
                problems.push(format!(
                    "prop {i} is made of {}, which is not in materials.ron",
                    prop.material
                ));
            }
            match check_shape(&prop.shape, params) {
                Err(e) => problems.push(format!("prop {i}: {e}")),
                Ok(()) => {
                    let (lo, hi) = prop.shape.solid().bounds();
                    if !in_bounds(lo) || !in_bounds(hi) {
                        problems.push(format!("prop {i} is outside the bounds"));
                    }
                }
            }
        }
        for (i, name) in self.situations.iter().enumerate() {
            if name.trim().is_empty() {
                problems.push(format!("situation {i} has no name"));
            } else if self.situations[..i].contains(name) {
                problems.push(format!("situation {name} is listed twice"));
            }
        }
        for (i, via) in self.via.iter().enumerate() {
            if via.from >= self.sockets.len() || via.to >= self.sockets.len() {
                problems.push(format!("checkpoint {i} names a socket that doesn't exist"));
            } else if !in_bounds(via.at) || inside_solid(via.at) {
                problems.push(format!("checkpoint {i} at {} isn't in open space", via.at));
            }
        }
        for (i, route) in self.routes.iter().enumerate() {
            let n = self.sockets.len();
            if route.from >= n || route.to >= n {
                problems.push(format!("route {i} names a socket that doesn't exist"));
            } else if route.from == route.to {
                problems.push(format!("route {i} starts and ends at the same socket"));
            }
        }

        if problems.is_empty() {
            Ok(())
        } else {
            Err(ChunkError::Invalid(problems))
        }
    }

    /// The static geometry, props and hazards. Tar starts again at the
    /// chunk's start point after a hazard.
    pub fn level(&self) -> Level {
        let zones = |shapes: &[Shape], hazard| {
            shapes
                .iter()
                .map(move |s| HazardRegion {
                    hazard,
                    shape: s.solid(),
                })
                .collect::<Vec<_>>()
        };
        Level {
            solids: self
                .solids
                .iter()
                .map(Shape::solid)
                .chain(
                    self.coats
                        .iter()
                        .map(|c| c.shape.solid().with_surface(c.kind)),
                )
                .collect(),
            props: self
                .props
                .iter()
                .enumerate()
                .map(|(i, p)| Prop::new(i as u32, p.shape.solid(), &p.material))
                .collect(),
            hazards: [
                zones(&self.hazards, Hazard::Spikes),
                zones(&self.water, Hazard::Water),
            ]
            .concat(),
            start: self.start_point(),
        }
    }

    /// Where Tar starts: the spawn point, or just inside the entry, or the
    /// middle of the chunk.
    pub fn start_point(&self) -> Vec2 {
        self.spawn.unwrap_or_else(|| {
            let entry = self
                .sockets
                .iter()
                .find(|s| s.gate == Gate::Entry)
                .or(self.sockets.first());
            match entry {
                Some(socket) => {
                    let (a, b) = socket.ends(self.bounds);
                    (a + b) * 0.5 + socket.inward()
                }
                None => (self.bounds.0 + self.bounds.1) * 0.5,
            }
        })
    }

    /// This chunk with every socket closed by a [`Socket::plug`], played as a
    /// stage on its own.
    pub fn sealed(&self, thickness: f32) -> Chunk {
        let mut chunk = self.clone();
        chunk.solids.extend(
            self.sockets
                .iter()
                .map(|socket| socket.plug(self.bounds, thickness)),
        );
        chunk
    }

    /// A simulation of this chunk played on its own, starting at its spawn
    /// point (or the middle of its first socket, or its centre).
    pub fn sim(&self) -> Sim {
        self.sim_at(self.start_point())
    }

    /// This chunk played on its own: entry and exit walled off so Tar can't
    /// leave.
    pub fn standalone(&self, params: &ChunkParams) -> Chunk {
        self.sealed(params.plug)
    }

    /// A simulation of this chunk with the blob starting at `spawn`.
    pub fn sim_at(&self, spawn: Vec2) -> Sim {
        // Waves and the view are not instantiated yet. Of the enemy slots
        // only the dummy exists so far; its slot position is where its feet
        // stand.
        let mut level = self.level();
        level.start = spawn;
        let mut sim = Sim::new(level, spawn);
        for slot in self.enemies.iter().filter(|s| s.kind == EnemyKind::Dummy) {
            if let Some(id) = sim.critters.spawn("dummy", slot.at) {
                sim.critters.enemies[id].facing = slot.facing.signum();
            }
        }
        sim
    }

    /// Captures a hand-built room: its solids and spawn.
    pub fn from_sim(id: &str, sim: &Sim, spawn: Vec2, bounds: (Vec2, Vec2)) -> Self {
        Self {
            format: CHUNK_FORMAT,
            id: id.to_string(),
            meta: Meta {
                generator: "hand-built".to_string(),
                ..Meta::default()
            },
            bounds,
            features: Vec::new(),
            solids: sim
                .level
                .solids
                .iter()
                .filter(|s| s.surface == SurfaceKind::Plain)
                .map(Shape::from_solid)
                .collect(),
            hazards: Vec::new(),
            water: Vec::new(),
            props: Vec::new(),
            situations: Vec::new(),
            coats: sim
                .level
                .solids
                .iter()
                .filter(|s| s.surface != SurfaceKind::Plain)
                .map(|s| Coat {
                    kind: s.surface,
                    shape: Shape::from_solid(s),
                })
                .collect(),
            enemies: Vec::new(),
            sockets: Vec::new(),
            reward_slots: Vec::new(),
            routes: Vec::new(),
            via: Vec::new(),
            spawn: Some(spawn),
            view: None,
            waves: Vec::new(),
            notices: Vec::new(),
        }
    }
}

/// The smallest box around every solid.
pub fn solid_bounds(level: &Level) -> (Vec2, Vec2) {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for v in level.solids.iter().flat_map(|s| &s.vertices) {
        min = min.min(*v);
        max = max.max(*v);
    }
    (min, max)
}

fn check_shape(shape: &Shape, params: &ChunkParams) -> Result<(), String> {
    let Shape::Curved(vertices, bulges) = shape else {
        return check_convex(&shape.vertices());
    };
    if bulges.len() != vertices.len() {
        return Err(format!(
            "{} corners but {} bulges",
            vertices.len(),
            bulges.len()
        ));
    }
    if vertices.len() < 2 {
        return Err("needs at least two corners".to_string());
    }
    let solid = Solid::unchecked(vertices.clone(), bulges.clone());
    if solid.signed_area() <= 0.0 {
        return Err("corners are not counter-clockwise".to_string());
    }
    for edge in solid.edges() {
        if let Edge::Arc { radius, sweep, .. } = edge {
            if radius < params.min_arc_radius - params.snap_epsilon {
                return Err(format!(
                    "an arc of radius {radius:.2} m is tighter than {} m",
                    params.min_arc_radius
                ));
            }
            // math: half a turn in radians.
            if sweep.abs() > std::f32::consts::PI + 1e-4 {
                return Err("an arc sweeps more than half a turn".to_string());
            }
        }
    }
    Ok(())
}

fn check_convex(vertices: &[Vec2]) -> Result<(), String> {
    let n = vertices.len();
    if n < 3 {
        return Err(format!("{n} vertices, needs at least three"));
    }
    let area: f32 = (0..n)
        .map(|i| vertices[i].perp_dot(vertices[(i + 1) % n]))
        .sum::<f32>()
        * 0.5;
    if area.abs() < 1e-6 {
        return Err("no area".to_string());
    }
    let sign = area.signum();
    for i in 0..n {
        let (a, b, c) = (vertices[i], vertices[(i + 1) % n], vertices[(i + 2) % n]);
        if (b - a).perp_dot(c - b) * sign < -1e-5 {
            return Err(format!("not convex at vertex {}", (i + 1) % n));
        }
    }
    Ok(())
}
