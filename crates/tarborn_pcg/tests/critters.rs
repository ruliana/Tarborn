//! The dummy walks in the training room.

use glam::Vec2;
use tarborn_pcg::chunk::{Chunk, EnemySlot};
use tarborn_sim::critters::Condition;
use tarborn_sim::intent::Intent;

const TRAINING: &str = include_str!("../../tarborn/assets/chunks/rooms/training.ron");

#[test]
fn the_dummy_walks_back_and_forth_in_the_training_room() {
    let mut chunk = Chunk::from_ron(TRAINING).expect("training room loads");
    // The room's own dummy starts inside the slope until W4 migrates the
    // room file; stand one on the flat floor on the left.
    chunk.enemies.retain(|e| e.role != "dummy");
    chunk.enemies.push(EnemySlot {
        role: "dummy".to_string(),
        at: Vec2::new(-12.0, 0.0),
        facing: 1.0,
    });
    // Tar waits well away from it, up on the shelf.
    let mut sim = chunk.sim_at(Vec2::new(-9.0, 6.5));
    assert_eq!(sim.critters.enemies.len(), 1, "one dummy placed");
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for _ in 0..1200 {
        sim.step(&Intent::default());
        let e = &sim.critters.enemies[0];
        assert_eq!(e.condition, Condition::Awake);
        lo = lo.min(e.pos.x);
        hi = hi.max(e.pos.x);
    }
    assert!(hi - lo > 3.0, "it only covered {lo}..{hi}");
}

#[test]
fn a_slot_naming_a_role_that_does_not_exist_is_invalid() {
    let mut chunk = Chunk::from_ron(TRAINING).expect("training room loads");
    chunk.enemies.push(EnemySlot {
        role: "grub".to_string(),
        at: Vec2::new(-12.0, 0.0),
        facing: 1.0,
    });
    let err = chunk
        .validate(&tarborn_pcg::ChunkParams::default())
        .expect_err("an unknown role is refused");
    assert!(err.to_string().contains("grub"), "{err}");
}
