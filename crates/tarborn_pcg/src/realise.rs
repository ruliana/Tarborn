//! The realiser: turns a [`Derivation`] into a chunk.
//!
//! Every chunk is a line. A flat lead-in, the derivation's situations in
//! order, a flat lead-out; the entry on the left and the exit on the right,
//! both at floor level, so any chunk can follow any other. Each situation's
//! [`Template`] builds one stretch of geometry from its numbers at the
//! chunk's difficulty. What the numbers are is data; what shape they make is
//! here, and the bots (not this code) decide whether it can be played.

use std::path::Path;

use serde::{Deserialize, Serialize};

use glam::Vec2;
use tarborn_sim::SurfaceKind;

use crate::Rng;
use crate::chunk::{
    CHUNK_FORMAT, Chunk, ChunkError, ChunkParams, EnemyKind, EnemySlot, Gate, Meta, PropSlot,
    Shape, Side, Socket, SocketKind, State,
};
use crate::feature::Feature;
use crate::grammar::{Derivation, Situation, SituationSet, Template};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/realise.ron");

/// Tunables for realising, from `assets/pcg/realise.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RealiseParams {
    pub lead: f32,
    pub room_height: f32,
    pub ceiling: f32,
    pub floor_depth: f32,
    pub margin: f32,
    pub runout: f32,
    pub wall: f32,
    pub socket_at: f32,
    pub socket_width: f32,
    pub spawn_x: f32,
    pub spawn_y: f32,
    pub spread: f32,
    pub set: String,
    pub generator: String,
    pub prop_w: f32,
    pub prop_h: f32,
    pub dummy_lift: f32,
}

impl Default for RealiseParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/realise.ron is valid")
    }
}

impl RealiseParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// The chunk a derivation describes, compiled and ready to validate. Its id
/// is `gen-<seed>`; the generator renames it when it keeps it. The same
/// derivation always gives the same chunk. Refuses a derivation that names
/// an unknown situation.
pub fn realise(
    d: &Derivation,
    set: &SituationSet,
    params: &RealiseParams,
    chunk: &ChunkParams,
) -> Result<Chunk, String> {
    let mut rng = Rng::new(d.seed);
    let mut out = Piece::default();
    out.features
        .push(floor(0.0, params.lead, params.floor_depth));
    let mut cursor = params.lead;
    for name in &d.situations {
        let situation = set
            .get(name)
            .ok_or_else(|| format!("unknown situation {name}"))?;
        let mut b = Builder {
            situation,
            difficulty: d.difficulty,
            rng: &mut rng,
            params,
            chunk,
            x: cursor,
        };
        let piece = b.build();
        cursor += piece.width;
        out.features.extend(piece.features);
        out.props.extend(piece.props);
        out.enemies.extend(piece.enemies);
    }
    let cell = chunk.cell;
    let width = ((cursor + params.lead) / cell).ceil() * cell;
    out.features.push(floor(cursor, width, params.floor_depth));
    let top = params.room_height;
    let opening = params.socket_at + params.socket_width * 0.5;
    out.features.push(Feature::Rect(
        Vec2::new(0.0, opening),
        Vec2::new(params.wall, top - params.ceiling),
    ));
    out.features.push(Feature::Rect(
        Vec2::new(width - params.wall, opening),
        Vec2::new(width, top - params.ceiling),
    ));
    out.features.push(Feature::Rect(
        Vec2::new(0.0, top - params.ceiling),
        Vec2::new(width, top),
    ));

    let mut tags: Vec<String> = Vec::new();
    for name in &d.situations {
        if !tags.contains(name) {
            tags.push(name.clone());
        }
    }
    let socket = |side, gate| Socket {
        side,
        at: params.socket_at,
        width: params.socket_width,
        kind: SocketKind::Walk,
        gate,
    };
    let mut c = Chunk {
        format: CHUNK_FORMAT,
        id: format!("gen-{}", d.seed),
        meta: Meta {
            seed: d.seed,
            derivation: d.situations.join(" > "),
            generator: params.generator.clone(),
            set: Some(params.set.clone()),
            source: Some(d.to_ron()),
        },
        bounds: (Vec2::new(0.0, -params.floor_depth), Vec2::new(width, top)),
        features: out.features,
        solids: Vec::new(),
        hazards: Vec::new(),
        coats: Vec::new(),
        water: Vec::new(),
        props: out.props,
        paints: Vec::new(),
        situations: tags,
        enemies: out.enemies,
        sockets: vec![
            socket(Side::Left, Gate::Entry),
            socket(Side::Right, Gate::Exit),
        ],
        spawn: Some(Vec2::new(params.spawn_x, params.spawn_y)),
        view: None,
        waves: Vec::new(),
        notices: Vec::new(),
    };
    c.compile(chunk);
    Ok(c)
}

