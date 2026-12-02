//! The hand-built rooms, read from their chunk files in
//! `assets/chunks/rooms/`. A file that is missing or broken falls back to
//! the copy built into the game, so the game always starts.

use std::path::PathBuf;

use bevy::log::{info, warn};
use bevy::math::Vec2;
use tarborn_pcg::library::Library;
use tarborn_pcg::{
    Assembler, Chunk, ChunkParams, Goal, Notice, Piece, RealiseParams, Sign, StageParams, Tutorial,
};
use tarborn_sim::Sim;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");

const BUILT_IN: [(&str, &str); 4] = [
    (
        "training",
        include_str!("../assets/chunks/rooms/training.ron"),
    ),
    ("arena", include_str!("../assets/chunks/rooms/arena.ron")),
    (
        "dressing",
        include_str!("../assets/chunks/rooms/dressing.ron"),
    ),
    (
        "surfaces",
        include_str!("../assets/chunks/rooms/surfaces.ron"),
    ),
];

const BUILT_IN_STAGES: [(&str, &str); 2] = [
    ("intro", include_str!("../assets/chunks/stages/intro.ron")),
    ("climb", include_str!("../assets/chunks/stages/climb.ron")),
];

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
    /// Signs where fighting through is the quick way (assembled stages).
    pub signs: Vec<Sign>,
    /// The tutorial's signs, numbered in order along the stage.
    pub notices: Vec<(usize, Notice)>,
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

mod baked {
    include!(concat!(env!("OUT_DIR"), "/baked.rs"));
}

/// A run stage: its simulation and its exit. A stage file
/// (`assets/stages/<id>.ron`) is assembled from the generated chunk library,
/// fresh for `seed`; otherwise `assets/chunks/stages/<id>.ron` is played as
/// a single chunk with every opening walled off and its exit inside the
/// last socket.
pub fn load_stage(id: &str, seed: u64, exit_depth: f32, seal: f32) -> Result<(Sim, Exit), String> {
    if let Some(stage) = stage_params(id) {
        return assemble(&stage?, seed);
    }
    let (sim, exit) = load_chunk(&format!("stages/{id}"), exit_depth, seal)?;
    let exit = exit.ok_or_else(|| format!("stage {id} has no exit socket"))?;
    Ok((sim, exit))
}

/// The stage file `id`, from disk or baked into the game; `None` if there
/// is no such stage file.
fn stage_params(id: &str) -> Option<Result<StageParams, String>> {
    let path = PathBuf::from(DIR).join(format!("stages/{id}.ron"));
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            Some(StageParams::from_ron(&text).map_err(|e| format!("{}: {e}", path.display())))
        }
        Err(_) => baked::STAGES
            .iter()
            .find(|(name, _)| *name == id)
            .map(|(_, text)| StageParams::from_ron(text).map_err(|e| e.to_string())),
    }
}

/// The generated chunk library, from disk or baked into the game.
pub fn library() -> Result<Vec<Chunk>, String> {
    let params = params();
    let dir = PathBuf::from(DIR);
    let disk = Library::load(&dir.join("pcg/library.ron"))
        .and_then(|index| index.load_chunks(&dir.join("chunks/library"), &params));
    match disk {
        Ok(chunks) if !chunks.is_empty() => Ok(chunks),
        other => {
            if let Err(e) = other {
                warn!("{e}; using the library built into the game");
            }
            let index = baked::LIBRARY_INDEX.ok_or("no chunk library has been generated")?;
            let index = Library::from_ron(index).map_err(|e| e.to_string())?;
            index
                .chunks
                .iter()
                .map(|entry| {
                    let (_, text) = baked::LIBRARY
                        .iter()
                        .find(|(name, _)| *name == entry.id)
                        .ok_or_else(|| format!("library chunk {} isn't built in", entry.id))?;
                    Chunk::from_ron(text).map_err(|e| e.to_string())
                })
                .collect()
        }
    }
}

/// A role library (`connectors`, `forks`): chunks the mission builder places
/// besides the main library, from disk or baked into the game.
fn set(name: &str) -> Result<Vec<Chunk>, String> {
    let params = params();
    let dir = PathBuf::from(DIR);
    let disk = Library::load(&dir.join(format!("pcg/{name}.ron")))
        .and_then(|index| index.load_chunks(&dir.join(format!("chunks/{name}")), &params));
    if let Ok(chunks) = disk {
        return Ok(chunks);
    }
    let (_, text) = baked::SET_INDEXES
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or_else(|| format!("no {name} library has been generated"))?;
    let index = Library::from_ron(text).map_err(|e| e.to_string())?;
    index
        .chunks
        .iter()
        .map(|entry| {
            let (_, text) = baked::LIBRARY
                .iter()
                .find(|(n, _)| *n == entry.id)
                .ok_or_else(|| format!("{name} chunk {} isn't built in", entry.id))?;
            Chunk::from_ron(text).map_err(|e| e.to_string())
        })
        .collect()
}

