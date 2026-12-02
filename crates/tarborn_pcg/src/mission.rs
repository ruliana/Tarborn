//! Mission graphs: the abstract plan of a stage, before any chunk is placed.
//!
//! A [`Mission`] is a small directed graph. Its nodes are single chunks that
//! matter to the plan (the start, the one exit, and the forks where the way
//! splits or rejoins). Its edges are chains of ordinary chunks, with a
//! length in chunks and short labels: must the chain be fought through,
//! must a pacifist be able to walk it, must it use a sticky shortcut. A loop
//! is two edges between the same pair of forks.
//!
//! A mission is plain RON that a person can write by hand:
//!
//! ```ron
//! (
//!     nodes: [("in", Start), ("split", Fork), ("merge", Fork), ("out", Exit)],
//!     edges: [
//!         (from: "in", to: "split", chunks: (1, 2)),
//!         (from: "split", to: "merge", chunks: (1, 1), way: Fight),
//!         (from: "split", to: "merge", chunks: (4, 5), way: Pacifist),
//!         (from: "merge", to: "out", chunks: (1, 2)),
//!     ],
//! )
//! ```
//!
//! The [`MissionGrammar`] writes such files: it starts from a straight spine
//! from the start to the exit and rewrites edges into loops, by weighted
//! rules with their numbers in the stage's RON file. The embedder (a later
//! step) places real chunks to realise whatever mission it is given, from
//! the grammar or from a hand-made file alike.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{ChunkError, Rng};

/// What a node stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    /// Where the blob enters: one edge out.
    Start,
    /// The only exit: one edge in.
    Exit,
    /// Where the way splits (one in, two out) or rejoins (two in, one out).
    Fork,
}

impl NodeKind {
    /// How many edges meet at a node of this kind.
    pub fn degree(self) -> usize {
        match self {
            NodeKind::Start | NodeKind::Exit => 1,
            NodeKind::Fork => 3,
        }
    }
}

/// What a chain of chunks must offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    /// Anything goes.
    #[default]
    Any,
    /// Gated: fighting is the quick way (or the only way) along it.
    Fight,
    /// The pacifist bot, who never uses an enemy, gets along it.
    Pacifist,
}

/// A named node.
pub type Node = (String, NodeKind);

/// A chain of chunks between two nodes, counted without the nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    /// How many chunks the chain holds, at least and at most.
    pub chunks: (usize, usize),
    #[serde(default)]
    pub way: Way,
    /// The chain includes a route that sticks to a wall or ceiling.
    #[serde(default)]
    pub sticky: bool,
    /// The difficulty bands the chain's chunks may be in, lowest and
    /// highest; none leaves them free.
    #[serde(default)]
    pub band: Option<(usize, usize)>,
}

impl Edge {
    fn new(from: &str, to: &str, chunks: usize, way: Way, sticky: bool) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            chunks: (chunks, chunks),
            way,
            sticky,
            band: None,
        }
    }
}

/// One way from the start to the exit.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPath {
    /// Indices into `Mission::edges`, in order.
    pub edges: Vec<usize>,
    /// Chunks along it, nodes included: at least and at most.
    pub chunks: (usize, usize),
}