/// One stretch of a chunk, in the chunk's own coordinates.
#[derive(Default)]
struct Piece {
    features: Vec<Feature>,
    props: Vec<PropSlot>,
    enemies: Vec<EnemySlot>,
    /// How far along the chunk it reaches, margins included.
    width: f32,
}

/// A hole in the floor: dry, or filled with water.
struct Hole {
    a: f32,
    b: f32,
    depth: f32,
    water: bool,
}

/// A slab of floor from `a` to `b`, down to `depth`.
fn floor(a: f32, b: f32, depth: f32) -> Feature {
    Feature::Rect(Vec2::new(a, -depth), Vec2::new(b, 0.0))
}

/// The floor from `x0` to `x1` with `holes` cut out of it (in order, none
/// touching), each with its bottom and its water.
fn floor_with_holes(x0: f32, x1: f32, holes: &[Hole], depth: f32) -> Vec<Feature> {
    let mut out = Vec::new();
    let mut at = x0;
    for h in holes {
        out.push(floor(at, h.a, depth));
        out.push(Feature::Rect(
            Vec2::new(h.a, -depth),
            Vec2::new(h.b, -h.depth),
        ));
        if h.water {
            let v = Vec2::new;
            out.push(Feature::Water(vec![
                v(h.a, -h.depth),
                v(h.b, -h.depth),
                v(h.b, 0.0),
                v(h.a, 0.0),
            ]));
        }
        at = h.b;
    }
    out.push(floor(at, x1, depth));
    out
}

struct Builder<'a> {
    situation: &'a Situation,
    difficulty: f32,
    rng: &'a mut Rng,
    params: &'a RealiseParams,
    chunk: &'a ChunkParams,
    /// Where the stretch starts.
    x: f32,
}

