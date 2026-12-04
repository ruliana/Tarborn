//! The movement vocabulary. [`MoveKind`] is the whole list of moves; each
//! move's numbers live in `moves.ron` under its kind, and its code lives in
//! one module in this directory.

pub mod bounce;
pub mod cling;
pub mod form;
pub mod ground;
pub mod lunge;
pub mod slam;
pub mod state;
pub mod steer;

use std::sync::OnceLock;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::DT;
use crate::blob::{Blob, Rebound};
use crate::event::Event;
use crate::fuel::FuelBonus;
use crate::intent::Intent;
use crate::ladder::{Rung, SkillLadder};
use crate::sim::Params;
use state::{Hold, MoveState, Press};

const BUILT_IN: &str = include_str!("../../../tarborn/assets/moves.ron");

/// Every move Tar can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MoveKind {
    Roll,
    Hop,
    Jump,
    HighJump,
    PinballBounce,
    TimedBounce,
    ShrinkBounce,
    Cling,
    WallKick,
    CeilingKick,
    ShrinkKick,
    Lunge,
    Slam,
}

/// The single door for move speed: every move leaves through one of these.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Launch {
    /// Velocity added to the body.
    pub velocity: Vec2,
    pub kind: MoveKind,
    pub rung: Rung,
}

/// A move happened.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveEvent {
    pub kind: MoveKind,
    pub rung: Rung,
    pub launch: Launch,
}

/// Applies the skill ladder's gain, then the fuel bonus, to a launch. Every
/// move's speed passes through here exactly once.
pub fn resolve_launch(base: Launch, ladder: &SkillLadder, bonus: FuelBonus) -> Launch {
    Launch {
        velocity: base.velocity * ladder.gain(base.rung) * bonus.jump,
        ..base
    }
}

/// Everything in `moves.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveParams {
    /// Upward speed of a plain jump, in metres per second.
    pub jump_speed: f32,
    pub landing: LandingParams,
    pub hop: HopParams,
    pub high_jump: HighJumpParams,
    pub pinball: PinballParams,
    pub kick: KickParams,
    pub slam: SlamParams,
    pub lunge: LungeParams,
    pub form: FormParams,
    pub steer: SteerParams,
}

/// Expand pressed near the floor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LandingParams {
    /// A press this long before landing waits for the landing.
    pub buffer_time: f32,
    /// A landing counts after this long in the air.
    pub min_air_time: f32,
    /// A touchdown is a landing event at this impact speed (m/s) or more.
    pub min_impact: f32,
    /// A timed bounce leaves at least this share of the impact speed.
    pub impact_share: f32,
    /// A shrink-expand is this much stronger than an expand.
    pub shrink_gain: f32,
}

/// Shrink then release.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HopParams {
    pub speed: f32,
    pub base: f32,
    pub gain: f32,
    pub limit: f32,
    pub chain_window: f32,
    pub buffer_time: f32,
}

/// Shrink held, then Expand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HighJumpParams {
    pub gain: f32,
    pub hold_time: f32,
}

/// Expand held in the air.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinballParams {
    /// Expand held this long through a jump (not pressed in the air) is
    /// pinball intent: a tap on the floor is only a jump.
    pub hold_time: f32,
    pub gain: f32,
    pub wall_lift: f32,
}

/// Expand while clinging.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KickParams {
    pub speed: f32,
    pub shrink_gain: f32,
    pub angle_slide: f32,
    pub angle_instant: f32,
}

/// Expand in the air with the stick down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlamParams {
    pub speed: f32,
    pub stick_down: f32,
}

/// Expand in the air at an enemy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LungeParams {
    pub speed: f32,
    pub range: f32,
    pub aim_angle: f32,
    pub max_time: f32,
    pub exit_keep: f32,
    pub down_reach: f32,
    pub floor_clearance: f32,
}

/// The body's size while Shrink is held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormParams {
    pub shrink_scale: f32,
    pub shrink_time: f32,
    pub expand_time: f32,
}

/// Stick-driven movement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SteerParams {
    pub momentum: f32,
    pub roll_cap: f32,
    pub control: f32,
    pub responsive_roll_share: f32,
    pub steer_pause: f32,
    pub coyote_time: f32,
    pub rest_speed: f32,
    pub deadzone: f32,
    pub stand_normal_y: f32,
}

impl MoveParams {
    /// The tuning built into the binary (a copy of `moves.ron`).
    pub fn built_in() -> &'static MoveParams {
        static PARAMS: OnceLock<MoveParams> = OnceLock::new();
        PARAMS.get_or_init(|| ron::from_str(BUILT_IN).expect("built-in moves.ron is valid"))
    }
}

