//! Enemies: bodies that move on the ground, and a small state machine that
//! decides what they do and how easy they are to hurt.
//!
//! Every enemy kind shares one vocabulary of [`State`]s but only uses some of
//! them. The state is the whole point: an enemy that hasn't noticed you takes
//! triple damage, a guard with its shield up can't be hurt from the front, an
//! enemy winding up an attack can be interrupted into dizziness, and so on.

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::controller::HitKind;
use crate::level::Level;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EnemyKind {
    /// Never moves or attacks. Respawns where it started a moment after dying.
    Dummy,
    /// Small and harmless. Wanders, startles, and runs away.
    Grub,
    /// Patrols. Blocks hits from the front with a shield and swings at you
    /// up close after a visible wind-up.
    Guard,
    /// Keeps its distance and spits tar at you after aiming. Wide open while
    /// it recovers from a shot.
    Spitter,
    /// Small and fast. Too twitchy to be surprised, hops out of the way of
    /// lunges and grabs, and pounces. Slams, pogos and anything thrown still hit it.
    Skitter,
    /// Big and slow. Its ground slam hurts everything on the ground nearby,
    /// friend or not: be in the air, or dodge it. Too heavy to grab
    /// or knock around, and it eats grubs to heal.
    Brute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AttackPhase {
    /// The telegraph. Hitting the enemy now interrupts it.
    Windup,
    /// The hitbox is out.
    Strike,
    /// Open after swinging.
    Recover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum State {
    /// Hasn't spotted the player. The first hit lands as a surprise.
    Unaware,
    /// Just caught off guard. Frozen for a moment and takes triple damage.
    Surprised,
    /// Spotted the player, then lost sight of them; checking where it last
    /// saw them.
    Searching,
    /// Sees its target and is going for it (skitters and brutes).
    Chasing,
    /// Knows where the player is and is coming for them, shield up.
    Defending,
    Attacking(AttackPhase),
    /// Stunned. Takes double damage.
    Dizzy,
    /// Knocked over. Takes double damage.
    Prone,
    Fleeing,
    /// Hopping out of the way of a lunge.
    Dodging,
}

/// What an enemy perceives this tick. Worked out by the simulation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Senses {
    pub player: Vec2,
    /// The player is on screen and not hidden behind level geometry.
    pub sees_player: bool,
    /// The closest other enemy it hunts and can see: grubs for skitters and
    /// brutes, skitters for guards.
    pub prey: Option<Vec2>,
    /// The closest enemy nearby that it is afraid of: brutes for skitters,
    /// brutes and skitters for grubs.
    pub threat: Option<Vec2>,
    /// The player is off the ground (jumping, lunging, falling).
    pub player_airborne: bool,
}

/// What happened when the player hit an enemy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HitOutcome {
    /// The shield took it. No damage.
    Blocked,
    Hurt {
        damage: f32,
        killed: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Enemy {
    pub kind: EnemyKind,
    pub state: State,
    /// Seconds spent in the current state.
    pub state_time: f32,
    /// Seconds added to this windup so the strike lands on the beat (see
    /// [`crate::BeatSnap`]). Never negative: a windup is never shortened.
    pub windup_extra: f32,
    /// 1 faces right, -1 faces left.
    pub facing: f32,
    pub position: Vec2,
    pub velocity: Vec2,
    pub radius: f32,
    pub health: f32,
    pub max_health: f32,
    /// Time left before it can be hit again, so one lunge is one hit.
    pub hit_cooldown: f32,
    /// Dead enemies stay dead. Anything that should come back comes out of
    /// a [`crate::Portal`].
    pub dead: bool,
    pub home: Vec2,
    pub on_ground: bool,
    /// Where it last saw its target.
    pub target: Option<Vec2>,
    /// Seconds since it last saw the player.
    pub unseen_for: f32,
    /// The current attack already hit someone.
    pub struck: bool,
    /// Horizontal speed it wants to move at.
    walk: f32,
    /// How long the player has been behind it while it is alert.
    turn_wait: f32,
    /// Set for one tick when it fires: the direction of the shot.
    pub fire: Option<Vec2>,
    /// The player is holding it. It can't act, and the simulation moves it.
    pub held: bool,
    /// Flying after a throw: it hurts whatever it hits.
    pub thrown: bool,
    /// Fastest speed into a surface during the last step.
    pub impact: f32,
    /// A guard: seconds left holding its baton up overhead, which it does
    /// whenever it sees the player in the air.
    pub baton_up: f32,
    /// A guard: seconds it has seen the player in the air, toward raising.
    raise_wait: f32,
}

/// A kind's body: its size, toughness and speeds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    pub radius: f32,
    pub health: f32,
    pub walk_speed: f32,
    pub run_speed: f32,
    /// Share of a knockback it takes: brutes barely budge.
    pub knockback_scale: f32,
}

/// How long each phase of an attack lasts, seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttackTiming {
    /// The telegraph: the time the player always gets to react.
    pub windup: f32,
    pub strike: f32,
    pub recover: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DummyParams {
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GrubParams {
    pub body: Body,
    /// Spotting the player closer than this startles it.
    pub startle_distance: f32,
    pub patrol_range: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuardParams {
    pub body: Body,
    pub attack: AttackTiming,
    /// It starts its swing with the target this close.
    pub reach: f32,
    /// It walks closer until the target is within this share of `reach`.
    pub approach_share: f32,
    /// A small step into the swing, m/s.
    pub swing_step: f32,
    /// Centre of the swing, ahead of it, and its radius.
    pub swing_offset: f32,
    pub swing_radius: f32,
    /// The swing's knockback on what it hits: sideways, up.
    pub swing_knockback: Vec2,
    /// Speed it slides back when its shield takes a hit.
    pub block_push: f32,
    /// Seeing the player in the air this long, it raises its baton overhead
    /// (a reaction delay, so a quick hop can still beat it).
    pub raise_delay: f32,
    /// Once raised, the baton stays up this long after the player was last
    /// seen in the air.
    pub raise_hold: f32,
    /// How long it takes to turn around once the player gets behind it: a
    /// window for the player.
    pub turn_time: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpitterParams {
    pub body: Body,
    /// `windup` is the aim.
    pub attack: AttackTiming,
    /// It backs away from a player closer than this...
    pub comfort: f32,
    /// ...for at most this long, and at least `back_off_min` once the player
    /// is far enough again.
    pub back_off_time: f32,
    pub back_off_min: f32,
    /// Its shots: speed, radius, seconds before they fizzle, and the gap
    /// between its body and a new shot.
    pub shot_speed: f32,
    pub shot_radius: f32,
    pub shot_life: f32,
    pub shot_gap: f32,
    /// A shot's knockback on an enemy it hits: along the shot, up.
    pub shot_knockback: Vec2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkitterParams {
    pub body: Body,
    /// `strike` is the pounce.
    pub attack: AttackTiming,
    /// It pounces from this far.
    pub reach: f32,
    /// The pounce's leap (forward, up), plus this much more up per metre the
    /// target is above it.
    pub pounce_velocity: Vec2,
    pub pounce_climb: f32,
    /// What its bite reaches beyond touching, and its knockback on enemies
    /// (away, up).
    pub bite_reach: f32,
    pub bite_knockback: Vec2,
    /// Its hop out of the way of a lunge (away, up), and how long it lasts.
    pub evade_velocity: Vec2,
    pub dodge_time: f32,
    /// Search walking speed as a share of its walk speed.
    pub search_speed_share: f32,
    /// It flees at least this long once nothing scares it any more.
    pub flee_min_time: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BruteParams {
    pub body: Body,
    pub attack: AttackTiming,
    /// It starts its slam with the target this close.
    pub reach: f32,
    /// Everything on the ground this close to its slam gets hit.
    pub slam_radius: f32,
    /// The slam's knockback (away, up), and the downward share of the hit's
    /// direction.
    pub quake_knockback: Vec2,
    pub quake_down: f32,
    /// It stops walking when the target is this close sideways.
    pub stop_distance: f32,
    /// It eats a grub within this much beyond touching, and heals this much.
    pub eat_reach: f32,
    pub meal: f32,
}

/// How enemies move, think and take hits, from `sim.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnemyParams {
    pub gravity: f32,
    pub ground_friction: f32,
    pub walk_accel: f32,
    /// A surface whose normal points up more than this is ground.
    pub ground_normal_y: f32,
    /// A hit (or grab) counts as from the front or behind when its sideways
    /// share against the facing is more than this.
    pub side_threshold: f32,
    /// A target closer than this sideways doesn't make it turn.
    pub face_deadzone: f32,
    /// Looking ahead for walls and ledges before walking: how far ahead of
    /// its edge, how far below its bottom, and the probe's size.
    pub ledge_probe_ahead: f32,
    pub ledge_probe_below: f32,
    pub ledge_probe_radius: f32,
    /// Line of sight is checked at points this far apart.
    pub sight_step: f32,
    pub patrol_range: f32,
    pub surprise_time: f32,
    pub dizzy_time: f32,
    pub prone_time: f32,
    pub search_time: f32,
    /// Searching, it walks to within this of where it last saw the target,
    /// then looks each way at this rate (turns per second / 2).
    pub search_arrive: f32,
    pub search_look_rate: f32,
    /// Out of sight this long, an enemy that was after the player starts searching.
    pub lose_track_time: f32,
    pub flee_time: f32,
    /// Spotting the player closer than this startles an unaware enemy.
    pub startle_distance: f32,
    /// Something it fears this close sends it running.
    pub fear_distance: f32,
    /// Damage multipliers: caught unaware, hit while open (recovering, dizzy,
    /// prone), and hit mid wind-up (which interrupts it).
    pub surprise_damage: f32,
    pub open_damage: f32,
    pub interrupt_damage: f32,
    pub dummy: DummyParams,
    pub grub: GrubParams,
    pub guard: GuardParams,
    pub spitter: SpitterParams,
    pub skitter: SkitterParams,
    pub brute: BruteParams,
}

impl Default for EnemyParams {
    fn default() -> Self {
        crate::SimParams::built_in().enemies.clone()
    }
}

impl EnemyParams {
    pub fn body(&self, kind: EnemyKind) -> &Body {
        match kind {
            EnemyKind::Dummy => &self.dummy.body,
            EnemyKind::Grub => &self.grub.body,
            EnemyKind::Guard => &self.guard.body,
            EnemyKind::Spitter => &self.spitter.body,
            EnemyKind::Skitter => &self.skitter.body,
            EnemyKind::Brute => &self.brute.body,
        }
    }

    /// The kind's attack timing. None for kinds that don't attack.
    pub fn attack(&self, kind: EnemyKind) -> Option<&AttackTiming> {
        match kind {
            EnemyKind::Guard => Some(&self.guard.attack),
            EnemyKind::Spitter => Some(&self.spitter.attack),
            EnemyKind::Skitter => Some(&self.skitter.attack),
            EnemyKind::Brute => Some(&self.brute.attack),
            EnemyKind::Dummy | EnemyKind::Grub => None,
        }
    }
}

impl EnemyKind {
    pub const ALL: [EnemyKind; 6] = [
        EnemyKind::Dummy,
        EnemyKind::Grub,
        EnemyKind::Guard,
        EnemyKind::Spitter,
        EnemyKind::Skitter,
        EnemyKind::Brute,
    ];

    /// Which other kinds it hunts.
    pub fn hunts(self, other: EnemyKind) -> bool {
        matches!(
            (self, other),
            (EnemyKind::Skitter | EnemyKind::Brute, EnemyKind::Grub)
                | (EnemyKind::Guard, EnemyKind::Skitter)
        )
    }

    /// Which other kinds it runs from.
    pub fn fears(self, other: EnemyKind) -> bool {
        matches!(
            (self, other),
            (EnemyKind::Skitter, EnemyKind::Brute)
                | (EnemyKind::Grub, EnemyKind::Brute | EnemyKind::Skitter)
        )
    }
}

impl Enemy {
    /// The shortest windup this kind of enemy has, in seconds: the time the
    /// player always gets to react. None for kinds that don't attack.
    pub fn windup_min(kind: EnemyKind, p: &EnemyParams) -> Option<f32> {
        p.attack(kind).map(|a| a.windup)
    }

    /// A new enemy, sized by the built-in `sim.ron`.
    pub fn new(kind: EnemyKind, position: Vec2) -> Self {
        Self::with_params(kind, position, &EnemyParams::default())
    }

    pub fn with_params(kind: EnemyKind, position: Vec2, p: &EnemyParams) -> Self {
        let stats = p.body(kind);
        Self {
            kind,
            state: State::Unaware,
            state_time: 0.0,
            windup_extra: 0.0,
            facing: 1.0,
            position,
            velocity: Vec2::ZERO,
            radius: stats.radius,
            health: stats.health,
            max_health: stats.health,
            hit_cooldown: 0.0,
            dead: false,
            home: position,
            on_ground: false,
            target: None,
            unseen_for: 0.0,
            struck: false,
            walk: 0.0,
            turn_wait: 0.0,
            fire: None,
            held: false,
            thrown: false,
            impact: 0.0,
            baton_up: 0.0,
            raise_wait: 0.0,
        }
    }

    pub fn dummy(position: Vec2) -> Self {
        Self::new(EnemyKind::Dummy, position)
    }

    pub fn spitter(position: Vec2) -> Self {
        Self::new(EnemyKind::Spitter, position)
    }

    pub fn grub(position: Vec2) -> Self {
        Self::new(EnemyKind::Grub, position)
    }

    pub fn guard(position: Vec2) -> Self {
        Self::new(EnemyKind::Guard, position)
    }

    pub fn skitter(position: Vec2) -> Self {
        Self::new(EnemyKind::Skitter, position)
    }

    pub fn brute(position: Vec2) -> Self {
        Self::new(EnemyKind::Brute, position)
    }

    pub fn alive(&self) -> bool {
        !self.dead
    }

    /// Whether a grab from `direction` (the way the lunge travels) can latch on.
    /// A guard's shield stops grabs from the front too.
    pub fn grabbable(&self, direction: Vec2, p: &EnemyParams) -> bool {
        let shield_up = matches!(
            self.state,
            State::Defending | State::Attacking(AttackPhase::Windup)
        );
        let from_front = direction.x * self.facing < -p.side_threshold;
        let guarded = self.kind == EnemyKind::Guard && shield_up && from_front;
        !guarded && self.kind != EnemyKind::Brute
    }

    /// A guard holding its baton up overhead, blocking hits from above.
    pub fn baton_raised(&self) -> bool {
        self.kind == EnemyKind::Guard && self.state == State::Defending && self.baton_up > 0.0
    }

    /// True while the attack can hurt.
    pub fn striking(&self) -> bool {
        self.state == State::Attacking(AttackPhase::Strike)
    }

    /// A skitter hops out of the way of lunges and grabs, unless it is stunned
    /// or committed to its own pounce.
    pub fn can_evade(&self) -> bool {
        self.kind == EnemyKind::Skitter
            && self.alive()
            && !self.held
            && !self.thrown
            && !matches!(
                self.state,
                State::Dizzy
                    | State::Prone
                    | State::Dodging
                    | State::Attacking(AttackPhase::Strike | AttackPhase::Recover)
            )
    }

    /// Hops up and away from something coming from `from`.
    pub fn evade(&mut self, from: Vec2, p: &EnemyParams) {
        let away = if self.position.x >= from.x { 1.0 } else { -1.0 };
        let hop = p.skitter.evade_velocity;
        self.velocity = Vec2::new(away * hop.x, hop.y);
        self.target = Some(from);
        self.face(from, p);
        self.set_state(State::Dodging);
        self.hit_cooldown = p.skitter.dodge_time;
    }

    /// Dies on the spot, with no hit (eaten).
    pub fn die(&mut self) {
        self.health = 0.0;
        self.held = false;
        self.thrown = false;
        self.dead = true;
    }

    /// Eats a grub: heals, and keeps its place.
    pub fn eat(&mut self, p: &EnemyParams) {
        self.health = (self.health + p.brute.meal).min(self.max_health);
    }

    fn set_state(&mut self, state: State) {
        if self.state != state {
            self.state = state;
            self.state_time = 0.0;
            self.struck = false;
            self.windup_extra = 0.0;
        }
    }

    fn face(&mut self, point: Vec2, p: &EnemyParams) {
        let dx = point.x - self.position.x;
        if dx.abs() > p.face_deadzone {
            self.facing = dx.signum();
        }
    }

    /// Takes a hit from the player. `direction` is the way the hit travels
    /// (from the player toward the enemy). The state decides the damage and
    /// what state it goes to next.
    pub fn take_hit(
        &mut self,
        kind: HitKind,
        direction: Vec2,
        damage: f32,
        knockback: Vec2,
        p: &EnemyParams,
    ) -> HitOutcome {
        if !self.alive() {
            return HitOutcome::Hurt {
                damage: 0.0,
                killed: false,
            };
        }
        // The hit comes from the side the enemy is facing when it travels against its facing.
        let from_front = direction.x * self.facing < -p.side_threshold;
        let from_behind = direction.x * self.facing > p.side_threshold;
        let (surprise, open, interrupt) = (p.surprise_damage, p.open_damage, p.interrupt_damage);
        let from_above = matches!(kind, HitKind::Slam | HitKind::Pogo | HitKind::Shockwave);
        let heavy = from_above || kind == HitKind::Impact;

        let (multiplier, next) = match self.kind {
            EnemyKind::Dummy => (1.0, self.state),
            EnemyKind::Grub => match self.state {
                State::Unaware | State::Surprised => (surprise, State::Fleeing),
                State::Prone => (open, State::Prone),
                _ if heavy => (1.0, State::Prone),
                _ => (1.0, State::Fleeing),
            },
            EnemyKind::Guard => match self.state {
                State::Defending | State::Attacking(AttackPhase::Windup)
                    if from_front && !from_above =>
                {
                    self.velocity = Vec2::new(direction.x.signum() * p.guard.block_push, 0.0);
                    return HitOutcome::Blocked;
                }
                // The raised baton takes hits from above, unless they come
                // from behind it.
                State::Defending if from_above && !from_behind && self.baton_raised() => {
                    return HitOutcome::Blocked;
                }
                State::Unaware | State::Surprised => (surprise, State::Surprised),
                State::Attacking(AttackPhase::Windup) => (interrupt, State::Dizzy),
                State::Attacking(AttackPhase::Recover) => (open, State::Defending),
                State::Dizzy | State::Prone if from_above => (open, State::Prone),
                State::Dizzy | State::Prone => (open, self.state),
                _ if from_above => (1.0, State::Dizzy),
                _ => (1.0, State::Defending),
            },
            EnemyKind::Spitter => match self.state {
                State::Unaware | State::Surprised => (surprise, State::Surprised),
                State::Attacking(AttackPhase::Recover) => (open, State::Fleeing),
                State::Dizzy | State::Prone if from_above => (open, State::Prone),
                State::Dizzy | State::Prone => (open, self.state),
                _ if from_above => (1.0, State::Dizzy),
                _ => (1.0, State::Fleeing),
            },
            // Too twitchy to be surprised. Area hits knock it silly.
            EnemyKind::Skitter => match self.state {
                State::Attacking(AttackPhase::Recover) => (open, State::Dizzy),
                State::Dizzy | State::Prone => (open, State::Dizzy),
                _ if heavy => (1.0, State::Dizzy),
                _ => (1.0, State::Chasing),
            },
            // The wind-up can't be interrupted: it just takes the hit.
            EnemyKind::Brute => match self.state {
                State::Unaware => (surprise, State::Chasing),
                State::Attacking(AttackPhase::Windup | AttackPhase::Strike) => (1.0, self.state),
                State::Attacking(AttackPhase::Recover) if from_above => (open, State::Prone),
                State::Attacking(AttackPhase::Recover) => (open, self.state),
                State::Dizzy | State::Prone => (open, self.state),
                _ if from_above => (1.0, State::Dizzy),
                _ => (1.0, State::Chasing),
            },
        };

        let damage = damage * multiplier;
        self.health -= damage;
        self.velocity = knockback * p.body(self.kind).knockback_scale;
        if self.health <= 0.0 {
            self.health = 0.0;
            self.dead = true;
            return HitOutcome::Hurt {
                damage,
                killed: true,
            };
        }
        // Being hit always tells it where you are.
        self.target = Some(self.position - direction);
        self.unseen_for = 0.0;
        let committed = matches!(self.state, State::Attacking(_)) && next == self.state;
        if !committed && (next != self.state || matches!(next, State::Dizzy | State::Prone)) {
            self.face(self.position - direction, p);
            self.state = next;
            self.state_time = 0.0;
        }
        HitOutcome::Hurt {
            damage,
            killed: false,
        }
    }

    /// Decides what to do this tick.
    pub fn think(&mut self, senses: Senses, level: &Level, dt: f32, p: &EnemyParams) {
        if !self.alive() {
            return;
        }
        if self.held || self.thrown {
            // Helpless: stays dizzy until it lands and recovers.
            self.walk = 0.0;
            if self.state != State::Prone {
                self.state = State::Dizzy;
                self.state_time = 0.0;
            }
            return;
        }
        self.state_time += dt;
        if senses.sees_player {
            self.target = Some(senses.player);
            self.unseen_for = 0.0;
        } else if let Some(prey) = senses.prey {
            // Hunting another enemy counts as seeing a target.
            self.target = Some(prey);
            self.unseen_for = 0.0;
        } else {
            self.unseen_for += dt;
        }
        self.walk = 0.0;
        match self.kind {
            EnemyKind::Dummy => {}
            EnemyKind::Grub => self.think_grub(senses, p),
            EnemyKind::Guard => self.think_guard(senses, dt, p),
            EnemyKind::Spitter => self.think_spitter(senses, p),
            EnemyKind::Skitter => self.think_skitter(senses, p),
            EnemyKind::Brute => self.think_brute(senses, p),
        }
        // Don't walk off ledges or into walls.
        if self.walk != 0.0 && !self.can_walk(level, self.walk.signum(), p) {
            self.walk = 0.0;
            if self.state == State::Unaware {
                self.facing = -self.facing;
            }
        }
    }

    fn think_grub(&mut self, senses: Senses, p: &EnemyParams) {
        let stats = &p.grub.body;
        let near = senses.player.distance(self.position) < p.grub.startle_distance;
        if let Some(threat) = senses.threat
            && matches!(self.state, State::Unaware | State::Fleeing)
        {
            self.target = Some(threat);
            self.unseen_for = 0.0;
            self.set_state(State::Fleeing);
        }
        match self.state {
            State::Unaware => {
                self.patrol(stats.walk_speed, p.grub.patrol_range);
                if senses.sees_player {
                    self.set_state(if near && senses.sees_player {
                        State::Surprised
                    } else {
                        State::Fleeing
                    });
                }
            }
            State::Surprised if self.state_time > p.surprise_time => self.set_state(State::Fleeing),
            State::Prone if self.state_time > p.prone_time => self.set_state(State::Fleeing),
            State::Dizzy if self.state_time > p.dizzy_time => self.set_state(State::Fleeing),
            State::Fleeing => {
                if let Some(threat) = self.target {
                    self.facing = (self.position.x - threat.x).signum();
                    if self.facing == 0.0 {
                        self.facing = 1.0;
                    }
                }
                self.walk = self.facing * stats.run_speed;
                if self.state_time > p.flee_time && self.unseen_for > p.flee_time {
                    self.target = None;
                    self.set_state(State::Unaware);
                }
            }
            _ => {}
        }
    }

    fn think_guard(&mut self, senses: Senses, dt: f32, p: &EnemyParams) {
        let g = &p.guard;
        let stats = &g.body;
        let t = self.state_time;
        // Up goes the baton whenever it sees the player jump.
        if senses.sees_player && senses.player_airborne && self.state == State::Defending {
            self.raise_wait += dt;
            if self.raise_wait >= g.raise_delay {
                self.baton_up = g.raise_hold;
            }
        } else {
            self.raise_wait = 0.0;
            self.baton_up = (self.baton_up - dt).max(0.0);
        }
        if self.state != State::Defending {
            self.baton_up = 0.0;
        }
        // Guards attack skitters on sight, as well as the player.
        let sees = senses.sees_player || senses.prey.is_some();
        match self.state {
            State::Unaware => {
                self.patrol(stats.walk_speed, p.patrol_range);
                if senses.sees_player {
                    let close = senses.player.distance(self.position) < p.startle_distance;
                    self.set_state(if close {
                        State::Surprised
                    } else {
                        State::Defending
                    });
                } else if sees {
                    self.set_state(State::Defending);
                }
            }
            State::Surprised if t > p.surprise_time => self.set_state(State::Defending),
            State::Dizzy if t > p.dizzy_time => self.set_state(State::Defending),
            State::Prone if t > p.prone_time => self.set_state(State::Dizzy),
            State::Defending => {
                if let Some(target) = self.target {
                    self.turn_slowly(target, dt, p);
                    let gap = (target - self.position).length();
                    // It holds the block while the baton is up, and swings once it's down.
                    if sees && gap < g.reach && self.baton_up <= 0.0 {
                        self.set_state(State::Attacking(AttackPhase::Windup));
                    } else if gap > g.reach * g.approach_share {
                        self.walk = self.facing * stats.run_speed;
                    }
                }
                if self.unseen_for > p.lose_track_time {
                    self.set_state(State::Searching);
                }
            }
            State::Attacking(AttackPhase::Windup) if t > g.attack.windup + self.windup_extra => {
                self.set_state(State::Attacking(AttackPhase::Strike));
                // A small step into the swing.
                self.velocity.x = self.facing * g.swing_step;
            }
            State::Attacking(AttackPhase::Strike) if t > g.attack.strike => {
                self.set_state(State::Attacking(AttackPhase::Recover));
            }
            State::Attacking(AttackPhase::Recover) if t > g.attack.recover => {
                self.set_state(State::Defending);
            }
            State::Searching => {
                if sees {
                    self.set_state(State::Defending);
                } else {
                    self.search(stats.walk_speed, p);
                }
            }
            _ => {}
        }
    }

    fn think_spitter(&mut self, senses: Senses, p: &EnemyParams) {
        let sp = &p.spitter;
        let stats = &sp.body;
        let t = self.state_time;
        let close = senses.player.distance(self.position) < sp.comfort;
        let attack_or_back_off = |e: &mut Self| {
            e.set_state(if close {
                State::Fleeing
            } else {
                State::Attacking(AttackPhase::Windup)
            });
        };
        match self.state {
            State::Unaware => {
                if senses.sees_player {
                    if close {
                        self.set_state(State::Surprised);
                    } else {
                        self.set_state(State::Attacking(AttackPhase::Windup));
                    }
                }
            }
            State::Surprised if t > p.surprise_time => self.set_state(State::Fleeing),
            State::Dizzy if t > p.dizzy_time => self.set_state(State::Fleeing),
            State::Prone if t > p.prone_time => self.set_state(State::Dizzy),
            State::Fleeing => {
                // Back away while still facing the player.
                if let Some(target) = self.target {
                    self.face(target, p);
                    self.walk = -self.facing * stats.run_speed;
                }
                if t > sp.back_off_time || !close && t > sp.back_off_min {
                    if senses.sees_player {
                        self.set_state(State::Attacking(AttackPhase::Windup));
                    } else {
                        self.set_state(State::Searching);
                    }
                }
            }
            State::Attacking(AttackPhase::Windup) => {
                if self.unseen_for > p.lose_track_time {
                    self.set_state(State::Searching);
                } else if let Some(target) = self.target {
                    self.face(target, p);
                    if t > sp.attack.windup + self.windup_extra {
                        self.fire = (target - self.position).try_normalize();
                        self.set_state(State::Attacking(AttackPhase::Strike));
                    }
                }
            }
            State::Attacking(AttackPhase::Strike) if t > sp.attack.strike => {
                self.set_state(State::Attacking(AttackPhase::Recover));
            }
            State::Attacking(AttackPhase::Recover) if t > sp.attack.recover => {
                if senses.sees_player {
                    attack_or_back_off(self);
                } else {
                    self.set_state(State::Searching);
                }
            }
            State::Searching => {
                if let Some(target) = self.target {
                    self.face(target, p);
                }
                if senses.sees_player {
                    attack_or_back_off(self);
                } else if t > p.search_time {
                    self.target = None;
                    self.set_state(State::Unaware);
                }
            }
            _ => {}
        }
    }

    fn think_skitter(&mut self, senses: Senses, p: &EnemyParams) {
        let sk = &p.skitter;
        let stats = &sk.body;
        let t = self.state_time;
        if let Some(threat) = senses.threat
            && !matches!(
                self.state,
                State::Dizzy | State::Prone | State::Dodging | State::Attacking(_)
            )
        {
            self.target = Some(threat);
            self.set_state(State::Fleeing);
        }
        let sees = senses.sees_player || senses.prey.is_some();
        match self.state {
            State::Unaware => {
                self.patrol(stats.walk_speed, p.patrol_range);
                if sees {
                    self.set_state(State::Chasing);
                }
            }
            State::Chasing => {
                if let Some(target) = self.target {
                    self.face(target, p);
                    if sees && (target - self.position).length() < sk.reach {
                        self.set_state(State::Attacking(AttackPhase::Windup));
                    } else {
                        self.walk = self.facing * stats.run_speed;
                    }
                }
                if self.unseen_for > p.lose_track_time {
                    self.set_state(State::Searching);
                }
            }
            State::Searching => {
                if sees {
                    self.set_state(State::Chasing);
                } else {
                    self.search(stats.walk_speed * sk.search_speed_share, p);
                }
            }
            State::Attacking(AttackPhase::Windup) => {
                if let Some(target) = self.target {
                    self.face(target, p);
                }
                if t > sk.attack.windup + self.windup_extra {
                    let target = self.target.unwrap_or(self.position);
                    let offset = target - self.position;
                    // A long, flat leap: it overshoots a target that holds still.
                    let leap = sk.pounce_velocity;
                    self.velocity = Vec2::new(
                        self.facing * leap.x,
                        leap.y + offset.y.max(0.0) * sk.pounce_climb,
                    );
                    self.set_state(State::Attacking(AttackPhase::Strike));
                }
            }
            State::Attacking(AttackPhase::Strike) if t > sk.attack.strike => {
                self.set_state(State::Attacking(AttackPhase::Recover));
            }
            State::Attacking(AttackPhase::Recover) if t > sk.attack.recover => {
                self.set_state(State::Chasing);
            }
            // Lands from the hop and comes right back at you.
            State::Dodging if t > sk.dodge_time && self.on_ground => {
                self.set_state(if sees {
                    State::Attacking(AttackPhase::Windup)
                } else {
                    State::Searching
                });
            }
            State::Dizzy if t > p.dizzy_time => self.set_state(State::Chasing),
            State::Prone if t > p.prone_time => self.set_state(State::Chasing),
            State::Fleeing => {
                if let Some(threat) = self.target {
                    self.facing = if self.position.x >= threat.x {
                        1.0
                    } else {
                        -1.0
                    };
                }
                self.walk = self.facing * stats.run_speed;
                if senses.threat.is_none() && t > sk.flee_min_time {
                    self.target = None;
                    self.set_state(State::Unaware);
                }
            }
            _ => {}
        }
    }

    fn think_brute(&mut self, senses: Senses, p: &EnemyParams) {
        let b = &p.brute;
        let stats = &b.body;
        let t = self.state_time;
        let sees = senses.sees_player || senses.prey.is_some();
        match self.state {
            State::Unaware => {
                self.patrol(stats.walk_speed, p.patrol_range);
                if sees {
                    self.set_state(State::Chasing);
                }
            }
            // Lumbering toward whatever it is after.
            State::Chasing => {
                if let Some(target) = self.target {
                    self.face(target, p);
                    let gap = (target - self.position).length();
                    if senses.sees_player && gap < b.reach && self.on_ground {
                        self.set_state(State::Attacking(AttackPhase::Windup));
                    } else if (target.x - self.position.x).abs() > b.stop_distance {
                        self.walk = self.facing * stats.run_speed;
                    }
                }
                if self.unseen_for > p.lose_track_time {
                    self.set_state(State::Searching);
                }
            }
            State::Searching => {
                if sees {
                    self.set_state(State::Chasing);
                } else {
                    self.search(stats.walk_speed, p);
                }
            }
            State::Attacking(AttackPhase::Windup) if t > b.attack.windup + self.windup_extra => {
                self.set_state(State::Attacking(AttackPhase::Strike));
            }
            State::Attacking(AttackPhase::Strike) if t > b.attack.strike => {
                self.set_state(State::Attacking(AttackPhase::Recover));
            }
            State::Attacking(AttackPhase::Recover) if t > b.attack.recover => {
                self.set_state(State::Chasing);
            }
            State::Dizzy if t > p.dizzy_time => self.set_state(State::Chasing),
            State::Prone if t > p.prone_time => self.set_state(State::Dizzy),
            _ => {}
        }
    }

    /// Walks to where it last saw its target and looks both ways, then gives
    /// up and goes back to its business.
    fn search(&mut self, speed: f32, p: &EnemyParams) {
        let t = self.state_time;
        if let Some(target) = self.target {
            if (target.x - self.position.x).abs() > p.search_arrive {
                self.face(target, p);
                self.walk = self.facing * speed;
            } else {
                self.facing = if ((t * p.search_look_rate) as u32).is_multiple_of(2) {
                    1.0
                } else {
                    -1.0
                };
            }
        }
        if t > p.search_time {
            self.target = None;
            self.set_state(State::Unaware);
        }
    }

    /// Turns to face `point`, but only once it has been behind for a moment.
    fn turn_slowly(&mut self, point: Vec2, dt: f32, p: &EnemyParams) {
        let behind = (point.x - self.position.x) * self.facing < -p.face_deadzone;
        if behind {
            self.turn_wait += dt;
            if self.turn_wait > p.guard.turn_time {
                self.facing = -self.facing;
                self.turn_wait = 0.0;
            }
        } else {
            self.turn_wait = 0.0;
        }
    }

    /// Walks back and forth around home.
    fn patrol(&mut self, speed: f32, range: f32) {
        let offset = self.position.x - self.home.x;
        if offset > range {
            self.facing = -1.0;
        } else if offset < -range {
            self.facing = 1.0;
        }
        self.walk = self.facing * speed;
    }

    fn can_walk(&self, level: &Level, direction: f32, p: &EnemyParams) -> bool {
        let r = self.radius;
        let ahead = self.position + Vec2::new(direction * (r + p.ledge_probe_ahead), 0.0);
        let below = self.position
            + Vec2::new(
                direction * (r + p.ledge_probe_ahead),
                -(r + p.ledge_probe_below),
            );
        let solid_at = |at: Vec2| {
            level
                .solids
                .iter()
                .any(|s| s.penetration(at, p.ledge_probe_radius).is_some())
        };
        !solid_at(ahead) && solid_at(below)
    }

    /// Physics: gravity, walking, and collision with the level.
    pub fn step(&mut self, level: &Level, dt: f32, p: &EnemyParams) {
        self.hit_cooldown = (self.hit_cooldown - dt).max(0.0);
        if self.dead {
            return;
        }
        if self.held {
            return;
        }
        let can_move = !matches!(
            self.state,
            State::Surprised | State::Dizzy | State::Prone | State::Attacking(_) | State::Dodging
        );
        if self.thrown {
            // A thrown body slides freely until it slows down or hits something.
        } else if self.on_ground && can_move {
            let change = (self.walk - self.velocity.x).clamp(-p.walk_accel * dt, p.walk_accel * dt);
            self.velocity.x += change;
        } else if self.on_ground {
            self.velocity.x *= (1.0 - p.ground_friction * dt).max(0.0);
        }
        self.velocity.y += p.gravity * dt;
        self.position += self.velocity * dt;
        self.on_ground = false;
        self.impact = 0.0;
        self.collide_with_level(level, p);
    }

    /// Pushes the body out of the level and stops its motion into it.
    pub(crate) fn collide_with_level(&mut self, level: &Level, p: &EnemyParams) {
        for solid in &level.solids {
            if let Some((normal, depth)) = solid.penetration(self.position, self.radius) {
                self.position += normal * depth;
                let into = self.velocity.dot(normal);
                if into < 0.0 {
                    self.velocity -= normal * into;
                    self.impact = self.impact.max(-into);
                }
                if normal.y > p.ground_normal_y {
                    self.on_ground = true;
                }
            }
        }
    }
}

/// True if nothing in the level blocks the straight line from `a` to `b`.
pub fn line_of_sight(level: &Level, a: Vec2, b: Vec2, step: f32) -> bool {
    let steps = (a.distance(b) / step).ceil().max(1.0) as usize;
    (1..steps).all(|i| {
        let p = a.lerp(b, i as f32 / steps as f32);
        level.solids.iter().all(|s| s.penetration(p, 0.0).is_none())
    })
}
