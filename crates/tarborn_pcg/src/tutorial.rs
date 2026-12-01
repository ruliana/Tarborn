//! The hand-made tutorial stage.
//!
//! The one place Tarborn is authored by hand instead of generated: a row of
//! small *pieces*, each teaching one move or one combination of moves, each
//! a RON file in `assets/tutorial/`. `assets/tutorial/tutorial.ron` lists
//! them in order, easiest first, and [`Tutorial::build`] joins them end to
//! end into one stage chunk (the way out of one piece is the way into the
//! next), with the signs that explain each lesson standing on the floor.
//!
//! A piece is a chunk written for people: besides boxes and polygons its
//! solids can be [`Part::Ramp`]s and [`Part::Arc`]s, so slopes and curves
//! are one line each instead of a fan of triangles. Its first socket is
//! the way in and its last the way out; any socket between is ignored.
//! Every number (sizes, how near a player must stand to read a sign) is in
//! the files.

use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::level::arc_points;
use tarborn_sim::{Level, Sim};

use crate::chunk::{Chunk, ChunkError, ChunkParams, EnemySlot, Meta, Shape, Side, Socket};
use crate::planner::{JumpUse, Macro};

/// One piece of authored geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Part {
    /// An axis-aligned box: minimum and maximum corners.
    Rect(Vec2, Vec2),
    /// A convex polygon.
    Poly(Vec<Vec2>),
    /// A slope: the top edge runs from `from` to `to`, and the solid goes
    /// straight down from it to the height `base`. Any angle.
    Ramp { from: Vec2, to: Vec2, base: f32 },
    /// A round hill: the arc of a circle round `center` from angle `from`
    /// to angle `to` (degrees, counter-clockwise from the right), closed by
    /// a flat bottom at height `base`. One convex solid, so the top is
    /// smooth.
    Cap {
        center: Vec2,
        radius: f32,
        from: f32,
        to: f32,
        base: f32,
        segments: usize,
    },
    /// A curved band round `center`, from angle `from` to angle `to` in
    /// degrees (counter-clockwise from the right), cut into `segments`
    /// convex slices. The band lies from `radius` out to `radius +
    /// thickness`: a positive thickness is solid outside the circle (a
    /// bowl or an arch seen from below, the surface faces the centre), a
    /// negative one solid inside it (a hill, the surface faces away).
    Arc {
        center: Vec2,
        radius: f32,
        from: f32,
        to: f32,
        thickness: f32,
        segments: usize,
    },
}

impl Part {
    /// The convex polygons this part is made of.
    pub fn polygons(&self) -> Vec<Vec<Vec2>> {
        match self {
            Part::Rect(min, max) => vec![vec![
                *min,
                Vec2::new(max.x, min.y),
                *max,
                Vec2::new(min.x, max.y),
            ]],
            Part::Poly(vertices) => vec![vertices.clone()],
            Part::Ramp { from, to, base } => {
                let mut polygon =
                    vec![*from, *to, Vec2::new(to.x, *base), Vec2::new(from.x, *base)];
                // A ramp that ends on its base is a triangle.
                polygon.dedup();
                vec![polygon]
            }
            Part::Cap {
                center,
                radius,
                from,
                to,
                base,
                segments,
            } => {
                let mut polygon = arc_points(
                    *center,
                    *radius,
                    from.to_radians(),
                    to.to_radians(),
                    *segments,
                );
                let (first, last) = (polygon[0], polygon[polygon.len() - 1]);
                polygon.push(Vec2::new(last.x, *base));
                polygon.push(Vec2::new(first.x, *base));
                vec![polygon]
            }
            Part::Arc {
                center,
                radius,
                from,
                to,
                thickness,
                segments,
            } => {
                let (a, b) = (from.to_radians(), to.to_radians());
                let near = arc_points(*center, *radius, a, b, *segments);
                let far = arc_points(*center, radius + thickness, a, b, *segments);
                near.windows(2)
                    .zip(far.windows(2))
                    .map(|(n, f)| vec![n[0], n[1], f[1], f[0]])
                    .collect()
            }
        }
    }

    fn shapes(&self) -> Vec<Shape> {
        match self {
            Part::Rect(min, max) => vec![Shape::Rect(*min, *max)],
            _ => self.polygons().into_iter().map(Shape::Poly).collect(),
        }
    }
}

