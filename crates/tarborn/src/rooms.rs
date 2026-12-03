//! The hand-built rooms, read from their chunk files in
//! `assets/chunks/rooms/`. A file that is missing or broken falls back to
//! the copy built into the game, so the game always starts.

use std::path::PathBuf;

use bevy::log::warn;
use bevy::math::Vec2;
use tarborn_pcg::{Chunk, ChunkParams, Notice};
use tarborn_sim::Sim;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");

const BUILT_IN: [(&str, &str); 3] = [
    (
        "training",
        include_str!("../assets/chunks/rooms/training.ron"),
    ),
    (
        "dressing",
        include_str!("../assets/chunks/rooms/dressing.ron"),
    ),
    (
        "surfaces",
        include_str!("../assets/chunks/rooms/surfaces.ron"),
    ),
];

/// The run's stages, built in so the browser (no disk) can play them.
const BUILT_IN_STAGES: [(&str, &str); 1] = [(
    "stages/level1",
    include_str!("../assets/chunks/stages/level1.ron"),
)];

/// The chunk rules, from `assets/pcg/chunk.ron` or the built-in copy.
pub fn chunk_params() -> ChunkParams {
    params()
}

fn params() -> ChunkParams {
    let path = PathBuf::from(DIR).join("pcg/chunk.ron");
    ChunkParams::load(&path).unwrap_or_else(|e| {
        warn!(
            "{}: {e}; using the built-in chunk parameters",
            path.display()
        );
        ChunkParams::default()
    })
}

/// A fresh simulation of the room `id`.
pub fn load(id: &str) -> Sim {
    let params = params();
    let path = PathBuf::from(DIR).join(format!("chunks/rooms/{id}.ron"));
    match Chunk::load(&path, &params) {
        Ok(chunk) => chunk.sim(),
        Err(e) => {
            warn!("{e}; using the built-in {id} room");
            let (_, text) = BUILT_IN
                .iter()
                .find(|(name, _)| *name == id)
                .unwrap_or_else(|| panic!("no built-in room {id}"));
            Chunk::from_ron(text)
                .expect("built-in room files parse")
                .sim()
        }
    }
}

/// The ways out of a stage, and the signs along the ways to them.
#[derive(Clone, Debug)]
pub struct Exit {
    /// Reaching any of these ends the stage: the far exit first, then the
    /// near one the short fighting way leads to, when there is one.
    pub doors: Vec<ExitDoor>,
    /// The tutorial's signs, numbered in order along the stage.
    pub notices: Vec<(usize, Notice)>,
}

/// Where a stage ends: the blob's centre inside the box, touching something
/// if `contact`, and moving no faster than `max_speed`. W8 reworks stages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    /// The middle of the goal region.
    pub at: Vec2,
    /// Half its size.
    pub half: Vec2,
    /// The blob must be touching something, so flying past doesn't count.
    pub contact: bool,
    /// ...and moving no faster than this.
    pub max_speed: f32,
}

impl Goal {
    pub fn reached(&self, sim: &Sim) -> bool {
        let d = ((sim.blob.center() - self.at).abs() - self.half).max(Vec2::ZERO);
        d.length() == 0.0
            && (!self.contact || sim.blob.touching_count() > 0)
            && sim.blob.velocity().length() <= self.max_speed
    }
}

/// One way out of a stage.
#[derive(Clone, Copy, Debug)]
pub struct ExitDoor {
    /// Reaching this region, just inside the exit opening, ends the stage.
    pub goal: Goal,
    /// Unit vector pointing out of the stage through the opening.
    pub outward: Vec2,
}

impl Exit {
    /// Whether the blob has reached any way out.
    pub fn reached(&self, sim: &Sim) -> bool {
        self.doors.iter().any(|d| d.goal.reached(sim))
    }
}

/// A run stage: `assets/chunks/stages/<id>.ron` played as a single chunk
/// with every opening walled off and its exit inside the last socket.
// W8: stages come back as linear lists of chunks (W10 generates them).
pub fn load_stage(id: &str, _seed: u64, exit_depth: f32, seal: f32) -> Result<(Sim, Exit), String> {
    let (sim, exit) = load_chunk(&format!("stages/{id}"), exit_depth, seal)?;
    let exit = exit.ok_or_else(|| format!("stage {id} has no exit socket"))?;
    Ok((sim, exit))
}

/// The tutorial is gone: the gym (W11) replaces it.
// W8: remove with the tutorial screen.
pub fn load_tutorial(_exit_depth: f32, _seal: f32) -> Result<(Sim, Exit), String> {
    Err("the tutorial is replaced by the gym".to_string())
}

