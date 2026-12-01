//! The chunk grammar and its proposer.
//!
//! A chunk is derived top down:
//!
//! ```text
//! Chunk    -> Shape Sockets Cell+        the footprint, in whole screens
//! Sockets  -> Single | Branch2 | Branch3 one entry and 1, 2 or 3 exits
//! Cell     -> Section Access*            what fills one screen of it
//! Section  -> Traverse | Gap | Ceiling | Encounter
//! Access   -> Steps | Wall | Burst | Drop  how a raised opening is reached
//! ```
//!
//! and every production ends in beats the two verbs produce (see
//! [`Section::beats`] and [`Access::beats`]). Each exit carries a target
//! difficulty band, and every section and access on the way to it is
//! sized for that band. The weights of every rule live in a grammar file
//! per stage, `assets/pcg/grammar/<stage>.ron`, so stages can favour
//! different beats.
//!
//! A [`Derivation`] is only a proposal: the realiser turns it into
//! geometry and the bots decide whether it is any good.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tarborn_sim::EnemyKind;

use crate::beats::BeatKind;
use crate::chunk::Side;
use crate::{ChunkError, Rng};

const BUILT_IN_INDUSTRIAL: &str = include_str!("../../tarborn/assets/pcg/grammar/industrial.ron");

/// Where an opening sits on one screen-sized cell of a chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Opening {
    /// On the left or right edge, at floor height.
    Low(Side),
    /// On the left or right edge, at the raised ledge's height.
    High(Side),
    /// A hole in the ceiling.
    Top,
    /// A hole in the floor.
    Bottom,
}

impl Opening {
    /// The cell edge it is on.
    pub fn side(self) -> Side {
        match self {
            Opening::Low(s) | Opening::High(s) => s,
            Opening::Top => Side::Top,
            Opening::Bottom => Side::Bottom,
        }
    }

    /// The matching opening on the neighbouring cell across the edge.
    pub fn opposite(self) -> Opening {
        let flip = |s: Side| match s {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            other => other,
        };
        match self {
            Opening::Low(s) => Opening::Low(flip(s)),
            Opening::High(s) => Opening::High(flip(s)),
            Opening::Top => Opening::Bottom,
            Opening::Bottom => Opening::Top,
        }
    }

    /// The step in cell coordinates to the neighbour across this portal.
    pub fn step(self) -> (i32, i32) {
        match self.side() {
            Side::Left => (-1, 0),
            Side::Right => (1, 0),
            Side::Top => (0, 1),
            Side::Bottom => (0, -1),
        }
    }

    /// Every portal a cell can have.
    pub const ALL: [Opening; 6] = [
        Opening::Low(Side::Left),
        Opening::Low(Side::Right),
        Opening::High(Side::Left),
        Opening::High(Side::Right),
        Opening::Top,
        Opening::Bottom,
    ];

    fn kind(self) -> OpeningKind {
        match self {
            Opening::Low(_) => OpeningKind::Low,
            Opening::High(_) => OpeningKind::High,
            Opening::Top => OpeningKind::Top,
            Opening::Bottom => OpeningKind::Bottom,
        }
    }
}

/// A portal without its side, for weighting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningKind {
    Low,
    High,
    Top,
    Bottom,
}

/// What fills a cell's floor between its left and right edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Section {
    /// Floor to roll along, with a bump or two.
    Traverse,
    /// A spiked pit to jump.
    Gap,
    /// A spiked pit under a low ceiling: too low to jump well, so stick to
    /// the ceiling and crawl across.
    Ceiling,
    /// Floor with enemies on it.
    Encounter,
    /// A spiked pit too wide to jump, with an enemy standing on a spiked
    /// pillar in the middle: lunge at it in mid-air and pogo off it to make
    /// the far side. Enemies as part of the route.
    Pogo,
    /// A low tunnel held by enemies, through a wall that fills the cell
    /// above it: fight through quickly, or crawl its ceiling over them
    /// slowly. Only in a cell whose openings are all low side ones, since
    /// the wall cuts the cell in two below its ceiling.
    Tunnel,
    /// A hill on the floor: roll up an inclined face and down the other
    /// side. The slope's angle is set by the band.
    Hill,
    /// A bowl in the floor, a circular arc: roll down it and use the speed
    /// to come up the far side.
    Bowl,
    /// A spiked pit like a Gap, but oil lies before it and after it: Tar
    /// can't brake or steer on the oil, so the jump has to be made with the
    /// speed it came with, and what it lands on carries it on.
    Ice,
    /// A pit too wide to jump with a cushion for a floor: fall in and be
    /// thrown out the far side. No spikes; it is the bounce that matters.
    Spring,
}

