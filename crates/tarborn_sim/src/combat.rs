//! How the blob hurts things and gets hurt.
//!
//! Damage comes from the body: lunges, slams, pogo bounces and fast impacts.
//! Every hit freezes the world for a moment (hitstop), knocks the target back,
//! and refreshes the player's lunge so hits can chain.

use glam::Vec2;

use crate::controller::{Event, HitKind, Intent};
use crate::enemy::{EnemyKind, HitOutcome, Senses, State, line_of_sight};
use crate::{DT, Sim, TarModes};

/// How hits, throws and getting hurt work, from `sim.ron`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CombatParams {
    pub max_health: u32,
    /// Health a rich drop can give above `max_health`, at most.
    pub overheal_cap: u32,
    /// Extra reach beyond the shapes when checking contact. Generous on purpose.
    pub hit_reach: f32,
    pub lunge_damage: f32,
    pub slam_damage: f32,
    pub shockwave_damage: f32,
    pub shockwave_radius: f32,
    pub pogo_damage: f32,
    /// Closing speed above which hitting an enemy hurts it. Above the top
    /// rolling speed (about 13.5 m/s), so running into an enemy doesn't hurt
    /// it; being flung, thrown or launched into one does.
    pub impact_speed: f32,
    /// Damage per m/s of closing speed above `impact_speed`.
    pub impact_damage_per_speed: f32,
    pub impact_min_damage: f32,
    pub knockback: f32,
    /// Upward speed after a slam or pogo hit.
    pub pogo_speed: f32,
    pub hitstop: f32,
    pub kill_hitstop: f32,
    pub hit_cooldown: f32,
    pub hurt_invulnerability: f32,
    pub hurt_knockback: Vec2,
    pub pickup_radius: f32,
    /// Speed of a thrown enemy, multiplied up to 2x by the shrink charge.
    pub throw_speed: f32,
    /// Damage a thrown body does: this plus `thrown_damage_per_speed` per m/s.
    pub thrown_damage: f32,
    pub thrown_damage_per_speed: f32,
    /// A thrown body hitting a wall faster than this hurts itself.
    pub splat_speed: f32,
    pub spit_damage: f32,
    pub swing_damage: f32,
    /// A skitter's pounce, to anything it lands on other than the player.
    pub pounce_damage: f32,
    /// A brute's slam, to other enemies.
    pub quake_damage: f32,

    // The player's hits.
    /// A hit whose direction points down more than this lands from above
    /// (a slam or a pogo).
    pub from_above_y: f32,
    /// A bouncy blob landing on an enemy from above faster than this pogos.
    pub bounce_pogo_speed: f32,
    /// Upward share added to a hit's direction for its knockback.
    pub knockback_lift: f32,
    /// The blob's rebound off a shield: speed back along the hit, and up.
    pub blocked_rebound: Vec2,
    /// Pogo bounce height multiplier while the blob is bouncy.
    pub bouncy_pogo_boost: f32,
    /// Share of sideways speed kept on a pogo or slam rebound, and the push
    /// back away from the enemy.
    pub pogo_keep_x: f32,
    pub pogo_push: f32,
    /// The blob's rebound after a lunge hit: speed back along it, and up.
    pub lunge_rebound: Vec2,
    /// After an impact hit, closing speed times this is taken off the blob.
    pub impact_rebound: f32,
    /// A shockwave knocks enemies this way (sideways share, up share), scaled
    /// to `knockback`.
    pub shockwave_lift: Vec2,
    /// Hitstop share for a hit that isn't the player's.
    pub struck_hitstop_share: f32,

    // Grabbing and throwing.
    /// Share of the blob's speed kept when a grab latches on.
    pub grab_keep_speed: f32,
    /// Where a held enemy sits: share of the reach ahead, and height.
    pub carry_ahead: f32,
    pub carry_lift: f32,
    /// A throw with no aim goes forward and this much up.
    pub throw_default_lift: f32,
    /// A thrown enemy can't be hit by the player for this long.
    pub thrown_hit_cooldown: f32,
    /// Gap between the blob and an enemy as it leaves the hand, metres.
    pub throw_gap: f32,
    /// Speed the blob is pushed back by a throw.
    pub throw_recoil: f32,
    /// Upward knockback of a thrown body that splats on a wall.
    pub splat_lift: f32,
    /// A thrown body on the ground slower than this stops being a projectile.
    pub thrown_stop_speed: f32,
    /// A thrown body's knockback on what it hits: share of its speed, and lift.
    pub thrown_knockback_share: f32,
    pub thrown_knockback_lift: f32,
    /// The thrown body bounces off what it hits: share of its speed, and lift,
    /// and takes this share of the damage it did.
    pub thrown_rebound_share: f32,
    pub thrown_rebound_lift: f32,
    pub thrown_rebound_damage: f32,
}

