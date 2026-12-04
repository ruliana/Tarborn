//! The planner bot: finds input tapes that take Tar to a goal, by searching
//! over macro-actions in the full simulation.
//!
//! The search is Go-Explore style: it keeps an archive of cells (bucketed
//! positions), each holding the quickest simulation state found that
//! reaches it, and each iteration expands the most promising cells plus a
//! few at random with every macro-action. Everything is deterministic: the
//! archive is ordered and the random picks come from a seeded generator.
//!
//! The macro-actions are generated from the move vocabulary
//! ([`tarborn_sim::moves::MoveKind`]): see [`library`]. A move with a timing
//! (a timed bounce, a kick) is a family of macros that differ in the press
//! offset, in ticks.

use std::collections::BTreeMap;
use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tarborn_sim::critters::CritterEvent;
use tarborn_sim::moves::MoveKind;
use tarborn_sim::props::WorldEvent;
use tarborn_sim::{Event, EventName, Sim};

use crate::tape::{Buttons, Tape, intent, play_until};
use crate::{ChunkError, Rng};

const BUILT_IN_PARAMS: &str = include_str!("../../tarborn/assets/pcg/planner.ron");

/// A stretch of ticks, `from` up to but not including `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub from: u64,
    pub to: u64,
}

impl Span {
    pub fn contains(&self, k: u64) -> bool {
        (self.from..self.to).contains(&k)
    }
}

/// One macro-action: a stick direction held throughout, and when each
/// button is down, in ticks from the start of the macro.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    /// For reports: the move and its timing, such as `TimedBounce@4`.
    pub name: String,
    /// The move this macro goes for.
    pub kind: MoveKind,
    pub stick: Vec2,
    pub shrink: Vec<Span>,
    pub expand: Vec<Span>,
}

impl Macro {
    /// What is held `k` ticks into the macro.
    pub fn buttons(&self, k: u64) -> Buttons {
        Buttons {
            shrink: self.shrink.iter().any(|s| s.contains(k)),
            expand: self.expand.iter().any(|s| s.contains(k)),
            stick: self.stick,
        }
    }

    /// Ticks until the last button comes up: the shortest the macro runs.
    pub fn len(&self) -> u64 {
        self.shrink
            .iter()
            .chain(&self.expand)
            .map(|s| s.to)
            .max()
            .unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the macro presses any button: moves other than rolling.
    pub fn uses_buttons(&self) -> bool {
        !self.shrink.is_empty() || !self.expand.is_empty()
    }

    /// The macro's behaviour without its name, to find duplicates.
    fn script(&self) -> (Vec<i32>, &[Span], &[Span]) {
        let stick = vec![
            (self.stick.x * 100.0).round() as i32,
            (self.stick.y * 100.0).round() as i32,
        ];
        (stick, &self.shrink, &self.expand)
    }
}

/// How the macro library is built from the moves, from the `library` block
/// of `assets/pcg/planner.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryParams {
    /// Stick x directions to try: -1 left, 0 none, 1 right.
    pub directions: Vec<f32>,
    /// Ticks an Expand press is held down.
    pub tap_ticks: u64,
    /// Ticks Shrink is held before it is let go (a hop) or before Expand
    /// (a high jump).
    pub shrink_holds: Vec<u64>,
    /// Ticks into a macro that a timed Expand goes down: the press offset
    /// of the timed moves. The first offset is the plain press.
    pub press_offsets: Vec<u64>,
    /// How far down the stick is pushed for a slam.
    pub stick_down: f32,
}