impl Section {
    pub const ALL: [Section; 10] = [
        Section::Traverse,
        Section::Gap,
        Section::Ceiling,
        Section::Encounter,
        Section::Pogo,
        Section::Tunnel,
        Section::Hill,
        Section::Bowl,
        Section::Ice,
        Section::Spring,
    ];

    /// Whether the section digs a pit into the floor (so it can't share the
    /// cell with a floor hole).
    pub fn pit(self) -> bool {
        matches!(
            self,
            Section::Gap
                | Section::Ceiling
                | Section::Pogo
                | Section::Bowl
                | Section::Ice
                | Section::Spring
        )
    }

    /// The beats the section asks for.
    pub fn beats(self) -> &'static [BeatKind] {
        match self {
            Section::Traverse => &[BeatKind::Roll],
            Section::Gap => &[BeatKind::Roll, BeatKind::Jump],
            Section::Ceiling => &[BeatKind::Jump, BeatKind::StickCeiling],
            Section::Encounter => &[BeatKind::Fight],
            Section::Pogo => &[BeatKind::Jump, BeatKind::Lunge, BeatKind::Pogo],
            Section::Tunnel => &[BeatKind::Fight],
            Section::Hill | Section::Bowl => &[BeatKind::Roll],
            Section::Ice => &[BeatKind::Jump, BeatKind::Slide],
            Section::Spring => &[BeatKind::Spring],
        }
    }
}

/// How a raised opening (a high ledge or a ceiling hole) is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Access {
    /// Platforms to jump up.
    Steps,
    /// A wall to stick to and climb: the sticky route.
    Wall,
    /// One tall step only a charged burst clears.
    Burst,
    /// An inclined ramp up to the ledge, its angle set by the band: roll up
    /// it, or stick to it when it is steep.
    Ramp,
}

impl Access {
    pub const ALL: [Access; 4] = [Access::Steps, Access::Wall, Access::Burst, Access::Ramp];

    pub fn beats(self) -> &'static [BeatKind] {
        match self {
            Access::Steps => &[BeatKind::Jump, BeatKind::Jump],
            Access::Wall => &[BeatKind::StickWall],
            Access::Burst => &[BeatKind::Burst],
            Access::Ramp => &[BeatKind::Roll],
        }
    }
}

/// A weighted choice in the grammar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weighted<T> {
    pub pick: T,
    pub weight: f32,
}

/// A footprint: which screen-sized cells the chunk covers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeRule {
    pub name: String,
    pub cells: Vec<(i32, i32)>,
    pub weight: f32,
}

/// A named difficulty band: route difficulties up to `max` (and above the
/// previous band's) fall in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub name: String,
    pub max: f32,
}

/// An enemy the grammar may place, from the band it first appears in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnemyRule {
    pub kind: EnemyKind,
    pub weight: f32,
    pub min_band: usize,
}

/// The rule weights for one stage, from `assets/pcg/grammar/<stage>.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grammar {
    pub name: String,
    pub shapes: Vec<ShapeRule>,
    /// How many sockets: 2 is a single path, 3 is Branch2, 4 is Branch3.
    pub sockets: Vec<Weighted<usize>>,
    pub portals: Vec<Weighted<OpeningKind>>,
    pub sections: Vec<Weighted<Section>>,
    /// Chance that a cell gets rounded corners where its floor meets its
    /// closed walls (a quarter-circle arc instead of a right angle).
    #[serde(default)]
    pub round_chance: f32,
    pub access: Vec<Weighted<Access>>,
    pub bands: Vec<Band>,
    /// Weight of each band when an exit's target is picked. Branches pick
    /// distinct bands when there are enough.
    pub band_weights: Vec<f32>,
    pub enemies: Vec<EnemyRule>,
    /// The enemy a Pogo section stands on its pillar: one that holds its
    /// ground there and survives being bounced on.
    pub pogo_enemies: Vec<Weighted<EnemyKind>>,
    /// The enemies a Tunnel is held by: ones that stand their ground and
    /// block it, rather than flee or dodge out of the way.
    pub tunnel_enemies: Vec<Weighted<EnemyKind>>,
    /// Enemies in an encounter, per band.
    pub encounter_size: Vec<usize>,
    /// Chance that a cell that isn't an encounter still gets one enemy.
    pub stray_enemy: f32,
    /// Proposals tried before giving up on a requested socket count.
    pub attempts: usize,
}