/// The abstract plan of a stage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mission {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Mission {
    pub fn from_ron(text: &str) -> Result<Self, ChunkError> {
        let mission: Self = ron::from_str(text).map_err(|e| ChunkError::Parse(e.to_string()))?;
        mission
            .validate()
            .map_err(|e| ChunkError::Invalid(vec![e]))?;
        Ok(mission)
    }

    pub fn load(path: &Path) -> Result<Self, ChunkError> {
        let text = std::fs::read_to_string(path).map_err(|e| ChunkError::Io(e.to_string()))?;
        Self::from_ron(&text)
    }

    pub fn to_ron(&self) -> String {
        let config = ron::ser::PrettyConfig::new()
            .depth_limit(3)
            .separate_tuple_members(false)
            .struct_names(false);
        let mut text = ron::ser::to_string_pretty(self, config).expect("a mission serialises");
        text.push('\n');
        text
    }

    /// The straight way from a start to an exit, `chunks` chunks long.
    pub fn straight(chunks: usize) -> Self {
        Self {
            nodes: vec![
                ("start".into(), NodeKind::Start),
                ("exit".into(), NodeKind::Exit),
            ],
            edges: vec![Edge::new("start", "exit", chunks, Way::Any, false)],
        }
    }

    pub fn kind(&self, name: &str) -> Option<NodeKind> {
        self.nodes.iter().find(|n| n.0 == name).map(|n| n.1)
    }

    /// Edges that join at `name`, in or out.
    pub fn degree(&self, name: &str) -> usize {
        self.edges
            .iter()
            .filter(|e| e.from == name || e.to == name)
            .count()
    }

    /// Independent loops: edges minus nodes plus one, for a connected graph.
    pub fn loops(&self) -> usize {
        (self.edges.len() + 1).saturating_sub(self.nodes.len())
    }

    /// The most chunks the mission can need: every node and every edge at
    /// its longest.
    pub fn max_chunks(&self) -> usize {
        self.nodes.len() + self.edges.iter().map(|e| e.chunks.1).sum::<usize>()
    }

    /// The fewest chunks the mission can need: every node, every edge at
    /// its shortest.
    pub fn fewest(&self) -> usize {
        self.nodes.len() + self.edges.iter().map(|e| e.chunks.0).sum::<usize>()
    }

    /// Edges leaving `name`, as indices.
    pub fn out_edges(&self, name: &str) -> Vec<usize> {
        (0..self.edges.len())
            .filter(|&i| self.edges[i].from == name)
            .collect()
    }

    /// The node where the two ways out of the split `name` first come
    /// together again: the nearest node both can reach.
    pub fn join_of(&self, name: &str) -> Option<String> {
        let outs = self.out_edges(name);
        let reach = |first: usize| -> Vec<(String, usize)> {
            let mut seen = vec![(self.edges[first].to.clone(), 1usize)];
            let mut i = 0;
            while i < seen.len() {
                let (n, d) = seen[i].clone();
                for e in self.edges.iter().filter(|e| e.from == n) {
                    if !seen.iter().any(|s| s.0 == e.to) {
                        seen.push((e.to.clone(), d + 1));
                    }
                }
                i += 1;
            }
            seen
        };
        let (a, b) = (reach(*outs.first()?), reach(*outs.get(1)?));
        a.iter()
            .filter_map(|(n, da)| {
                b.iter()
                    .find(|(m, _)| m == n)
                    .map(|(_, db)| (da.max(db), n))
            })
            .min()
            .map(|(_, n)| n.clone())
    }

    /// Whether the plan is well formed: unique names, known endpoints, one
    /// start and one exit, the right number of edges at each node, edges
    /// that run the way the blob travels (so every node is on a way from the
    /// start to the exit), and chunk ranges the right way round.
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for (name, _) in &self.nodes {
            if !seen.insert(name) {
                return Err(format!("node {name:?} appears twice"));
            }
        }
        for kind in [NodeKind::Start, NodeKind::Exit] {
            let n = self.nodes.iter().filter(|n| n.1 == kind).count();
            if n != 1 {
                return Err(format!("needs exactly one {kind:?} node, has {n}"));
            }
        }
        for e in &self.edges {
            for end in [&e.from, &e.to] {
                if self.kind(end).is_none() {
                    return Err(format!(
                        "edge {} to {} names unknown node {end:?}",
                        e.from, e.to
                    ));
                }
            }
            if e.chunks.0 > e.chunks.1 {
                return Err(format!(
                    "edge {} to {} has chunks {:?}",
                    e.from, e.to, e.chunks
                ));
            }
            if e.from == e.to {
                return Err(format!("edge from {} to itself", e.from));
            }
        }
        for (name, kind) in &self.nodes {
            let degree = self.degree(name);
            if degree != kind.degree() {
                return Err(format!(
                    "{kind:?} node {name:?} has {degree} edges, wants {}",
                    kind.degree()
                ));
            }
        }
        let paths = self.paths();
        for (i, e) in self.edges.iter().enumerate() {
            if !paths.iter().any(|p| p.edges.contains(&i)) {
                return Err(format!(
                    "edge {} to {} is on no way from start to exit",
                    e.from, e.to
                ));
            }
        }
        Ok(())
    }

    /// Every simple way from the start to the exit, following edges in
    /// their direction.
    pub fn paths(&self) -> Vec<MissionPath> {
        let Some(start) = self.nodes.iter().find(|n| n.1 == NodeKind::Start) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut trail = Vec::new();
        let mut visited = vec![start.0.as_str()];
        self.walk(&start.0, &mut trail, &mut visited, &mut found);
        found
    }

    fn walk<'a>(
        &'a self,
        at: &'a str,
        trail: &mut Vec<usize>,
        visited: &mut Vec<&'a str>,
        found: &mut Vec<MissionPath>,
    ) {
        if self.kind(at) == Some(NodeKind::Exit) {
            let (mut lo, mut hi) = (self.nodes_on(trail), self.nodes_on(trail));
            for &i in trail.iter() {
                lo += self.edges[i].chunks.0;
                hi += self.edges[i].chunks.1;
            }
            found.push(MissionPath {
                edges: trail.clone(),
                chunks: (lo, hi),
            });
            return;
        }
        for (i, e) in self.edges.iter().enumerate() {
            if e.from == at && !visited.contains(&e.to.as_str()) {
                trail.push(i);
                visited.push(&e.to);
                self.walk(&e.to, trail, visited, found);
                visited.pop();
                trail.pop();
            }
        }
    }

    /// Nodes on a way along `trail`: one more than its edges.
    fn nodes_on(&self, trail: &[usize]) -> usize {
        trail.len() + 1
    }

    /// The shortest way, in chunks at their fewest, among those `keep` accepts.
    pub fn shortest(&self, keep: impl Fn(&MissionPath) -> bool) -> Option<MissionPath> {
        self.paths()
            .into_iter()
            .filter(|p| keep(p))
            .min_by_key(|p| p.chunks.0)
    }

    /// Whether a way crosses an edge with this way label.
    pub fn crosses(&self, path: &MissionPath, way: Way) -> bool {
        path.edges.iter().any(|&i| self.edges[i].way == way)
    }

    /// Chunks the fighting way saves over the shortest way without a gate,
    /// counting only where the two differ (the chunks both cross cancel):
    /// the calm way at its fewest against the fighting way at its most.
    /// `None` when the mission has no gated way or no way without one.
    pub fn fight_saves(&self) -> Option<usize> {
        let fight = self.shortest(|p| self.crosses(p, Way::Fight))?;
        let calm = self.shortest(|p| !self.crosses(p, Way::Fight))?;
        let apart = |p: &MissionPath, q: &MissionPath, pick: fn(&Edge) -> usize| -> usize {
            p.edges
                .iter()
                .filter(|i| !q.edges.contains(i))
                .map(|&i| pick(&self.edges[i]) + 1)
                .sum()
        };
        apart(&calm, &fight, |e| e.chunks.0).checked_sub(apart(&fight, &calm, |e| e.chunks.1))
    }
}