/// Every macro for the given moves. The match is exhaustive: a new
/// [`MoveKind`] cannot be added without saying how a bot plays it.
///
/// Moves that only ever happen on their own (a cling, a landing) are the
/// plain stick macro, a push toward the surface.
pub fn library(kinds: &[MoveKind], p: &LibraryParams) -> Vec<Macro> {
    let tap = p.tap_ticks;
    let mut out: Vec<Macro> = Vec::new();
    let mut add = |name: String, kind, stick: Vec2, shrink: Vec<Span>, expand: Vec<Span>| {
        out.push(Macro {
            name,
            kind,
            stick,
            shrink,
            expand,
        });
    };
    let held = |from: u64, to: u64| vec![Span { from, to }];
    let side = |dir: f32| Vec2::new(dir, 0.0);
    for &kind in kinds {
        match kind {
            // Pushing along a surface: a roll, or pressing into a wall.
            MoveKind::Roll | MoveKind::Cling => {
                for &d in &p.directions {
                    add(format!("{kind:?}{d:+}"), kind, side(d), vec![], vec![]);
                }
            }
            MoveKind::Hop => {
                for &d in &p.directions {
                    for &h in &p.shrink_holds {
                        add(format!("Hop{d:+}/{h}"), kind, side(d), held(0, h), vec![]);
                    }
                }
            }
            MoveKind::Jump => {
                for &d in &p.directions {
                    add(format!("Jump{d:+}"), kind, side(d), vec![], held(0, tap));
                }
            }
            MoveKind::HighJump => {
                for &d in &p.directions {
                    for &h in &p.shrink_holds {
                        add(
                            format!("HighJump{d:+}/{h}"),
                            kind,
                            side(d),
                            held(0, h + tap),
                            held(h, h + tap),
                        );
                    }
                }
            }
            // Expand held in the air.
            MoveKind::PinballBounce => {
                for &d in &p.directions {
                    for &h in &p.shrink_holds {
                        add(
                            format!("Pinball{d:+}/{h}"),
                            kind,
                            side(d),
                            vec![],
                            held(0, h),
                        );
                    }
                }
            }
            MoveKind::TimedBounce | MoveKind::WallKick | MoveKind::CeilingKick => {
                let up = if kind == MoveKind::CeilingKick {
                    1.0
                } else {
                    0.0
                };
                for &d in &p.directions {
                    for &o in &p.press_offsets {
                        add(
                            format!("{kind:?}{d:+}@{o}"),
                            kind,
                            Vec2::new(d, up),
                            vec![],
                            held(o, o + tap),
                        );
                    }
                }
            }
            MoveKind::ShrinkBounce | MoveKind::ShrinkKick => {
                for &d in &p.directions {
                    for &o in &p.press_offsets {
                        add(
                            format!("{kind:?}{d:+}@{o}"),
                            kind,
                            side(d),
                            held(0, o + tap),
                            held(o, o + tap),
                        );
                    }
                }
            }
            MoveKind::Lunge => {
                for &d in &p.directions {
                    add(format!("Lunge{d:+}"), kind, side(d), vec![], held(0, tap));
                }
            }
            MoveKind::Slam => {
                add(
                    "Slam".to_string(),
                    kind,
                    Vec2::new(0.0, -p.stick_down),
                    vec![],
                    held(0, tap),
                );
            }
        }
    }
    // Two moves can come down to the same buttons (a cling is a roll toward
    // a wall): keep the first.
    let mut seen = Vec::new();
    out.retain(|m| {
        let script = (m.script().0, m.shrink.clone(), m.expand.clone());
        let fresh = !seen.contains(&script);
        seen.push(script);
        fresh
    });
    out
}

/// Tunables for the planner, from `assets/pcg/planner.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlannerParams {
    pub cell: f32,
    pub beam: usize,
    pub explore: usize,
    pub iterations: usize,
    pub tick_budget: u64,
    pub settle_ticks: u64,
    pub goal_half: Vec2,
    pub goal_contact: bool,
    pub goal_max_speed: f32,
    pub time_weight: f32,
    pub visit_weight: f32,
    /// How long each macro-action runs at least, in ticks (a macro that
    /// needs longer runs to its own end).
    pub durations: Vec<u64>,
    pub library: LibraryParams,
    pub solutions: usize,
    pub enemy_seeds: u64,
    pub pass_share: f32,
    pub enemy_jitter: f32,
    pub replay_slack: u64,
}

