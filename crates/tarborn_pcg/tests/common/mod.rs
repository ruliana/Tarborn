//! Small chunks the bot tests play, built from text so each test says what
//! is in the way.
#![allow(dead_code)]

use tarborn_pcg::{Chunk, ChunkParams};

/// A hall 30 m long with the entry on the left and the exit on the right,
/// both at floor level, and `extra` features added (RON, comma-terminated).
/// The floor's top is at y = 1.
pub fn hall(extra: &str) -> Chunk {
    let text = format!(
        r#"(
    format: 2,
    id: "hall",
    bounds: ((0.0, -4.0), (30.0, 10.0)),
    features: [
        Rect((0.0, 9.0), (30.0, 10.0)),
        {extra}
    ],
    sockets: [
        (side: Left, at: 3.0, width: 3.0, kind: Walk, gate: Entry),
        (side: Right, at: 3.0, width: 3.0, kind: Walk, gate: Exit),
    ],
    spawn: Some((3.0, 2.0)),
)"#
    );
    let chunk = Chunk::from_ron(&text).expect("the hall parses");
    chunk
        .validate(&ChunkParams::default())
        .expect("the hall is valid");
    chunk
}

/// A flat hall: nothing in the way.
pub fn flat() -> Chunk {
    hall("Rect((0.0, 0.0), (30.0, 1.0)),")
}

/// A hall with a water pit `width` metres wide in the middle of the floor:
/// falling in sends Tar back to the start.
pub fn pit(width: f32) -> Chunk {
    let (a, b) = (15.0 - width / 2.0, 15.0 + width / 2.0);
    hall(&format!(
        "Rect((0.0, 0.0), ({a}, 1.0)),
         Rect(({b}, 0.0), (30.0, 1.0)),
         Rect(({a}, -4.0), ({b}, -3.0)),
         Water([({a}, -3.0), ({b}, -3.0), ({b}, 1.0), ({a}, 1.0)]),"
    ))
}

/// A hall with a wall from the floor to the ceiling in the middle: no way
/// through.
pub fn blocked() -> Chunk {
    hall(
        "Rect((0.0, 0.0), (30.0, 1.0)),
         Rect((14.5, 1.0), (15.5, 9.0)),",
    )
}

/// The three rooms the bots prove, by id.
pub const PROVING_ROOMS: [&str; 3] = ["training", "surfaces", "dressing"];

/// A proving room, loaded from the game's assets.
pub fn room(id: &str) -> Chunk {
    Chunk::load(
        &tarborn_pcg::chunk_dir("rooms").join(format!("{id}.ron")),
        &ChunkParams::default(),
    )
    .expect("the room loads")
}
