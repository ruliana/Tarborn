//! Enemies: bodies that move on the ground, and a small state machine that
//! decides what they do and how easy they are to hurt.
//!
//! Every enemy kind shares one vocabulary of [`State`]s but only uses some of
//! them. The state is the whole point: an enemy that hasn't noticed you takes
//! triple damage, a guard with its shield up can't be hurt from the front, an
//! enemy winding up an attack can be interrupted into dizziness, and so on.

use std::collections::BTreeMap;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::controller::HitKind;
use crate::hitbox::{Aim, Attacker, Hitbox};
use crate::level::Level;
use crate::side;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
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
        /// The hit took the last of its health: it passes out.
        downed: bool,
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
    /// Dead for good: only a hazard kills. A hit that takes the last of its
    /// health makes an enemy pass out instead (see `out`).
    pub dead: bool,
    /// Seconds left passed out, lying down with no health; zero when awake.
    /// A body that is out stays in the world, solid, and wakes when it runs
    /// out.
    pub out: f32,
    /// Its tar drop was already given, so waking and passing out again
    /// doesn't pay twice.
    pub looted: bool,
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
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttackTiming {
    /// The telegraph: the time the player always gets to react.
    pub windup: f32,
    pub strike: f32,
    pub recover: f32,
}

/// Everything that makes one kind of enemy what it is. Kinds differ only in
/// these numbers and lists; the code that reads them is shared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Archetype {
    pub body: Body,
    /// How it decides what to do.
    pub brain: Brain,
    /// The player can latch onto it (unless something it does blocks a lunge).
    pub grabbable: bool,
    /// Kinds it goes after on sight, as it does the player.
    pub hunts: Vec<EnemyKind>,
    /// Kinds that send it running when they come close.
    pub fears: Vec<EnemyKind>,
    /// Kinds it eats by touching them, to heal.
    pub eats: Option<Diet>,
    /// It hops out of the way of lunges and grabs.
    pub evade: Option<Evade>,
    pub attack: Option<Attack>,
    /// How it takes a hit, by state: the first rule that matches decides.
    /// With none matching, it takes the plain damage and keeps its state.
    pub reactions: Vec<Reaction>,
}

/// The behaviour an archetype runs, with the numbers only it uses. Each
/// brain is a small state machine over the shared [`State`]s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Brain {
    /// Never moves or attacks.
    Still,
    /// Wanders, startles, and runs from the player and from what it fears.
    Skittish {
        /// Spotting the player closer than this startles it.
        startle_distance: f32,
        patrol_range: f32,
    },
    /// Holds a shield up, turns slowly, and attacks up close. Raises its
    /// baton overhead when it sees the player in the air.
    Sentinel {
        /// It starts its attack with the target this close...
        reach: f32,
        /// ...and walks closer until the target is within this share of it.
        approach_share: f32,
        /// A small step into the attack, m/s.
        lunge_step: f32,
        /// How long it takes to turn around once the player gets behind it.
        turn_time: f32,
        /// Seeing the player in the air this long, it raises its baton
        /// overhead (a reaction delay, so a quick hop can still beat it)...
        raise_delay: f32,
        /// ...and keeps it up this long after last seeing them in the air.
        raise_hold: f32,
    },
    /// Keeps its distance and attacks from afar after aiming.
    Ranged {
        /// It backs away from a player closer than this...
        comfort: f32,
        /// ...for at most this long, and at least `back_off_min` once the
        /// player is far enough again.
        back_off_time: f32,
        back_off_min: f32,
    },
    /// Chases and leaps at what it is after.
    Pouncer {
        /// It pounces from this far.
        reach: f32,
        /// The leap (forward, up), plus this much more up per metre the
        /// target is above it.
        leap: Vec2,
        climb: f32,
        /// Search walking speed as a share of its walk speed.
        search_speed_share: f32,
        /// It flees at least this long once nothing scares it any more.
        flee_min_time: f32,
    },
    /// Lumbers after what it is after and attacks from the ground.
    Bruiser {
        /// It starts its attack with the target this close.
        reach: f32,
        /// It stops walking when the target is this close sideways.
        stop_distance: f32,
    },
}