impl Default for PlannerParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN_PARAMS).expect("built-in assets/pcg/planner.ron is valid")
    }
}

impl PlannerParams {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }
}

/// Where a route ends and what counts as arriving there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    /// The middle of the goal region.
    pub at: Vec2,
    /// Half its size: Tar's centre must be inside the box...
    pub half: Vec2,
    /// ...while touching something, so flying past doesn't count...
    pub contact: bool,
    /// ...and moving no faster than this, so rolling across doesn't either.
    pub max_speed: f32,
}

impl Goal {
    /// Arriving anywhere in the box counts, at any speed: an opening to go
    /// through, such as a chunk's exit.
    pub fn region(at: Vec2, half: Vec2) -> Self {
        Self {
            at,
            half,
            contact: false,
            max_speed: f32::INFINITY,
        }
    }

    pub fn reached(&self, sim: &Sim) -> bool {
        self.distance(sim) == 0.0
            && (!self.contact || sim.blob.touching_count() > 0)
            && sim.blob.velocity().length() <= self.max_speed
    }

    /// How far Tar's centre is from the goal region, 0 inside it.
    pub fn distance(&self, sim: &Sim) -> f32 {
        let d = (sim.blob.center() - self.at).abs() - self.half;
        d.max(Vec2::ZERO).length()
    }

    /// The same rules around another point.
    pub fn moved_to(self, at: Vec2) -> Self {
        Self { at, ..self }
    }
}

/// A tape that reached the goal.
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    pub tape: Tape,
    /// Ticks from the start until Tar was within reach of the goal.
    pub ticks: u64,
    /// The moves performed on the way, in order.
    pub moves: Vec<EventName>,
    /// Share of enemy variations the tape also works on, from 0 to 1.
    pub pass_rate: f32,
}

impl Solution {
    pub fn passes(&self, params: &PlannerParams) -> bool {
        self.pass_rate >= params.pass_share
    }
}

/// What the search found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Distinct solutions, quickest first.
    pub solutions: Vec<Solution>,
    /// Iterations run and cells reached, for reports.
    pub iterations: usize,
    pub cells: usize,
    /// The closest the search got to the goal.
    pub closest: f32,
}

impl Plan {
    pub fn reached(&self) -> bool {
        !self.solutions.is_empty()
    }

    pub fn quickest(&self) -> Option<&Solution> {
        self.solutions.first()
    }
}

#[derive(Clone)]
struct Node {
    sim: Sim,
    tape: Tape,
    tick: u64,
    /// What was held on the last tick, so a new press can let go first.
    last: Buttons,
    visits: u32,
    /// The moves done so far, so a solution's moves are known the moment it
    /// reaches the goal.
    moves: Vec<EventName>,
}

type Cell = (i32, i32, bool);

fn cell_of(sim: &Sim, size: f32) -> Cell {
    let c = sim.blob.center();
    (
        (c.x / size).floor() as i32,
        (c.y / size).floor() as i32,
        sim.blob.touching_count() > 0,
    )
}

/// Moves each critter sideways by up to `jitter` metres and picks its
/// facing at random. Seed 0 leaves the critters as they are.
pub fn vary_enemies(sim: &mut Sim, seed: u64, jitter: f32) {
    if seed == 0 {
        return;
    }
    let mut rng = Rng::new(seed);
    for enemy in &mut sim.critters.enemies {
        enemy.pos.x += (rng.unit() * 2.0 - 1.0) * jitter;
        enemy.facing = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
    }
}