/// A sign: a board on a post, standing on the floor, that explains a lesson.
/// The board shows the lesson's number and an arrow; the words appear on
/// screen while the player is near.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    /// Where its foot stands, in the piece.
    pub at: Vec2,
    /// The lesson, a few words: "Jump".
    pub title: String,
    /// What to do, in a sentence or two. `\n` starts a new line.
    pub text: String,
    /// Which way the arrow on the board points (the way on, usually).
    #[serde(default = "right")]
    pub points: Vec2,
    /// How near (metres) the blob's centre must be for the words to show.
    pub reach: f32,
}

fn yes() -> bool {
    true
}

fn right() -> Vec2 {
    Vec2::X
}

/// A move the player can learn. The bots check each piece with only the
/// moves taught so far, and again without the one it teaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Skill {
    /// Rolling left and right.
    Roll,
    /// A tap of Jump: the hop.
    Jump,
    /// Jump held for height (and in the air, the bounce).
    HeldJump,
    /// Grip alone: stick to walls and ceilings and roll along them.
    Grip,
    /// Grip and Jump: the burst.
    Burst,
    /// Down and Jump in the air: the slam.
    Slam,
    /// Using enemies: lunge, hit, pogo, grab, throw, stand on a body.
    Enemies,
}

impl Skill {
    /// Whether a planner macro-action uses this skill.
    pub fn uses(self, m: &Macro) -> bool {
        let jumping = m.jump != JumpUse::None;
        match self {
            Skill::Roll => !jumping && !m.grip,
            Skill::Jump => m.jump == JumpUse::Tap && !m.grip && m.dir.y >= 0.0,
            Skill::HeldJump => m.jump == JumpUse::Hold && !m.grip,
            Skill::Grip => m.grip && !jumping,
            Skill::Burst => m.grip && jumping,
            Skill::Slam => jumping && !m.grip && m.dir.y < 0.0,
            Skill::Enemies => false,
        }
    }

    /// The macro-actions that use only the skills in `known`.
    pub fn macros(known: &[Skill], all: &[Macro]) -> Vec<Macro> {
        all.iter()
            .copied()
            .filter(|m| known.iter().any(|k| k.uses(m)))
            .collect()
    }
}

/// One lesson, as written in `assets/tutorial/<name>.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub id: String,
    /// The move or combination it teaches, for reports.
    pub teaches: String,
    /// The moves this piece introduces. Every move from the pieces before
    /// it is known too.
    pub skills: Vec<Skill>,
    /// Whether the piece can't be passed without the moves it introduces
    /// (false for a piece that is only practice).
    #[serde(default = "yes")]
    pub required: bool,
    /// Minimum and maximum corners.
    pub bounds: (Vec2, Vec2),
    pub solids: Vec<Part>,
    #[serde(default)]
    pub hazards: Vec<Part>,
    #[serde(default)]
    pub enemies: Vec<EnemySlot>,
    /// The first is the way in, the last the way out.
    pub sockets: Vec<Socket>,
    #[serde(default)]
    pub notices: Vec<Notice>,
    /// Where the blob starts, for the first piece.
    #[serde(default)]
    pub spawn: Option<Vec2>,
}

impl Piece {
    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    /// The piece as a chunk, for the editor. Ramps and caps become plain
    /// convex shapes.
    pub fn to_chunk(&self) -> Chunk {
        Chunk {
            id: self.id.clone(),
            meta: Meta {
                generator: "hand-built".to_string(),
                ..Meta::default()
            },
            bounds: self.bounds,
            solids: self.solids.iter().flat_map(Part::shapes).collect(),
            hazards: self.hazards.iter().flat_map(Part::shapes).collect(),
            pickups: Vec::new(),
            overheal: Vec::new(),
            enemies: self.enemies.clone(),
            sockets: self.sockets.clone(),
            reward_slots: Vec::new(),
            routes: Vec::new(),
            via: Vec::new(),
            spawn: self.spawn,
            view: None,
            waves: Vec::new(),
            notices: self.notices.clone(),
        }
    }

    /// This piece with the geometry, enemies, openings and signs of an
    /// edited chunk. What the editor did not change keeps its original form
    /// (a ramp stays a ramp); what it did becomes plain shapes. The lesson,
    /// its skills and its other settings are kept.
    pub fn with_chunk(&self, chunk: &Chunk) -> Piece {
        let before = self.to_chunk();
        let parts = |old: &[Part], was: &[Shape], now: &[Shape]| -> Vec<Part> {
            if was == now {
                return old.to_vec();
            }
            now.iter()
                .map(|shape| match shape {
                    Shape::Rect(min, max) => Part::Rect(*min, *max),
                    Shape::Poly(v) => Part::Poly(v.clone()),
                })
                .collect()
        };
        Piece {
            bounds: chunk.bounds,
            solids: parts(&self.solids, &before.solids, &chunk.solids),
            hazards: parts(&self.hazards, &before.hazards, &chunk.hazards),
            enemies: chunk.enemies.clone(),
            sockets: chunk.sockets.clone(),
            notices: chunk.notices.clone(),
            spawn: chunk.spawn,
            ..self.clone()
        }
    }

