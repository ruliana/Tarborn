//! Engine-free simulation core for Tarborn.
//!
//! Everything that decides how the game plays lives here, with no Bevy
//! dependency, so it can be unit tested headlessly and stays deterministic.
//! The game crate only feeds it input and draws the result.

pub mod arena;
pub mod beat;
pub mod blob;
pub mod combat;
pub mod contact;
pub mod controller;
pub mod enemy;
pub mod level;
pub mod portal;

pub use arena::{ARENA_SPAWN, Arena, Phase};
pub use beat::{BeatClock, BeatPosition, BeatSnap};
pub use blob::{Blob, BlobParams, TarModes};
pub use combat::{CombatParams, Projectile};
pub use contact::ContactParams;
pub use controller::{Controller, Event, FeelParams, HitKind, Intent};
pub use enemy::{AttackPhase, Enemy, EnemyKind, State};
pub use level::{Level, Solid};
pub use portal::{Portal, PortalParams, PortalPhase};

use glam::Vec2;

/// The fixed simulation rate. Gameplay always advances in steps of this size,
/// regardless of the display's frame rate.
pub const TICKS_PER_SECOND: f32 = 120.0;
pub const DT: f32 = 1.0 / TICKS_PER_SECOND;

/// Half the screen, in metres, in the training room and in the arena.
pub const TRAINING_VIEW: Vec2 = Vec2::new(13.3, 7.5);
pub const ARENA_VIEW: Vec2 = Vec2::new(21.3, 12.0);

/// Seconds a chain stays alive without another hit.
pub const COMBO_WINDOW: f32 = 2.0;

/// Hits chained without a pause longer than [`COMBO_WINDOW`] or getting hurt.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Combo {
    pub count: u32,
    /// The longest chain so far.
    pub best: u32,
    /// Seconds left before the chain drops.
    pub left: f32,
}

impl Combo {
    fn update(&mut self, events: &[Event], dt: f32) {
        self.left -= dt;
        for event in events {
            match event {
                // Anything hurting an enemy keeps the chain going, including
                // enemies hurting each other.
                Event::Hit { .. } | Event::Struck { .. } => {
                    self.count += 1;
                    self.best = self.best.max(self.count);
                    self.left = COMBO_WINDOW;
                }
                Event::PlayerHurt { .. } => {
                    self.count = 0;
                    self.left = 0.0;
                }
                _ => {}
            }
        }
        if self.left <= 0.0 {
            self.count = 0;
            self.left = 0.0;
        }
    }
}

/// The whole simulated world.
#[derive(Clone, Debug)]
pub struct Sim {
    pub level: Level,
    pub blob: Blob,
    pub controller: Controller,
    pub combat: CombatParams,
    /// How the blob and enemies push each other apart.
    pub contact: ContactParams,
    pub enemies: Vec<Enemy>,
    /// Where enemies come back from. Dead enemies otherwise stay dead.
    pub portals: Vec<Portal>,
    /// Regions that hurt the player on touch, such as spikes.
    pub hazards: Vec<Solid>,
    /// Tar drops that heal one health pip.
    pub pickups: Vec<Vec2>,
    /// Rich drops that give one pip even above the maximum, up to
    /// `combat.overheal_cap` extra.
    pub overheal: Vec<Vec2>,
    /// Enemy shots in flight.
    pub projectiles: Vec<Projectile>,
    /// Half the size of the screen around the player, in metres. Enemies see
    /// the player when both are on screen and no terrain is in between.
    pub view: Vec2,
    /// The enemy held in the blob's grip, if any.
    pub held: Option<usize>,
    /// Waves of enemies, in the arena room.
    pub arena: Option<Arena>,
    pub combo: Combo,
    pub health: u32,
    pub max_health: u32,
    pub dead: bool,
    pub tick: u64,
    /// The musical beat, counted in ticks. It keeps counting through
    /// hitstop, so the music never stutters on a hit.
    pub clock: BeatClock,
    /// How enemy windups line up with the beat.
    pub beat_snap: BeatSnap,
    /// Time left with the world frozen after a hit, so contact feels solid.
    hitstop_left: f32,
    /// Time left invulnerable after being hurt.
    pub(crate) hurt_left: f32,
    /// An attack that reached the player while they could still dodge: which
    /// way it knocks them (-1 or 1) and how long a late Grip has to dodge it.
    pub(crate) pending_hurt: Option<(f32, f32)>,
    /// Presses that arrived during hitstop, replayed when it ends.
    pending_jump: bool,
    pending_lunge: bool,
    /// Time left counting the blob as standing on top of an enemy (not in
    /// the air, so it can't grab it). Refreshed while it rests on one.
    pub(crate) on_enemy_left: f32,
    /// Each enemy's offset from the blob's centre at the end of the last
    /// tick (None if it wasn't in contact), to catch fast passes.
    pub(crate) contact_offsets: Vec<Option<Vec2>>,
}

impl Sim {
    pub fn new(level: Level, spawn: Vec2) -> Self {
        let combat = CombatParams::default();
        Self {
            level,
            blob: Blob::new(spawn, BlobParams::default()),
            controller: Controller::new(FeelParams::default()),
            enemies: Vec::new(),
            portals: Vec::new(),
            hazards: Vec::new(),
            pickups: Vec::new(),
            overheal: Vec::new(),
            view: TRAINING_VIEW,
            projectiles: Vec::new(),
            held: None,
            arena: None,
            combo: Combo::default(),
            health: combat.max_health,
            max_health: combat.max_health,
            combat,
            contact: ContactParams::default(),
            contact_offsets: Vec::new(),
            dead: false,
            tick: 0,
            clock: BeatClock::default(),
            beat_snap: BeatSnap::default(),
            hitstop_left: 0.0,
            on_enemy_left: 0.0,
            hurt_left: 0.0,
            pending_hurt: None,
            pending_jump: false,
            pending_lunge: false,
        }
    }