impl Default for CombatParams {
    fn default() -> Self {
        crate::SimParams::built_in().combat.clone()
    }
}

/// Runs after the player's move each tick: enemy physics, hits, hazards, pickups.
pub(crate) fn resolve(sim: &mut Sim, intent: Intent, events: &mut Vec<Event>) {
    let modes = intent.modes;
    late_dodge(sim, events);
    carry(sim, intent, events);
    let slams: Vec<Vec2> = events
        .iter()
        .filter_map(|e| match e {
            Event::Slammed { at, .. } => Some(*at),
            _ => None,
        })
        .collect();

    perceive_and_think(sim);
    for enemy in &mut sim.enemies {
        enemy.step(&sim.level, DT, &sim.enemy_params);
    }
    enemy_attacks(sim, events);
    spawn_projectiles(sim);
    move_projectiles(sim, events);
    thrown_bodies(sim, events);
    eating(sim, events);
    for i in 0..sim.enemies.len() {
        player_hits(sim, i, modes, events);
    }
    for at in slams {
        shockwave(sim, at, events);
    }
    sim.on_enemy_left = (sim.on_enemy_left - DT).max(0.0);
    crate::contact::resolve(sim);
    hazards(sim, events);
    pickups(sim, events);
}

fn player_hits(sim: &mut Sim, i: usize, modes: TarModes, events: &mut Vec<Event>) {
    let p = &sim.combat;
    let enemy = &sim.enemies[i];
    if !enemy.alive() || enemy.hit_cooldown > 0.0 || enemy.held || enemy.thrown {
        return;
    }
    let reach = enemy.radius + sim.blob.params.point_radius + p.hit_reach;
    let closest = sim
        .blob
        .positions
        .iter()
        .map(|q| q.distance(enemy.position))
        .fold(f32::INFINITY, f32::min);
    // Grip held reaches a little further: grabbing should be easy.
    let gripping = modes.sticky && sim.held.is_none() && !sim.controller.is_slamming();
    // Grabs happen only in the air: a touch with Grip held while airborne,
    // or a lunge arriving with Grip held. Standing on a surface, or on top
    // of an enemy, nothing grabs. Landing on one with Grip held still does.
    let airborne = sim.blob.touching_count() == 0 && sim.on_enemy_left <= 0.0;
    let touch_grab = gripping && airborne;
    let can_grab = touch_grab || (gripping && sim.controller.is_lunging());
    let grab_reach = reach + sim.controller.params.grab_reach;
    if closest >= reach && !(can_grab && closest < grab_reach) {
        return;
    }
    let center = sim.blob.center();
    let direction = (enemy.position - center).normalize_or(Vec2::X);
    // Only the player's own speed counts: an enemy running into a still
    // blob doesn't hurt itself.
    let closing = sim.blob.velocity().dot(direction) - enemy.velocity.dot(direction).max(0.0);
    let from_above = direction.y < -p.from_above_y;

    let kind = if sim.controller.is_slamming() && from_above {
        HitKind::Slam
    } else if sim.controller.is_lunging() && enemy.can_evade() {
        // A skitter sees lunges coming and hops aside; the lunge carries on.
        let at = enemy.position;
        sim.enemies[i].evade(center, &sim.enemy_params);
        events.push(Event::Evaded { enemy: i, at });
        return;
    } else if sim.controller.is_lunging() {
        // What the player holds when the lunge arrives decides what it does.
        if gripping && enemy.grabbable(direction, &sim.enemy_params) {
            grab(sim, i, events);
            return;
        } else if closest >= reach {
            return;
        } else if sim.controller.jump_is_held() && !modes.sticky {
            HitKind::Pogo
        } else {
            HitKind::Lunge
        }
    } else if touch_grab && enemy.grabbable(direction, &sim.enemy_params) {
        // Touching an enemy in the air with Grip held grabs it.
        if enemy.can_evade() {
            let at = enemy.position;
            sim.enemies[i].evade(center, &sim.enemy_params);
            events.push(Event::Evaded { enemy: i, at });
        } else {
            grab(sim, i, events);
        }
        return;
    } else if closest >= reach {
        return;
    } else if modes.bouncy && from_above && closing > p.bounce_pogo_speed {
        HitKind::Pogo
    } else if closing > p.impact_speed {
        HitKind::Impact
    } else {
        return;
    };
    let damage = match kind {
        HitKind::Lunge => p.lunge_damage * (1.0 + sim.controller.lunge_power()),
        HitKind::Slam => p.slam_damage,
        HitKind::Pogo => p.pogo_damage,
        HitKind::Impact => {
            p.impact_min_damage + (closing - p.impact_speed) * p.impact_damage_per_speed
        }
        HitKind::Shockwave => p.shockwave_damage,
    };

    sim.controller.cancel_moves(&mut sim.blob);
    let knockback = (direction + Vec2::Y * p.knockback_lift).normalize() * p.knockback;
    let p = sim.combat.clone();
    if apply_hit(sim, i, kind, direction, damage, knockback, events) {
        // Blocked: bounced back, and no free lunge.
        let back = p.blocked_rebound;
        sim.blob
            .set_velocity(-direction * back.x + Vec2::Y * back.y);
        return;
    }

    // The player rebounds: up off the top of things, back off the sides.
    let v = sim.blob.velocity();
    let rebound = match kind {
        HitKind::Slam | HitKind::Pogo => {
            let up = if modes.bouncy {
                p.pogo_speed * p.bouncy_pogo_boost
            } else {
                p.pogo_speed
            };
            Vec2::new(v.x * p.pogo_keep_x - direction.x * p.pogo_push, up)
        }
        HitKind::Lunge => -direction * p.lunge_rebound.x + Vec2::Y * p.lunge_rebound.y,
        _ => v - direction * closing * p.impact_rebound,
    };
    sim.blob.set_velocity(rebound);
    sim.controller.refresh_lunge();
}

