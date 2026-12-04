//! What the moves remember between ticks.

use glam::Vec2;

use crate::cling::Cling;

/// An Expand press waiting for the moment it can act.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    /// The tick it went down on.
    pub tick: u64,
    /// Shrink was held when it did.
    pub shrunk: bool,
    /// How many ticks Shrink had been held.
    pub shrink_ticks: u32,
}

/// The run of hops Tar is on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HopChain {
    /// The speed the last hop left at.
    pub speed: f32,
    /// The side it went to: 1 or -1.
    pub dir: f32,
    /// The tick of the last hop.
    pub last_tick: Option<u64>,
}

/// A lunge under way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lunging {
    /// Seconds left.
    pub left: f32,
    /// How Tar moves while it lasts.
    pub velocity: Vec2,
}

/// What a held move (a cling, a lunge) asks of the body this tick: the
/// one place that says how Tar is carried. While a move holds, gravity is
/// off and the stick does not steer; the body is driven by the hold alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    /// Velocity to set this tick; `None` leaves it as the move left it.
    pub velocity: Option<Vec2>,
    /// Scale on the ground's friction (a cling slides: 0).
    pub friction_scale: f32,
}

/// Everything the movement stages carry from one tick to the next.
#[derive(Clone, Debug, Default)]
pub struct MoveState {
    /// Consecutive ticks off every floor.
    pub airborne_ticks: u32,
    /// Ticks since Tar last stood on a floor (0 while it does).
    pub ticks_since_floor: u32,
    /// A launch since the floor spends the coyote time.
    pub coyote_spent: bool,
    /// The tick of the last landing, if any.
    pub contact: Option<u64>,
    /// How fast Tar hit the floor at the last landing.
    pub impact: f32,
    /// Tar's velocity going into the latest airborne tick.
    pub air_velocity: Vec2,
    pub press: Option<Press>,
    /// A Shrink release waiting for the floor: the tick it came on.
    pub hop_buffer: Option<u64>,
    /// Ticks Shrink has been held.
    pub shrink_ticks: u32,
    /// Ticks Expand has been held.
    pub expand_ticks: u32,
    /// Expand springs the body back: Shrink counts as released until it is
    /// let go and pressed again.
    pub sprung: bool,
    pub hop: HopChain,
    /// Pinball mode: Expand is held in the air, so Tar rebounds off
    /// whatever it hits. Set each tick by the sim.
    pub pinball: bool,
    /// Expand was pressed in the air with nothing to land on or lunge at:
    /// the mode starts at once, not after `pinball.hold_time`. Lasts while
    /// Expand is held.
    pub pinball_pressed: bool,
    pub cling: Option<Cling>,
    pub lunge: Option<Lunging>,
    /// Set by the moves stage each tick while a move holds Tar.
    pub held: Option<Hold>,
    /// A lunge since the surface (or the last hit) is spent.
    pub lunge_spent: bool,
    /// Ticks the cling has had no surface under it.
    pub cling_lost: u32,
    /// A surface just let go of, and seconds until Tar may cling to it again.
    pub recling: Option<(Vec2, f32)>,
    /// Seconds the stick may not slow Tar down.
    pub steer_pause: f32,
    /// The side the stick last pointed to: 1 or -1; 0 before it did.
    pub facing: f32,
}

impl MoveState {
    /// True while Tar is held to a wall or ceiling.
    pub fn clinging(&self) -> bool {
        self.cling.is_some()
    }

    /// True while a lunge drives Tar.
    pub fn lunging(&self) -> bool {
        self.lunge.is_some()
    }
}