/// What the moves decided this tick.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Velocity to add to the body, each already through `resolve_launch`.
    pub launches: Vec<Launch>,
    pub events: Vec<Event>,
}

impl Outcome {
    fn emit(&mut self, launch: Launch, ladder: &SkillLadder, bonus: FuelBonus) {
        let launch = resolve_launch(launch, ladder, bonus);
        self.events.push(Event::Move(MoveEvent {
            kind: launch.kind,
            rung: launch.rung,
            launch,
        }));
        self.launches.push(launch);
    }
}

fn ticks(seconds: f32) -> u64 {
    (seconds / DT).round() as u64
}

/// What the moves stage needs to know about the world around Tar.
pub struct Surroundings<'a> {
    /// Normal of a knocked-out critter underfoot, if any.
    pub foothold: Option<Vec2>,
    /// Centres of the awake enemies a lunge could aim at.
    pub targets: &'a [Vec2],
    /// Whether the floor is close enough that a press should land, not lunge.
    pub floor_close: bool,
}

/// The moves stage: reads the stick and buttons, remembers what needs
/// remembering, and says which moves happen this tick.
pub fn tick(
    state: &mut MoveState,
    blob: &mut Blob,
    intent: &Intent,
    params: &Params,
    bonus: FuelBonus,
    tick: u64,
    around: &Surroundings,
) -> Outcome {
    state.held = None;
    let out = decide(state, blob, intent, params, bonus, tick, around);
    // Held moves carry Tar here and nowhere else.
    if let Some(Hold {
        velocity: Some(v), ..
    }) = state.held
    {
        blob.set_velocity(v);
    }
    out
}