fn shockwave(sim: &mut Sim, at: Vec2, events: &mut Vec<Event>) {
    for i in 0..sim.enemies.len() {
        let enemy = &sim.enemies[i];
        let offset = enemy.position - at;
        if !enemy.alive()
            || enemy.held
            || enemy.hit_cooldown > 0.0
            || offset.length() > sim.combat.shockwave_radius + enemy.radius
        {
            continue;
        }
        let side = if offset.x.abs() > sim.enemy_params.face_deadzone {
            offset.x.signum()
        } else {
            1.0
        };
        let lift = sim.combat.shockwave_lift;
        let knockback = Vec2::new(side * lift.x, lift.y).normalize() * sim.combat.knockback;
        let damage = sim.combat.shockwave_damage;
        let direction = offset.normalize_or(Vec2::Y);
        apply_hit(
            sim,
            i,
            HitKind::Shockwave,
            direction,
            damage,
            knockback,
            events,
        );
    }
}

/// Hits enemy `i`. Returns true if its shield blocked the hit.
fn apply_hit(
    sim: &mut Sim,
    i: usize,
    kind: HitKind,
    direction: Vec2,
    damage: f32,
    knockback: Vec2,
    events: &mut Vec<Event>,
) -> bool {
    let enemy = &mut sim.enemies[i];
    enemy.hit_cooldown = sim.combat.hit_cooldown;
    let at = enemy.position;
    let (damage, killed) =
        match enemy.take_hit(kind, direction, damage, knockback, &sim.enemy_params) {
            HitOutcome::Blocked => {
                events.push(Event::Blocked { enemy: i, at });
                sim.freeze(sim.combat.hitstop);
                return true;
            }
            HitOutcome::Hurt { damage, killed } => (damage, killed),
        };
    events.push(Event::Hit {
        enemy: i,
        kind,
        damage,
        at,
    });
    if killed {
        events.push(Event::Killed { enemy: i, at });
        sim.pickups.push(at);
        sim.freeze(sim.combat.kill_hitstop);
    } else {
        sim.freeze(sim.combat.hitstop);
    }
    false
}