/// Assembles a stage from the library (and, for the mission builder, the
/// connectors and forks).
fn assemble(stage: &StageParams, seed: u64) -> Result<(Sim, Exit), String> {
    let mut chunks = library()?;
    if stage.builder == tarborn_pcg::assemble::Builder::Mission {
        chunks.extend(set("connectors")?);
        chunks.extend(set("forks")?);
    }
    let realise =
        RealiseParams::load(&PathBuf::from(DIR).join("pcg/realise.ron")).unwrap_or_default();
    let assembler = Assembler {
        library: &chunks,
        stage,
        realise: &realise,
    };
    let built = assembler.build(seed).ok_or_else(|| {
        format!(
            "stage {} couldn't be assembled from seed {seed}",
            stage.name
        )
    })?;
    let r = &built.report;
    info!(
        "stage {} from seed {}: {} chunks, {} ways through, {} loops, easiest band {}{}",
        stage.name,
        r.built_from,
        r.chunks,
        r.paths,
        r.loops,
        r.easy_band,
        if r.broken.is_empty() {
            String::new()
        } else {
            format!("; breaks {:?}", r.broken)
        }
    );
    let exit = Exit {
        doors: built
            .exits
            .iter()
            .map(|e| ExitDoor {
                goal: Goal {
                    at: e.region.0,
                    half: e.region.1,
                    contact: false,
                    max_speed: f32::INFINITY,
                },
                outward: e.outward,
            })
            .collect(),
        signs: built.signs.clone(),
        notices: Vec::new(),
    };
    Ok((built.chunk.sim(), exit))
}

/// The hand-made tutorial stage, joined from the pieces in `assets/tutorial/`
/// (on disk when they're there, else baked into the game): its simulation
/// with the way in walled off, and its exit and signs.
pub fn load_tutorial(exit_depth: f32, seal: f32) -> Result<(Sim, Exit), String> {
    let params = params();
    let dir = PathBuf::from(DIR).join("tutorial");
    let tutorial = Tutorial::load(&dir, &params).or_else(|e| {
        warn!("{e}; using the tutorial built into the game");
        let list = baked::TUTORIAL
            .iter()
            .find(|(name, _)| *name == "tutorial")
            .map(|(_, text)| *text)
            .ok_or_else(|| e.to_string())?;
        Tutorial::from_texts(
            list,
            |name| {
                baked::TUTORIAL
                    .iter()
                    .find(|(piece, _)| *piece == name)
                    .map(|(_, text)| (*text).to_string())
            },
            &params,
        )
        .map_err(|e| e.to_string())
    })?;
    let chunk = &tutorial.chunk;
    // Its last socket is the way out; the first, the way in, is sealed.
    let socket = chunk.sockets.last().ok_or("the tutorial has no way out")?;
    let (at, half) = socket.region(chunk.bounds, exit_depth);
    let exit = Exit {
        doors: vec![ExitDoor {
            goal: Goal {
                at,
                half,
                contact: false,
                max_speed: f32::INFINITY,
            },
            outward: -socket.inward(),
        }],
        signs: Vec::new(),
        notices: tutorial.notices.clone(),
    };
    Ok((chunk.sealed(seal).sim(), exit))
}

