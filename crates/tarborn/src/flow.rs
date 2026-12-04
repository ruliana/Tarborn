//! The run loop around the stages: start menu, loading, playing a stage,
//! pausing, the transition to the next one, and the run-over screen. Pure
//! logic with no Bevy in it, so the whole loop is tested headlessly; the
//! game turns its orders into loading, drawing and sound.
//!
//! Every screen that waits for the player is a menu: Up and Down move the
//! cursor, Confirm (Jump) picks the item under it.

use serde::Deserialize;
use tarborn_sim::event::Event;
use tarborn_sim::motion::Motion;
use tarborn_sim::props::WorldEvent;

/// Built-in run parameters, used when `assets/run.ron` can't be read.
pub const BUILT_IN: &str = include_str!("../assets/run.ron");

/// The largest seed the start menu takes.
pub const MAX_SEED: u64 = 999_999_999_999;

/// Tunables for the run loop, from `assets/run.ron`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RunParams {
    /// The stages of a run, in order. A stage is a line of chunks: the paths
    /// of chunk files (relative to `assets/chunks/`, no extension), played
    /// one after the other.
    pub stages: Vec<Vec<String>>,
    /// How a finished run is graded.
    pub grade: GradeParams,
    /// The debug rooms on the start menu: (room id, label).
    pub rooms: Vec<(String, String)>,
    /// How far inside the exit socket the blob must get, in metres.
    pub exit_depth: f32,
    /// How thick the walls that close a stage's other openings are, in metres.
    pub seal_thickness: f32,
    /// Seconds to fade out after reaching a stage's exit, and to fade in.
    pub fade_out: f32,
    pub fade_in: f32,
    /// The loading screen shows for at least this long.
    pub loading_min: f32,
    /// The run-over menu ignores Confirm for this long, so a held button
    /// doesn't skip it.
    pub run_over_min: f32,
    /// How dark the start and run-over screens make the world behind them.
    pub dim: f32,
    /// How dark the pause menu makes the world behind it.
    pub pause_dim: f32,
    pub title_size: f32,
    pub text_size: f32,
    /// The exit marker drawn in each stage's exit opening.
    pub exit_marker: ExitMarker,
    /// The words of a tutorial sign, shown while the player is near it.
    pub caption: Caption,
    pub texts: Texts,
}

impl Default for RunParams {
    fn default() -> Self {
        ron::from_str(BUILT_IN).expect("built-in assets/run.ron is valid")
    }
}

/// How a stage's exit is shown: a frame around the exit region and arrows
/// sliding out through it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ExitMarker {
    /// Linear RGB.
    pub color: (f32, f32, f32),
    /// Arrows across the opening.
    pub arrows: u32,
    /// Arrow size, as a share of the opening's width.
    pub arrow_size: f32,
    /// Arrows travel this many metres outward, in a loop, per second.
    pub speed: f32,
    /// How far the arrows travel before looping, in metres.
    pub travel: f32,
    /// Line thickness, in metres, drawn as this many side-by-side lines.
    pub stroke: f32,
    pub strokes: u32,
}

/// How a tutorial sign's words are shown: a panel at the top of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Caption {
    /// Text sizes in logical pixels.
    pub title_size: f32,
    pub text_size: f32,
    /// The panel's distance from the top of the screen, its widest, and the
    /// space inside its edge, in logical pixels.
    pub top: f32,
    pub max_width: f32,
    pub padding: f32,
    /// Seconds the panel takes to fade in or out.
    pub fade: f32,
    /// sRGB colors: the panel (with alpha), the title, the words.
    pub background: (f32, f32, f32, f32),
    pub title: (f32, f32, f32),
    pub words: (f32, f32, f32),
}

/// Every word the run screens show.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Texts {
    pub title: String,
    pub start: String,
    pub seed: String,
    pub seed_help: String,
    pub menu_help: String,
    pub paused: String,
    pub resume: String,
    pub restart_run: String,
    pub restart_room: String,
    pub restart_chunk: String,
    /// Shown on the loading screen.
    pub chunks: String,
    pub chunk_list: String,
    pub editor: String,
    pub quit: String,
    /// The one-tap music ratings on the pause and run-over menus, and the
    /// mark next to the one picked.
    pub music_liked: String,
    pub music_disliked: String,
    pub rated: String,
    pub loading: String,
    pub cleared: String,
    pub died: String,
    pub stages: String,
    pub time: String,
    pub best_combo: String,
    pub grade: String,
    pub stops: String,
    pub again: String,
}

/// What the player did over a stretch of play, measured from the
/// simulation's events and Tar's [`Motion`]. A run's grade is computed from
/// it. (W5's bots measure the same things for generated content.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunReport {
    /// Seconds played.
    pub seconds: f32,
    /// Seconds spent stopped on a surface.
    pub stopped_seconds: f32,
    /// Times Tar came to a stop.
    pub stops: u32,
    /// The longest chain of linked events.
    pub best_chain: u32,
    /// Times a hazard sent Tar back to the chunk start.
    pub resets: u32,
    /// Chunks finished.
    pub chunks: u32,
    was_stopped: bool,
}

impl RunReport {
    /// One tick of play of `dt` seconds: Tar's `motion`, the tick's `events`
    /// and the current chain length.
    pub fn observe(&mut self, motion: Motion, events: &[Event], chain: usize, dt: f32) {
        self.seconds += dt;
        let stopped = motion == Motion::Stopped;
        if stopped {
            self.stopped_seconds += dt;
            if !self.was_stopped {
                self.stops += 1;
            }
        }
        self.was_stopped = stopped;
        self.best_chain = self.best_chain.max(chain as u32);
        self.resets += events
            .iter()
            .filter(|e| matches!(e, Event::World(WorldEvent::Reset { .. })))
            .count() as u32;
    }

    /// Adds another stretch of play to this one.
    pub fn add(&mut self, other: &RunReport) {
        self.seconds += other.seconds;
        self.stopped_seconds += other.stopped_seconds;
        self.stops += other.stops;
        self.resets += other.resets;
        self.chunks += other.chunks;
        self.best_chain = self.best_chain.max(other.best_chain);
    }