/// Enemies see by line of sight only: anything on screen with no terrain in
/// the way. The screen is centred on the player, so an enemy is on screen
/// when it is within the view's half-size of them.
fn in_view(view: Vec2, a: Vec2, b: Vec2) -> bool {
    let offset = (a - b).abs();
    offset.x < view.x && offset.y < view.y
}

fn perceive_and_think(sim: &mut Sim) {
    let player = sim.blob.center();
    let view = sim.view;
    let sight_step = sim.enemy_params.sight_step;
    // Where everyone is, before anyone moves.
    let bodies: Vec<(EnemyKind, Vec2, bool)> = sim
        .enemies
        .iter()
        .map(|e| (e.kind, e.position, e.alive() && !e.held))
        .collect();
    for (i, enemy) in sim.enemies.iter_mut().enumerate() {
        if !enemy.alive() {
            continue;
        }
        let closest = |wanted: &dyn Fn(EnemyKind, Vec2) -> bool| {
            bodies
                .iter()
                .enumerate()
                .filter(|(j, (kind, at, ok))| *j != i && *ok && wanted(*kind, *at))
                .map(|(_, (_, at, _))| *at)
                .min_by(|a, b| {
                    a.distance(enemy.position)
                        .total_cmp(&b.distance(enemy.position))
                })
        };
        let prey = closest(&|kind, at| {
            enemy.kind.hunts(kind)
                && in_view(view, at, enemy.position)
                && line_of_sight(&sim.level, enemy.position, at, sight_step)
        });
        let threat = closest(&|kind, at| {
            enemy.kind.fears(kind) && at.distance(enemy.position) < sim.enemy_params.fear_distance
        });
        let player_airborne = sim.blob.touching_count() == 0;
        let sees_player = !sim.dead
            && in_view(view, player, enemy.position)
            && line_of_sight(&sim.level, enemy.position, player, sight_step);
        let senses = Senses {
            player,
            sees_player,
            prey,
            threat,
            player_airborne,
        };
        enemy.think(senses, &sim.level, DT, &sim.enemy_params);
    }
}

/// Attacks that are out this tick: swings, pounces and quakes.
fn enemy_attacks(sim: &mut Sim, events: &mut Vec<Event>) {
    for i in 0..sim.enemies.len() {
        let enemy = &sim.enemies[i];
        if !enemy.alive() || !enemy.striking() {
            continue;
        }
        match enemy.kind {
            EnemyKind::Skitter => {
                pounce(sim, i, events);
                continue;
            }
            EnemyKind::Brute => {
                quake(sim, i, events);
                continue;
            }
            _ => {}
        }
        let guard = &sim.enemy_params.guard;
        let (swing_radius, swing_knockback) = (guard.swing_radius, guard.swing_knockback);
        let center = enemy.position + Vec2::X * enemy.facing * guard.swing_offset;
        // The swing hits anything in it, friend or not.
        let facing = enemy.facing;
        for j in 0..sim.enemies.len() {
            let other = &sim.enemies[j];
            if j != i
                && other.alive()
                && other.hit_cooldown <= 0.0
                && other.position.distance(center) < swing_radius + other.radius
            {
                let direction = Vec2::new(facing, 0.0);
                let knockback = Vec2::new(facing * swing_knockback.x, swing_knockback.y);
                let damage = sim.combat.swing_damage;
                strike(sim, j, direction, damage, knockback, events);
            }
        }
        if sim.enemies[i].struck {
            continue;
        }
        let reach = swing_radius + sim.blob.params.point_radius;
        let hit = sim
            .blob
            .positions
            .iter()
            .any(|q| q.distance(center) < reach);
        if hit {
            let away = sim.enemies[i].facing;
            sim.enemies[i].struck |= dodge_or_hurt(sim, away, events);
        }
    }
}