/// Any chunk file, `assets/chunks/<path>.ron`, played on its own: its
/// simulation with every opening walled off, and its exit (inside the last
/// socket) if it has sockets. Built-in stages stand in for missing files.
pub fn load_chunk(path: &str, exit_depth: f32, seal: f32) -> Result<(Sim, Option<Exit>), String> {
    let params = params();
    let file = PathBuf::from(DIR).join(format!("chunks/{path}.ron"));
    let chunk = match Chunk::load(&file, &params) {
        Ok(chunk) => chunk,
        Err(e) => {
            let text = path
                .strip_prefix("stages/")
                .and_then(|id| BUILT_IN_STAGES.iter().find(|(name, _)| *name == id))
                .map(|(_, text)| *text)
                .ok_or_else(|| e.to_string())?;
            warn!("{e}; using the built-in {path}");
            Chunk::from_ron(text).map_err(|e| e.to_string())?
        }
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
            signs: Vec::new(),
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

/// The size of one screen of chunk, from the realiser's parameters.
pub fn screen_size() -> Vec2 {
    RealiseParams::load(&PathBuf::from(DIR).join("pcg/realise.ron"))
        .unwrap_or_default()
        .module
}

/// The chunk file `path` (as the chunk list names it), for the editor to
/// change. Built-in stages stand in for missing files, as when playing.
pub fn chunk_for_editing(path: &str) -> Result<Chunk, String> {
    let file = PathBuf::from(DIR).join(format!("chunks/{path}.ron"));
    Chunk::load(&file, &params()).or_else(|e| {
        path.strip_prefix("stages/")
            .and_then(|id| BUILT_IN_STAGES.iter().find(|(name, _)| *name == id))
            .map(|(_, text)| Chunk::from_ron(text).map_err(|e| e.to_string()))
            .unwrap_or_else(|| Err(e.to_string()))
    })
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

/// The tutorial's lessons are opened in the editor as `tutorial/<name>`.
pub const TUTORIAL_SET: &str = "tutorial";

fn tutorial_file(name: &str) -> PathBuf {
    PathBuf::from(DIR)
        .join("tutorial")
        .join(format!("{name}.ron"))
}

/// Everything the editor can open: every chunk file, then the tutorial's
/// lessons in order.
pub fn editable_files() -> Vec<String> {
    let mut files = chunk_files();
    let list = std::fs::read_to_string(PathBuf::from(DIR).join("tutorial/tutorial.ron"))
        .ok()
        .and_then(|text| tarborn_pcg::tutorial::TutorialParams::from_ron(&text).ok());
    files.extend(
        list.into_iter()
            .flat_map(|l| l.pieces)
            .map(|name| format!("{TUTORIAL_SET}/{name}")),
    );
    files
}

/// A file from [`editable_files`], as a chunk.
pub fn load_for_editing(path: &str) -> Result<Chunk, String> {
    match path.strip_prefix(&format!("{TUTORIAL_SET}/")) {
        Some(name) => {
            let text = std::fs::read_to_string(tutorial_file(name)).map_err(|e| e.to_string())?;
            Ok(Piece::from_ron(&text)
                .map_err(|e| e.to_string())?
                .to_chunk(&params()))
        }
        None => chunk_for_editing(path),
    }
}

/// Writes an edited chunk back over the file it came from, or to a new file
/// in the user's folder. A tutorial lesson keeps its skills and settings.
/// Fails where there is no disk to write to (the browser).
pub fn save_edited(path: &str, chunk: &Chunk) -> Result<(), String> {
    if let Some(name) = path.strip_prefix(&format!("{TUTORIAL_SET}/")) {
        let file = tutorial_file(name);
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let piece = Piece::from_ron(&text).map_err(|e| e.to_string())?;
        return std::fs::write(file, piece.with_chunk(chunk).to_ron()).map_err(|e| e.to_string());
    }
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
        assert!(
            files.iter().any(|f| f.starts_with("tutorial/")),
            "{files:?}"
        );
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
        for (id, text) in BUILT_IN.into_iter().chain(BUILT_IN_STAGES) {
            let chunk = Chunk::from_ron(text).unwrap_or_else(|e| panic!("{id}: {e}"));
            chunk
                .validate(&params)
                .unwrap_or_else(|e| panic!("{id}: {e}"));
        }
    }

    #[test]
    fn every_stage_is_walled_in_and_exits_on_the_right() {
        for (id, text) in BUILT_IN_STAGES {
            let chunk = Chunk::from_ron(text).unwrap();
            let (sim, exit) = load_stage(id, 1, 1.0, 1.0).unwrap();
            assert_eq!(
                sim.level.solids.len(),
                chunk.solids.len() + chunk.sockets.len(),
                "{id}: one plug per opening"
            );
            assert_eq!(exit.doors.len(), 1, "{id}");
            assert_eq!(exit.doors[0].outward, Vec2::X, "{id}");
        }
    }

    #[test]
    fn the_chunk_list_has_the_stages_but_not_the_rooms() {
        let files = chunk_files();
        assert!(files.contains(&"stages/intro".to_string()), "{files:?}");
        assert!(files.contains(&"stages/climb".to_string()), "{files:?}");
        assert!(files.iter().all(|f| !f.starts_with("rooms/")), "{files:?}");
        for file in files {
            load_chunk(&file, 1.0, 1.0).unwrap_or_else(|e| panic!("{file}: {e}"));
        }
        assert!(load_chunk("stages/nowhere", 1.0, 1.0).is_err());
    }
}