impl Default for Grammar {
    fn default() -> Self {
        ron::from_str(BUILT_IN_INDUSTRIAL).expect("built-in grammar/industrial.ron is valid")
    }
}

impl Grammar {
    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        ron::from_str(&text).map_err(|e| ChunkError::Parse(e.to_string()))
    }

    /// The band a measured difficulty falls in.
    pub fn band_of(&self, difficulty: f32) -> usize {
        self.bands
            .iter()
            .position(|b| difficulty <= b.max)
            .unwrap_or(self.bands.len().saturating_sub(1))
    }
}

/// One screen of a chunk and what fills it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellPlan {
    /// Position in screens from the chunk's lower-left cell.
    pub at: (i32, i32),
    /// Every opening of this cell, to other cells or out of the chunk.
    pub portals: Vec<Opening>,
    pub section: Section,
    /// The band the section is sized for.
    pub band: usize,
    /// How each raised portal (High or Top) is reached, and for which band.
    pub access: Vec<(Opening, Access, usize)>,
    pub enemies: Vec<EnemyKind>,
    /// Whether the floor meets the closed walls in arcs, not right angles.
    #[serde(default)]
    pub round: bool,
    /// Seeds the realiser's choices in this cell.
    pub seed: u64,
}

/// A whole proposal for one chunk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Derivation {
    pub grammar: String,
    pub shape: String,
    pub cells: Vec<CellPlan>,
    /// The openings out of the chunk: (cell index, portal). The first is
    /// the entry; the rest are exits.
    pub sockets: Vec<(usize, Opening)>,
    /// Target band of each socket's route from the entry (the entry's own
    /// entry is unused).
    pub bands: Vec<usize>,
    /// Openings between two cells of the chunk: (cell a, portal of a, cell b).
    pub links: Vec<(usize, Opening, usize)>,
    pub seed: u64,
}

impl Derivation {
    /// The cells from socket `from`'s cell to socket `to`'s cell along the
    /// links, with the portal each step leaves through.
    pub fn path(&self, from: usize, to: usize) -> Vec<(usize, Option<Opening>)> {
        let (start, _) = self.sockets[from];
        let (goal, _) = self.sockets[to];
        // Breadth-first over the links (a tree, so the path is unique).
        let n = self.cells.len();
        let mut prev: Vec<Option<(usize, Opening)>> = vec![None; n];
        let mut seen = vec![false; n];
        seen[start] = true;
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(c) = queue.pop_front() {
            for &(a, portal, b) in &self.links {
                let (next, out) = if a == c {
                    (b, portal)
                } else if b == c {
                    (a, portal.opposite())
                } else {
                    continue;
                };
                if !seen[next] {
                    seen[next] = true;
                    prev[next] = Some((c, out));
                    queue.push_back(next);
                }
            }
        }
        let mut path = vec![(goal, None)];
        let mut c = goal;
        while let Some((p, out)) = prev[c] {
            path.push((p, Some(out)));
            c = p;
        }
        path.reverse();
        path
    }

    /// The lowest and highest cell positions: the chunk's bounding box in cells.
    pub fn cell_box(&self) -> ((i32, i32), (i32, i32)) {
        let lo = self.cells.iter().fold((i32::MAX, i32::MAX), |m, c| {
            (m.0.min(c.at.0), m.1.min(c.at.1))
        });
        let hi = self.cells.iter().fold((i32::MIN, i32::MIN), |m, c| {
            (m.0.max(c.at.0), m.1.max(c.at.1))
        });
        (lo, hi)
    }