/// A pouncing skitter bites whatever it lands on. Shrinking doesn't help:
/// it bites low.
fn pounce(sim: &mut Sim, i: usize, events: &mut Vec<Event>) {
    let (at, radius, facing) = {
        let e = &sim.enemies[i];
        (e.position, e.radius, e.facing)
    };
    let (bite_reach, bite) = (
        sim.enemy_params.skitter.bite_reach,
        sim.enemy_params.skitter.bite_knockback,
    );
    for j in 0..sim.enemies.len() {
        let other = &sim.enemies[j];
        if j != i
            && other.alive()
            && other.hit_cooldown <= 0.0
            && other.position.distance(at) < radius + other.radius + bite_reach
        {
            let direction = (other.position - at).normalize_or(Vec2::X * facing);
            let damage = sim.combat.pounce_damage;
            strike(
                sim,
                j,
                direction,
                damage,
                direction * bite.x + Vec2::Y * bite.y,
                events,
            );
        }
    }
    if sim.enemies[i].struck {
        return;
    }
    let reach = radius + sim.blob.params.point_radius + sim.combat.hit_reach;
    let hit = sim.blob.positions.iter().any(|q| q.distance(at) < reach);
    if hit {
        sim.enemies[i].struck |= dodge_or_hurt(sim, facing, events);
    }
}

/// A brute's slam hits everything on the ground around it, once. Shrinking
/// doesn't dodge it; being in the air does.
fn quake(sim: &mut Sim, i: usize, events: &mut Vec<Event>) {
    if sim.enemies[i].struck {
        return;
    }
    sim.enemies[i].struck = true;
    let at = sim.enemies[i].position;
    let brute = &sim.enemy_params.brute;
    let (slam_radius, push, down) = (brute.slam_radius, brute.quake_knockback, brute.quake_down);
    events.push(Event::Quake { enemy: i, at });
    for j in 0..sim.enemies.len() {
        let other = &sim.enemies[j];
        if j != i
            && other.alive()
            && other.on_ground
            && other.position.distance(at) < slam_radius + other.radius
        {
            let side = if other.position.x >= at.x { 1.0 } else { -1.0 };
            let damage = sim.combat.quake_damage;
            let knockback = Vec2::new(side * push.x, push.y);
            strike_as(
                sim,
                j,
                HitKind::Shockwave,
                Vec2::new(side, -down),
                damage,
                knockback,
                events,
            );
        }
    }
    let center = sim.blob.center();
    let grounded = sim.blob.touching_count() > 0;
    if grounded && center.distance(at) < slam_radius + sim.blob.params.radius {
        let away = if center.x >= at.x { 1.0 } else { -1.0 };
        dodge_or_hurt(sim, away, events);
    }
}

/// A brute that touches a grub eats it.
fn eating(sim: &mut Sim, events: &mut Vec<Event>) {
    for i in 0..sim.enemies.len() {
        let brute = &sim.enemies[i];
        let busy = matches!(
            brute.state,
            State::Attacking(_) | State::Dizzy | State::Prone
        );
        if brute.kind != EnemyKind::Brute || !brute.alive() || brute.held || busy {
            continue;
        }
        let (at, reach) = (
            brute.position,
            brute.radius + sim.enemy_params.brute.eat_reach,
        );
        let meal = (0..sim.enemies.len()).find(|&j| {
            let e = &sim.enemies[j];
            e.kind == EnemyKind::Grub
                && e.alive()
                && !e.held
                && e.position.distance(at) < reach + e.radius
        });
        if let Some(j) = meal {
            sim.enemies[j].die();
            sim.enemies[i].eat(&sim.enemy_params);
            events.push(Event::Eaten { enemy: i, prey: j });
        }
    }
}

fn hazards(sim: &mut Sim, events: &mut Vec<Event>) {
    if sim.player_invulnerable() {
        return;
    }
    let radius = sim.blob.params.point_radius;
    let Some(hazard) = sim.hazards.iter().find(|h| {
        sim.blob
            .positions
            .iter()
            .any(|q| h.penetration(*q, radius).is_some())
    }) else {
        return;
    };
    let middle = hazard.vertices.iter().copied().sum::<Vec2>() / hazard.vertices.len() as f32;
    let away = if sim.blob.center().x >= middle.x {
        1.0
    } else {
        -1.0
    };
    hurt_player(sim, away, events);
}