/// What a kind eats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diet {
    pub prey: Vec<EnemyKind>,
    /// It eats what is within this much beyond touching, and heals this much.
    pub reach: f32,
    pub meal: f32,
}

/// A hop out of the way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evade {
    /// (away, up), m/s.
    pub velocity: Vec2,
    /// How long the hop lasts; it can't be hit meanwhile.
    pub time: f32,
}

/// A kind's attack: when it is out, and what it puts out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attack {
    pub timing: AttackTiming,
    /// Damage to other enemies (the player loses a pip whatever hits it).
    pub damage: f32,
    pub out: Out,
}

/// What an attack puts out while it strikes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Out {
    /// A hitbox on the body.
    Hitbox(HitboxShape),
    /// A shot fired at the target when the windup ends.
    Shot(Shot),
}

/// A hitbox an attack puts out, relative to the enemy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HitboxShape {
    /// Its centre from the body's (ahead, up).
    pub offset: Vec2,
    pub radius: Size,
    /// Reach beyond touching.
    pub reach: f32,
    /// Only hits what stands on the ground.
    pub ground_only: bool,
    /// Hits once, on the first tick of the strike, instead of all through it.
    pub pulse: bool,
    pub kind: HitKind,
    pub aim: AimShape,
    pub push: crate::hitbox::Push,
}

/// A hitbox's size.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Size {
    /// The size of the body.
    Body,
    Fixed(f32),
}

/// The way an attack's hit travels, relative to the enemy's facing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum AimShape {
    /// Straight ahead.
    Ahead,
    /// Out from the hitbox's centre, or along (ahead, up) for a victim right on it.
    Radial(Vec2),
}

/// A shot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub speed: f32,
    pub radius: f32,
    /// Seconds before it fizzles.
    pub life: f32,
    /// Gap between the body and a new shot.
    pub gap: f32,
    /// Knockback on an enemy it hits (along the shot, up).
    pub knockback: Vec2,
}

/// One rule of how a kind takes a hit. Every condition left out matches anything.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reaction {
    /// The states it applies in; empty is all of them.
    #[serde(default)]
    pub states: Vec<State>,
    /// The hit comes down from above (slams, pogos, shockwaves).
    #[serde(default)]
    pub above: Option<bool>,
    /// The hit is from above or an impact.
    #[serde(default)]
    pub heavy: Option<bool>,
    /// The hit comes at its front, or at its back.
    #[serde(default)]
    pub front: Option<bool>,
    #[serde(default)]
    pub behind: Option<bool>,
    /// Its baton is raised overhead.
    #[serde(default)]
    pub baton: Option<bool>,
    /// The hit is blocked: no damage.
    #[serde(default)]
    pub block: bool,
    /// Blocking, it slides back at this speed.
    #[serde(default)]
    pub shove: Option<f32>,
    #[serde(default)]
    pub damage: Multiplier,
    /// The state it goes to; left out, it keeps its state.
    #[serde(default)]
    pub next: Option<State>,
}

/// Which of the shared damage multipliers a hit takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Multiplier {
    #[default]
    Normal,
    /// Caught unaware.
    Surprise,
    /// Hit while open (recovering, dizzy, prone).
    Open,
    /// Hit mid wind-up.
    Interrupt,
}

/// The facts about one hit that reactions look at.
#[derive(Clone, Copy, Debug)]
struct HitFacts {
    above: bool,
    heavy: bool,
    front: bool,
    behind: bool,
    baton: bool,
}