/// Whether Tar met a critter this tick: hit one, was bumped by one, or
/// lunged at one. A bot that never uses an enemy treats this as a dead end.
pub fn met_enemy(events: &[Event]) -> bool {
    events.iter().any(|e| match e {
        Event::Hit(_) | Event::Critter(CritterEvent::KnockedOut { .. }) => true,
        Event::Move(m) => m.kind == MoveKind::Lunge,
        _ => false,
    })
}

/// Whether a hazard sent Tar back to the start this tick.
pub fn was_reset(events: &[Event]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::World(WorldEvent::Reset { .. })))
}

/// What became of one macro-action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Extended {
    /// Still on the way.
    Going,
    /// Within reach of the goal; the tape ends at that tick.
    Reached,
    /// A dead end: a hazard reset Tar, or a bot that avoids enemies met one.
    Lost,
}

/// Plans routes from a starting simulation to goals.
#[derive(Clone)]
pub struct Planner {
    pub params: PlannerParams,
    /// The macro-actions the search may use.
    pub macros: Vec<Macro>,
    /// Never meet an enemy (see [`met_enemy`]).
    pub avoid_enemies: bool,
}

impl Planner {
    /// A planner that plays the given moves.
    pub fn new(params: PlannerParams, kinds: &[MoveKind]) -> Self {
        let macros = library(kinds, &params.library);
        Self {
            params,
            macros,
            avoid_enemies: false,
        }
    }

    /// The same planner, avoiding enemies or not.
    pub fn with_avoid_enemies(mut self, avoid: bool) -> Self {
        self.avoid_enemies = avoid;
        self
    }

    /// `sim` after `settle_ticks` with nothing held, so plans start from
    /// Tar at rest rather than one still dropping in at the spawn.
    pub fn settle(&self, sim: &Sim) -> Sim {
        let mut sim = sim.clone();
        for _ in 0..self.params.settle_ticks {
            sim.step(&intent(Buttons::NONE, Buttons::NONE));
        }
        sim
    }

    /// A goal at `at`, with the arrival rules from the parameters.
    pub fn goal(&self, at: Vec2) -> Goal {
        Goal {
            at,
            half: self.params.goal_half,
            contact: self.params.goal_contact,
            max_speed: self.params.goal_max_speed,
        }
    }

    /// Searches for up to `solutions` distinct tapes that take Tar in
    /// `start` to `goal`, then checks each against enemy variations.
    pub fn plan(&self, start: &Sim, goal: Goal) -> Plan {
        let mut plan = self.search(start, goal, Buttons::NONE);
        plan.solutions = std::mem::take(&mut plan.solutions)
            .into_iter()
            .map(|s| self.verify(start, goal, s))
            .collect();
        plan
    }