    /// The piece as RON, for saving.
    pub fn to_ron(&self) -> String {
        let config = ron::ser::PrettyConfig::new()
            .depth_limit(4)
            .separate_tuple_members(false)
            .struct_names(false);
        let mut text = ron::ser::to_string_pretty(self, config).expect("pieces serialise");
        text.push('\n');
        text
    }

    fn entry(&self) -> Result<&Socket, ChunkError> {
        self.sockets
            .first()
            .ok_or_else(|| problem(&self.id, "has no sockets"))
    }

    fn exit(&self) -> Result<&Socket, ChunkError> {
        self.sockets
            .last()
            .ok_or_else(|| problem(&self.id, "has no sockets"))
    }
}

fn problem(id: &str, what: &str) -> ChunkError {
    ChunkError::Invalid(vec![format!("piece {id} {what}")])
}

/// The order of the pieces, from `assets/tutorial/tutorial.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TutorialParams {
    /// Piece file names (without `.ron`), first lesson first.
    pub pieces: Vec<String>,
}

impl TutorialParams {
    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// Where one piece sits in the joined stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub id: String,
    pub teaches: String,
    pub skills: Vec<Skill>,
    pub required: bool,
    /// Its bounds in the stage.
    pub bounds: (Vec2, Vec2),
    /// The middle of its way in, and just inside it: the bots start here.
    pub entry: Vec2,
    /// The middle of its way out.
    pub exit: Vec2,
    /// Just inside its way out: the blob has finished the piece there.
    pub finish: Vec2,
    /// Where the blob stands to start the piece: just inside the way in.
    pub start: Vec2,
}

/// The pieces joined into one stage.
#[derive(Clone, Debug)]
pub struct Tutorial {
    /// The whole stage: its openings are the way in (first socket) and the
    /// way out (last socket); the game seals the first and plays to the last.
    pub chunk: Chunk,
    /// Every sign, in stage coordinates, with `number` its place in the row.
    pub notices: Vec<(usize, Notice)>,
    pub spans: Vec<Span>,
}

/// How far inside a socket the blob stands to start a piece.
const START_INSET: f32 = 1.5;