impl Reaction {
    fn matches(&self, state: State, hit: HitFacts) -> bool {
        let wants = |want: Option<bool>, is: bool| want.is_none_or(|w| w == is);
        (self.states.is_empty() || self.states.contains(&state))
            && wants(self.above, hit.above)
            && wants(self.heavy, hit.heavy)
            && wants(self.front, hit.front)
            && wants(self.behind, hit.behind)
            && wants(self.baton, hit.baton)
    }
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
    /// How long an enemy lies passed out after its health runs out, seconds.
    pub pass_out_time: f32,
    /// Share of its full health it wakes up with.
    pub wake_health: f32,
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
    /// Every kind, by name.
    pub kinds: BTreeMap<EnemyKind, Archetype>,
}

impl Default for EnemyParams {
    fn default() -> Self {
        crate::SimParams::built_in().enemies.clone()
    }
}

impl EnemyParams {
    /// The archetype of `kind`. Every kind has one (checked on loading).
    pub fn kind(&self, kind: EnemyKind) -> &Archetype {
        &self.kinds[&kind]
    }

    pub fn body(&self, kind: EnemyKind) -> &Body {
        &self.kind(kind).body
    }

    /// The kind's attack timing. None for kinds that don't attack.
    pub fn attack(&self, kind: EnemyKind) -> Option<&AttackTiming> {
        self.kind(kind).attack.as_ref().map(|a| &a.timing)
    }

    fn multiplier(&self, m: Multiplier) -> f32 {
        match m {
            Multiplier::Normal => 1.0,
            Multiplier::Surprise => self.surprise_damage,
            Multiplier::Open => self.open_damage,
            Multiplier::Interrupt => self.interrupt_damage,
        }
    }

    /// Problems the file's shape doesn't rule out.
    pub fn validate(&self) -> Result<(), String> {
        if self.pass_out_time <= 0.0 || !(0.0..=1.0).contains(&self.wake_health) {
            return Err("enemies: pass_out_time must be positive and wake_health 0..1".into());
        }
        for kind in EnemyKind::ALL {
            let Some(a) = self.kinds.get(&kind) else {
                return Err(format!("enemies.kinds: {kind:?} is missing"));
            };
            if a.body.radius <= 0.0 || a.body.health <= 0.0 {
                return Err(format!(
                    "enemies: {kind:?} needs a positive radius and health"
                ));
            }
            let attacks = !matches!(a.brain, Brain::Still | Brain::Skittish { .. });
            if attacks != a.attack.is_some() {
                return Err(format!(
                    "enemies: {kind:?}: a {:?} brain {} an attack",
                    a.brain,
                    if attacks { "needs" } else { "has no use for" }
                ));
            }
        }
        Ok(())
    }
}