/// A rewrite rule: what it turns an edge into.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RuleKind {
    /// An edge becomes a loop with a short gated way and a longer pacifist
    /// way between two forks. Applies to edges that are free (`Any`).
    FightOrAvoid {
        /// Chunks on the gated way, at least and at most.
        fight: (usize, usize),
        /// The pacifist way has at least this many chunks more.
        saved: usize,
        /// ... and up to this many more on top.
        slack: usize,
    },
    /// An edge becomes a loop with a short sticky way and a longer plain
    /// way. Applies to free and pacifist edges, and the plain way keeps the
    /// label.
    StickyShortcut {
        short: (usize, usize),
        saved: usize,
        slack: usize,
    },
}

/// A weighted rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub rule: RuleKind,
    pub weight: f32,
    /// Times it may fire in one mission.
    pub max_uses: usize,
}

/// The grammar of missions, from a stage's RON file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MissionGrammar {
    /// Chunks on the straight spine the grammar starts from, at least and
    /// at most.
    pub spine: (usize, usize),
    /// No rewrite may take the mission past this many chunks (at their
    /// fewest).
    pub max_chunks: usize,
    /// Rewrites per mission, at least and at most.
    pub rewrites: (usize, usize),
    pub rules: Vec<Rule>,
    /// How the embedder places the plan.
    #[serde(default)]
    pub embed: EmbedParams,
}

/// How the embedder places a mission: the numbers it searches with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmbedParams {
    /// The longer way of a loop leaves this many of its chunks to
    /// connectors: it grows real chunks toward the join, then tiles the
    /// rest of the gap.
    pub tile_reserve: usize,
    /// The most connector tiles one loop closure may use.
    pub max_tiles: usize,
    /// Placements the tiling search may expand before it gives up.
    pub expansions: usize,
    /// Weight multiplier for a candidate chunk that brings a closing way
    /// one cell nearer the join (and its inverse for one that takes it
    /// further): steers the long way back to where it has to arrive.
    pub steer: f32,
    /// Weight multiplier for a chunk on a way the easy path may take whose
    /// route is in the stage's easy bands: the easy way is built easy, not
    /// found easy.
    pub easy_bias: f32,
}

impl Default for EmbedParams {
    fn default() -> Self {
        Self {
            tile_reserve: 1,
            max_tiles: 6,
            expansions: 300,
            steer: 3.0,
            easy_bias: 4.0,
        }
    }
}

