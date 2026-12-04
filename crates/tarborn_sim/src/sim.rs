//! The whole simulated world under the new contracts, and the one place
//! that defines the order things happen in.
//!
//! Each tick runs [`Stage::ORDER`]; each stage is a function in its
//! owner's module. W0 owns this file and it is frozen after W0.

use glam::Vec2;

use crate::DT;
use crate::beat::BeatClock;
use crate::blob::Blob;
use crate::chain::Chain;
use crate::cling::ClingParams;
use crate::critters::{CritterEvent, Critters, RoleBook, TarBody};
use crate::event::Event;
use crate::form::Form;
use crate::fuel::{Fuel, FuelParams};
use crate::hazard::{HazardRegion, HazardZone};
use crate::intent::Intent;
use crate::ladder::SkillLadderSet;
use crate::level::Level;
use crate::motion::{self, Motion};
use crate::moves::state::MoveState;
use crate::moves::{self, MoveParams, form as form_step, steer};
use crate::props::MaterialSet;

/// One step of the pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Input,
    Form,
    Moves,
    Blob,
    Hits,
    Critters,
    World,
    Chain,
    Fuel,
}

impl Stage {
    /// The order a tick runs in.
    pub const ORDER: [Stage; 9] = [
        Stage::Input,
        Stage::Form,
        Stage::Moves,
        Stage::Blob,
        Stage::Hits,
        Stage::Critters,
        Stage::World,
        Stage::Chain,
        Stage::Fuel,
    ];
}

/// Every parameter file the simulation reads.
#[derive(Clone, Debug)]
pub struct Params {
    pub moves: MoveParams,
    pub ladders: SkillLadderSet,
    pub cling: ClingParams,
    pub fuel: FuelParams,
    /// What things are made of (`materials.ron`).
    pub materials: MaterialSet,
    /// Every enemy role (`roles/*.ron`).
    pub roles: RoleBook,
}

impl Params {
    /// The files built into the binary.
    pub fn built_in() -> Self {
        Self {
            moves: MoveParams::built_in().clone(),
            ladders: SkillLadderSet::built_in().clone(),
            cling: ClingParams::built_in().clone(),
            fuel: FuelParams::built_in().clone(),
            materials: MaterialSet::built_in().clone(),
            roles: RoleBook::built_in(),
        }
    }
}

/// The world.
#[derive(Clone, Debug)]
pub struct Sim {
    pub level: Level,
    pub blob: Blob,
    pub params: Params,
    pub form: Form,
    pub motion: Motion,
    /// What the movement stages remember between ticks.
    pub movement: MoveState,
    pub chain: Chain,
    pub fuel: Fuel,
    /// The critters (W3).
    pub critters: Critters,
    /// Hazard regions, until W4 moves them into the level.
    pub hazards: Vec<HazardZone>,
    /// Half the screen around Tar, in metres: what the camera frames.
    pub view: Vec2,
    pub tick: u64,
    /// The musical beat, counted in ticks. The music sets its tempo.
    pub clock: BeatClock,
    /// The stages the last tick ran, in order, when `tracing` is on.
    pub trace: Vec<Stage>,
    pub tracing: bool,
}

impl Sim {
    /// A world with the built-in parameters, Tar at `spawn`.
    pub fn new(level: Level, spawn: Vec2) -> Self {
        let sim_params = crate::SimParams::built_in();
        Self {
            level,
            blob: Blob::new(spawn, sim_params.blob.clone()),
            params: Params::built_in(),
            form: Form::default(),
            motion: Motion::default(),
            movement: MoveState::default(),
            chain: Chain::default(),
            fuel: Fuel::default(),
            critters: Critters::default(),
            hazards: Vec::new(),
            view: sim_params.world.default_view,
            tick: 0,
            clock: BeatClock::default(),
            trace: Vec::new(),
            tracing: false,
        }
    }

    /// Takes new tuning for the blob and the world, for edits made while the
    /// game runs. The blob keeps its point count (a new count takes effect
    /// in the next room).
    pub fn apply(&mut self, params: &crate::SimParams) {
        if params.blob.point_count == self.blob.params.point_count {
            self.blob.params.clone_from(&params.blob);
        }
    }