    /// The beats the derivation asks for along the route from the entry to
    /// socket `exit`, from the productions it used.
    pub fn intended_beats(&self, exit: usize) -> Vec<BeatKind> {
        let mut beats = Vec::new();
        for (cell, _) in self.path(0, exit) {
            let plan = &self.cells[cell];
            beats.extend_from_slice(plan.section.beats());
            for (_, access, _) in &plan.access {
                beats.extend_from_slice(access.beats());
            }
        }
        beats
    }

    /// Checks the derivation against the grammar: every production used is
    /// one the grammar has with a weight above zero, the cells form the
    /// named shape, links join neighbours, sockets face out of the chunk,
    /// and every socket is reachable from the entry.
    pub fn check(&self, grammar: &Grammar) -> Result<(), String> {
        let shape = grammar
            .shapes
            .iter()
            .find(|s| s.name == self.shape && s.weight > 0.0)
            .ok_or_else(|| format!("shape {} isn't in the grammar", self.shape))?;
        let cells: BTreeSet<(i32, i32)> = self.cells.iter().map(|c| c.at).collect();
        let want: BTreeSet<(i32, i32)> = shape.cells.iter().copied().collect();
        if cells != want || cells.len() != self.cells.len() {
            return Err(format!("cells {cells:?} aren't shape {}", self.shape));
        }
        if !grammar
            .sockets
            .iter()
            .any(|r| r.weight > 0.0 && r.pick == self.sockets.len())
        {
            return Err(format!(
                "{} sockets isn't a grammar rule",
                self.sockets.len()
            ));
        }
        if self.bands.len() != self.sockets.len()
            || self.bands.iter().any(|&b| b >= grammar.bands.len())
        {
            return Err("bands don't match the sockets".to_string());
        }
        let index_of = |at: (i32, i32)| self.cells.iter().position(|c| c.at == at);
        for (i, cell) in self.cells.iter().enumerate() {
            if !allowed(&grammar.sections, |s| *s == cell.section) {
                return Err(format!(
                    "cell {i}: section {:?} isn't allowed",
                    cell.section
                ));
            }
            for (portal, access, band) in &cell.access {
                if !allowed(&grammar.access, |a| a == access) {
                    return Err(format!("cell {i}: access {access:?} isn't allowed"));
                }
                if !cell.portals.contains(portal) || *band >= grammar.bands.len() {
                    return Err(format!("cell {i}: access for a portal it lacks"));
                }
            }
            if cell.section == Section::Pogo
                && !cell
                    .enemies
                    .first()
                    .is_some_and(|k| allowed(&grammar.pogo_enemies, |p| p == k))
            {
                return Err(format!("cell {i}: Pogo needs a pogo enemy first"));
            }
            if cell.section == Section::Tunnel
                && (cell.enemies.is_empty()
                    || !cell
                        .enemies
                        .iter()
                        .all(|k| allowed(&grammar.tunnel_enemies, |t| t == k)))
            {
                return Err(format!("cell {i}: a Tunnel is held by tunnel enemies"));
            }
            for &kind in &cell.enemies {
                if !grammar
                    .enemies
                    .iter()
                    .any(|e| e.kind == kind && e.weight > 0.0)
                {
                    return Err(format!("cell {i}: enemy {kind:?} isn't allowed"));
                }
            }
            for &portal in &cell.portals {
                if !allowed(&grammar.portals, |k| *k == portal.kind()) {
                    return Err(format!("cell {i}: portal {portal:?} isn't allowed"));
                }
                let (dx, dy) = portal.step();
                let across = index_of((cell.at.0 + dx, cell.at.1 + dy));
                let linked = self.links.iter().any(|&(a, p, b)| {
                    (a == i && p == portal) || (b == i && p.opposite() == portal)
                });
                let socket = self.sockets.contains(&(i, portal));
                let (lo, hi) = self.cell_box();
                let (nx, ny) = (cell.at.0 + dx, cell.at.1 + dy);
                let off_box = nx < lo.0 || nx > hi.0 || ny < lo.1 || ny > hi.1;
                if socket && (across.is_some() || !off_box) {
                    return Err(format!("cell {i}: socket {portal:?} faces another cell"));
                }
                if !socket && !linked {
                    return Err(format!("cell {i}: portal {portal:?} leads nowhere"));
                }
            }
            if !conflicts_ok(cell) {
                return Err(format!("cell {i}: portals and section conflict"));
            }
        }
        for &(a, portal, b) in &self.links {
            let (dx, dy) = portal.step();
            let (pa, pb) = (self.cells[a].at, self.cells[b].at);
            if (pa.0 + dx, pa.1 + dy) != pb {
                return Err(format!("link {a}->{b} doesn't join neighbours"));
            }
            if !self.cells[a].portals.contains(&portal)
                || !self.cells[b].portals.contains(&portal.opposite())
            {
                return Err(format!("link {a}->{b} has no portals"));
            }
        }
        for s in 1..self.sockets.len() {
            let path = self.path(0, s);
            if path.first().map(|p| p.0) != Some(self.sockets[0].0) {
                return Err(format!("socket {s} can't be reached from the entry"));
            }
        }
        Ok(())
    }
}