impl Builder<'_> {
    /// The situation's number `key` at the chunk's difficulty, moved by up
    /// to `spread` either way.
    fn num(&mut self, key: &str) -> f32 {
        let (lo, hi) = self.situation.numbers[key];
        let jitter = (self.rng.unit() * 2.0 - 1.0) * self.params.spread;
        let t = (self.difficulty + jitter).clamp(0.0, 1.0);
        lo + (hi - lo) * t
    }

    /// A count: the number rounded, at least one.
    fn count(&mut self, key: &str) -> usize {
        self.num(key).round().max(1.0) as usize
    }

    fn prop(&mut self, x: f32, y: f32) -> PropSlot {
        let materials = &self.situation.materials;
        let material = materials[self.rng.below(materials.len())].clone();
        let (w, h) = (self.params.prop_w, self.params.prop_h);
        PropSlot {
            shape: Shape::Rect(Vec2::new(x - w * 0.5, y), Vec2::new(x + w * 0.5, y + h)),
            material,
        }
    }

    fn build(&mut self) -> Piece {
        let p = self.params;
        let (x0, margin, depth) = (self.x, p.margin, p.floor_depth);
        let xs = x0 + margin;
        let mut piece = Piece::default();
        let inner = match self.situation.template {
            Template::BounceRun => self.bounce_run(xs, &mut piece),
            Template::WallKickShaft => self.wall_kick_shaft(xs, &mut piece),
            Template::CritterLadder => self.critter_ladder(xs, &mut piece),
            Template::SlamPit => self.slam_pit(xs, &mut piece),
            Template::BurstGap => self.burst_gap(xs, &mut piece),
            Template::CeilingRicochet => self.ceiling_ricochet(xs, &mut piece),
            Template::SlickRamp => self.slick_ramp(xs, &mut piece),
            Template::HazardThreading => self.hazard_threading(xs, &mut piece),
        };
        piece.width = margin + inner.width + margin;
        // The floor under the stretch: flat except where it has holes.
        let mut holes = inner.holes;
        holes.sort_by(|a, b| a.a.total_cmp(&b.a));
        piece
            .features
            .extend(floor_with_holes(x0, x0 + piece.width, &holes, depth));
        piece
    }

    fn bounce_run(&mut self, xs: f32, piece: &mut Piece) -> Inner {
        let n = self.count("bumps");
        let (pitch, bump_h, bump_w, lift) = (
            self.num("pitch"),
            self.num("bump_h"),
            self.num("bump_w"),
            self.num("prop_lift"),
        );
        let prop_h = self.params.prop_h;
        for i in 0..n {
            let c = xs + pitch * (i as f32 + 0.5);
            piece.features.push(Feature::Rect(
                Vec2::new(c - bump_w * 0.5, 0.0),
                Vec2::new(c + bump_w * 0.5, bump_h),
            ));
            let above = self.prop(c, bump_h + lift);
            piece.props.push(above);
            if i + 1 < n {
                let between = self.prop(c + pitch * 0.5, 0.0);
                piece.props.push(between);
            }
        }
        let _ = prop_h;
        Inner::width(pitch * n as f32)
    }

    fn wall_kick_shaft(&mut self, xs: f32, piece: &mut Piece) -> Inner {
        let (height, step_h, step_w, top_w) = (
            self.num("height"),
            self.num("step_h"),
            self.num("step_w"),
            self.num("top_w"),
        );
        let stairs = ((height / step_h).ceil() as usize).saturating_sub(1);
        for i in 0..stairs {
            let a = xs + step_w * i as f32;
            piece.features.push(Feature::Rect(
                Vec2::new(a, 0.0),
                Vec2::new(a + step_w, step_h * (i + 1) as f32),
            ));
        }
        let top = xs + step_w * stairs as f32;
        piece.features.push(Feature::Rect(
            Vec2::new(top, 0.0),
            Vec2::new(top + top_w, height),
        ));
        let on_top = self.prop(top + top_w * 0.5, height + self.params.dummy_lift);
        piece.props.push(on_top);
        Inner::width(step_w * stairs as f32 + top_w + self.params.runout)
    }

    fn critter_ladder(&mut self, xs: f32, piece: &mut Piece) -> Inner {
        let n = self.count("rungs");
        let (rung_h, plat_w, gap) = (self.num("rung_h"), self.num("plat_w"), self.num("gap"));
        for i in 0..n {
            let a = xs + (plat_w + gap) * i as f32;
            let top = rung_h * (i + 1) as f32;
            piece
                .features
                .push(Feature::Rect(Vec2::new(a, 0.0), Vec2::new(a + plat_w, top)));
            let centre = a + plat_w * 0.5;
            let hung = self.prop(centre, top + 1.4);
            piece.props.push(hung);
            if i % 2 == 1 {
                piece.enemies.push(EnemySlot {
                    kind: EnemyKind::Dummy,
                    at: Vec2::new(centre, top + self.params.dummy_lift),
                    facing: -1.0,
                    state: State::Unaware,
                });
            }
        }
        Inner::width((plat_w + gap) * n as f32 + self.params.runout)
    }

    fn slam_pit(&mut self, xs: f32, piece: &mut Piece) -> Inner {
        let (pit_w, depth, ramp_w, cushion_w) = (
            self.num("pit_w"),
            self.num("depth"),
            self.num("ramp_w"),
            self.num("cushion_w"),
        );
        let v = Vec2::new;
        let end = xs + pit_w;
        piece.features.push(Feature::Ramp {
            from: v(end - ramp_w, -depth),
            to: v(end, 0.0),
            base: -depth,
        });
        let coat = self.chunk.coat_height;
        let a = xs + 0.5;
        piece.features.push(Feature::Patch(
            SurfaceKind::Bouncy,
            vec![
                v(a, -depth),
                v(a + cushion_w, -depth),
                v(a + cushion_w, -depth + coat),
                v(a, -depth + coat),
            ],
        ));
        let hung = self.prop(xs + pit_w * 0.5, 0.5);
        piece.props.push(hung);
        Inner {
            width: pit_w,
            holes: vec![Hole {
                a: xs,
                b: end,
                depth,
                water: false,
            }],
        }
    }

    fn burst_gap(&mut self, xs: f32, piece: &mut Piece) -> Inner {
        let (gap_w, span, pillar_w, depth) = (
            self.num("gap_w"),
            self.num("span"),
            self.num("pillar_w"),
            self.num("depth"),
        );
        let pillars = (gap_w / span).ceil() as usize - 1;
        for j in 0..pillars {
            let c = xs + gap_w * (j + 1) as f32 / (pillars + 1) as f32;
            piece.features.push(Feature::Rect(
                Vec2::new(c - pillar_w * 0.5, -depth),
                Vec2::new(c + pillar_w * 0.5, 0.0),
            ));
        }
        let over = self.prop(xs + gap_w * 0.5, 1.5);
        piece.props.push(over);
        Inner {
            width: gap_w,
            holes: vec![Hole {
                a: xs,
                b: xs + gap_w,
                depth,
                water: true,
            }],
        }
    }

    fn ceiling_ricochet(&mut self, xs: f32, piece: &mut Piece) -> Inner {
        let (length, clearance, pool_w) = (
            self.num("length"),
            self.num("clearance"),
            self.num("pool_w"),
        );
        let p = self.params;
        piece.features.push(Feature::Rect(
            Vec2::new(xs, clearance),
            Vec2::new(xs + length, p.room_height - p.ceiling),
        ));
        let mid = xs + length * 0.5;
        let hung = self.prop(xs + length * 0.3, clearance - p.prop_h);
        piece.props.push(hung);
        Inner {
            width: length,
            holes: vec![Hole {
                a: mid - pool_w * 0.5,
                b: mid + pool_w * 0.5,
                depth: p.floor_depth - 2.0,
                water: true,
            }],
        }
    }

    fn slick_ramp(&mut self, xs: f32, piece: &mut Piece) -> Inner {
        let (run, rise, plateau, oil) = (
            self.num("run"),
            self.num("rise"),
            self.num("plateau"),
            self.num("oil").clamp(0.0, 1.0),
        );
        let v = Vec2::new;
        piece.features.push(Feature::Ramp {
            from: v(xs, 0.0),
            to: v(xs + run, rise),
            base: 0.0,
        });
        piece
            .features
            .push(Feature::Rect(v(xs + run, 0.0), v(xs + run + plateau, rise)));
        piece.features.push(Feature::Ramp {
            from: v(xs + run + plateau, rise),
            to: v(xs + 2.0 * run + plateau, 0.0),
            base: 0.0,
        });
        if oil > 0.0 {
            // A slab of oil on the middle of the way up.
            let (a, b) = (xs + run * (0.5 - oil * 0.5), xs + run * (0.5 + oil * 0.5));
            let y = |x: f32| rise * (x - xs) / run;
            let c = self.chunk.coat_height;
            piece.features.push(Feature::Patch(
                SurfaceKind::Slippery,
                vec![v(a, y(a)), v(b, y(b)), v(b, y(b) + c), v(a, y(a) + c)],
            ));
        }
        let on_ramp = self.prop(xs + run * 0.5, rise * 0.5);
        piece.props.push(on_ramp);
        let on_top = self.prop(xs + run + plateau * 0.5, rise);
        piece.props.push(on_top);
        Inner::width(2.0 * run + plateau)
    }

    fn hazard_threading(&mut self, xs: f32, piece: &mut Piece) -> Inner {
        let n = self.count("strips");
        let (strip_w, pitch, strip_h, pool_w) = (
            self.num("strip_w"),
            self.num("pitch"),
            self.num("strip_h"),
            self.num("pool_w"),
        );
        let v = Vec2::new;
        for i in 0..n {
            let c = xs + pitch * (i as f32 + 0.5);
            let (a, b) = (c - strip_w * 0.5, c + strip_w * 0.5);
            piece.features.push(Feature::Hazard(vec![
                v(a, 0.0),
                v(b, 0.0),
                v(b, strip_h),
                v(a, strip_h),
            ]));
            let above = self.prop(c, strip_h + 1.4);
            piece.props.push(above);
        }
        let pool_a = xs + pitch * n as f32;
        Inner {
            width: pitch * n as f32 + pool_w,
            holes: vec![Hole {
                a: pool_a,
                b: pool_a + pool_w,
                depth: self.params.floor_depth - 2.0,
                water: true,
            }],
        }
    }
}

/// What a template builds: how wide, and the holes in the floor under it.
struct Inner {
    width: f32,
    holes: Vec<Hole>,
}

impl Inner {
    fn width(width: f32) -> Self {
        Self {
            width,
            holes: Vec::new(),
        }
    }
}
