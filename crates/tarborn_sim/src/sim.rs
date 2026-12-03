//! The whole simulated world under the new contracts, and the one place
//! that defines the order things happen in.
//!
//! Each tick runs [`Stage::ORDER`]; each stage is a function in its
//! owner's module. W0 owns this file and it is frozen after W0.

use glam::Vec2;

use crate::DT;
use crate::beat::BeatClock;
use crate::blob::{Blob, TarModes};
use crate::chain::Chain;
use crate::cling::ClingParams;
use crate::critters::{Critters, TarBody};
use crate::event::Event;
use crate::form::Form;
use crate::fuel::{Fuel, FuelParams};
use crate::hazard::{HazardRegion, HazardZone};
use crate::intent::Intent;
use crate::ladder::SkillLadderSet;
use crate::level::Level;
use crate::motion::Motion;
use crate::moves::{MoveEvent, MoveParams, ground, resolve_launch};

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
}

impl Params {
    /// The files built into the binary.
    pub fn built_in() -> Self {
        Self {
            moves: MoveParams::built_in().clone(),
            ladders: SkillLadderSet::built_in().clone(),
            cling: ClingParams::built_in().clone(),
            fuel: FuelParams::built_in().clone(),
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
        for stage in Stage::ORDER {
            if self.tracing {
                self.trace.push(stage);
            }
            match stage {
                Stage::Moves => {
                    let grounded = self.blob.support_normal(TarModes::default()).is_some();
                    if let Some(base) = ground::jump(
                        intent,
                        grounded,
                        self.form,
                        &self.params.moves,
                        &self.params.ladders,
                    ) {
                        let launch = resolve_launch(base, &self.params.ladders.landing, bonus);
                        events.push(Event::Move(MoveEvent {
                            kind: launch.kind,
                            rung: launch.rung,
                            launch,
                        }));
                        launches.push(launch);
                    }
                }
                Stage::Blob => {
                    for launch in launches.drain(..) {
                        self.blob.launch(launch.velocity);
                    }
                    // Fuel's hang bonus is the only thing that scales gravity.
                    self.blob.gravity_scale = 1.0 / bonus.hang;
                    self.blob
                        .step(&self.level, DT, intent.stick.x, TarModes::default());
                }
                Stage::Hits => {
                    let tar = TarBody {
                        center: self.blob.center(),
                        radius: self.blob.params.radius * self.blob.scale,
                        velocity: self.blob.velocity(),
                        airborne: self.blob.support_normal(TarModes::default()).is_none(),
                    };
                    let out = self.critters.hit_stage(&tar, self.tick, &events);
                    self.blob.shift(out.shift, &self.level);
                    self.blob.add_velocity(out.velocity);
                    self.fuel.level = (self.fuel.level - out.fuel_drain).max(0.0);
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
                        &mut self.level,
                        self.blob.center(),
                        self.blob.params.radius,
                    );
                    events.extend(out.events.into_iter().map(Event::World));
                    if let Some(start) = out.reset {
                        self.blob = Blob::new(start, self.blob.params.clone());
                    }
                }
                // Input, form, chain and fuel are filled in by their
                // workstreams; they run here in order.
                Stage::Input | Stage::Form | Stage::Chain | Stage::Fuel => {}
            }
        }
        events
    }
}