fn allowed<T>(rules: &[Weighted<T>], pick: impl Fn(&T) -> bool) -> bool {
    rules.iter().any(|r| r.weight > 0.0 && pick(&r.pick))
}

/// Combinations one cell can't build: a high and low opening on one side
/// share the edge only if the ledge floats, which only steps and burst
/// build; a floor hole leaves no room for a pit; and a tunnel's wall leaves
/// room only for low side openings.
fn conflicts_ok(cell: &CellPlan) -> bool {
    for side in [Side::Left, Side::Right] {
        if cell.portals.contains(&Opening::Low(side))
            && let Some((_, Access::Wall | Access::Ramp, _)) = cell
                .access
                .iter()
                .find(|(p, _, _)| *p == Opening::High(side))
        {
            return false;
        }
    }
    let only_low = cell.portals.iter().all(|p| matches!(p, Opening::Low(_)));
    !(cell.portals.contains(&Opening::Bottom) && cell.section.pit())
        && (only_low || cell.section != Section::Tunnel)
}

impl fmt::Display for Derivation {
    /// One line naming every production, as stored in a chunk's meta.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let band = |b: usize| b.to_string();
        write!(f, "{} {}:", self.grammar, self.shape)?;
        for (i, (cell, portal)) in self.sockets.iter().enumerate() {
            let role = if i == 0 { "in" } else { "out" };
            write!(f, " {role}{i}=c{cell}.{portal:?}")?;
            if i > 0 {
                write!(f, "[b{}]", band(self.bands[i]))?;
            }
        }
        for (i, c) in self.cells.iter().enumerate() {
            write!(f, " | c{i} {:?}[b{}]", c.section, c.band)?;
            for (p, a, b) in &c.access {
                write!(f, " {p:?}<-{a:?}[b{b}]")?;
            }
            if !c.enemies.is_empty() {
                write!(f, " {:?}", c.enemies)?;
            }
        }
        Ok(())
    }
}

/// Picks expansions. The weighted sampler is the first proposer; an LLM can
/// stand behind the same interface later. Either way the output is only a
/// proposal.
pub trait Proposer {
    /// A derivation with `sockets` sockets (or the grammar's pick when
    /// `None`), or `None` if none fits after the grammar's attempts.
    fn propose(&mut self, grammar: &Grammar, sockets: Option<usize>) -> Option<Derivation>;
}

/// Samples every choice by the grammar's weights.
pub struct WeightedProposer {
    rng: Rng,
}

impl WeightedProposer {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
        }
    }
}

fn pick<'a, T>(rng: &mut Rng, items: &'a [T], weight: impl Fn(&T) -> f32) -> Option<&'a T> {
    let total: f32 = items.iter().map(|i| weight(i).max(0.0)).sum();
    if total <= 0.0 {
        return None;
    }
    let mut r = rng.unit() * total;
    for item in items {
        let w = weight(item).max(0.0);
        if r < w {
            return Some(item);
        }
        r -= w;
    }
    items.iter().rev().find(|i| weight(i) > 0.0)
}

impl Proposer for WeightedProposer {
    fn propose(&mut self, grammar: &Grammar, sockets: Option<usize>) -> Option<Derivation> {
        for _ in 0..grammar.attempts.max(1) {
            let seed = self.rng.next_u64();
            if let Some(d) = propose_once(grammar, sockets, seed)
                && d.check(grammar).is_ok()
            {
                return Some(d);
            }
        }
        None
    }
}

