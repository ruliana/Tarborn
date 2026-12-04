//! The hand-built rooms, read from their chunk files in
//! `assets/chunks/rooms/`. A file that is missing or broken falls back to
//! the copy built into the game, so the game always starts.

use std::path::PathBuf;

use bevy::log::warn;
use bevy::math::Vec2;
use tarborn_pcg::planner::Goal;
use tarborn_pcg::{Chunk, ChunkParams, Notice};
use tarborn_sim::Sim;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");

const BUILT_IN: [(&str, &str); 4] = [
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
    ("gym", include_str!("../assets/chunks/rooms/gym.ron")),
];

/// The stage files, built in so the browser (no disk) can read them.
const BUILT_IN_STAGE_FILES: [(&str, &str); 1] =
    [("desk-1", include_str!("../assets/stages/desk-1.stage.ron"))];

/// The built-in text of stage `id`.
pub fn built_in_stage(id: &str) -> Result<&'static str, String> {
    BUILT_IN_STAGE_FILES
        .iter()
        .find(|(name, _)| *name == id)
        .map(|(_, text)| *text)
        .ok_or_else(|| format!("no built-in stage {id}"))
}

/// The text of stage `id`: its file, or the built-in copy.
pub fn stage_file(id: &str) -> Result<String, String> {
    let path = PathBuf::from(DIR).join(format!("stages/{id}.stage.ron"));
    std::fs::read_to_string(&path).or_else(|e| {
        built_in_stage(id)
            .map(str::to_string)
            .map_err(|_| format!("{}: {e}", path.display()))
    })
}

/// The run's chunks, built in so the browser (no disk) can play them: the
/// hand-built slice and the chunks of the pilot stage `desk-1`
/// (`assets/stages/desk-1.stage.ron`).
const BUILT_IN_STAGES: [(&str, &str); 7] = [
    (
        "stages/level1",
        include_str!("../assets/chunks/stages/level1.ron"),
    ),
    (
        "library/desk-06",
        include_str!("../assets/chunks/library/desk-06.ron"),
    ),
    (
        "library/desk-07",
        include_str!("../assets/chunks/library/desk-07.ron"),
    ),
    (
        "library/desk-09",
        include_str!("../assets/chunks/library/desk-09.ron"),
    ),
    (
        "library/desk-01",
        include_str!("../assets/chunks/library/desk-01.ron"),
    ),
    (
        "library/desk-03",
        include_str!("../assets/chunks/library/desk-03.ron"),
    ),
    (
        "library/desk-08",
        include_str!("../assets/chunks/library/desk-08.ron"),
    ),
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
        Ok(chunk) => chunk.standalone(&params).sim(),
        Err(e) => {
            warn!("{e}; using the built-in {id} room");
            let (_, text) = BUILT_IN
                .iter()
                .find(|(name, _)| *name == id)
                .unwrap_or_else(|| panic!("no built-in room {id}"));
            Chunk::from_ron(text)
                .expect("built-in room files parse")
                .standalone(&params)
                .sim()
        }
    }
}

/// The way out of a stage, and the signs along the way to it.
#[derive(Clone, Debug)]
pub struct Exit {
    /// Reaching this ends the stage. A chunk with no exit socket has none.
    pub door: Option<ExitDoor>,
    /// The tutorial's signs, numbered in order along the stage.
    pub notices: Vec<(usize, Notice)>,
}

/// The way out of a stage.
#[derive(Clone, Copy, Debug)]
pub struct ExitDoor {
    /// Reaching this region, just inside the exit opening, ends the stage:
    /// the same goal the bots prove each chunk against.
    pub goal: Goal,
    /// Unit vector pointing out of the stage through the opening.
    pub outward: Vec2,
}

impl Exit {
    /// Whether the blob has reached the way out.
    pub fn reached(&self, sim: &Sim) -> bool {
        self.door.is_some_and(|d| d.goal.reached(sim))
    }
}