    /// The share of the time spent stopped, 0 to 1.
    pub fn stopped_share(&self) -> f32 {
        if self.seconds <= 0.0 {
            0.0
        } else {
            (self.stopped_seconds / self.seconds).clamp(0.0, 1.0)
        }
    }
}

/// How a run is graded: flow first, speed second. Everything is data, from
/// `assets/run.ron`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GradeParams {
    /// Weight of flow in the score...
    pub flow_weight: f32,
    /// ...and of speed. Flow is the bigger one.
    pub speed_weight: f32,
    /// Each reset takes this share off the flow score.
    pub reset_cost: f32,
    /// Share of the flow score that comes from the longest chain...
    pub chain_share: f32,
    /// ...reaching the full share at this chain length.
    pub chain_full: u32,
    /// Seconds a chunk takes at the full speed score.
    pub par_seconds: f32,
    /// Letters from best to worst, with the lowest score each one needs.
    pub letters: Vec<(String, f32)>,
}

/// A graded run.
#[derive(Clone, Debug, PartialEq)]
pub struct Grade {
    /// 0 to 1.
    pub score: f32,
    /// The letter, from [`GradeParams::letters`].
    pub letter: String,
}

/// Grades a run: flow first, speed second.
///
/// Flow is the time kept moving, less a cost per reset, blended with how long
/// the chain got. Speed is par time over the time taken, at most 1. The score
/// is their weighted mean; the letter is the first whose minimum it reaches.
pub fn grade(report: &RunReport, params: &GradeParams) -> Grade {
    let moving = 1.0 - report.stopped_share();
    let clean = (1.0 - params.reset_cost * report.resets as f32).max(0.0);
    let chain = (report.best_chain as f32 / params.chain_full.max(1) as f32).min(1.0);
    let flow = (1.0 - params.chain_share) * moving * clean + params.chain_share * chain;
    let par = params.par_seconds * report.chunks.max(1) as f32;
    let speed = (par / report.seconds.max(1e-3)).min(1.0);
    let weights = (params.flow_weight + params.speed_weight).max(1e-3);
    let score =
        ((params.flow_weight * flow + params.speed_weight * speed) / weights).clamp(0.0, 1.0);
    let letter = params
        .letters
        .iter()
        .find(|(_, min)| score >= *min)
        .or(params.letters.last())
        .map(|l| l.0.clone())
        .unwrap_or_default();
    Grade { score, letter }
}

/// Which screen is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    Loading,
    Playing,
    /// The pause menu over a frozen stage or room.
    Paused,
    /// The list of chunk files to playtest one by one.
    Chunks,
    /// The chunk editor; the editor itself draws and reads input.
    Editor,
    /// Fading out after the exit, before loading the next stage.
    Transition,
    RunOver,
}

/// What is being played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A run through the stages.
    Run,
    /// A debug room (training, dressing, surfaces, dark), outside any run.
    Room(String),
    /// One chunk file played on its own, to playtest it: entry `i` of
    /// [`Flow::chunks`].
    Chunk(usize),
}

/// One line of a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// Start a run with the shown seed.
    Start,
    /// Open the list of chunk files.
    Chunks,
    /// Open the chunk editor.
    Editor,
    /// Play entry `i` of [`Flow::chunks`].
    Chunk(usize),
    /// The seed: Left and Right step it, Confirm rolls a random one.
    Seed,
    /// Open debug room `i` of [`RunParams::rooms`].
    Room(usize),
    Resume,
    /// Start the run again from its first stage, or reopen the room.
    Restart,
    /// A new run with the same seed, from the run-over screen.
    Again,
    /// Back to the start menu.
    Quit,
    /// Back to the list of chunks.
    ChunkList,
    /// One-tap rating of the stage's music: liked it (+1) or not (-1).
    RateMusic(i8),
}

/// Something that happened, fed into [`Flow::update`].
#[derive(Clone, Debug, PartialEq)]
pub enum Signal {
    /// Jump or Enter went down: pick the menu item under the cursor.
    Confirm,
    /// Escape or the pad's Start: pause, resume, or go back.
    Back,
    /// Menu cursor moves.
    Up,
    Down,
    Left,
    Right,
    /// The pointer moved over menu item `i`. (A pointer that sits still
    /// while a menu opens under it doesn't move the cursor.)
    Hover(usize),
    /// Menu item `i` was clicked.
    Pick(usize),
    /// Set the seed (typed on the start menu).
    Seed(u64),
    /// The stage asked for has been built.
    Loaded,
    /// The stage or chunk asked for couldn't be built, for this reason.
    Failed(String),
    /// The blob reached the stage's exit.
    Exit,
    /// The editor starts or stops playtesting its chunk.
    Playtest(bool),
    /// The longest combo so far in this stage.
    Combo(u32),
    /// How the chunk just played went, sent with [`Signal::Exit`].
    Report(RunReport),
}

/// What the game must do in answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Build chunk `chunk` of stage `stage` of the run from `seed`.
    Load {
        stage: usize,
        chunk: usize,
        seed: u64,
    },
    /// Open a debug room, fresh.
    OpenRoom(String),
    /// Build the chunk file at this path (relative to `assets/chunks/`, no
    /// extension) to be played on its own.
    LoadChunk(String),
    /// Read the list of chunk files again into [`Flow::chunks`].
    ScanChunks,
    /// Open the chunk editor on a fresh or the last chunk.
    OpenEditor,
    /// Roll a random seed and send it back as [`Signal::Seed`].
    RandomSeed,
    /// Something to log for telemetry: every screen change.
    Entered(Screen),
    /// The player rated the music of stage `stage`: +1 liked, -1 didn't.
    RateMusic { stage: usize, rating: i8 },
}

/// Totals for the run-over screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunStats {
    pub cleared: usize,
    /// Seconds spent playing stages.
    pub time: f32,
    pub best_combo: u32,
    /// Finished every stage, rather than dying.
    pub won: bool,
}

