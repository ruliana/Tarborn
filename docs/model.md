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
| Cling | `Cling { normal, material, elapsed, deform, phase }`, `ClingParams` | Replaces sticking. Behaviour is W1's. |
| Chain | `Chain { trail: VecDeque<(Tick, EventName)> }` | A fold over the event stream, not a second vocabulary. Links and worth in `fuel.ron`. W2's. |
| Fuel | `Fuel { level }`, `FuelParams`, `FuelBonus { hang, jump }`, `FuelEvent::Full` | One meter, shown as the flame. `FuelParams::bonus(0)` is exactly `FuelBonus::NONE`. Never changes body size. W2's. |
| Events | `Event { Move, Hit, Critter, World, Fuel }` | One nested enum per workstream, in its own module. An event lives one tick. |
| Event name | `Event::name() -> EventName` | `Category.Name`: `Move.TimedBounce`, `Critter.KnockedOut`, `World.Ignited`, `Fuel.Full`. A move is named by its kind. The one key for `fuel.ron`, `sfx.ron`, `camera.ron`, `music.ron`. |
| Hit | `HitEvent` (W3 grows it to `Hit`, `HitRule`) | One rule decides every hit. |
| Critter | `CritterEvent { KnockedOut, GotUp, Died }` | W3. One walking dummy first. |
| World | `WorldEvent::Ignited`, `Hazard { Spikes, Water }` | W4. |

Planned by later workstreams, named here so nothing collides: `Material`, `Prop`, `Burn`, `Role`, `Enemy { role, behaviour, condition }`, `Condition { Awake, Out, Dead }`, `Chunk`, `Stage`, `FlowReport`, `Bot`.

## Parameter files (`crates/tarborn/assets/`)

`moves.ron`, `skill_ladders.ron`, `cling.ron`, `fuel.ron` (W0 skeletons; owners grow them), `sim.ron` (blob and world). Each is read through a `built_in()` loader and hot-reloaded by the game.

## Testkit

`tarborn_sim::testkit`: `Room` builders (`floor`, `with_wall`, `with_ceiling`, `with_slope`, `with_gap`, `with_pit`), `Scenario` (`tar_at`, `settle`, `drop_from`, `press`, `hold`, `at_tick`, `at_offset(Anchor::Contact, ticks)`, `run`) and readers (`moves`, `peak_height`, `speed`, `rung_of`, `fuel`, `grounded`, `contact_tick`, `log`, `inputs`). Timing is stated in ticks, so ladder tests are exact: `press(Verb::Expand).at_offset(Anchor::Contact, -3)` after `drop_from(h)` presses three ticks before landing.

## Process

Tests first: a workstream's first PR holds tests tagged `#[ignore = "Wn.m"]` that fail on assertions; the second makes them pass and removes the tags. `.github/finished-steps.txt` lists finished workstreams; CI (`.github/scripts/ignored-guard.sh`) fails if any test is still ignored for one of them.

## What Gate 0 removed

The sticky-era code is gone from `rebuild`; recover anything from the tag `old-sticky`. Removed: the controller, grip/sticky and lunge-grab-throw combat, the old enemies (all kinds), hitboxes, arena and the old fixtures, the whole assembly/mission/beats/roles/tutorial generator in `tarborn_pcg`, every bot binary, and the game's enemy, projectile, health bar, baton, stain and organic-motion drawing. `tarborn_pcg` keeps the chunk format, the editor document and the editor's tools; its planner, reach, verify, check and metrics (W5) and generate, realise, grammar and archive (W10) are doc stubs. Stages are one hand-built chunk (`assets/chunks/stages/level1.ron`) until W8. The editor's bot Check/Watch actions are removed and return with W5.

## Defaults taken (unconfirmed by Ronie)

Integration branch `rebuild`, with main tagged `old-sticky`. What hurts Tar: enemy touch is knockback plus a fuel drain, a hazard resets Tar to the chunk start. Both are parameters, not structure, so they change cheaply.