/// An attack reaches the player: a shrinking blob dodges it, anything else
/// that isn't invulnerable gets hurt. Returns true if the attack is spent.
///
/// A player who could still dodge gets a moment of grace: the hurt waits
/// `dodge_grace` seconds, and a Grip press meanwhile dodges it after all.
fn dodge_or_hurt(sim: &mut Sim, away: f32, events: &mut Vec<Event>) -> bool {
    if sim.controller.is_dodging() {
        events.push(Event::Dodged {
            at: sim.blob.center(),
        });
        true
    } else if sim.player_invulnerable() {
        false
    } else if sim.pending_hurt.is_some() {
        // Already waiting on a late dodge; this attack shares its fate.
        true
    } else if sim.controller.can_dodge() && sim.controller.params.dodge_grace > 0.0 {
        sim.pending_hurt = Some((away, sim.controller.params.dodge_grace));
        true
    } else {
        hurt_player(sim, away, events);
        true
    }
}

/// An attack that landed a moment ago: dodged if Grip went down since,
/// otherwise it hurts once the grace runs out.
fn late_dodge(sim: &mut Sim, events: &mut Vec<Event>) {
    let Some((away, left)) = sim.pending_hurt else {
        return;
    };
    if sim.controller.is_dodging() {
        sim.pending_hurt = None;
        events.push(Event::Dodged {
            at: sim.blob.center(),
        });
    } else if left <= DT || !sim.controller.can_dodge() {
        sim.pending_hurt = None;
        hurt_player(sim, away, events);
    } else {
        sim.pending_hurt = Some((away, left - DT));
    }
}

/// Takes one health pip and knocks the player toward `away` (-1 or 1).
pub(crate) fn hurt_player(sim: &mut Sim, away: f32, events: &mut Vec<Event>) {
    if sim.player_invulnerable() || sim.dead {
        return;
    }
    sim.health = sim.health.saturating_sub(1);
    sim.hurt_left = sim.combat.hurt_invulnerability;
    let k = sim.combat.hurt_knockback;
    sim.controller.cancel_moves(&mut sim.blob);
    sim.blob.unstick();
    sim.blob.set_velocity(Vec2::new(k.x * away, k.y));
    events.push(Event::PlayerHurt { health: sim.health });
    if sim.health == 0 {
        sim.dead = true;
        events.push(Event::PlayerDied);
    }
}

fn pickups(sim: &mut Sim, events: &mut Vec<Event>) {
    let center = sim.blob.center();
    let reach = sim.combat.pickup_radius + sim.blob.params.radius;
    if sim.health < sim.max_health
        && let Some(index) = sim.pickups.iter().position(|p| p.distance(center) < reach)
    {
        sim.pickups.remove(index);
        sim.health += 1;
        events.push(Event::Healed { health: sim.health });
    }
    // Rich drops heal past the maximum, up to the cap.
    if sim.health < sim.max_health + sim.combat.overheal_cap
        && let Some(index) = sim.overheal.iter().position(|p| p.distance(center) < reach)
    {
        sim.overheal.remove(index);
        sim.health += 1;
        events.push(Event::Healed { health: sim.health });
    }
}

/// A glob of spit flying in a straight line.
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    pub position: Vec2,
    pub velocity: Vec2,
    /// Seconds left before it fizzles out.
    pub life: f32,
    /// Already passed through a shrunk player, so it doesn't count twice.
    pub dodged: bool,
    /// The enemy that fired it, which it can't hit.
    pub owner: usize,
}

fn spawn_projectiles(sim: &mut Sim) {
    let spit = &sim.enemy_params.spitter;
    for (owner, enemy) in sim.enemies.iter_mut().enumerate() {
        if let Some(direction) = enemy.fire.take() {
            sim.projectiles.push(Projectile {
                position: enemy.position
                    + direction * (enemy.radius + spit.shot_radius + spit.shot_gap),
                velocity: direction * spit.shot_speed,
                life: spit.shot_life,
                dodged: false,
                owner,
            });
        }
    }
}