/// Any chunk file, `assets/chunks/<path>.ron`, played on its own: its
/// simulation with every opening walled off, and its exit if it has one.
/// Built-in stages stand in for missing files.
pub fn load_chunk(path: &str) -> Result<(Sim, Option<Exit>), String> {
    let params = params();
    let file = PathBuf::from(DIR).join(format!("chunks/{path}.ron"));
    let chunk = match Chunk::load(&file, &params) {
        Ok(chunk) => chunk,
        Err(e) => match BUILT_IN_STAGES.iter().find(|(id, _)| *id == path) {
            Some((_, text)) => Chunk::from_ron(text).map_err(|e| e.to_string())?,
            None => return Err(e.to_string()),
        },
    };
    let door = chunk
        .exit_socket()
        .zip(chunk.exit_goal(&params))
        .map(|(socket, goal)| ExitDoor {
            goal,
            outward: -socket.inward(),
        });
    let exit = door.map(|door| Exit {
        door: Some(door),
        notices: chunk
            .notices
            .iter()
            .enumerate()
            .map(|(i, n)| (i + 1, n.clone()))
            .collect(),
    });
    // A chunk on its own joins onto nothing, so its entrance is sealed. The
    // exit is sealed too, just past the exit region, so the blob can't
    // leave while the screen fades.
    Ok((chunk.standalone(&params).sim(), exit))
}

/// The ids of the hand-built debug rooms that have a chunk file.
pub fn room_files() -> Vec<String> {
    BUILT_IN.iter().map(|(id, _)| (*id).to_string()).collect()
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

    /// A hazard sends Tar back to where the chunk starts, so a fall onto
    /// spikes costs a few seconds, never the run.
    #[test]
    fn a_hazard_resets_tar_to_the_chunk_start() {
        use tarborn_sim::event::Event;
        use tarborn_sim::props::WorldEvent;
        let mut sim = load("surfaces");
        let start = sim.level.start;
        let zone = sim
            .level
            .hazards
            .first()
            .expect("the surfaces room has spikes");
        let (lo, hi) = zone.shape.bounds();
        let inside = (lo + hi) / 2.0;
        sim.blob = tarborn_sim::Blob::new(inside, sim.blob.params.clone());
        let events = sim.step(&tarborn_sim::Intent::default());
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::World(WorldEvent::Reset { .. }))),
            "{events:?}"
        );
        assert!((sim.blob.center() - start).length() < 0.5);
    }

    #[test]
    fn the_chunk_list_leaves_out_the_rooms() {
        let files = chunk_files();
        assert!(files.iter().all(|f| !f.starts_with("rooms/")), "{files:?}");
        for file in files {
            load_chunk(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
        }
        assert!(load_chunk("stages/nowhere").is_err());
    }

    #[test]
    fn every_chunk_of_every_stage_is_built_in_and_nothing_else_is() {
        let mut listed: Vec<String> = Vec::new();
        for (id, text) in BUILT_IN_STAGE_FILES {
            let stage = tarborn_pcg::stage::Stage::from_ron(text).expect("stage file parses");
            assert_eq!(stage.id, id);
            listed.extend(stage.chunks);
        }
        for path in &listed {
            assert!(
                BUILT_IN_STAGES.iter().any(|(id, _)| id == path),
                "{path} is in a stage but not built in"
            );
        }
        for (id, _) in BUILT_IN_STAGES
            .iter()
            .filter(|(id, _)| id.starts_with("library/"))
        {
            assert!(
                listed.iter().any(|p| p == id),
                "{id} is built in but no stage plays it"
            );
        }
        let run = crate::flow::RunParams::default();
        assert!(!run.stages.is_empty() && run.stages.iter().all(|s| !s.is_empty()));
    }

    #[test]
    fn the_run_stage_loads_with_an_exit_on_the_right() {
        let (sim, exit) = load_chunk("stages/level1").expect("the slice stage loads");
        let exit = exit.expect("the stage chunk has an exit");
        assert!(!sim.level.solids.is_empty());
        assert_eq!(exit.door.expect("a door").outward, Vec2::X);
        assert!(!exit.reached(&sim), "the blob starts away from the exit");
    }
}