impl Archetype {
    /// Its attack's timing. Only brains that attack ask, and those always
    /// have an attack (checked on loading).
    fn timing(&self) -> AttackTiming {
        self.attack
            .as_ref()
            .map(|a| a.timing)
            .expect("an attacking brain has an attack")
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
            out: 0.0,
            looted: false,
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

    /// Still in the world, awake or passed out.
    pub fn alive(&self) -> bool {
        !self.dead
    }

    /// Awake: it thinks, acts, can be hit and is a target.
    pub fn awake(&self) -> bool {
        !self.dead && self.out <= 0.0
    }

    /// Passes out where it is, for `p.pass_out_time`.
    pub fn pass_out(&mut self, p: &EnemyParams) {
        self.health = 0.0;
        self.out = p.pass_out_time;
        self.walk = 0.0;
        self.struck = false;
        self.fire = None;
        self.set_state(State::Prone);
    }

    /// Share of the time it has left passed out, 1 just after it dropped
    /// and 0 as it wakes; None when awake.
    pub fn out_share(&self, p: &EnemyParams) -> Option<f32> {
        (self.alive() && self.out > 0.0).then(|| self.out / p.pass_out_time)
    }

    /// Wakes up groggy, with the health the wake-up gives.
    fn wake(&mut self, p: &EnemyParams) {
        self.out = 0.0;
        self.health = self.max_health * p.wake_health;
        self.set_state(State::Dizzy);
    }

    /// Whether a grab from `direction` (the way the lunge travels) can latch
    /// on: a kind that can be grabbed, unless whatever would block a lunge
    /// from there (a guard's shield) is up.
    pub fn grabbable(&self, direction: Vec2, p: &EnemyParams) -> bool {
        let blocked = self
            .reaction(HitKind::Lunge, direction, p)
            .is_some_and(|r| r.block);
        p.kind(self.kind).grabbable && !blocked
    }

    /// Holding its baton up overhead, blocking hits from above.
    pub fn baton_raised(&self) -> bool {
        self.state == State::Defending && self.baton_up > 0.0
    }

    /// The hitbox its attack puts out while it strikes, as enemy number `i`,
    /// and whether it hits only on the first tick of the strike (a pulse,
    /// like a quake). None for kinds with no attack or one that shoots.
    pub fn attack_hitbox(&self, i: usize, p: &EnemyParams) -> Option<(Hitbox, bool)> {
        let e = self;
        let attack = p.kind(e.kind).attack.as_ref()?;
        let Out::Hitbox(shape) = &attack.out else {
            return None;
        };
        // Shapes are written facing right.
        let ahead = |v: Vec2| Vec2::new(v.x * e.facing, v.y);
        let radius = match shape.radius {
            Size::Body => e.radius,
            Size::Fixed(r) => r,
        };
        let aim = match shape.aim {
            AimShape::Ahead => Aim::Ahead(e.facing),
            AimShape::Radial(fallback) => Aim::Radial {
                fallback: ahead(fallback),
            },
        };
        let hitbox = Hitbox {
            owner: Attacker::Enemy(i),
            at: e.position + ahead(shape.offset),
            radius,
            reach: shape.reach,
            ground_only: shape.ground_only,
            hits_player: !e.struck,
            kind: shape.kind,
            damage: attack.damage,
            aim,
            push: shape.push,
        };
        Some((hitbox, shape.pulse))
    }

    /// True while the attack can hurt.
    pub fn striking(&self) -> bool {
        self.state == State::Attacking(AttackPhase::Strike)
    }

    /// A skitter hops out of the way of lunges and grabs, unless it is stunned
    /// or committed to its own pounce.
    pub fn can_evade(&self, p: &EnemyParams) -> bool {
        p.kind(self.kind).evade.is_some()
            && self.awake()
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
        let Some(evade) = &p.kind(self.kind).evade else {
            return;
        };
        let away = side(self.position.x, from.x);
        let hop = evade.velocity;
        self.velocity = Vec2::new(away * hop.x, hop.y);
        self.target = Some(from);
        self.face(from, p);
        self.set_state(State::Dodging);
        self.hit_cooldown = evade.time;
    }

    /// Dies for good on the spot, with no hit (a hazard).
    pub fn die(&mut self) {
        self.health = 0.0;
        self.held = false;
        self.thrown = false;
        self.dead = true;
    }

    /// Eats something: heals, and keeps its place.
    pub fn eat(&mut self, p: &EnemyParams) {
        if let Some(diet) = &p.kind(self.kind).eats {
            self.health = (self.health + diet.meal).min(self.max_health);
        }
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
        // A body that is out can't be hurt: it only lies there.
        if !self.awake() {
            return HitOutcome::Hurt {
                damage: 0.0,
                downed: false,
            };
        }
        let (multiplier, next) = match self.reaction(kind, direction, p) {
            Some(r) if r.block => {
                if let Some(shove) = r.shove {
                    self.velocity = Vec2::new(direction.x.signum() * shove, 0.0);
                }
                return HitOutcome::Blocked;
            }
            Some(r) => (p.multiplier(r.damage), r.next.unwrap_or(self.state)),
            None => (1.0, self.state),
        };

        let damage = damage * multiplier;
        self.health -= damage;
        self.velocity = knockback * p.body(self.kind).knockback_scale;
        if self.health <= 0.0 {
            self.pass_out(p);
            return HitOutcome::Hurt {
                damage,
                downed: true,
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
            downed: false,
        }
    }

    /// The first of its kind's reactions that fits a hit of `kind`
    /// travelling along `direction` (from the attacker toward it).
    fn reaction<'a>(
        &self,
        kind: HitKind,
        direction: Vec2,
        p: &'a EnemyParams,
    ) -> Option<&'a Reaction> {
        // The hit comes at the side it faces when it travels against its facing.
        let above = matches!(kind, HitKind::Slam | HitKind::Pogo | HitKind::Shockwave);
        let hit = HitFacts {
            above,
            heavy: above || kind == HitKind::Impact,
            front: direction.x * self.facing < -p.side_threshold,
            behind: direction.x * self.facing > p.side_threshold,
            baton: self.baton_raised(),
        };
        p.kind(self.kind)
            .reactions
            .iter()
            .find(|r| r.matches(self.state, hit))
    }

