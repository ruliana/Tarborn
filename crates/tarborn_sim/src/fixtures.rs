//! Hand-built rooms kept in code for tests: copies of the room files in
//! `crates/tarborn/assets/chunks/rooms/` (the pcg crate's `rooms` tests
//! check that the files rebuild them exactly). The game plays the files;
//! these exist so the simulation can be tested without the chunk loader.
//! Their numbers are level layout, not tuning, so they are the one place
//! in the simulation allowed to write numbers in code.

use glam::Vec2;

use crate::Sim;
use crate::arena::{Arena, Drop};
use crate::enemy::{Enemy, EnemyKind};
use crate::level::{Level, Solid, arc_points, arch, fillet};
use crate::portal::{Portal, PortalParams};

/// Where the player starts: on the high middle platform.
pub const ARENA_SPAWN: Vec2 = Vec2::new(0.0, 9.0);

/// Half the screen, in metres, in the arena fixture (a copy of
/// `chunks/rooms/arena.ron`).
pub const ARENA_VIEW: Vec2 = Vec2::new(21.3, 12.0);

/// Portals in the corners that keep a grub around each, to throw or to
/// feed the brutes.
const GRUB_PORTALS: [Vec2; 2] = [Vec2::new(-17.0, 0.6), Vec2::new(17.0, 0.6)];

impl Arena {
    /// The waves in the arena room, mixing every kind more and more.
    pub fn standard() -> Self {
        use EnemyKind::*;
        let d = |kind, x: f32, y: f32| Drop {
            kind,
            at: Vec2::new(x, y),
        };
        Self::new(vec![
            // Shields: flank, slam, or throw a grub.
            vec![d(Guard, -10.0, 2.0), d(Guard, 10.0, 2.0)],
            // Ranged from the ledges, and a skitter that won't take a lunge.
            vec![
                d(Spitter, -11.0, 6.5),
                d(Spitter, 11.0, 6.5),
                d(Skitter, -6.0, 2.0),
            ],
            // A skitter pack, and guards that hate skitters.
            vec![
                d(Skitter, -15.0, 2.0),
                d(Skitter, 6.0, 2.0),
                d(Skitter, 15.0, 2.0),
                d(Guard, -12.0, 2.0),
                d(Guard, 12.0, 2.0),
            ],
            // A brute, with company to get caught in its slams.
            vec![
                d(Brute, 12.0, 2.5),
                d(Guard, -10.0, 2.0),
                d(Spitter, -11.0, 6.5),
            ],
            // Everything.
            vec![
                d(Brute, -12.0, 2.5),
                d(Brute, 12.0, 2.5),
                d(Skitter, -6.0, 2.0),
                d(Skitter, 6.0, 2.0),
                d(Spitter, 11.0, 6.5),
                d(Guard, 0.0, 10.0),
            ],
        ])
    }
}

impl Sim {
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
        sim.hazards = arena_hazards();
        sim.arena = Some(Arena::standard());
        sim.portals = grub_portals();
        // The arena camera is zoomed out to show the whole room.
        sim.view = ARENA_VIEW;
        sim
    }
}

impl Level {
    /// A small hand-built test room: floor, walls, a ceiling, a slope and a ledge.
    /// Units are metres; the blob is about one metre across.
    pub fn test_room() -> Self {
        let v = Vec2::new;
        Self {
            solids: vec![
                Solid::rect(v(-20.0, -2.0), v(20.0, 0.0)),   // floor
                Solid::rect(v(-21.0, -2.0), v(-20.0, 12.0)), // left wall
                Solid::rect(v(20.0, -2.0), v(21.0, 12.0)),   // right wall
                Solid::rect(v(-21.0, 12.0), v(21.0, 13.0)),  // ceiling
                Solid::new(vec![v(4.0, 0.0), v(12.0, 0.0), v(12.0, 4.0)]), // slope
                Solid::rect(v(12.0, 0.0), v(20.0, 4.0)),     // plateau after the slope
                Solid::rect(v(-12.0, 5.0), v(-6.0, 5.5)),    // floating ledge
                Solid::rect(v(-4.0, 0.0), v(-3.0, 8.0)),     // tall pillar to climb
            ],
        }
    }
}