fn decide(
    state: &mut MoveState,
    blob: &mut Blob,
    intent: &Intent,
    params: &Params,
    bonus: FuelBonus,
    tick: u64,
    around: &Surroundings,
) -> Outcome {
    let mp = &params.moves;
    let ladders = &params.ladders;
    let mut out = Outcome::default();
    // A knocked-out critter is a floor too.
    let floor = blob.support_normal().or(around.foothold);
    let grounded = floor.is_some();

    // Where Tar has been.
    if let Some(normal) = floor {
        if state.airborne_ticks as f32 * DT >= mp.landing.min_air_time {
            state.contact = Some(tick.saturating_sub(1));
            state.impact = (-state.air_velocity.dot(normal)).max(0.0);
        }
        state.airborne_ticks = 0;
        state.ticks_since_floor = 0;
        state.coyote_spent = false;
        state.lunge_spent = false;
    } else {
        state.airborne_ticks += 1;
        state.ticks_since_floor += 1;
        state.air_velocity = blob.velocity();
    }

    // What the buttons are doing.
    let shrink_was = state.shrink_ticks;
    state.shrink_ticks = if intent.shrink.held {
        shrink_was + 1
    } else {
        0
    };
    let released = intent.shrink.released && shrink_was > 0;
    if !intent.shrink.held {
        state.sprung = false;
    }
    state.expand_ticks = if intent.expand.held {
        state.expand_ticks + 1
    } else {
        0
    };
    if state.expand_ticks == 0 {
        state.pinball_pressed = false;
    }
    if intent.stick.x.abs() > mp.steer.deadzone {
        state.facing = intent.stick.x.signum();
    }
    if intent.expand.pressed {
        state.press = Some(Press {
            tick,
            shrunk: intent.shrink.held,
            shrink_ticks: state.shrink_ticks,
        });
    }
    if released && !intent.expand.pressed {
        state.hop_buffer = Some(tick);
    }

    // A lunge in progress drives Tar and nothing else.
    if lunge::drive(state, blob, &mp.lunge) {
        state.press = None;
        return out;
    }

    // Clinging, and kicking off it.
    cling::tick_recling(state);
    let mut started = false;
    if let Some((cling, launch)) =
        cling::begin(state, blob, grounded, wants_pinball(state, mp), ladders)
    {
        state.cling = Some(cling);
        state.lunge_spent = false;
        out.events.push(Event::Move(MoveEvent {
            kind: launch.kind,
            rung: launch.rung,
            launch,
        }));
        started = true;
    }
    if let (Some(press), true) = (state.press, state.cling.is_some())
        && let Some(launch) = cling::kick(
            state,
            press,
            intent,
            mp,
            ladders,
            blob.params.ceiling_normal_y,
            params.cling.recling_time,
        )
    {
        state.press = None;
        blob.set_velocity(Vec2::ZERO);
        out.emit(launch, &ladders.wall, bonus);
        state.coyote_spent = true;
        state.steer_pause = mp.steer.steer_pause;
        return out;
    }
    // Pinball mode wins over a cling it finds Tar in: let go and bounce.
    if wants_pinball(state, mp)
        && let Some(held) = state.cling.take()
    {
        cling::end(state, &held, params.cling.recling_time);
    }
    if state.cling.is_some() {
        cling::hold(state, blob, grounded, &params.cling, started);
        if state.cling.is_some() {
            return out;
        }
    }

    // Moves off the floor and out of the air.
    let coyote =
        u64::from(state.ticks_since_floor) <= ticks(mp.steer.coyote_time) && !state.coyote_spent;
    let floor_ok = grounded || coyote;
    let normal = floor.unwrap_or(Vec2::Y);
    let mut launched = false;
    if let Some(press) = state.press {
        let lunge = (!floor_ok && !around.floor_close && press.tick == tick)
            .then(|| {
                lunge::allowed(state, intent, mp.slam.stick_down)
                    .then(|| {
                        lunge::pick(
                            blob.center(),
                            intent.stick,
                            around.targets,
                            &mp.lunge,
                            ladders,
                        )
                    })
                    .flatten()
            })
            .flatten();
        if let Some((launch, left)) = lunge {
            blob.set_velocity(Vec2::ZERO);
            out.emit(launch, &ladders.landing, bonus);
            let velocity = out.launches.last().map_or(launch.velocity, |l| l.velocity);
            state.lunge = Some(state::Lunging { left, velocity });
            state.held = Some(Hold {
                velocity: None,
                friction_scale: 1.0,
            });
            state.lunge_spent = true;
            state.press = None;
            launched = true;
        } else if !floor_ok && press.tick == tick && intent.stick.y < -mp.slam.stick_down {
            out.emit(slam::slam(mp, ladders), &ladders.landing, bonus);
            state.press = None;
            launched = true;
        } else if !floor_ok && !around.floor_close && press.tick == tick {
            // Expand in the air with nothing to land on or lunge at starts
            // pinball mode, which lasts while Expand is held.
            state.press = None;
            state.pinball_pressed = true;
        } else if floor_ok {
            let offset = state.contact.map(|c| press.tick as i64 - c as i64);
            let rung = offset.map_or(
                Rung {
                    index: 0,
                    of: ladders.landing.rungs.len(),
                },
                |o| ladders.landing.rung_for(o as f32 * DT),
            );
            let launch = if rung.index > 0 {
                bounce::timed(press, rung, normal, state.impact, mp)
            } else {
                ground::jump(press, normal, mp, ladders)
            };
            blob.cancel_along(normal);
            out.emit(launch, &ladders.landing, bonus);
            state.press = None;
            state.sprung = true;
            launched = true;
        } else if tick.saturating_sub(press.tick) > ticks(mp.landing.buffer_time) {
            state.press = None;
        }
    }
    if let Some(at) = state.hop_buffer {
        if launched || tick.saturating_sub(at) > ticks(mp.hop.buffer_time) {
            state.hop_buffer = None;
        } else if floor_ok {
            let vx = blob.velocity().x;
            let launch = ground::hop(
                state,
                intent.stick.x,
                vx,
                tick,
                mp.steer.deadzone,
                mp,
                ladders,
            );
            blob.cancel_along(normal);
            out.emit(launch, &ladders.landing, bonus);
            state.hop_buffer = None;
            launched = true;
        }
    }
    if launched {
        state.coyote_spent = true;
        state.steer_pause = state.steer_pause.max(mp.steer.steer_pause);
    }
    out
}

/// Expand is down in a way that asks for pinball: pressed in the air, or
/// held through a jump long enough.
fn wants_pinball(state: &MoveState, params: &MoveParams) -> bool {
    let held = state.expand_ticks as f32 * DT >= params.pinball.hold_time;
    state.expand_ticks > 0 && (state.pinball_pressed || held)
}

/// Pinball mode: Expand pressed in the air, or held through a jump, makes
/// the body bouncy. A press
/// still waiting for the floor is a timed bounce instead, and a cling or a
/// lunge has Tar already.
pub fn is_bouncy(state: &MoveState, blob: &Blob, params: &MoveParams) -> bool {
    wants_pinball(state, params)
        && state.press.is_none()
        && !state.clinging()
        && !state.lunging()
        && blob.support_normal().is_none()
}

/// After the body stepped: a pinball bounce adds its escalation.
pub fn after_step(
    blob: &Blob,
    rebound: Option<Rebound>,
    params: &Params,
    bonus: FuelBonus,
) -> Outcome {
    let mut out = Outcome::default();
    if let Some(r) = rebound
        && !r.sprung
    {
        let launch = bounce::pinball(
            r.incoming,
            r.normal,
            blob.velocity(),
            &params.moves,
            &params.ladders,
        );
        out.emit(launch, &params.ladders.landing, bonus);
    }
    out
}