#[derive(Clone, Debug)]
pub struct Flow {
    pub params: RunParams,
    pub screen: Screen,
    pub mode: Mode,
    pub seed: u64,
    /// The stage being played or loaded, from 0.
    pub stage: usize,
    /// The chunk of that stage, from 0.
    pub chunk: usize,
    pub stats: RunStats,
    /// How the run has gone so far.
    pub report: RunReport,
    /// The grade, once the run is finished.
    pub grade: Option<Grade>,
    /// Seconds on the current screen.
    pub timer: f32,
    /// The menu item under the cursor.
    pub cursor: usize,
    /// The chunk files that can be played on their own, as paths relative
    /// to `assets/chunks/` without the extension. The game fills it.
    pub chunks: Vec<String>,
    /// Why the last stage or chunk failed to load, shown on the menus.
    pub error: Option<String>,
    /// The editor is playing its chunk (Tab), rather than editing it.
    pub playtest: bool,
    loaded: bool,
    /// The play timer when the game was paused, restored on resume.
    paused_at: f32,
    /// The music rating given to this stage, if any.
    pub rated: Option<i8>,
}

impl Flow {
    pub fn new(params: RunParams, seed: u64) -> Self {
        Self {
            params,
            screen: Screen::Start,
            mode: Mode::Run,
            seed,
            stage: 0,
            chunk: 0,
            stats: RunStats::default(),
            report: RunReport::default(),
            grade: None,
            timer: 0.0,
            cursor: 0,
            chunks: Vec::new(),
            error: None,
            playtest: false,
            loaded: false,
            paused_at: 0.0,
            rated: None,
        }
    }

    /// 0 shows the game, 1 is black.
    pub fn fade(&self) -> f32 {
        let p = &self.params;
        match self.screen {
            Screen::Transition => (self.timer / p.fade_out.max(1e-3)).min(1.0),
            Screen::Playing if !matches!(self.mode, Mode::Room(_)) => {
                1.0 - (self.timer / p.fade_in.max(1e-3)).min(1.0)
            }
            Screen::Loading => 1.0,
            Screen::Start | Screen::RunOver | Screen::Chunks => p.dim,
            Screen::Paused => p.pause_dim,
            Screen::Playing | Screen::Editor => 0.0,
        }
    }

    /// True while the simulation should advance.
    pub fn simulating(&self) -> bool {
        self.screen == Screen::Playing || (self.screen == Screen::Editor && self.playtest)
    }

    /// The menu on the current screen, top to bottom; empty when there is
    /// none.
    pub fn menu(&self) -> Vec<Item> {
        match self.screen {
            Screen::Start => [Item::Start, Item::Seed, Item::Chunks, Item::Editor]
                .into_iter()
                .chain((0..self.params.rooms.len()).map(Item::Room))
                .collect(),
            Screen::Chunks => (0..self.chunks.len())
                .map(Item::Chunk)
                .chain([Item::Quit])
                .collect(),
            Screen::Paused if matches!(self.mode, Mode::Chunk(_)) => vec![
                Item::Resume,
                Item::Restart,
                Item::ChunkList,
                Item::Quit,
                Item::RateMusic(1),
                Item::RateMusic(-1),
            ],
            Screen::Paused => vec![
                Item::Resume,
                Item::Restart,
                Item::Quit,
                Item::RateMusic(1),
                Item::RateMusic(-1),
            ],
            Screen::RunOver => vec![
                Item::Again,
                Item::Quit,
                Item::RateMusic(1),
                Item::RateMusic(-1),
            ],
            Screen::Loading | Screen::Playing | Screen::Transition | Screen::Editor => Vec::new(),
        }
    }

    /// The first menu item shown when only `lines` fit: the cursor stays in
    /// view, kept near the middle of a long list.
    pub fn menu_first(&self, lines: usize) -> usize {
        let len = self.menu().len();
        if len <= lines {
            return 0;
        }
        self.cursor.saturating_sub(lines / 2).min(len - lines)
    }

    /// The words for a menu item.
    pub fn label(&self, item: Item) -> String {
        let t = &self.params.texts;
        match item {
            Item::Start => t.start.clone(),
            Item::Seed => format!("{}  < {} >", t.seed, self.seed),
            Item::Room(i) => self.params.rooms[i].1.clone(),
            Item::Resume => t.resume.clone(),
            Item::Chunks => t.chunks.clone(),
            Item::Editor => t.editor.clone(),
            Item::Chunk(i) => self.chunks.get(i).cloned().unwrap_or_default(),
            Item::ChunkList => t.chunk_list.clone(),
            Item::Restart => match self.mode {
                Mode::Run => t.restart_run.clone(),
                Mode::Room(_) => t.restart_room.clone(),
                Mode::Chunk(_) => t.restart_chunk.clone(),
            },
            Item::Again => t.again.clone(),
            Item::Quit => t.quit.clone(),
            Item::RateMusic(r) => {
                let words = if r > 0 {
                    &t.music_liked
                } else {
                    &t.music_disliked
                };
                if self.rated == Some(r) {
                    format!("{words}{}", t.rated)
                } else {
                    words.clone()
                }
            }
        }
    }

    fn enter(&mut self, screen: Screen, orders: &mut Vec<Order>) {
        self.screen = screen;
        self.timer = 0.0;
        self.cursor = 0;
        orders.push(Order::Entered(screen));
    }

    fn load(&mut self, orders: &mut Vec<Order>) {
        self.loaded = false;
        self.rated = None;
        self.enter(Screen::Loading, orders);
        orders.push(Order::Load {
            stage: self.stage,
            chunk: self.chunk,
            seed: self.seed,
        });
    }

    fn start_run(&mut self, orders: &mut Vec<Order>) {
        self.mode = Mode::Run;
        self.stage = 0;
        self.chunk = 0;
        self.stats = RunStats::default();
        self.report = RunReport::default();
        self.grade = None;
        self.load(orders);
    }

    fn open_room(&mut self, id: String, orders: &mut Vec<Order>) {
        self.mode = Mode::Room(id.clone());
        self.enter(Screen::Playing, orders);
        orders.push(Order::OpenRoom(id));
    }

    fn load_chunk(&mut self, i: usize, orders: &mut Vec<Order>) {
        let Some(path) = self.chunks.get(i).cloned() else {
            return;
        };
        self.mode = Mode::Chunk(i);
        self.loaded = false;
        self.enter(Screen::Loading, orders);
        orders.push(Order::LoadChunk(path));
    }