impl Tutorial {
    /// Joins `pieces` end to end. Each piece's way out meets the next one's
    /// way in: the sockets must be on opposite sides and as wide as each
    /// other, and the pieces slide so the openings coincide.
    pub fn join(pieces: &[Piece], params: &ChunkParams) -> Result<Self, ChunkError> {
        let first = pieces
            .first()
            .ok_or_else(|| problem("tutorial", "is empty"))?;
        let mut shift = Vec2::ZERO;
        let mut chunk = Chunk {
            id: "tutorial".to_string(),
            meta: Meta {
                generator: "hand-built".to_string(),
                ..Meta::default()
            },
            bounds: first.bounds,
            solids: Vec::new(),
            hazards: Vec::new(),
            pickups: Vec::new(),
            overheal: Vec::new(),
            enemies: Vec::new(),
            sockets: Vec::new(),
            reward_slots: Vec::new(),
            routes: Vec::new(),
            via: Vec::new(),
            spawn: first.spawn,
            view: None,
            waves: Vec::new(),
            notices: Vec::new(),
        };
        let mut notices = Vec::new();
        let mut spans = Vec::new();
        let mut previous: Option<(Socket, Vec2, (Vec2, Vec2))> = None;
        let (mut min, mut max) = first.bounds;
        for piece in pieces {
            let entry = *piece.entry()?;
            if let Some((out, out_shift, out_bounds)) = &previous {
                if opposite(out.side) != entry.side {
                    return Err(problem(
                        &piece.id,
                        &format!(
                            "way in is on the {:?} but the last way out on the {:?}",
                            entry.side, out.side
                        ),
                    ));
                }
                if (out.width - entry.width).abs() > params.snap_epsilon {
                    return Err(problem(
                        &piece.id,
                        &format!(
                            "way in is {} m wide, the last way out {} m",
                            entry.width, out.width
                        ),
                    ));
                }
                // Where the last opening is, in the stage; slide this piece
                // so its way in is there.
                let (a, _) = out.ends(*out_bounds);
                let (b, _) = entry.ends(piece.bounds);
                shift = a + *out_shift - b;
            }
            let at = |p: Vec2| p + shift;
            chunk.solids.extend(
                piece
                    .solids
                    .iter()
                    .flat_map(Part::shapes)
                    .map(|s| shifted(&s, shift)),
            );
            chunk.hazards.extend(
                piece
                    .hazards
                    .iter()
                    .flat_map(Part::shapes)
                    .map(|s| shifted(&s, shift)),
            );
            chunk.enemies.extend(
                piece
                    .enemies
                    .iter()
                    .map(|e| EnemySlot { at: at(e.at), ..*e }),
            );
            for notice in &piece.notices {
                notices.push((
                    notices.len() + 1,
                    Notice {
                        at: at(notice.at),
                        ..notice.clone()
                    },
                ));
            }
            let exit = *piece.exit()?;
            let (ea, eb) = entry.ends(piece.bounds);
            let (xa, xb) = exit.ends(piece.bounds);
            let middle = |a: Vec2, b: Vec2| at((a + b) * 0.5);
            spans.push(Span {
                id: piece.id.clone(),
                teaches: piece.teaches.clone(),
                skills: piece.skills.clone(),
                required: piece.required,
                bounds: (at(piece.bounds.0), at(piece.bounds.1)),
                entry: middle(ea, eb),
                exit: middle(xa, xb),
                finish: middle(xa, xb) + exit.inward() * START_INSET,
                start: middle(ea, eb) + entry.inward() * START_INSET,
            });
            min = min.min(at(piece.bounds.0));
            max = max.max(at(piece.bounds.1));
            previous = Some((exit, shift, piece.bounds));
        }
        let (last_exit, last_shift, last_bounds) = previous.expect("at least one piece");
        let entry = *first.entry()?;
        if entry.side != Side::Left || last_exit.side != Side::Right {
            return Err(problem(
                &first.id,
                "the stage has to run left to right: first way in on the Left, last way out on the Right",
            ));
        }
        if min.x != first.bounds.0.x || max.x != last_bounds.1.x + last_shift.x {
            return Err(problem(
                &first.id,
                "a piece sticks out past the stage's first or last opening",
            ));
        }
        chunk.bounds = (min, max);
        chunk.sockets = vec![
            entry,
            Socket {
                at: last_exit.at + last_shift.y,
                ..last_exit
            },
        ];
        chunk.spawn = first.spawn.or(Some(spans[0].start));
        chunk.validate(params)?;
        Ok(Self {
            chunk,
            notices,
            spans,
        })
    }

    /// Reads the piece files `params` lists, from `dir`.
    pub fn load(dir: &Path, chunk_params: &ChunkParams) -> Result<Self, ChunkError> {
        let list = std::fs::read_to_string(dir.join("tutorial.ron"))
            .map_err(|e| ChunkError::Io(format!("tutorial.ron: {e}")))?;
        let list = TutorialParams::from_ron(&list)?;
        let pieces = list
            .pieces
            .iter()
            .map(|name| {
                let path = dir.join(format!("{name}.ron"));
                let text = std::fs::read_to_string(&path)
                    .map_err(|e| ChunkError::Io(format!("{}: {e}", path.display())))?;
                Piece::from_ron(&text).map_err(|e| ChunkError::Parse(format!("{name}: {e}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::join(&pieces, chunk_params)
    }

    /// Joins the pieces from texts: `list` is `tutorial.ron` and `piece`
    /// gives the text of a piece by name (the web build bakes them in).
    pub fn from_texts(
        list: &str,
        piece: impl Fn(&str) -> Option<String>,
        chunk_params: &ChunkParams,
    ) -> Result<Self, ChunkError> {
        let list = TutorialParams::from_ron(list)?;
        let pieces = list
            .pieces
            .iter()
            .map(|name| {
                let text = piece(name)
                    .ok_or_else(|| ChunkError::Io(format!("tutorial piece {name} is missing")))?;
                Piece::from_ron(&text).map_err(|e| ChunkError::Parse(format!("{name}: {e}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::join(&pieces, chunk_params)
    }

    /// The stage as a simulation.
    pub fn level(&self) -> Level {
        self.chunk.level()
    }

    /// A simulation of the stage with the blob at `at`.
    pub fn sim_at(&self, at: Vec2) -> Sim {
        self.chunk.sim_at(at)
    }
}

fn opposite(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
        Side::Top => Side::Bottom,
        Side::Bottom => Side::Top,
    }
}

fn shifted(shape: &Shape, by: Vec2) -> Shape {
    match shape {
        Shape::Rect(a, b) => Shape::Rect(*a + by, *b + by),
        Shape::Poly(v) => Shape::Poly(v.iter().map(|p| *p + by).collect()),
    }
}