fn move_projectiles(sim: &mut Sim, events: &mut Vec<Event>) {
    let (shot_radius, shot_knockback) = (
        sim.enemy_params.spitter.shot_radius,
        sim.enemy_params.spitter.shot_knockback,
    );
    let mut i = 0;
    while i < sim.projectiles.len() {
        let shot = &mut sim.projectiles[i];
        shot.position += shot.velocity * DT;
        shot.life -= DT;
        let at = shot.position;
        let blocked = shot.life <= 0.0
            || sim
                .level
                .solids
                .iter()
                .any(|s| s.penetration(at, shot_radius).is_some());
        if blocked {
            sim.projectiles.remove(i);
            continue;
        }
        // Spit hits other enemies too, including one the player is holding.
        let owner = sim.projectiles[i].owner;
        let victim = (0..sim.enemies.len()).find(|&j| {
            let e = &sim.enemies[j];
            j != owner && e.alive() && e.position.distance(at) < e.radius + shot_radius
        });
        if let Some(j) = victim {
            let direction = sim.projectiles[i].velocity.normalize_or(Vec2::X);
            sim.projectiles.remove(i);
            let damage = sim.combat.spit_damage;
            strike(
                sim,
                j,
                direction,
                damage,
                direction * shot_knockback.x + Vec2::Y * shot_knockback.y,
                events,
            );
            continue;
        }
        let reach = shot_radius + sim.blob.params.point_radius;
        let touching = sim.blob.center().distance(at) < sim.blob.params.radius
            || sim.blob.positions.iter().any(|q| q.distance(at) < reach);
        if touching && sim.controller.is_dodging() {
            // Passes straight through a shrinking blob.
            if !sim.projectiles[i].dodged {
                sim.projectiles[i].dodged = true;
                events.push(Event::Dodged { at });
            }
        } else if touching && !sim.player_invulnerable() && !sim.projectiles[i].dodged {
            let away = sim.projectiles[i].velocity.x.signum();
            sim.projectiles.remove(i);
            dodge_or_hurt(sim, away, events);
            continue;
        }
        i += 1;
    }
}

/// Latches onto enemy `i`: the lunge stops and the enemy is held.
fn grab(sim: &mut Sim, i: usize, events: &mut Vec<Event>) {
    sim.controller.cancel_moves(&mut sim.blob);
    let v = sim.blob.velocity();
    sim.blob.set_velocity(v * sim.combat.grab_keep_speed);
    sim.controller.refresh_lunge();
    let enemy = &mut sim.enemies[i];
    enemy.held = true;
    enemy.thrown = false;
    enemy.velocity = Vec2::ZERO;
    sim.held = Some(i);
    events.push(Event::Grabbed { enemy: i });
    sim.freeze(sim.combat.hitstop);
}

/// Keeps the held enemy in front of the blob, and drops it when Grip lets go.
fn carry(sim: &mut Sim, intent: Intent, events: &mut Vec<Event>) {
    let Some(i) = sim.held else {
        return;
    };
    let enemy = &mut sim.enemies[i];
    if !enemy.alive() {
        enemy.held = false;
        sim.held = None;
        return;
    }
    if !intent.modes.sticky {
        enemy.held = false;
        enemy.velocity = sim.blob.velocity();
        sim.held = None;
        events.push(Event::Dropped { enemy: i });
        return;
    }
    let reach = sim.blob.params.radius * sim.blob.scale + enemy.radius;
    let (ahead, lift) = (sim.combat.carry_ahead, sim.combat.carry_lift);
    enemy.position = sim.blob.center() + Vec2::new(sim.controller.facing() * reach * ahead, lift);
    enemy.velocity = sim.blob.velocity();
}