impl Level {
    /// A room for trying the level dressing: a ramp, quarter-pipe corners, an
    /// arched bridge, a dome and a ledge. Units are metres.
    pub fn dressing_room() -> Self {
        use std::f32::consts::PI;
        let v = Vec2::new;
        let mut solids = vec![
            Solid::rect(v(-20.0, -2.0), v(20.0, 0.0)),   // floor
            Solid::rect(v(-21.0, -2.0), v(-20.0, 15.0)), // left wall
            Solid::rect(v(20.0, -2.0), v(21.0, 15.0)),   // right wall
            Solid::rect(v(-21.0, 14.0), v(21.0, 15.0)),  // ceiling
            Solid::new(vec![v(2.0, 0.0), v(8.0, 0.0), v(8.0, 2.5)]), // ramp
            Solid::rect(v(8.0, 0.0), v(20.0, 2.5)),      // plateau
            Solid::rect(v(-14.0, 4.5), v(-9.0, 4.9)),    // ledge
        ];
        // Quarter-pipes where the floor meets the left wall and the plateau the right.
        solids.extend(fillet(v(-20.0, 0.0), v(-17.5, 2.5), 2.5, PI, 1.5 * PI, 10));
        solids.extend(fillet(
            v(20.0, 2.5),
            v(18.5, 4.0),
            1.5,
            1.5 * PI,
            2.0 * PI,
            8,
        ));
        // A rounded corner where the ceiling meets the left wall.
        solids.extend(fillet(
            v(-20.0, 14.0),
            v(-17.0, 11.0),
            3.0,
            0.5 * PI,
            PI,
            12,
        ));
        // An arched bridge and a dome on the plateau.
        solids.extend(arch(-4.0, 4.0, 7.5, 1.6, 0.5, 12));
        solids.push(Solid::convex(arc_points(v(14.0, 2.5), 1.6, 0.0, PI, 14)));
        Self { solids }
    }
}

/// The arena's grub portals, spitting toward the middle of the room.
pub(crate) fn grub_portals() -> Vec<Portal> {
    GRUB_PORTALS
        .iter()
        .map(|&at| {
            let inward = Vec2::new(-at.x.signum(), 1.0);
            Portal::new(EnemyKind::Grub, at, inward, PortalParams::default())
        })
        .collect()
}

impl Level {
    /// A wide room with ledges, a high middle platform, walls to climb and a
    /// strip of spikes under the middle.
    pub fn arena() -> Self {
        let v = Vec2::new;
        Self {
            solids: vec![
                Solid::rect(v(-20.0, -2.0), v(20.0, 0.0)),   // floor
                Solid::rect(v(-21.0, -2.0), v(-20.0, 17.0)), // left wall
                Solid::rect(v(20.0, -2.0), v(21.0, 17.0)),   // right wall
                Solid::rect(v(-21.0, 16.0), v(21.0, 17.0)),  // ceiling
                Solid::rect(v(-14.0, 5.0), v(-8.0, 5.5)),    // left ledge
                Solid::rect(v(8.0, 5.0), v(14.0, 5.5)),      // right ledge
                Solid::rect(v(-3.0, 8.0), v(3.0, 8.5)),      // high middle platform
                Solid::rect(v(-20.0, 0.0), v(-18.0, 2.5)),   // left step
                Solid::rect(v(18.0, 0.0), v(20.0, 2.5)),     // right step
            ],
        }
    }
}

/// The spikes under the middle platform.
pub fn arena_hazards() -> Vec<Solid> {
    vec![Solid::rect(Vec2::new(-1.5, 0.0), Vec2::new(1.5, 0.3))]
}