    /// Decides what to do this tick.
    pub fn think(&mut self, senses: Senses, level: &Level, dt: f32, p: &EnemyParams) {
        if !self.alive() {
            return;
        }
        if self.out > 0.0 {
            // Passed out: lies there until the time is up.
            self.out -= dt;
            self.walk = 0.0;
            if self.out <= 0.0 {
                self.wake(p);
            }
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
        match p.kind(self.kind).brain {
            Brain::Still => {}
            Brain::Skittish {
                startle_distance,
                patrol_range,
            } => self.skittish(senses, startle_distance, patrol_range, p),
            Brain::Sentinel { .. } => self.sentinel(senses, dt, p),
            Brain::Ranged { .. } => self.ranged(senses, p),
            Brain::Pouncer { .. } => self.pouncer(senses, p),
            Brain::Bruiser { .. } => self.bruiser(senses, p),
        }
        // Don't walk off ledges or into walls.
        if self.walk != 0.0 && !self.can_walk(level, self.walk.signum(), p) {
            self.walk = 0.0;
            if self.state == State::Unaware {
                self.facing = -self.facing;
            }
        }
    }

    fn skittish(
        &mut self,
        senses: Senses,
        startle_distance: f32,
        patrol_range: f32,
        p: &EnemyParams,
    ) {
        let stats = p.body(self.kind);
        let near = senses.player.distance(self.position) < startle_distance;
        if let Some(threat) = senses.threat
            && matches!(self.state, State::Unaware | State::Fleeing)
        {
            self.target = Some(threat);
            self.unseen_for = 0.0;
            self.set_state(State::Fleeing);
        }
        match self.state {
            State::Unaware => {
                self.patrol(stats.walk_speed, patrol_range);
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

    fn sentinel(&mut self, senses: Senses, dt: f32, p: &EnemyParams) {
        let kind = p.kind(self.kind);
        let Brain::Sentinel {
            reach,
            approach_share,
            lunge_step,
            turn_time,
            raise_delay,
            raise_hold,
        } = kind.brain
        else {
            return;
        };
        let (stats, timing) = (&kind.body, kind.timing());
        let t = self.state_time;
        // Up goes the baton whenever it sees the player jump.
        if senses.sees_player && senses.player_airborne && self.state == State::Defending {
            self.raise_wait += dt;
            if self.raise_wait >= raise_delay {
                self.baton_up = raise_hold;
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
                    self.turn_slowly(target, dt, turn_time, p);
                    let gap = (target - self.position).length();
                    // It holds the block while the baton is up, and swings once it's down.
                    if sees && gap < reach && self.baton_up <= 0.0 {
                        self.set_state(State::Attacking(AttackPhase::Windup));
                    } else if gap > reach * approach_share {
                        self.walk = self.facing * stats.run_speed;
                    }
                }
                if self.unseen_for > p.lose_track_time {
                    self.set_state(State::Searching);
                }
            }
            State::Attacking(AttackPhase::Windup) if t > timing.windup + self.windup_extra => {
                self.set_state(State::Attacking(AttackPhase::Strike));
                // A small step into the swing.
                self.velocity.x = self.facing * lunge_step;
            }
            State::Attacking(AttackPhase::Strike) if t > timing.strike => {
                self.set_state(State::Attacking(AttackPhase::Recover));
            }
            State::Attacking(AttackPhase::Recover) if t > timing.recover => {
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

    fn ranged(&mut self, senses: Senses, p: &EnemyParams) {
        let kind = p.kind(self.kind);
        let Brain::Ranged {
            comfort,
            back_off_time,
            back_off_min,
        } = kind.brain
        else {
            return;
        };
        let (stats, timing) = (&kind.body, kind.timing());
        let t = self.state_time;
        let close = senses.player.distance(self.position) < comfort;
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
                if t > back_off_time || !close && t > back_off_min {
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
                    if t > timing.windup + self.windup_extra {
                        self.fire = (target - self.position).try_normalize();
                        self.set_state(State::Attacking(AttackPhase::Strike));
                    }
                }
            }
            State::Attacking(AttackPhase::Strike) if t > timing.strike => {
                self.set_state(State::Attacking(AttackPhase::Recover));
            }
            State::Attacking(AttackPhase::Recover) if t > timing.recover => {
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

    fn pouncer(&mut self, senses: Senses, p: &EnemyParams) {
        let kind = p.kind(self.kind);
        let Brain::Pouncer {
            reach,
            leap,
            climb,
            search_speed_share,
            flee_min_time,
        } = kind.brain
        else {
            return;
        };
        let (stats, timing) = (&kind.body, kind.timing());
        let dodge_time = kind.evade.as_ref().map_or(0.0, |e| e.time);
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
                    if sees && (target - self.position).length() < reach {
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
                    self.search(stats.walk_speed * search_speed_share, p);
                }
            }
            State::Attacking(AttackPhase::Windup) => {
                if let Some(target) = self.target {
                    self.face(target, p);
                }
                if t > timing.windup + self.windup_extra {
                    let target = self.target.unwrap_or(self.position);
                    let offset = target - self.position;
                    // A long, flat leap: it overshoots a target that holds still.
                    self.velocity =
                        Vec2::new(self.facing * leap.x, leap.y + offset.y.max(0.0) * climb);
                    self.set_state(State::Attacking(AttackPhase::Strike));
                }
            }
            State::Attacking(AttackPhase::Strike) if t > timing.strike => {
                self.set_state(State::Attacking(AttackPhase::Recover));
            }
            State::Attacking(AttackPhase::Recover) if t > timing.recover => {
                self.set_state(State::Chasing);
            }
            // Lands from the hop and comes right back at you.
            State::Dodging if t > dodge_time && self.on_ground => {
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
                    self.facing = side(self.position.x, threat.x);
                }
                self.walk = self.facing * stats.run_speed;
                if senses.threat.is_none() && t > flee_min_time {
                    self.target = None;
                    self.set_state(State::Unaware);
                }
            }
            _ => {}
        }
    }

    fn bruiser(&mut self, senses: Senses, p: &EnemyParams) {
        let kind = p.kind(self.kind);
        let Brain::Bruiser {
            reach,
            stop_distance,
        } = kind.brain
        else {
            return;
        };
        let (stats, timing) = (&kind.body, kind.timing());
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
                    if senses.sees_player && gap < reach && self.on_ground {
                        self.set_state(State::Attacking(AttackPhase::Windup));
                    } else if (target.x - self.position.x).abs() > stop_distance {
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
            State::Attacking(AttackPhase::Windup) if t > timing.windup + self.windup_extra => {
                self.set_state(State::Attacking(AttackPhase::Strike));
            }
            State::Attacking(AttackPhase::Strike) if t > timing.strike => {
                self.set_state(State::Attacking(AttackPhase::Recover));
            }
            State::Attacking(AttackPhase::Recover) if t > timing.recover => {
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
    fn turn_slowly(&mut self, point: Vec2, dt: f32, turn_time: f32, p: &EnemyParams) {
        let behind = (point.x - self.position.x) * self.facing < -p.face_deadzone;
        if behind {
            self.turn_wait += dt;
            if self.turn_wait > turn_time {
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