/// Throws the held enemy along the aim (or forward and a little up), harder
/// with more shrink charge.
pub(crate) fn throw(sim: &mut Sim, aim: Vec2, events: &mut Vec<Event>) {
    let Some(i) = sim.held.take() else {
        return;
    };
    let facing = sim.controller.facing();
    let direction = aim
        .try_normalize()
        .filter(|_| aim.length() > sim.controller.params.aim_deadzone)
        .unwrap_or(Vec2::new(facing, sim.combat.throw_default_lift).normalize());
    let power = sim.controller.charge();
    sim.controller.spend_charge();
    let max = sim.controller.params.coil_max_power;
    let speed = sim.combat.throw_speed * (1.0 + (max - 1.0) * power);
    let reach = sim.blob.params.radius * sim.blob.scale;
    let c = &sim.combat;
    let enemy = &mut sim.enemies[i];
    enemy.held = false;
    enemy.thrown = true;
    enemy.hit_cooldown = c.thrown_hit_cooldown;
    enemy.position = sim.blob.center() + direction * (reach + enemy.radius + c.throw_gap);
    enemy.velocity = direction * speed;
    let v = sim.blob.velocity();
    let recoil = c.throw_recoil;
    sim.blob.set_velocity(v - direction * recoil);
    events.push(Event::Thrown { enemy: i, speed });
}

/// A thrown enemy hurts the first other enemy it hits, and itself when it
/// hits a wall hard. It stops being a projectile once it slows down.
fn thrown_bodies(sim: &mut Sim, events: &mut Vec<Event>) {
    for i in 0..sim.enemies.len() {
        let body = &sim.enemies[i];
        if !body.alive() || !body.thrown {
            continue;
        }
        let speed = body.velocity.length();
        if body.impact > sim.combat.splat_speed {
            let damage = body.impact * sim.combat.thrown_damage_per_speed;
            let direction = -body.velocity.normalize_or(Vec2::Y);
            sim.enemies[i].thrown = false;
            let lift = sim.combat.splat_lift;
            strike(sim, i, direction, damage, Vec2::Y * lift, events);
            continue;
        }
        if speed < sim.combat.thrown_stop_speed && body.on_ground {
            sim.enemies[i].thrown = false;
            continue;
        }
        let (at, radius, velocity) = (body.position, body.radius, body.velocity);
        let victim = (0..sim.enemies.len()).find(|&j| {
            let e = &sim.enemies[j];
            j != i && e.alive() && !e.held && e.position.distance(at) < e.radius + radius
        });
        let Some(j) = victim else {
            continue;
        };
        let direction = (sim.enemies[j].position - at).normalize_or(velocity.normalize_or(Vec2::X));
        let damage = sim.combat.thrown_damage + speed * sim.combat.thrown_damage_per_speed;
        let c = &sim.combat;
        let knockback =
            direction * speed * c.thrown_knockback_share + Vec2::Y * c.thrown_knockback_lift;
        // The thrown body bounces off and takes a share of the damage.
        let rebound = -direction * speed * c.thrown_rebound_share + Vec2::Y * c.thrown_rebound_lift;
        let rebound_damage = damage * c.thrown_rebound_damage;
        strike(sim, j, direction, damage, knockback, events);
        let body = &mut sim.enemies[i];
        body.thrown = false;
        body.velocity = rebound;
        strike(sim, i, -direction, rebound_damage, rebound, events);
    }
}

/// Damage to enemy `j` from something other than the player.
fn strike(
    sim: &mut Sim,
    j: usize,
    direction: Vec2,
    damage: f32,
    knockback: Vec2,
    events: &mut Vec<Event>,
) {
    strike_as(
        sim,
        j,
        HitKind::Impact,
        direction,
        damage,
        knockback,
        events,
    );
}

fn strike_as(
    sim: &mut Sim,
    j: usize,
    kind: HitKind,
    direction: Vec2,
    damage: f32,
    knockback: Vec2,
    events: &mut Vec<Event>,
) {
    let enemy = &mut sim.enemies[j];
    enemy.hit_cooldown = sim.combat.hit_cooldown;
    let at = enemy.position;
    let knockback = if enemy.held { Vec2::ZERO } else { knockback };
    match enemy.take_hit(kind, direction, damage, knockback, &sim.enemy_params) {
        HitOutcome::Blocked => events.push(Event::Blocked { enemy: j, at }),
        HitOutcome::Hurt { damage, killed } => {
            events.push(Event::Struck {
                enemy: j,
                damage,
                at,
            });
            if killed {
                events.push(Event::Killed { enemy: j, at });
                sim.pickups.push(at);
                if sim.held == Some(j) {
                    sim.held = None;
                    sim.enemies[j].held = false;
                }
            }
            sim.freeze(sim.combat.hitstop * sim.combat.struck_hitstop_share);
        }
    }
}