fn propose_once(grammar: &Grammar, sockets: Option<usize>, seed: u64) -> Option<Derivation> {
    let rng = &mut Rng::new(seed);
    let shape = pick(rng, &grammar.shapes, |s| s.weight)?.clone();
    let count = match sockets {
        Some(n) => n,
        None => pick(rng, &grammar.sockets, |w| w.weight)?.pick,
    };
    let at: Vec<(i32, i32)> = shape.cells.clone();
    let index_of = |p: (i32, i32)| at.iter().position(|&c| c == p);

    // Links: a random spanning tree over neighbouring cells. Side links
    // pick low or high by the portal weights; vertical ones are holes.
    let side_weight = |k: OpeningKind| {
        grammar
            .portals
            .iter()
            .filter(|w| w.pick == k)
            .map(|w| w.weight)
            .sum::<f32>()
    };
    let mut links: Vec<(usize, Opening, usize)> = Vec::new();
    let mut joined = vec![false; at.len()];
    joined[0] = true;
    while joined.iter().any(|j| !j) {
        let mut options = Vec::new();
        for (a, &pa) in at.iter().enumerate().filter(|(i, _)| joined[*i]) {
            for portal in [
                Opening::Low(Side::Right),
                Opening::Low(Side::Left),
                Opening::Top,
                Opening::Bottom,
            ] {
                let (dx, dy) = portal.step();
                if let Some(b) = index_of((pa.0 + dx, pa.1 + dy))
                    && !joined[b]
                {
                    options.push((a, portal, b));
                }
            }
        }
        let &(a, mut portal, b) = options.get(rng.below(options.len().max(1)))?;
        if let Opening::Low(side) = portal {
            let (low, high) = (
                side_weight(OpeningKind::Low),
                side_weight(OpeningKind::High),
            );
            if rng.unit() * (low + high) >= low {
                portal = Opening::High(side);
            }
        }
        joined[b] = true;
        links.push((a, portal, b));
    }

    // Sockets: openings on edges that face out of the chunk.
    let lo = at
        .iter()
        .fold((i32::MAX, i32::MAX), |m, c| (m.0.min(c.0), m.1.min(c.1)));
    let hi = at
        .iter()
        .fold((i32::MIN, i32::MIN), |m, c| (m.0.max(c.0), m.1.max(c.1)));
    let mut free: Vec<(usize, Opening)> = Vec::new();
    for (i, &p) in at.iter().enumerate() {
        for portal in Opening::ALL {
            let (dx, dy) = portal.step();
            // Only edges on the chunk's bounding box: the filler of an L or
            // S shape is solid, and assembly treats it as taken.
            let (nx, ny) = (p.0 + dx, p.1 + dy);
            let outside = nx < lo.0 || nx > hi.0 || ny < lo.1 || ny > hi.1;
            if outside {
                free.push((i, portal));
            }
        }
    }
    let mut chosen: Vec<(usize, Opening)> = Vec::new();
    while chosen.len() < count {
        let options: Vec<(usize, Opening)> = free
            .iter()
            .copied()
            .filter(|&(c, p)| {
                // One opening per edge, and keep sockets on different edges
                // of a cell apart from a low and high pair on one side.
                !chosen
                    .iter()
                    .any(|&(oc, op)| oc == c && op.side() == p.side())
            })
            .collect();
        let &(c, p) = pick(rng, &options, |(_, p)| side_weight(p.kind()))?;
        chosen.push((c, p));
    }

    // Bands: each exit gets a target; branches spread over distinct bands.
    let mut bands = vec![0usize; count];
    let mut used: Vec<usize> = Vec::new();
    let band_ids: Vec<usize> = (0..grammar.bands.len()).collect();
    for b in bands.iter_mut().skip(1) {
        let fresh: Vec<usize> = band_ids
            .iter()
            .copied()
            .filter(|i| !used.contains(i))
            .collect();
        let pool = if fresh.is_empty() { &band_ids } else { &fresh };
        let w = |i: &usize| grammar.band_weights.get(*i).copied().unwrap_or(1.0);
        *b = *pick(rng, pool, w)?;
        used.push(*b);
    }

    let mut derivation = Derivation {
        grammar: grammar.name.clone(),
        shape: shape.name.clone(),
        cells: at
            .iter()
            .map(|&a| CellPlan {
                at: a,
                portals: Vec::new(),
                section: Section::Traverse,
                band: 0,
                access: Vec::new(),
                enemies: Vec::new(),
                round: false,
                seed: 0,
            })
            .collect(),
        sockets: chosen,
        bands,
        links,
        seed,
    };
    for &(a, p, b) in &derivation.links.clone() {
        derivation.cells[a].portals.push(p);
        derivation.cells[b].portals.push(p.opposite());
    }
    for &(c, p) in &derivation.sockets.clone() {
        derivation.cells[c].portals.push(p);
    }

    // Each cell is sized for the easiest band of the routes through it, and
    // each raised portal for the band of the route that leaves through it.
    let n = derivation.cells.len();
    let mut cell_band = vec![usize::MAX; n];
    let mut opening_band: Vec<(usize, Opening, usize)> = Vec::new();
    for exit in 1..count {
        let band = derivation.bands[exit];
        let path = derivation.path(0, exit);
        for (cell, out) in &path {
            cell_band[*cell] = cell_band[*cell].min(band);
            let out = out.unwrap_or(derivation.sockets[exit].1);
            opening_band.push((*cell, out, band));
        }
        // The entry portal too, read as raised when walking in from it.
        opening_band.push((derivation.sockets[0].0, derivation.sockets[0].1, band));
    }
    for (i, cell) in derivation.cells.iter_mut().enumerate() {
        cell.seed = rng.next_u64();
        cell.band = cell_band[i].min(grammar.bands.len() - 1);
        cell.portals.sort();
        cell.portals.dedup();
        let has_bottom = cell.portals.contains(&Opening::Bottom);
        let only_low = cell.portals.iter().all(|p| matches!(p, Opening::Low(_)));
        let sections: Vec<Weighted<Section>> = grammar
            .sections
            .iter()
            .filter(|w| !(has_bottom && w.pick.pit()))
            .filter(|w| only_low || w.pick != Section::Tunnel)
            .cloned()
            .collect();
        cell.section = pick(rng, &sections, |w| w.weight)?.pick;
        for &portal in &cell.portals.clone() {
            if !matches!(portal, Opening::High(_) | Opening::Top) {
                continue;
            }
            let band = opening_band
                .iter()
                .filter(|(c, p, _)| *c == i && *p == portal)
                .map(|(_, _, b)| *b)
                .min()
                .unwrap_or(cell.band);
            let low_too =
                matches!(portal, Opening::High(s) if cell.portals.contains(&Opening::Low(s)));
            let options: Vec<Weighted<Access>> = grammar
                .access
                .iter()
                .filter(|w| !(low_too && matches!(w.pick, Access::Wall | Access::Ramp)))
                // A ramp climbs to a ledge at the side, not to a hole above.
                .filter(|w| !(matches!(portal, Opening::Top) && w.pick == Access::Ramp))
                .cloned()
                .collect();
            let access = pick(rng, &options, |w| w.weight)?.pick;
            cell.access.push((portal, access, band));
        }
        if grammar.round_chance > 0.0 {
            cell.round = rng.unit() < grammar.round_chance;
        }
        let enemies: Vec<&EnemyRule> = grammar
            .enemies
            .iter()
            .filter(|e| e.min_band <= cell.band)
            .collect();
        // A Pogo section's first enemy is the one on its pillar.
        if cell.section == Section::Pogo {
            cell.enemies
                .push(pick(rng, &grammar.pogo_enemies, |w| w.weight)?.pick);
        }
        let size = grammar.encounter_size.get(cell.band).copied().unwrap_or(1);
        if cell.section == Section::Tunnel {
            for _ in 0..size.max(1) {
                cell.enemies
                    .push(pick(rng, &grammar.tunnel_enemies, |w| w.weight)?.pick);
            }
        }
        let count = match cell.section {
            Section::Encounter => size,
            Section::Tunnel => 0,
            _ if rng.unit() < grammar.stray_enemy => 1,
            _ => 0,
        };
        for _ in 0..count {
            if let Some(e) = pick(rng, &enemies, |e| e.weight) {
                cell.enemies.push(e.kind);
            }
        }
    }
    Some(derivation)
}