    /// The search alone, without checking enemy variations: up to
    /// `solutions` distinct tapes from `start`, where `last` was held on the
    /// tick before. Pass rates are left at 0.
    pub fn search(&self, start: &Sim, goal: Goal, last: Buttons) -> Plan {
        let p = &self.params;
        let mut rng = Rng::new(0x7a7b_0123);
        let mut archive: BTreeMap<Cell, Node> = BTreeMap::new();
        archive.insert(
            cell_of(start, p.cell),
            Node {
                sim: start.clone(),
                tape: Tape::new(),
                tick: 0,
                last,
                visits: 0,
                moves: Vec::new(),
            },
        );
        let mut plan = Plan {
            closest: goal.distance(start),
            ..Plan::default()
        };
        let mut found: Vec<Solution> = Vec::new();
        let score = |n: &Node| {
            goal.distance(&n.sim) + p.time_weight * n.tick as f32 + p.visit_weight * n.visits as f32
        };

        for iteration in 0..p.iterations {
            plan.iterations = iteration + 1;
            // Pick the cells to expand.
            let mut ranked: Vec<(f32, Cell)> =
                archive.iter().map(|(c, n)| (score(n), *c)).collect();
            ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut picks: Vec<Cell> = ranked.iter().take(p.beam).map(|(_, c)| *c).collect();
            let rest: Vec<Cell> = ranked.iter().skip(p.beam).map(|(_, c)| *c).collect();
            for _ in 0..p.explore.min(rest.len()) {
                let c = rest[rng.below(rest.len())];
                if !picks.contains(&c) {
                    picks.push(c);
                }
            }

            for cell in picks {
                let Some(parent) = archive.get_mut(&cell) else {
                    continue;
                };
                parent.visits += 1;
                let parent = parent.clone();
                if parent.tick >= p.tick_budget {
                    continue;
                }
                for m in &self.macros {
                    for &duration in &p.durations {
                        let mut node = parent.clone();
                        node.visits = 0;
                        let outcome = self.extend(&mut node, m, duration, goal);
                        if outcome == Extended::Lost {
                            continue;
                        }
                        plan.closest = plan.closest.min(goal.distance(&node.sim));
                        if outcome == Extended::Reached {
                            add_distinct(
                                &mut found,
                                Solution {
                                    tape: node.tape,
                                    ticks: node.tick,
                                    moves: node.moves,
                                    pass_rate: 0.0,
                                },
                            );
                            continue;
                        }
                        let key = cell_of(&node.sim, p.cell);
                        let better = archive.get(&key).is_none_or(|old| node.tick < old.tick);
                        if better {
                            archive.insert(key, node);
                        }
                    }
                }
            }
            plan.cells = archive.len();
            if found.len() >= p.solutions {
                break;
            }
        }

        found.sort_by_key(|s| s.ticks);
        found.truncate(p.solutions);
        plan.solutions = found;
        plan
    }

    /// Runs one macro-action on `node`, a tick at a time.
    fn extend(&self, node: &mut Node, m: &Macro, duration: u64, goal: Goal) -> Extended {
        let p = &self.params;
        let run_for = duration.max(m.len());
        // A press straight after one held on needs a tick let go to count.
        let release = u64::from(
            (m.buttons(0).expand && node.last.expand) || (m.buttons(0).shrink && node.last.shrink),
        );
        for k in 0..run_for + release {
            if node.tick >= p.tick_budget {
                break;
            }
            let buttons = if k < release {
                Buttons::stick(m.stick)
            } else {
                m.buttons(k - release)
            };
            if buttons != node.last || node.tape.changes.is_empty() {
                node.tape.set(node.tick, buttons);
            }
            let events = node.sim.step(&intent(buttons, node.last));
            node.moves.extend(
                events
                    .iter()
                    .filter(|e| matches!(e, Event::Move(_)))
                    .map(Event::name),
            );
            node.last = buttons;
            node.tick += 1;
            if was_reset(&events) || (self.avoid_enemies && met_enemy(&events)) {
                return Extended::Lost;
            }
            if goal.reached(&node.sim) {
                return Extended::Reached;
            }
        }
        Extended::Going
    }

    /// Replays a solution on every enemy variation, for its pass rate.
    pub fn verify(&self, start: &Sim, goal: Goal, mut solution: Solution) -> Solution {
        let p = &self.params;
        let seeds = p.enemy_seeds.max(1);
        let mut passed = 0;
        for seed in 0..seeds {
            let mut sim = start.clone();
            vary_enemies(&mut sim, seed, p.enemy_jitter);
            let ticks = solution.ticks + p.replay_slack;
            play_until(&mut sim, &solution.tape, ticks, |s| goal.reached(s));
            if goal.reached(&sim) {
                passed += 1;
            }
        }
        solution.pass_rate = passed as f32 / seeds as f32;
        solution
    }
}

/// Keeps the quickest solution for each distinct sequence of moves.
fn add_distinct(found: &mut Vec<Solution>, solution: Solution) {
    match found.iter_mut().find(|s| s.moves == solution.moves) {
        Some(old) if solution.ticks < old.ticks => *old = solution,
        Some(_) => {}
        None => found.push(solution),
    }
}
