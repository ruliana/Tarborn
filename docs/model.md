# Tarborn domain model

The contract the rebuild codes from. Names below are the names in code (`tarborn_sim`). A feature that needs a special case outside the module that owns its concept means the model is wrong: fix the model.

Source of truth for the design is the vision doc; the plan this implements is the "Tarborn parkour rebuild plan". After W0 this file is frozen: changes are additive and go through the W0 owner.

## Principles

1. **The simulation names what happened.** It emits `Event::Move`, `Event::Hit` and so on. Fuel, chain, sound, music, camera and bots read events; nobody re-infers a move from physics.
2. **One closed vocabulary.** `MoveKind` is the whole list of moves. Each move's numbers live in `moves.ron`; its code lives in one module under `moves/`.
3. **Velocity enters in two places only.** `Launch` (every move) and `Steer` (stick-driven rolling, capped). The roll cap, the fuel bonus and the skill ladder gain are each applied once, there.
4. **Skill is timing mapped to a rung.** A `SkillLadder` turns a timing offset into a `Rung`. Ladders are data (`skill_ladders.ron`); the code is one function.
5. **Behaviour and condition are separate.** What a critter is doing is not whether it is awake. Tar and critters have no health.
6. **Roles are data.** A critter is a `Role` from `roles/*.ron`, not a Rust enum arm.
7. **Every number is data.** Every params struct is plain serde; `no_magic_numbers` scans all simulation code (nested modules included).
8. **Levels are tagged data.** A chunk carries props, critters and situation tags; a stage is a plain list of chunks.
9. **Deterministic.** Fixed 120 Hz step, no wall clock, seeded randomness, one `Sim::step` pipeline.

## Pipeline

`Sim::step(&Intent) -> Vec<Event>` runs `Stage::ORDER`:

`Input → Form → Moves → Blob → Hits → Critters → World → Chain → Fuel`

`sim.rs` is the only place that defines this order. A stage is a function in its owner's module. With `Sim::tracing` on, `Sim::trace` records the stages the last tick ran.

## Types (tarborn_sim)

