# Tarborn

A 2D parkour game about a tiny blob of tar going home: movement mastery in
the spirit of Mirror's Edge, read and adapt rather than memorise. Stages are
generated and proven playable by bots. The design lives in
[`docs/model.md`](docs/model.md) (the domain model and the rules every crate
follows).

## Stack

- **Rust** (stable, 1.97.1 or newer) and **Bevy 0.20**.
- The tar blob is a custom position-based soft body, not an engine physics
  body. It lives in its own crate with no Bevy dependency, so it is
  deterministic and unit tested headlessly.

```
crates/
  tarborn_sim/   Simulation core: blob solver, level collision, moves, fuel,
                 critters, hazards. Pure Rust + glam. All gameplay rules live here.
  tarborn_sfx/   Procedural sound synthesis (sfxr-style, layered). No engine.
  tarborn_music/ Generative music director.
  tarborn_pcg/   Level generation: chunk files, bots, metrics, grading, stages.
                 Depends only on tarborn_sim, never on Bevy.
  tarborn/       The Bevy game: input, fixed 120 Hz tick, rendering, sound.
```

## Running

```sh
cargo run -p tarborn                 # play
cargo run -p tarborn --features dev  # faster rebuilds (dynamic linking)
cargo test -p tarborn_sim            # physics and feel tests, runs in well under a second
```

On Linux you need the usual Bevy system packages first:

```sh
sudo apt install libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev pkg-config
```

## Playing in a browser