    /// The test room with a dummy, grubs, guards, a spitter, a skitter, a brute
    /// and spikes. Each enemy has a portal that brings it back.
    pub fn training_room(spawn: Vec2) -> Self {
        let v = Vec2::new;
        let mut sim = Self::new(Level::test_room(), spawn);
        sim.enemies = vec![
            Enemy::guard(v(-8.0, 0.6)),
            Enemy::grub(v(-9.0, 5.85)),
            Enemy::dummy(v(6.0, 0.6)),
            Enemy::guard(v(16.0, 4.6)),
            Enemy::grub(v(2.5, 0.35)),
            Enemy::spitter(v(-10.5, 5.95)),
            Enemy::skitter(v(-13.0, 0.3)),
            Enemy::brute(v(18.5, 4.9)),
        ];
        sim.hazards = vec![Solid::rect(v(-19.0, 0.0), v(-15.0, 0.3))];
        // A practice room: every enemy comes back, out of a portal where it
        // started.
        sim.portals = sim
            .enemies
            .iter()
            .enumerate()
            .map(|(i, e)| Portal::keeping(i, e, e.position, Vec2::Y, PortalParams::default()))
            .collect();
        sim
    }

    /// The dressing test room: slopes and arcs, a grub and a guard.
    pub fn dressing_room(spawn: Vec2) -> Self {
        let v = Vec2::new;
        let mut sim = Self::new(Level::dressing_room(), spawn);
        sim.enemies = vec![Enemy::grub(v(-6.0, 0.35)), Enemy::guard(v(11.0, 3.1))];
        sim
    }

    /// The arena room: waves of every enemy kind.
    pub fn arena_room() -> Self {
        let mut sim = Self::new(Level::arena(), ARENA_SPAWN);
        sim.hazards = arena::arena_hazards();
        sim.arena = Some(Arena::standard());
        sim.portals = arena::grub_portals();
        // The arena camera is zoomed out to show the whole room.
        sim.view = ARENA_VIEW;
        sim
    }

    /// True while frozen by a hit.
    pub fn in_hitstop(&self) -> bool {
        self.hitstop_left > 0.0
    }

    /// The player can't be hurt while lunging, slamming, or just after a hit.
    pub fn player_invulnerable(&self) -> bool {
        self.controller.invulnerable() || self.hurt_left > 0.0
    }

    /// Advances one fixed tick.
    pub fn step(&mut self, mut intent: Intent) -> Vec<Event> {
        self.tick += 1;
        if self.dead {
            return Vec::new();
        }
        if self.hitstop_left > 0.0 {
            self.hitstop_left -= DT;
            self.pending_jump |= intent.jump_pressed;
            self.pending_lunge |= intent.lunge_pressed;
            return Vec::new();
        }
        intent.jump_pressed |= std::mem::take(&mut self.pending_jump);
        // Holding jump keeps the body springy, unless gripping (then it shrinks).
        intent.modes.bouncy |= intent.jump_held && !intent.modes.sticky;
        intent.lunge_pressed |= std::mem::take(&mut self.pending_lunge);

        let mut events = Vec::new();
        // While holding an enemy, Jump throws it instead of jumping.
        if self.held.is_some() && intent.jump_pressed {
            intent.jump_pressed = false;
            combat::throw(self, intent.aim, &mut events);
        }
        let targets: Vec<Vec2> = self
            .enemies
            .iter()
            .filter(|e| e.alive() && !e.held && !e.thrown)
            .map(|e| e.position)
            .collect();
        events.extend(
            self.controller
                .step(&mut self.blob, &self.level, intent, &targets, DT),
        );
        self.hurt_left = (self.hurt_left - DT).max(0.0);
        combat::resolve(self, intent, &mut events);
        self.snap_windups();
        if let Some(arena) = &mut self.arena {
            arena.step(&mut self.enemies, DT, &mut events);
        }
        for (i, portal) in self.portals.iter_mut().enumerate() {
            portal.step(
                i,
                &mut self.enemies,
                &self.blob,
                &self.level,
                DT,
                &mut events,
            );
        }
        self.combo.update(&events, DT);
        events
    }

    /// Stretches each windup so its strike lands on the beat. Re-aimed
    /// every tick, so a hitstop (which pauses enemies but not the beat)
    /// doesn't knock it off; a windup is never shortened.
    fn snap_windups(&mut self) {
        let now = self.tick as f64;
        for e in &mut self.enemies {
            if e.state != State::Attacking(AttackPhase::Windup) {
                continue;
            }
            let Some(windup) = Enemy::windup_min(e.kind) else {
                continue;
            };
            if let Some(extra) =
                self.beat_snap
                    .extra(&self.clock, now, e.state_time, windup, TICKS_PER_SECOND)
            {
                e.windup_extra = extra;
            }
        }
    }

    pub(crate) fn freeze(&mut self, seconds: f32) {
        self.hitstop_left = self.hitstop_left.max(seconds);
    }
}
