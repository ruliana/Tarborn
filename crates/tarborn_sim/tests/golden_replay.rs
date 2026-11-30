//! Golden replays: a scripted player fights through the arena and the
//! training room, and everything that happens is fingerprinted. Refactors of
//! the simulation must keep every fingerprint identical, tick for tick, so a
//! structural change can never quietly change how the game plays.
//!
//! When a change is *meant* to alter gameplay, re-record with
//! `UPDATE_GOLDEN=1 cargo test -p tarborn_sim --test golden_replay` and say
//! why in the commit. On a mismatch the full trace is written to
//! `target/golden/<name>.trace` (and the recorded one, when re-recording,
//! to `<name>.golden.trace`) so the first differing tick is easy to find.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use glam::Vec2;
use tarborn_sim::{Event, Intent, Sim, TarModes};

const TICKS_PER_SECOND: u64 = 120;
/// Ticks between full snapshots of the world in the trace.
const SNAPSHOT_EVERY: u64 = 15;

/// A tiny deterministic generator, so the script never depends on a crate.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// A restless player: heads for the nearest enemy and mashes the verbs in
/// short random bursts, so lunges, slams, pogos, grabs, throws, dodges and
/// bounces all happen, and enemies get to attack.
struct Script {
    rng: Lcg,
    hold: u64,
    intent: Intent,
}

impl Script {
    fn new(seed: u64) -> Self {
        Self {
            rng: Lcg(seed),
            hold: 0,
            intent: Intent::default(),
        }
    }

    fn intent(&mut self, sim: &Sim) -> Intent {
        let me = sim.blob.center();
        let nearest = sim
            .enemies
            .iter()
            .filter(|e| e.alive())
            .map(|e| e.position)
            .min_by(|a, b| a.distance(me).total_cmp(&b.distance(me)));
        if self.hold == 0 {
            self.hold = 6 + self.rng.next() % 30;
            let toward = nearest.map_or(0.0, |at| (at.x - me.x).signum());
            let roll = match self.rng.next() % 4 {
                0 => -toward,
                1 => 0.0,
                _ => toward,
            };
            let aim_y = match self.rng.next() % 5 {
                0 => -1.0,
                1 => 1.0,
                _ => 0.0,
            };
            self.intent = Intent {
                roll,
                aim: Vec2::new(roll, aim_y).clamp_length_max(1.0),
                jump_pressed: false,
                jump_held: self.rng.chance(35),
                lunge_pressed: false,
                modes: TarModes {
                    sticky: self.rng.chance(30),
                    bouncy: false,
                },
            };
        }
        self.hold -= 1;
        let mut intent = self.intent;
        intent.jump_pressed = self.rng.chance(6);
        intent.jump_held |= intent.jump_pressed;
        intent
    }
}

struct Trace {
    text: String,
    counts: BTreeMap<String, usize>,
}

/// The event's variant, and for a hit who dealt it ("Hit by Player").
fn event_name(event: &Event) -> String {
    let debug = format!("{event:?}");
    let name = debug
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    match event {
        Event::Hit { by, .. } => {
            let by = format!("{by:?}");
            let who = by.split('(').next().unwrap_or_default();
            format!("{name} by {who}")
        }
        _ => name.to_string(),
    }
}

fn record(mut sim: Sim, seed: u64, seconds: u64) -> Trace {
    // Enough health to keep fighting the whole time.
    sim.max_health = 1_000;
    sim.health = 1_000;
    let mut script = Script::new(seed);
    let mut text = String::new();
    let mut counts = BTreeMap::new();
    for tick in 0..seconds * TICKS_PER_SECOND {
        let intent = script.intent(&sim);
        let events = sim.step(intent);
        for event in &events {
            *counts.entry(event_name(event)).or_insert(0) += 1;
            writeln!(text, "{tick} {event:?}").unwrap();
        }
        if tick % SNAPSHOT_EVERY == 0 {
            writeln!(
                text,
                "{tick} blob {:?} {:?} hp {} dead {}",
                sim.blob.center(),
                sim.blob.velocity(),
                sim.health,
                sim.dead
            )
            .unwrap();
            for (i, e) in sim.enemies.iter().enumerate() {
                writeln!(
                    text,
                    "{tick} enemy {i} {:?} {:?} {:?} {:?} {} {}",
                    e.kind, e.state, e.position, e.velocity, e.health, e.dead
                )
                .unwrap();
            }
            for p in &sim.projectiles {
                writeln!(text, "{tick} shot {p:?}").unwrap();
            }
        }
    }
    Trace { text, counts }
}

/// FNV-1a, 64 bit: stable across platforms and Rust versions.
fn fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden_replay.ron")
}

fn trace_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/golden")
}

fn read_golden() -> BTreeMap<String, String> {
    let Ok(text) = std::fs::read_to_string(golden_path()) else {
        return BTreeMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with("//") || line.is_empty() {
                return None;
            }
            let (name, hash) = line.split_once(':')?;
            Some((name.trim().to_string(), hash.trim().to_string()))
        })
        .collect()
}

/// Scenarios run in parallel; re-recording rewrites one shared file.
static GOLDEN_FILE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn write_golden(name: &str, hash: &str) {
    let _lock = GOLDEN_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut golden = read_golden();
    golden.insert(name.to_string(), hash.to_string());
    let mut text = String::from(
        "// Fingerprints of the golden replays (tests/golden_replay.rs).\n\
         // Re-record only when gameplay is meant to change.\n",
    );
    for (name, hash) in golden {
        writeln!(text, "{name}: {hash}").unwrap();
    }
    std::fs::write(golden_path(), text).unwrap();
}

fn check(name: &str, sim: Sim, seed: u64, seconds: u64, must_see: &[&str]) {
    let trace = record(sim, seed, seconds);
    for wanted in must_see {
        assert!(
            trace.counts.contains_key(*wanted),
            "{name}: the script never produced {wanted}, so the replay doesn't cover it: {:?}",
            trace.counts
        );
    }
    let hash = fingerprint(&trace.text);
    let dir = trace_dir();
    std::fs::create_dir_all(&dir).ok();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        write_golden(name, &hash);
        std::fs::write(dir.join(format!("{name}.golden.trace")), &trace.text).ok();
        return;
    }
    let expected = read_golden().get(name).cloned();
    if expected.as_deref() != Some(hash.as_str()) {
        std::fs::write(dir.join(format!("{name}.trace")), &trace.text).ok();
        panic!(
            "{name}: replay fingerprint {hash} != recorded {expected:?}. Gameplay changed; \
             the trace is in target/golden/{name}.trace. Counts: {:?}",
            trace.counts
        );
    }
}

#[test]
fn the_arena_replays_identically() {
    check(
        "arena",
        Sim::arena_room(),
        1,
        300,
        &[
            "Hit by Player",
            "PassedOut",
            "WokeUp",
            "Grabbed",
            "Thrown",
            "Blocked",
            "PlayerHurt",
            "WaveStarted",
        ],
    );
}

#[test]
fn the_training_room_replays_identically() {
    check(
        "training",
        Sim::training_room(Vec2::new(0.0, 2.0)),
        2,
        120,
        &[
            "Hit by Player",
            "Hit by Enemy",
            "PassedOut",
            "WokeUp",
            "Killed",
            "Grabbed",
            "Thrown",
            "Quake",
            "PortalSpat",
        ],
    );
}