The game also builds to WebAssembly and runs in any recent browser, with
sound and music (click once so the browser allows audio):

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130   # match wasm-bindgen in Cargo.lock
npm install -g binaryen                            # wasm-opt, optional but 3x smaller
web/build.sh                                       # writes target/web-dist/
python3 -m http.server -d target/web-dist 8000     # then open http://localhost:8000
```

The web build has every tunable baked in: the RON files are read at build
time, and hot reload is desktop only. The `Web build` workflow builds it on
every push to main (download it from the run's artifacts) and publishes it to
GitHub Pages once Pages is turned on for the repo.

## Camera tuning

The camera (look-ahead, zoom out at speed, zoom in while shrunk, screen
shake on impacts) is tuned in [`camera.ron`](crates/tarborn/assets/camera.ron).
The game reloads it while running: edit, save, and the change shows within
half a second. A typo keeps the last good tuning and logs the error. Set
`TARBORN_CAMERA=path/to/other.ron` to try an alternate tuning.

## Level dressing

The filled looks dress the level from its shape alone, so any room gets
dressed without hand placement. The game reads the solids (a raster, a
distance field, and the outline labelled as floor, slope, wall, ceiling,
concave or convex arc, and outer or inner corners), then lays pieces on
it: a body shader that colors solids by depth (trim band, seam, panels),
strips along each kind of edge, corner pieces, a WFC fill deep inside,
hanging parts that sway, and a parallax skyline.

Which pieces, and every number about them, is a dressing set: one RON file
per stage in [`crates/tarborn/assets/dressing/`](crates/tarborn/assets/dressing/)
(`industrial.ron`, `forest.ron`). The toggle menu (0) cycles sets, and edits to a set file
show within half a second. How the shape is read is under `dressing` in
[`visuals.ron`](crates/tarborn/assets/visuals.ron). The **dressing room**
(T cycles rooms) has a ramp, rounded corners, an arch and a dome to see
every piece on.

## Controls

Two buttons, plus the stick:

| Action  | Keyboard               | Gamepad                         |
|---------|------------------------|---------------------------------|
| Move/aim| A / D / W / S, arrows  | Left stick, D-pad               |
| Expand  | Space or J (press)     | South (A / Cross)               |
| Shrink  | K or Left Shift (hold) | Either trigger, or West (X / Square) |
| Restart | R                      |                                 |
| Switch room | T                  |                                 |
| Toggle menu | 0 opens and closes it, 1 to 9 pick a toggle |   |

Two verbs: **Shrink** makes Tar small, **Expand** springs it back and is
every jump. What a press does depends on what Tar is doing and when: timing
an expand against the floor, or a kick against a wall, climbs a skill ladder
(`assets/skill_ladders.ron`); moves chain, and a chain fills **fuel**, shown
as the flame. The full list of moves, rungs and rules is in
[`docs/model.md`](docs/model.md) and the parameter files in
[`crates/tarborn/assets/`](crates/tarborn/assets/): `moves.ron`, `cling.ron`,
`fuel.ron`, `materials.ron`, `sim.ron`, `roles/*.ron`. All of them are re-read
while the game runs (roles excepted).

**The toggle menu.** 0 opens a see-through panel on the right that lists
the toggles, numbered. A toggle's number flips or cycles it, and 0 closes
the panel. The game keeps running while it is open. It stays shut on the
start screen, where digits type the seed. Its order and look are in
`assets/toggles.ron`. To add a toggle, call `app.add_toggle(id, name)` in a
plugin, then in a system check `toggles.pressed(id)` and report the setting
with `toggles.show(id, value)` (see `src/toggles.rs`).

### The run

The game opens on the **start menu**. Every screen that waits for you is a
menu: Up and Down move the cursor, Expand or Enter picks, and the mouse can
point and click. Start run begins a run: a short loading screen, then the
stages one after another. A stage is a stage file
(`assets/stages/<id>.stage.ron`, named in `assets/run.ron`) that lists its
chunks. Each chunk is walled in except for its exit socket, drawn as a gold
frame with arrows. Reach it and the chunk fades out and the next one loads.
Clearing the last stage shows the **run-over** screen (seed, time, stages
cleared, best chain, grade) with Run again and Quit to title. The grade comes
from the same flow measures and table (`assets/grades.ron`) the
generator's bots are held to.

On the start menu, the seed line takes Left and Right to step the seed,
typed digits (Backspace erases), or Expand for a random one. The menu also
opens the debug rooms listed in `run.ron`, and **Play a chunk** lists every
chunk file under [`assets/chunks/`](crates/tarborn/assets/chunks/) except the
rooms, read fresh each time. **Esc** (or the pad's Start) pauses.

### Chunks and generation

A chunk is one RON file: solids, surfaces, props, enemy slots (each names a
role in `assets/roles/`), an entry and an exit socket. The chunk rules are in
[`assets/pcg/chunk.ron`](crates/tarborn/assets/pcg/chunk.ron) (the exit depth
and the seal thickness live there). The in-game editor (start menu) edits
chunks with clicks.

```sh
cargo run --release -p tarborn_pcg --bin chunkgen   # generate and prove chunks
cargo run --release -p tarborn_pcg --bin stage      # assemble a stage file
```

Bots prove every chunk can be finished, and measure it (`tarborn_pcg::bots`,
`metrics`, `flow`): the library index (`assets/pcg/library.ron`) is derived
data, and a test fails when it no longer matches the physics: regenerate it
after changing a move or the blob.

## Sound

There are no recorded sounds. Every effect is synthesized at startup from
numbers in [`crates/tarborn/assets/sfx.ron`](crates/tarborn/assets/sfx.ron),
and the game reloads that file within half a second of saving it, so sounds
can be tuned while playing. A mistake in the file is logged and the previous
sounds stay. Set `TARBORN_SFX=/path/to/file.ron` to play from another file.

The synth follows [sfxr](https://www.drpetter.se/project_sfxr.html) and its
descendants ([jsfxr](https://sfxr.me/), bfxr, ChipTone): each voice is a
waveform (sine, triangle, square, saw or noise) with a pitch glide, an
envelope with punch, vibrato, an arpeggio step, and swept resonant low- and
high-pass filters. Unlike sfxr, a sound is several **layers** mixed together,
each with its own delay. That is how impacts are built: a bright transient
click, a pitched body thump that drops in pitch, and a filtered noise tail.

Each sound also says how it varies per play: random pitch and volume
spread, how intensity (hit damage, fall speed, charge) maps to volume and
pitch, a cooldown and a voice limit. The `cues` section tunes when sounds
fire, such as how far critters can be heard.

- **Every event is a moment with a row** in the `moments` map of `sfx.ron`,
  keyed by `Event::name()` (`Move.WallKick`, `Critter.KnockedOut`,
  `World.Ignited`): a sound, or `sound: ""` for an explicit silence. A test
  checks that every event the simulation can announce has a row and that
  every sound in the file is played by something.
- **The ladder is audible.** A move's rung (0 a miss, 1 the best its ladder
  has) is its charge, so a better timed bounce or kick sounds louder and
  higher.
- **The chain is audible.** Each event `fuel.ron` lists as a link plays
  `chain_sound`, climbing an octave as the chain fills.
- Critter sounds (`heard_at`) get quieter with distance from the blob.
- Landing is the `Motion.Landed` event, so its sound is a row like any other.

To listen outside the game, render every sound to WAV files:

```sh
cargo run -p tarborn_sfx --example render -- crates/tarborn/assets/sfx.ron sfx_out/
```

## Look

The default look, Pitch, draws filled shapes: a glossy black tar blob on a
pale industrial level, with girders inside the walls generated by wave
function collapse. The toggle menu's Look (0, then its number) cycles through the original line drawing, Pitch, and
Pitch dithered down to four colors. Every visual number lives in
`crates/tarborn/assets/visuals.ron`, which the running game re-reads when it changes.