    fn chunk_list(&mut self, orders: &mut Vec<Order>) {
        let at = match self.mode {
            Mode::Chunk(i) => i,
            _ => 0,
        };
        self.mode = Mode::Run;
        self.enter(Screen::Chunks, orders);
        orders.push(Order::ScanChunks);
        self.cursor = at;
    }

    fn resume(&mut self, orders: &mut Vec<Order>) {
        self.enter(Screen::Playing, orders);
        self.timer = self.paused_at;
    }

    fn quit(&mut self, orders: &mut Vec<Order>) {
        self.mode = Mode::Run;
        self.playtest = false;
        self.enter(Screen::Start, orders);
    }

    /// Advances `dt` seconds with the signals that arrived since the last call.
    pub fn update(&mut self, dt: f32, signals: &[Signal]) -> Vec<Order> {
        let mut orders = Vec::new();
        self.timer += dt;
        if self.screen == Screen::Playing && self.mode == Mode::Run {
            self.stats.time += dt;
        }
        for signal in signals {
            self.signal(signal, &mut orders);
        }
        let p = self.params.clone();
        match self.screen {
            Screen::Loading if self.loaded && self.timer >= p.loading_min => {
                self.enter(Screen::Playing, &mut orders);
            }
            Screen::Transition if self.timer >= p.fade_out && self.mode != Mode::Run => {
                self.chunk_list(&mut orders);
            }
            Screen::Transition if self.timer >= p.fade_out => {
                if self.chunk + 1 < p.stages[self.stage].len() {
                    self.chunk += 1;
                    self.load(&mut orders);
                } else {
                    self.stats.cleared += 1;
                    if self.stage + 1 >= p.stages.len() {
                        self.stats.won = true;
                        self.grade = Some(grade(&self.report, &p.grade));
                        self.enter(Screen::RunOver, &mut orders);
                    } else {
                        self.stage += 1;
                        self.chunk = 0;
                        self.load(&mut orders);
                    }
                }
            }
            _ => {}
        }
        orders
    }

    fn signal(&mut self, signal: &Signal, orders: &mut Vec<Order>) {
        let menu = self.menu();
        match (self.screen, signal) {
            (_, Signal::Up) if !menu.is_empty() => {
                self.cursor = (self.cursor + menu.len() - 1) % menu.len();
            }
            (_, Signal::Down) if !menu.is_empty() => {
                self.cursor = (self.cursor + 1) % menu.len();
            }
            (_, Signal::Hover(i)) if *i < menu.len() => self.cursor = *i,
            (_, Signal::Pick(i)) if *i < menu.len() => {
                self.cursor = *i;
                self.choose(menu[*i], orders);
            }
            (_, Signal::Confirm) if !menu.is_empty() => {
                self.choose(menu[self.cursor.min(menu.len() - 1)], orders);
            }
            (Screen::Start, Signal::Left) if menu.get(self.cursor) == Some(&Item::Seed) => {
                self.seed = self.seed.saturating_sub(1);
            }
            (Screen::Start, Signal::Right) if menu.get(self.cursor) == Some(&Item::Seed) => {
                self.seed = (self.seed + 1).min(MAX_SEED);
            }
            (Screen::Start, Signal::Seed(seed)) => self.seed = (*seed).min(MAX_SEED),
            (Screen::Loading, Signal::Loaded) => {
                self.loaded = true;
                self.error = None;
            }
            (Screen::Loading, Signal::Failed(why)) => {
                self.error = Some(why.clone());
                if matches!(self.mode, Mode::Chunk(_)) {
                    self.chunk_list(orders);
                } else {
                    self.quit(orders);
                }
            }
            (Screen::Playing, Signal::Report(part)) => {
                self.report.add(part);
                self.report.chunks += 1;
            }
            (Screen::Playing, Signal::Combo(c)) => {
                self.stats.best_combo = self.stats.best_combo.max(*c);
            }
            (Screen::Playing, Signal::Exit) if matches!(self.mode, Mode::Chunk(_)) => {
                self.enter(Screen::Transition, orders);
            }
            (Screen::Playing, Signal::Exit) if self.mode == Mode::Run => {
                self.enter(Screen::Transition, orders);
            }
            (Screen::Playing, Signal::Back) => {
                self.paused_at = self.timer;
                self.enter(Screen::Paused, orders);
            }
            (Screen::Paused, Signal::Back) => self.resume(orders),
            (Screen::Editor, Signal::Playtest(on)) => self.playtest = *on,
            (Screen::Editor, Signal::Back) if self.playtest => self.playtest = false,
            (Screen::Editor, Signal::Back) => self.quit(orders),
            (Screen::Loading, Signal::Back) if matches!(self.mode, Mode::Chunk(_)) => {
                self.chunk_list(orders);
            }
            (Screen::RunOver | Screen::Loading | Screen::Chunks, Signal::Back) => self.quit(orders),
            _ => {}
        }
    }