| Concept | Code | Notes |
|---|---|---|
| Input | `Intent { stick, shrink, expand }`, `Button { held, pressed, released }` | Two verbs. Tapes record this. |
| Body form | `Form { Normal, Shrinking, Shrunk, Expanding }` | The only thing that changes Tar's size. |
| Motion | `Motion { Airborne, Rolling, Stopped, Clinging }` | Set once per tick (W1's classifier). Fuel, camera, music read it. |
| Move | `MoveKind`, `MoveEvent { kind, rung, launch }` | `Event::Move` is emitted when one happens. |
| Skill ladder | `SkillLadder { rungs }`, `Rung { index, of }`, `SkillLadderSet { landing, wall }` | Rung 0 is a miss (gain 1.0: never worse than no input). The tightest window is the best rung (`index == rungs.len()`). Early and late count the same. |
| Launch | `Launch { velocity, kind, rung }`, `resolve_launch(base, ladder, FuelBonus)` | Ladder gain first, then `FuelBonus.jump`. |
| Hold | `Hold { velocity, friction_scale }`, `MoveState.held` | A held move (cling, lunge) says here how it carries Tar. Set once per tick by `moves::tick`, the only place that applies it. While `held` is set gravity is off and the stick does not steer. `sim.rs` reads `held`, never the individual moves. |
| Cling | `Cling { normal, material, elapsed, deform, phase }`, `ClingParams` | Replaces sticking. Behaviour is W1's. |
| Chain | `Chain { trail: VecDeque<(Tick, EventName)> }` | A fold over the event stream, not a second vocabulary. Links and worth in `fuel.ron`. W2's. |
| Fuel | `Fuel { level }`, `FuelParams`, `FuelBonus { hang, jump }`, `FuelEvent::Full` | One meter, shown as the flame. `FuelParams::bonus(0)` is exactly `FuelBonus::NONE`. Never changes body size. W2's. |
| Events | `Event { Move, Hit, Critter, World, Fuel }` | One nested enum per workstream, in its own module. An event lives one tick. |
| Event name | `Event::name() -> EventName` | `Category.Name`: `Move.TimedBounce`, `Critter.KnockedOut`, `World.Ignited`, `Fuel.Full`. A move is named by its kind. The one key for `fuel.ron`, `sfx.ron`, `camera.ron`, `music.ron`. |
| Hit | `HitEvent` (W3 grows it to `Hit`, `HitRule`) | One rule decides every hit. |
| Critter | `CritterEvent { KnockedOut, GotUp, Died }` | W3. One walking dummy first. |
| World | `WorldEvent { Ignited, BurnedOut, Reset }`, `Hazard { Spikes, Water }`, `HazardZone` | W4. `World.Reset` is a hazard sending Tar to the chunk start. |
| Material | `Material { flammable, burn_time, fuel_gain, cling_gain }`, `MaterialSet` | W4. From `materials.ron`: unknown keys are refused. Surface kinds name a material too (`MaterialSet::surface(kind)`), so `cling_gain` is one number for props and ground. Oil is 0, a plain wall 1. |
| Prop | `Prop { id, shape, material, burn }`, `Burn { Unlit, Burning { left }, Ash }` | W4. Passable; Tar's contact moves it Unlit, Burning, Ash, once. Ash is inert. Only Tar ignites. |

Planned by later workstreams, named here so nothing collides: `Role`, `Enemy { role, behaviour, condition }`, `Condition { Awake, Out, Dead }`, `Chunk`, `Stage`, `FlowReport`, `Bot`.

`Params` carries every file the sim reads, materials and roles included. The sim reads no global table: it reads `sim.params`, so hot reload and the gym reach all of it. (`MaterialSet::built_in()` and `RoleBook::built_in()` are only loaders for the shipped files.)

## Parameter files (`crates/tarborn/assets/`)

`moves.ron`, `skill_ladders.ron`, `cling.ron`, `fuel.ron` (W0 skeletons; owners grow them), `materials.ron` (W4), `sim.ron` (blob and world). Each is read through a `built_in()` loader and hot-reloaded by the game.

## Chunk format v2

Frozen by W4. A chunk is one RON file under `assets/chunks/<set>/`. Format 1 files are deleted, not migrated: a file without `format: 2` fails to parse.

| Field | Meaning |
|---|---|
| `format` | Required, `2` (`CHUNK_FORMAT`). |
| `id`, `meta`, `bounds` | As before. Bounds sit on the 0.5 m grid. |
| `features` | The authored geometry. `Water([points])` is a convex pool; spikes are `Surface(property: Spikes)`. Solids, spike slabs, `water` and coats are compiled from it and not saved. |
| `solids`, `hazards`, `water`, `coats` | Compiled output (or the source, for chunks without features). `hazards` are spikes; `water` is water. Both become `HazardZone`s in the level. |
| `props` | `[(shape, material)]`: flammable, passable objects. `material` must be a name in `materials.ron`; the shape must be valid and inside the bounds. Prop ids are list indices. |
| `situations` | Tags naming what the chunk practises (bounce run, wall-kick shaft, slam pit, ...), by name in `situations/*.ron` (W10 owns the list). Non-empty and unique here. |
| `sockets` | Openings on the border. Exactly one has `gate: Entry` and exactly one `gate: Exit`; others are `Open` (the default). A stage is linear: in at the entry, out at the exit. |
| `spawn` | Where Tar starts, and where a hazard puts Tar back. Without it: just inside the entry. |
| `enemies`, `notices`, `view`, `waves` | Unchanged placeholders; W3 turns enemy kinds into roles. `reward_slots`, `routes` and `via` are the mission-graph leftovers W5, W6 and W10 retire. |

`Chunk::level()` builds the `Level` (solids, props, hazard zones, `start`). `Chunk::standalone(params)` walls off the entry and exit (`plug` in `pcg/chunk.ron`) for a chunk played on its own.

## Testkit

`tarborn_sim::testkit`: `Room` builders (`floor`, `with_wall`, `with_ceiling`, `with_slope`, `with_gap`, `with_pit`), `Scenario` (`tar_at`, `settle`, `drop_from`, `press`, `hold`, `at_tick`, `at_offset(Anchor::Contact, ticks)`, `run`) and readers (`moves`, `peak_height`, `speed`, `rung_of`, `fuel`, `grounded`, `contact_tick`, `log`, `inputs`). Timing is stated in ticks, so ladder tests are exact: `press(Verb::Expand).at_offset(Anchor::Contact, -3)` after `drop_from(h)` presses three ticks before landing.

## Process

Tests first: a workstream's first PR holds tests tagged `#[ignore = "Wn.m"]` that fail on assertions; the second makes them pass and removes the tags. `.github/finished-steps.txt` lists finished workstreams; CI (`.github/scripts/ignored-guard.sh`) fails if any test is still ignored for one of them.

## What Gate 0 removed

The sticky-era code is gone from `rebuild`; recover anything from the tag `old-sticky`. Removed: the controller, grip/sticky and lunge-grab-throw combat, the old enemies (all kinds), hitboxes, arena and the old fixtures, the whole assembly/mission/beats/roles/tutorial generator in `tarborn_pcg`, every bot binary, and the game's enemy, projectile, health bar, baton, stain and organic-motion drawing. `tarborn_pcg` keeps the chunk format, the editor document and the editor's tools; its planner, reach, verify, check and metrics (W5) and generate, realise, grammar and archive (W10) are doc stubs. Stages are one hand-built chunk (`assets/chunks/stages/level1.ron`) until W8. The editor's bot Check/Watch actions are removed and return with W5.

## Defaults taken (unconfirmed by Ronie)

Integration branch `rebuild`, with main tagged `old-sticky`. What hurts Tar: enemy touch is knockback plus a fuel drain, a hazard resets Tar to the chunk start. Both are parameters, not structure, so they change cheaply.

## The gym and the tuning panel (W11)

`assets/chunks/rooms/gym.ron` is a hand-built room of thirteen lessons in a
row, one per move; `assets/gym.ron` holds their words, where each starts, the
tuning values each is about, and how the panel looks. Start menu: "Movement
gym". F2 opens the panel, F5 saves.

The panel (`crates/tarborn/src/gym.rs`, `knobs.rs`) has no per-parameter code:
`Knobs` serialises a params struct to a RON value, lists every number and flag
in it as a knob named by its path, and turns edited knobs back into the real
type. Saving writes each changed number into the tuning file's own text, so
comments and layout stay. A value added to `FeelParams`-style structs in
`sim.ron`, `moves.ron`, `skill_ladders.ron`, `cling.ron` or `fuel.ron` is on the
panel with no further change. `materials.ron` is not hot-reloaded and is not
on the panel yet.