    /// Advances one fixed tick and returns what happened.
    pub fn step(&mut self, intent: &Intent) -> Vec<Event> {
        self.tick += 1;
        self.trace.clear();
        let bonus = self.params.fuel.bonus(self.fuel.level);
        let mut events = Vec::new();
        let mut launches = Vec::new();
        let mut fed = 0.0;
        for stage in Stage::ORDER {
            if self.tracing {
                self.trace.push(stage);
            }
            match stage {
                Stage::Form => {
                    let held = intent.shrink.held && !self.movement.sprung;
                    form_step::step(
                        &mut self.form,
                        &mut self.blob,
                        held,
                        &self.params.moves.form,
                    );
                }
                Stage::Moves => {
                    let targets: Vec<Vec2> = self
                        .critters
                        .enemies
                        .iter()
                        .filter(|e| !e.condition.is_body())
                        .map(|e| e.pos + Vec2::new(0.0, e.role.size.y * 0.5)) // math: the body's middle
                        .collect();
                    // How far a falling Tar travels before a press now would
                    // be too early for the landing: the buffer's worth of fall.
                    let buffer = self.params.moves.landing.buffer_time;
                    let fall = -self.blob.velocity().y * buffer
                        // math: distance gravity adds over the buffer, g t^2 / 2.
                        - 0.5 * self.blob.params.gravity.y * self.blob.gravity_scale * buffer * buffer;
                    let reach = self.params.moves.lunge.floor_clearance.max(fall);
                    let floor_close = self.blob.floor_within(&self.level, reach);
                    let foothold = self.critters.foothold_under(
                        self.blob.center(),
                        self.blob.params.radius * self.blob.scale,
                    );
                    let out = moves::tick(
                        &mut self.movement,
                        &mut self.blob,
                        intent,
                        &self.params,
                        bonus,
                        self.tick,
                        &moves::Surroundings {
                            foothold,
                            targets: &targets,
                            floor_close,
                        },
                    );
                    events.extend(out.events);
                    launches.extend(out.launches);
                }
                Stage::Blob => {
                    for launch in launches.drain(..) {
                        self.blob.launch(launch.velocity);
                    }
                    let held = self.movement.held;
                    let clinging = self.movement.clinging();
                    // Fuel's hang bonus is the only thing that scales
                    // gravity; a held move takes gravity away altogether
                    // and says what the ground's friction does.
                    self.blob.gravity_scale = if held.is_some() {
                        0.0
                    } else {
                        1.0 / bonus.hang
                    };
                    self.blob.friction_scale = held.map_or(1.0, |h| h.friction_scale);
                    let steer_params = &self.params.moves.steer;
                    let grounded = self.blob.support_normal().is_some();
                    let bouncy = moves::is_bouncy(&self.movement, &self.blob, &self.params.moves);
                    self.movement.pinball = bouncy;
                    self.blob.drag_scale = if bouncy { 0.0 } else { 1.0 };
                    let roll = if held.is_some() {
                        0.0
                    } else {
                        intent.push(steer_params.deadzone)
                    };
                    if held.is_some() {
                        self.blob.drive_scale = 0.0;
                    } else {
                        steer::steer(
                            &mut self.movement,
                            &mut self.blob,
                            intent,
                            grounded,
                            bouncy,
                            steer_params,
                        );
                    }
                    let rebound = self.blob.step(&self.level, DT, roll, bouncy);
                    let out = moves::after_step(&self.blob, rebound, &self.params, bonus);
                    for launch in &out.launches {
                        self.blob.launch(launch.velocity);
                    }
                    events.extend(out.events);
                    let before = self.motion;
                    self.motion = motion::classify(
                        clinging,
                        self.blob.support_normal().is_some(),
                        self.blob.velocity().length(),
                        steer_params.rest_speed,
                    );
                    let impact = self
                        .blob
                        .support_normal()
                        .map_or(0.0, |n| (-self.movement.air_velocity.dot(n)).max(0.0));
                    let landed = motion::landed(
                        before,
                        self.motion,
                        self.movement.airborne_ticks as f32 * DT,
                        impact,
                        events.iter().any(|e| matches!(e, Event::Move(_))),
                        &self.params.moves.landing,
                    );
                    events.extend(landed.map(Event::Motion));
                }
                // The chain folds this tick's events into fuel; the meter
                // then drains by Motion. Both are W2's, in chain.rs and fuel.rs.
                Stage::Chain => fed = self.chain.push(self.tick, &events, &self.params.fuel),
                Stage::Fuel => {
                    let full = self
                        .fuel
                        .step(self.motion, fed, &self.params.fuel, DT)
                        .map(Event::Fuel);
                    events.extend(full);
                }
                Stage::Hits => {
                    let tar = TarBody {
                        center: self.blob.center(),
                        radius: self.blob.params.radius * self.blob.scale,
                        velocity: self.blob.velocity(),
                        airborne: self.blob.support_normal().is_none(),
                    };
                    let out = self.critters.hit_stage(&tar, self.tick, &events);
                    self.blob.shift(out.shift, &self.level);
                    self.blob.add_velocity(out.velocity);
                    self.fuel.level = (self.fuel.level - out.fuel_drain).max(0.0);
                    if out
                        .events
                        .iter()
                        .any(|e| matches!(e, Event::Critter(CritterEvent::KnockedOut { .. })))
                    {
                        moves::lunge::hit(
                            &mut self.movement,
                            &mut self.blob,
                            &self.params.moves.lunge,
                        );
                    }
                    events.extend(out.events);
                }
                Stage::Critters => {
                    // The sim's own zones and the level's hazard regions.
                    let zones: Vec<HazardZone> = self
                        .hazards
                        .iter()
                        .copied()
                        .chain(self.level.hazards.iter().map(HazardRegion::zone))
                        .collect();
                    events.extend(self.critters.critter_stage(&self.level, &zones));
                }
                Stage::World => {
                    let out = crate::props::step(
                        &self.params.materials,
                        &mut self.level,
                        self.blob.center(),
                        self.blob.params.radius,
                    );
                    events.extend(out.events.into_iter().map(Event::World));
                    if let Some(start) = out.reset {
                        self.blob = Blob::new(start, self.blob.params.clone());
                    }
                }
                // Input is filled in by its workstream; it runs here in order.
                Stage::Input => {}
            }
        }
        events
    }
}