    fn choose(&mut self, item: Item, orders: &mut Vec<Order>) {
        if self.screen == Screen::RunOver && self.timer < self.params.run_over_min {
            return;
        }
        match item {
            Item::Start | Item::Again => self.start_run(orders),
            Item::Seed => orders.push(Order::RandomSeed),
            Item::Chunks => self.chunk_list(orders),
            Item::Editor => {
                self.playtest = false;
                self.enter(Screen::Editor, orders);
                orders.push(Order::OpenEditor);
            }
            Item::Chunk(i) => self.load_chunk(i, orders),
            Item::ChunkList => self.chunk_list(orders),
            Item::Room(i) => {
                let id = self.params.rooms[i].0.clone();
                self.open_room(id, orders);
            }
            Item::Resume => self.resume(orders),
            Item::Restart => match self.mode.clone() {
                Mode::Run => self.start_run(orders),
                Mode::Room(id) => self.open_room(id, orders),
                Mode::Chunk(i) => self.load_chunk(i, orders),
            },
            Item::Quit => self.quit(orders),
            Item::RateMusic(rating) => {
                self.rated = Some(rating);
                orders.push(Order::RateMusic {
                    stage: self.stage,
                    rating,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: f32 = 1.0 / 120.0;

    fn flow() -> Flow {
        let params = RunParams {
            stages: vec![vec!["a".into()], vec!["b".into()], vec!["c".into()]],
            ..RunParams::default()
        };
        Flow::new(params, 42)
    }

    /// Runs `seconds` of ticks with no signals, collecting the orders.
    fn wait(flow: &mut Flow, seconds: f32) -> Vec<Order> {
        let mut orders = Vec::new();
        let mut t = 0.0;
        while t < seconds {
            orders.extend(flow.update(TICK, &[]));
            t += TICK;
        }
        orders
    }

    fn loads(orders: &[Order]) -> Vec<usize> {
        orders
            .iter()
            .filter_map(|o| match o {
                Order::Load { stage, .. } => Some(*stage),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_whole_run_from_start_through_every_stage_to_run_over() {
        let mut f = flow();
        let p = f.params.clone();
        assert_eq!(f.screen, Screen::Start);
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert_eq!(f.screen, Screen::Loading);
        assert_eq!(loads(&orders), [0]);
        assert_eq!(f.fade(), 1.0);

        for stage in 0..3 {
            // Not playing until both loaded and shown long enough.
            wait(&mut f, p.loading_min);
            assert_eq!(f.screen, Screen::Loading, "stage {stage}");
            f.update(TICK, &[Signal::Loaded]);
            wait(&mut f, p.loading_min);
            assert_eq!(f.screen, Screen::Playing, "stage {stage}");
            assert!(f.simulating());
            assert!(f.fade() > 0.0, "fades in");
            wait(&mut f, p.fade_in + 0.1);
            assert_eq!(f.fade(), 0.0);
            f.update(TICK, &[Signal::Combo(stage as u32 + 4)]);

            f.update(TICK, &[Signal::Exit]);
            assert_eq!(f.screen, Screen::Transition);
            assert!(!f.simulating(), "input frozen during the fade");
            let orders = wait(&mut f, p.fade_out + 0.05);
            if stage < 2 {
                assert_eq!(f.screen, Screen::Loading);
                assert_eq!(loads(&orders), [stage + 1]);
            }
        }
        assert_eq!(f.screen, Screen::RunOver);
        assert!(f.stats.won);
        assert_eq!(f.stats.cleared, 3);
        assert_eq!(f.stats.best_combo, 6);
        assert!(f.stats.time > 0.0);

        // A held Jump doesn't skip the screen; a press after a moment does.
        f.update(TICK, &[Signal::Confirm]);
        assert_eq!(f.screen, Screen::RunOver);
        wait(&mut f, p.run_over_min);
        f.update(TICK, &[Signal::Down, Signal::Confirm]);
        assert_eq!(f.screen, Screen::Start);
    }

    #[test]
    fn a_new_run_starts_fresh_with_the_chosen_seed() {
        let mut f = flow();
        f.update(TICK, &[Signal::Seed(7)]);
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert!(
            orders
                .iter()
                .any(|o| matches!(o, Order::Load { seed: 7, .. }))
        );
        f.update(TICK, &[Signal::Back]);
        assert_eq!(f.screen, Screen::Start, "Escape while loading");
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert_eq!(loads(&orders), [0]);
        assert_eq!(f.stats, RunStats::default());
    }

    #[test]
    fn the_editor_opens_from_the_start_menu_and_playtests_on_demand() {
        let mut f = flow();
        f.update(TICK, &[Signal::Down, Signal::Down, Signal::Down]);
        assert_eq!(f.menu()[f.cursor], Item::Editor);
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert_eq!(f.screen, Screen::Editor);
        assert!(orders.contains(&Order::OpenEditor));
        assert_eq!(f.fade(), 0.0);
        assert!(!f.simulating(), "editing is a frozen world");
        f.update(TICK, &[Signal::Playtest(true)]);
        assert!(f.simulating());
        // Escape stops the playtest first, then leaves the editor.
        f.update(TICK, &[Signal::Back]);
        assert_eq!(f.screen, Screen::Editor);
        assert!(!f.simulating());
        f.update(TICK, &[Signal::Back]);
        assert_eq!(f.screen, Screen::Start);
    }

    #[test]
    fn debug_rooms_open_from_the_start_screen_and_escape_back() {
        let mut f = flow();
        let p = f.params.clone();
        // Down past Start, Seed, the chunk list and the editor, to the
        // third room (the gym and the training room come first).
        f.update(
            TICK,
            &[
                Signal::Down,
                Signal::Down,
                Signal::Down,
                Signal::Down,
                Signal::Down,
                Signal::Down,
            ],
        );
        assert_eq!(f.menu()[f.cursor], Item::Room(2));
        assert_eq!(p.rooms[2].0, "dressing");
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert_eq!(f.screen, Screen::Playing);
        assert_eq!(f.mode, Mode::Room("dressing".into()));
        assert!(orders.contains(&Order::OpenRoom("dressing".into())));
        assert_eq!(f.fade(), 0.0);
        // Escape pauses; Restart reopens the room; Quit goes to the start.
        f.update(TICK, &[Signal::Back]);
        assert_eq!(f.screen, Screen::Paused);
        let orders = f.update(TICK, &[Signal::Down, Signal::Confirm]);
        assert_eq!(f.screen, Screen::Playing);
        assert!(orders.contains(&Order::OpenRoom("dressing".into())));
        f.update(TICK, &[Signal::Back]);
        let quit = f.menu().iter().position(|i| *i == Item::Quit).unwrap();
        f.update(TICK, &[Signal::Pick(quit)]);
        assert_eq!(f.screen, Screen::Start);
        assert_eq!(f.mode, Mode::Run);
    }

    #[test]
    fn every_screen_change_is_reported() {
        let mut f = flow();
        let p = f.params.clone();
        let mut seen = Vec::new();
        let mut collect = |orders: Vec<Order>| {
            seen.extend(orders.into_iter().filter_map(|o| match o {
                Order::Entered(s) => Some(s),
                _ => None,
            }));
        };
        collect(f.update(TICK, &[Signal::Confirm]));
        collect(f.update(TICK, &[Signal::Loaded]));
        collect(wait(&mut f, p.loading_min + 0.1));
        collect(f.update(TICK, &[Signal::Exit]));
        collect(wait(&mut f, p.fade_out + 0.05));
        assert_eq!(
            seen,
            [
                Screen::Loading,
                Screen::Playing,
                Screen::Transition,
                Screen::Loading
            ]
        );
    }

    /// Reaches every stage's exit in turn, ending the run.
    fn clear_every_stage(f: &mut Flow) {
        let p = f.params.clone();
        for _ in 0..p.stages.len() {
            f.update(TICK, &[Signal::Exit]);
            wait(f, p.fade_out + 0.05);
            if f.screen == Screen::RunOver {
                return;
            }
            f.update(TICK, &[Signal::Loaded]);
            wait(f, p.loading_min + 0.1);
        }
    }

    fn playing() -> Flow {
        let mut f = flow();
        let p = f.params.clone();
        f.update(TICK, &[Signal::Confirm]);
        f.update(TICK, &[Signal::Loaded]);
        wait(&mut f, p.loading_min + 0.1);
        assert_eq!(f.screen, Screen::Playing);
        f
    }

    #[test]
    fn escape_pauses_and_resumes_where_it_left_off() {
        let mut f = playing();
        let p = f.params.clone();
        wait(&mut f, p.fade_in * 0.5);
        let (timer, fade) = (f.timer, f.fade());
        f.update(0.0, &[Signal::Back]);
        let time = f.stats.time;
        assert_eq!(f.screen, Screen::Paused);
        assert!(!f.simulating());
        assert_eq!(f.fade(), p.pause_dim);
        assert_eq!(
            f.menu(),
            [
                Item::Resume,
                Item::Restart,
                Item::Quit,
                Item::RateMusic(1),
                Item::RateMusic(-1)
            ]
        );
        wait(&mut f, 2.0);
        assert_eq!(f.stats.time, time, "the clock stops while paused");
        f.update(0.0, &[Signal::Back]);
        assert_eq!(f.screen, Screen::Playing);
        assert_eq!((f.timer, f.fade()), (timer, fade), "the fade-in picks up");
        // Resume from the menu too.
        f.update(0.0, &[Signal::Back, Signal::Confirm]);
        assert_eq!(f.screen, Screen::Playing);
    }

    #[test]
    fn restart_starts_the_run_over_from_the_first_stage() {
        let mut f = playing();
        let p = f.params.clone();
        f.update(TICK, &[Signal::Combo(5), Signal::Exit]);
        wait(&mut f, p.fade_out + 0.05);
        assert_eq!(f.stage, 1);
        f.update(TICK, &[Signal::Loaded]);
        wait(&mut f, p.loading_min + 0.1);
        f.update(TICK, &[Signal::Back, Signal::Down]);
        assert_eq!(f.menu()[f.cursor], Item::Restart);
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert_eq!(f.screen, Screen::Loading);
        assert_eq!(loads(&orders), [0]);
        assert_eq!(f.stats, RunStats::default());
    }

    #[test]
    fn menus_wrap_and_answer_the_pointer() {
        let mut f = flow();
        f.cursor = 0;
        let n = f.menu().len();
        assert_eq!(n, 4 + f.params.rooms.len());
        f.update(TICK, &[Signal::Up]);
        assert_eq!(f.cursor, n - 1);
        f.update(TICK, &[Signal::Down]);
        assert_eq!(f.cursor, 0);
        f.update(TICK, &[Signal::Hover(1)]);
        assert_eq!(f.menu()[f.cursor], Item::Seed);
        f.update(TICK, &[Signal::Hover(99)]);
        assert_eq!(f.cursor, 1, "off the menu is ignored");
        let orders = f.update(TICK, &[Signal::Pick(0)]);
        assert_eq!(loads(&orders), [0]);
    }

    #[test]
    fn the_seed_line_steps_and_rolls() {
        let mut f = flow();
        f.update(TICK, &[Signal::Right]);
        assert_eq!(f.seed, 42, "only on the seed line");
        f.update(TICK, &[Signal::Down, Signal::Right, Signal::Right]);
        assert_eq!(f.seed, 44);
        f.update(TICK, &[Signal::Left]);
        assert_eq!(f.seed, 43);
        assert!(f.label(Item::Seed).contains("43"));
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert_eq!(orders, [Order::RandomSeed]);
        assert_eq!(f.screen, Screen::Start);
        f.update(TICK, &[Signal::Seed(u64::MAX)]);
        assert_eq!(f.seed, MAX_SEED);
    }

    #[test]
    fn run_over_offers_another_go_or_the_title() {
        let mut f = playing();
        let p = f.params.clone();
        clear_every_stage(&mut f);
        assert_eq!(f.screen, Screen::RunOver);
        assert_eq!(
            f.menu(),
            [
                Item::Again,
                Item::Quit,
                Item::RateMusic(1),
                Item::RateMusic(-1)
            ]
        );
        wait(&mut f, p.run_over_min);
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert_eq!(loads(&orders), [0]);
    }

    #[test]
    fn the_music_is_rated_in_one_tap_from_pause_or_run_over() {
        let mut f = playing();
        let p = f.params.clone();
        f.update(TICK, &[Signal::Back]);
        let liked = f
            .menu()
            .iter()
            .position(|i| *i == Item::RateMusic(1))
            .unwrap();
        let orders = f.update(TICK, &[Signal::Pick(liked)]);
        assert!(orders.contains(&Order::RateMusic {
            stage: 0,
            rating: 1
        }));
        assert_eq!(f.screen, Screen::Paused, "rating doesn't leave the menu");
        assert!(f.label(Item::RateMusic(1)).ends_with(&p.texts.rated));
        assert_eq!(f.label(Item::RateMusic(-1)), p.texts.music_disliked);
        f.update(TICK, &[Signal::Back]);
        clear_every_stage(&mut f);
        wait(&mut f, p.run_over_min + 0.1);
        assert_eq!(f.screen, Screen::RunOver);
        let didnt = f
            .menu()
            .iter()
            .position(|i| *i == Item::RateMusic(-1))
            .unwrap();
        let orders = f.update(TICK, &[Signal::Pick(didnt)]);
        // The run ended after its last stage, so that is the one rated.
        assert!(orders.contains(&Order::RateMusic {
            stage: 2,
            rating: -1
        }));
        // A new stage starts unrated.
        f.update(TICK, &[Signal::Pick(0)]);
        assert_eq!(f.rated, None);
    }

    fn with_chunks() -> Flow {
        let mut f = flow();
        f.chunks = vec!["stages/a".into(), "stages/b".into(), "library/c".into()];
        f
    }

    #[test]
    fn a_chunk_is_picked_from_the_list_and_played_on_its_own() {
        let mut f = with_chunks();
        let p = f.params.clone();
        f.update(TICK, &[Signal::Down, Signal::Down]);
        assert_eq!(f.menu()[f.cursor], Item::Chunks);
        let orders = f.update(TICK, &[Signal::Confirm]);
        assert_eq!(f.screen, Screen::Chunks);
        assert!(
            orders.contains(&Order::ScanChunks),
            "the list is read fresh"
        );
        assert_eq!(
            f.menu(),
            [Item::Chunk(0), Item::Chunk(1), Item::Chunk(2), Item::Quit]
        );
        assert_eq!(f.label(Item::Chunk(2)), "library/c");

        let orders = f.update(TICK, &[Signal::Down, Signal::Confirm]);
        assert_eq!(f.screen, Screen::Loading);
        assert_eq!(f.mode, Mode::Chunk(1));
        assert!(orders.contains(&Order::LoadChunk("stages/b".into())));
        f.update(TICK, &[Signal::Loaded]);
        wait(&mut f, p.loading_min + 0.1);
        assert_eq!(f.screen, Screen::Playing);
        assert_eq!(f.stats.time, 0.0, "not a run");

        // The exit fades back to the list, with the cursor on the chunk.
        f.update(TICK, &[Signal::Exit]);
        assert_eq!(f.screen, Screen::Transition);
        wait(&mut f, p.fade_out + 0.05);
        assert_eq!(f.screen, Screen::Chunks);
        assert_eq!(f.cursor, 1);
        assert_eq!(f.stats.cleared, 0);
        f.update(TICK, &[Signal::Back]);
        assert_eq!(f.screen, Screen::Start);
    }

    #[test]
    fn the_pause_menu_of_a_chunk_restarts_it_or_goes_back_to_the_list() {
        let mut f = with_chunks();
        let p = f.params.clone();
        f.update(TICK, &[Signal::Down, Signal::Down, Signal::Confirm]);
        f.update(TICK, &[Signal::Down, Signal::Down, Signal::Confirm]);
        f.update(TICK, &[Signal::Loaded]);
        wait(&mut f, p.loading_min + 0.1);
        f.update(TICK, &[Signal::Back]);
        assert_eq!(
            f.menu(),
            [
                Item::Resume,
                Item::Restart,
                Item::ChunkList,
                Item::Quit,
                Item::RateMusic(1),
                Item::RateMusic(-1)
            ]
        );
        assert_eq!(f.label(Item::Restart), p.texts.restart_chunk);
        let orders = f.update(TICK, &[Signal::Down, Signal::Confirm]);
        assert!(orders.contains(&Order::LoadChunk("library/c".into())));
        f.update(TICK, &[Signal::Loaded]);
        wait(&mut f, p.loading_min + 0.1);
        f.update(
            TICK,
            &[Signal::Back, Signal::Down, Signal::Down, Signal::Confirm],
        );
        assert_eq!(f.screen, Screen::Chunks);
        assert_eq!(f.cursor, 2);
    }

    #[test]
    fn a_long_menu_scrolls_to_keep_the_cursor_in_view() {
        let mut f = with_chunks();
        f.chunks = (0..30).map(|i| format!("library/{i}")).collect();
        f.update(TICK, &[Signal::Down, Signal::Down, Signal::Confirm]);
        assert_eq!(f.menu_first(10), 0);
        for _ in 0..12 {
            f.update(TICK, &[Signal::Down]);
        }
        assert_eq!(f.menu_first(10), 7);
        f.update(TICK, &[Signal::Up]);
        assert_eq!(f.cursor, 11);
        assert_eq!(f.menu_first(10), 6);
        assert_eq!(f.menu_first(100), 0);
        f.update(TICK, &vec![Signal::Up; 12]);
        assert_eq!(f.cursor, 30, "wraps to Back");
        assert_eq!(f.menu_first(10), 21);
    }

    #[test]
    fn a_chunk_that_fails_to_load_goes_back_to_the_list_and_says_why() {
        let mut f = with_chunks();
        f.update(TICK, &[Signal::Down, Signal::Down, Signal::Confirm]);
        f.update(TICK, &[Signal::Confirm]);
        assert_eq!(f.screen, Screen::Loading);
        f.update(TICK, &[Signal::Failed("socket 1 is blocked".into())]);
        assert_eq!(f.screen, Screen::Chunks);
        assert_eq!(f.error.as_deref(), Some("socket 1 is blocked"));
        f.update(TICK, &[Signal::Confirm, Signal::Loaded]);
        assert_eq!(f.error, None);
    }

    // ----- W8: the stage run, its report and its grade -----

    /// A stage of `n` chunks and a one-stage run.
    fn one_stage_of(n: usize) -> Flow {
        let chunks = (0..n).map(|i| format!("stages/c{i}")).collect();
        let params = RunParams {
            stages: vec![chunks],
            ..RunParams::default()
        };
        Flow::new(params, 7)
    }

    /// Long enough for a fade out and for the loading screen.
    const FADE: f32 = 0.5;
    const LOAD: f32 = 0.5;

    fn load_orders(orders: &[Order]) -> Vec<(usize, usize)> {
        orders
            .iter()
            .filter_map(|o| match o {
                Order::Load { stage, chunk, .. } => Some((*stage, *chunk)),
                _ => None,
            })
            .collect()
    }

    /// Starts the run and plays through loading.
    fn into_play(f: &mut Flow) -> Vec<Order> {
        let mut orders = f.update(TICK, &[Signal::Confirm]);
        orders.extend(f.update(TICK, &[Signal::Loaded]));
        orders.extend(wait(f, LOAD));
        orders
    }

    #[test]
    fn a_stage_run_advances_from_chunk_to_chunk() {
        let mut f = one_stage_of(3);
        let mut orders = into_play(&mut f);
        for _ in 0..2 {
            f.update(TICK, &[Signal::Exit]);
            orders.extend(wait(&mut f, FADE));
            f.update(TICK, &[Signal::Loaded]);
            orders.extend(wait(&mut f, LOAD));
        }
        assert_eq!(load_orders(&orders), [(0, 0), (0, 1), (0, 2)]);
        assert_eq!((f.stage, f.chunk), (0, 2));
        assert_eq!(f.screen, Screen::Playing);
    }

    #[test]
    fn leaving_the_last_chunk_finishes_the_stage_with_a_grade() {
        let mut f = one_stage_of(2);
        into_play(&mut f);
        for last in [false, true] {
            f.update(TICK, &[Signal::Exit]);
            wait(&mut f, FADE);
            if !last {
                f.update(TICK, &[Signal::Loaded]);
                wait(&mut f, LOAD);
            }
        }
        assert_eq!(f.screen, Screen::RunOver);
        assert!(f.stats.won);
        assert_eq!(f.stats.cleared, 1, "one stage cleared");
        let grade = f.grade.as_ref().expect("a finished run is graded");
        assert!(
            f.params
                .grade
                .letters
                .iter()
                .any(|(l, _)| *l == grade.letter)
        );
    }

    #[test]
    fn the_run_adds_up_each_chunks_report() {
        let mut f = one_stage_of(2);
        into_play(&mut f);
        let part = RunReport {
            seconds: 10.0,
            stopped_seconds: 1.0,
            stops: 2,
            best_chain: 4,
            resets: 1,
            ..RunReport::default()
        };
        f.update(TICK, &[Signal::Report(part), Signal::Exit]);
        wait(&mut f, FADE);
        f.update(TICK, &[Signal::Loaded]);
        wait(&mut f, LOAD);
        let part2 = RunReport {
            seconds: 5.0,
            best_chain: 6,
            ..RunReport::default()
        };
        f.update(TICK, &[Signal::Report(part2), Signal::Exit]);
        assert_eq!(f.report.seconds, 15.0);
        assert_eq!(f.report.stops, 2);
        assert_eq!(f.report.resets, 1);
        assert_eq!(f.report.best_chain, 6, "the best chain, not the sum");
        assert_eq!(f.report.chunks, 2);
    }

    #[test]
    fn the_report_counts_stops_resets_and_the_best_chain_from_play() {
        use tarborn_sim::hazard::Hazard;
        let reset = Event::World(WorldEvent::Reset {
            hazard: Hazard::Spikes,
        });
        let mut r = RunReport::default();
        let dt = 0.5;
        r.observe(Motion::Rolling, &[], 1, dt);
        r.observe(Motion::Stopped, &[], 0, dt);
        r.observe(Motion::Stopped, &[], 0, dt);
        r.observe(Motion::Airborne, std::slice::from_ref(&reset), 5, dt);
        r.observe(Motion::Stopped, &[], 2, dt);
        assert_eq!(r.seconds, 2.5);
        assert_eq!(r.stopped_seconds, 1.5);
        assert_eq!(r.stops, 2, "a stop is the moment Tar comes to rest");
        assert_eq!(r.resets, 1);
        assert_eq!(r.best_chain, 5);
        assert!((r.stopped_share() - 0.6).abs() < 1e-6);
    }

    fn report(seconds: f32, stopped: f32, chain: u32, resets: u32) -> RunReport {
        RunReport {
            seconds,
            stopped_seconds: stopped,
            best_chain: chain,
            resets,
            chunks: 1,
            ..RunReport::default()
        }
    }

    fn graded(r: &RunReport) -> f32 {
        grade(r, &RunParams::default().grade).score
    }

    #[test]
    fn staying_in_motion_grades_better_than_stopping() {
        let flowing = graded(&report(30.0, 0.0, 6, 0));
        let stopping = graded(&report(30.0, 20.0, 6, 0));
        assert!(flowing > stopping, "{flowing} vs {stopping}");
    }

    #[test]
    fn flow_counts_for_more_than_speed() {
        // Slow but never stopping, against fast but stopping all the time.
        let slow_smooth = graded(&report(90.0, 0.0, 8, 0));
        let fast_halting = graded(&report(20.0, 14.0, 0, 0));
        assert!(
            slow_smooth > fast_halting,
            "{slow_smooth} vs {fast_halting}"
        );
    }

    #[test]
    fn a_faster_run_never_grades_lower_and_a_reset_never_helps() {
        let base = report(40.0, 4.0, 4, 0);
        let faster = report(30.0, 4.0, 4, 0);
        let reset = report(40.0, 4.0, 4, 2);
        assert!(graded(&faster) >= graded(&base));
        assert!(graded(&reset) < graded(&base));
        let longer_chain = report(40.0, 4.0, 8, 0);
        assert!(graded(&longer_chain) > graded(&base));
    }

    #[test]
    fn the_letter_follows_the_score_and_the_ladder_is_ordered() {
        let p = RunParams::default().grade;
        let scores: Vec<f32> = p.letters.iter().map(|l| l.1).collect();
        assert!(scores.windows(2).all(|w| w[0] > w[1]), "best to worst");
        assert_eq!(*scores.last().unwrap(), 0.0, "every run gets a letter");
        let perfect = grade(&report(10.0, 0.0, p.chain_full, 0), &p);
        assert_eq!(perfect.letter, p.letters[0].0);
        let awful = grade(&report(600.0, 590.0, 0, 5), &p);
        assert_eq!(awful.letter, p.letters.last().unwrap().0);
        // A grade's letter is the first whose minimum the score reaches.
        for (letter, min) in &p.letters {
            let probe = RunReport {
                seconds: 1.0,
                chunks: 1,
                ..RunReport::default()
            };
            let g = grade(&probe, &p);
            if g.score >= *min {
                assert_eq!(&g.letter, letter);
                break;
            }
        }
    }

    #[test]
    fn the_shipped_grade_weights_put_flow_first() {
        let p = RunParams::default().grade;
        assert!(p.flow_weight > p.speed_weight);
        assert!(p.par_seconds > 0.0 && p.chain_full > 0);
    }

    #[test]
    fn the_start_menu_lists_only_rooms_that_exist() {
        let p = RunParams::default();
        let files = crate::rooms::room_files();
        for (id, _) in &p.rooms {
            assert!(files.contains(id), "no room file for {id}");
        }
    }
}