/// Any chunk file, `assets/chunks/<path>.ron`, played on its own: its
/// simulation with every opening walled off, and its exit (inside the last
/// socket) if it has sockets. Built-in stages stand in for missing files.
pub fn load_chunk(path: &str, exit_depth: f32, seal: f32) -> Result<(Sim, Option<Exit>), String> {
    let params = params();
    let file = PathBuf::from(DIR).join(format!("chunks/{path}.ron"));
    let chunk = match Chunk::load(&file, &params) {
        Ok(chunk) => chunk,
        Err(e) => match BUILT_IN_STAGES.iter().find(|(id, _)| *id == path) {
            Some((_, text)) => Chunk::from_ron(text).map_err(|e| e.to_string())?,
            None => return Err(e.to_string()),
        },
    };
    let exit = chunk.sockets.last().map(|socket| {
        let (at, half) = socket.region(chunk.bounds, exit_depth);
        Exit {
            doors: vec![ExitDoor {
                goal: Goal {
                    at,
                    half,
                    contact: false,
                    max_speed: f32::INFINITY,
                },
                outward: -socket.inward(),
            }],
            notices: chunk
                .notices
                .iter()
                .enumerate()
                .map(|(i, n)| (i + 1, n.clone()))
                .collect(),
        }
    });
    // A chunk on its own joins onto nothing, so its entrance is sealed. The
    // exit is sealed too, just past the exit region, so the blob can't
    // leave while the screen fades.
    Ok((chunk.sealed(seal).sim(), exit))
}

/// The size of one screen of chunk.
pub fn screen_size() -> Vec2 {
    tarborn_sim::SimParams::built_in().world.default_view * 2.0
}

/// The chunk file `path` (as the chunk list names it), for the editor to
/// change.
pub fn chunk_for_editing(path: &str) -> Result<Chunk, String> {
    let file = PathBuf::from(DIR).join(format!("chunks/{path}.ron"));
    Chunk::load(&file, &params()).map_err(|e| e.to_string())
}

/// The folder the editor saves into: `assets/chunks/user/`.
pub const USER_SET: &str = "user";

/// The first id `user-NNN` that no chunk file has.
pub fn next_user_id() -> String {
    let taken = chunk_files();
    (1..)
        .map(|n| format!("user-{n:03}"))
        .find(|id| !taken.contains(&format!("{USER_SET}/{id}")))
        .expect("an unused id")
}

/// Everything the editor can open: every chunk file.
pub fn editable_files() -> Vec<String> {
    chunk_files()
}

/// A file from [`editable_files`], as a chunk.
pub fn load_for_editing(path: &str) -> Result<Chunk, String> {
    chunk_for_editing(path)
}

/// Writes an edited chunk back over the file it came from, or to a new file
/// in the user's folder. Fails where there is no disk to write to (the
/// browser).
pub fn save_edited(path: &str, chunk: &Chunk) -> Result<(), String> {
    let file = PathBuf::from(DIR).join(format!("chunks/{path}.ron"));
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(file, chunk.to_ron()).map_err(|e| e.to_string())
}

/// Every chunk file that can be played on its own: `assets/chunks/<set>/
/// <id>.ron` for every set but the hand-built rooms, as `<set>/<id>`,
/// sorted. Sets nested deeper are listed too.
pub fn chunk_files() -> Vec<String> {
    let root = PathBuf::from(DIR).join("chunks");
    let mut found = Vec::new();
    let mut dirs = vec![root.clone()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.flatten().map(|e| e.path()) {
            if path.is_dir() {
                if path != root.join("rooms") {
                    dirs.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "ron")
                && let Ok(rel) = path.with_extension("").strip_prefix(&root)
            {
                found.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_the_editor_can_open_loads_and_is_a_valid_chunk() {
        let params = ChunkParams::default();
        let files = editable_files();
        for file in files {
            let chunk = load_for_editing(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
            chunk
                .validate(&params)
                .unwrap_or_else(|e| panic!("{file}: {e:?}"));
        }
    }

    #[test]
    fn every_built_in_room_parses_and_validates() {
        let params = ChunkParams::default();
        for (id, text) in BUILT_IN {
            let chunk = Chunk::from_ron(text).unwrap_or_else(|e| panic!("{id}: {e}"));
            chunk
                .validate(&params)
                .unwrap_or_else(|e| panic!("{id}: {e}"));
        }
    }

    #[test]
    fn the_chunk_list_leaves_out_the_rooms() {
        let files = chunk_files();
        assert!(files.iter().all(|f| !f.starts_with("rooms/")), "{files:?}");
        for file in files {
            load_chunk(&file, 1.0, 1.0).unwrap_or_else(|e| panic!("{file}: {e}"));
        }
        assert!(load_chunk("stages/nowhere", 1.0, 1.0).is_err());
    }

    #[test]
    fn the_run_stage_loads_with_an_exit_on_the_right() {
        let (sim, exit) = load_stage("level1", 1, 1.0, 1.0).expect("the slice stage loads");
        assert!(!sim.level.solids.is_empty());
        assert_eq!(exit.doors.len(), 1);
        assert_eq!(exit.doors[0].outward, Vec2::X);
        assert!(!exit.reached(&sim), "the blob starts away from the exit");
    }
}