impl MissionGrammar {
    /// Writes one mission from the seed.
    pub fn generate(&self, seed: u64) -> Mission {
        let mut rng = Rng::new(seed ^ 0x6d69_7373_696f_6e00);
        let (lo, hi) = self.spine;
        let mut mission = Mission::straight(lo + rng.below(hi - lo + 1));
        let (min, max) = self.rewrites;
        let target = min + rng.below(max.saturating_sub(min) + 1);
        let mut uses = vec![0usize; self.rules.len()];
        let mut serial = 0;
        for _ in 0..target {
            // Rules that can fire now, with the edges they could take.
            let options: Vec<(usize, Vec<usize>)> = self
                .rules
                .iter()
                .enumerate()
                .filter(|(i, r)| uses[*i] < r.max_uses && r.weight > 0.0)
                .map(|(i, r)| (i, self.eligible(&mission, &r.rule)))
                .filter(|(_, edges)| !edges.is_empty())
                .collect();
            let total: f32 = options.iter().map(|(i, _)| self.rules[*i].weight).sum();
            if options.is_empty() || total <= 0.0 {
                break;
            }
            let mut pick = rng.unit() * total;
            let (rule, edges) = options
                .iter()
                .find(|(i, _)| {
                    pick -= self.rules[*i].weight;
                    pick < 0.0
                })
                .unwrap_or(&options[options.len() - 1]);
            let edge = edges[rng.below(edges.len())];
            serial += 1;
            self.apply(
                &mut mission,
                edge,
                &self.rules[*rule].rule,
                serial,
                &mut rng,
            );
            uses[*rule] += 1;
        }
        mission
    }

    /// The edges `rule` could rewrite without going past the chunk budget.
    fn eligible(&self, mission: &Mission, rule: &RuleKind) -> Vec<usize> {
        let fewest = mission.fewest();
        mission
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                // A rewrite turns two of the edge's chunks into forks, so
                // the mission grows by the two new chains only.
                let (applies, added) = match rule {
                    RuleKind::FightOrAvoid { fight, saved, .. } => {
                        (e.way == Way::Any && !e.sticky, 2 * fight.0 + saved)
                    }
                    RuleKind::StickyShortcut { short, saved, .. } => {
                        (e.way != Way::Fight, 2 * short.0 + saved)
                    }
                };
                applies && e.chunks.0 >= 2 && fewest + added <= self.max_chunks
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Rewrites `edge`: its first chunk becomes a fork, its last a join, and
    /// the rest of its chunks lead in and out of the loop.
    fn apply(&self, m: &mut Mission, edge: usize, rule: &RuleKind, serial: usize, rng: &mut Rng) {
        let room = self.max_chunks.saturating_sub(m.fewest());
        let old = m.edges.remove(edge);
        let (fork, join) = (format!("fork{serial}"), format!("join{serial}"));
        // The old chain's chunks, less the two that become nodes, split
        // between the lead-in and the lead-out.
        let spare = old.chunks.0 - 2;
        let lead = rng.below(spare + 1);
        let (fast, slow, fast_way, slow_way, sticky) = match rule {
            RuleKind::FightOrAvoid {
                fight,
                saved,
                slack,
            } => {
                let (f, g) = pick(*fight, *saved, *slack, room, rng);
                (f, g, Way::Fight, Way::Pacifist, false)
            }
            RuleKind::StickyShortcut {
                short,
                saved,
                slack,
            } => {
                let (f, g) = pick(*short, *saved, *slack, room, rng);
                (f, g, old.way, old.way, true)
            }
        };
        m.nodes.push((fork.clone(), NodeKind::Fork));
        m.nodes.push((join.clone(), NodeKind::Fork));
        let mut edges = vec![
            Edge::new(&old.from, &fork, lead, old.way, false),
            Edge::new(&fork, &join, fast, fast_way, sticky),
            Edge::new(&fork, &join, slow, slow_way, false),
            Edge::new(&join, &old.to, spare - lead, old.way, false),
        ];
        edges[0].band = old.band;
        edges[3].band = old.band;
        for (k, e) in edges.into_iter().enumerate() {
            m.edges.insert(edge + k, e);
        }
    }
}

/// Picks the short and long chain lengths of a loop: the short one in
/// `short`, the long one `saved` to `saved + slack` chunks more, and both
/// together within `room` chunks (the rule only fires where the smallest
/// choice fits).
fn pick(
    short: (usize, usize),
    saved: usize,
    slack: usize,
    room: usize,
    rng: &mut Rng,
) -> (usize, usize) {
    let fit = (room.saturating_sub(saved) / 2).max(short.0);
    let f = short.0 + rng.below(short.1.min(fit) - short.0 + 1);
    let spare = room.saturating_sub(2 * f + saved).min(slack);
    (f, f + saved + rng.below(spare + 1))
}
