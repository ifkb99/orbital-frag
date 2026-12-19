//! Health, damage, knockback, death and respawning.

use avian3d::prelude::*;
use bevy::prelude::*;

use serde::{Deserialize, Serialize};

use crate::{
    CurrentTick, arena,
    player::{Player, SpawnPoint},
    tuning::Tuning,
    weapons::Gun,
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Hits>()
        .init_resource::<Referee>()
        .add_message::<Hurt>();
}

pub const FULL_HEALTH: f32 = 100.0;

/// Present on the machine that decides who gets hurt: the host. Players who joined
/// predict movement, shots and knockback, but wait for the host's word on health.
#[derive(Resource, Default)]
pub struct Referee;

#[derive(Component, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Health(pub f32);

/// Waiting to respawn. Until then the player can't move, shoot or be hit.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dead {
    until_tick: u32,
}

/// Everything that hit someone this tick. Weapons add to it and [`apply_hits`] empties
/// it, so damage and knockback are only ever applied in one place.
#[derive(Resource, Default)]
pub struct Hits(pub Vec<Hit>);

pub struct Hit {
    pub victim: Entity,
    /// Nobody, if they drifted out of the arena.
    pub attacker: Option<Entity>,
    pub damage: f32,
    /// Change in the victim's velocity, in m/s.
    pub push: Vec3,
}

/// Someone got hurt. For showing it on screen; the simulation doesn't listen.
/// Only the host knows this for sure, so only the host writes it.
#[derive(Message, Debug, Clone, Serialize, Deserialize)]
pub struct Hurt {
    pub victim: Entity,
    pub attacker: Option<Entity>,
    /// How much health it took.
    pub damage: f32,
    pub killed: bool,
}

pub fn kill_lost_players(
    players: Query<(Entity, &Position), (With<Player>, Without<Dead>)>,
    tuning: Res<Tuning>,
    mut hits: ResMut<Hits>,
) {
    for (victim, position) in &players {
        if position.distance(arena::CENTER) > tuning.arena_radius {
            hits.0.push(Hit {
                victim,
                attacker: None,
                damage: f32::INFINITY,
                push: Vec3::ZERO,
            });
        }
    }
}

pub fn apply_hits(
    mut commands: Commands,
    mut hits: ResMut<Hits>,
    mut players: Query<(&mut Health, &mut LinearVelocity), Without<Dead>>,
    mut hurt: MessageWriter<Hurt>,
    referee: Option<Res<Referee>>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    for hit in hits.0.drain(..) {
        let Ok((mut health, mut velocity)) = players.get_mut(hit.victim) else {
            continue;
        };
        if health.0 <= 0.0 {
            // Already killed by an earlier hit this tick.
            continue;
        }
        velocity.0 += hit.push;
        if referee.is_none() {
            continue;
        }
        let damage = hit.damage.min(health.0);
        health.0 -= damage;
        let killed = health.0 <= 0.0;
        if killed {
            velocity.0 = Vec3::ZERO;
            let wait = (tuning.respawn_delay / time.delta_secs()).round() as u32;
            let until_tick = tick.0 + wait;
            commands.entity(hit.victim).insert(Dead { until_tick });
        }
        hurt.write(Hurt {
            victim: hit.victim,
            attacker: hit.attacker,
            damage,
            killed,
        });
    }
}

pub fn respawn(
    mut commands: Commands,
    mut players: Query<(
        Entity,
        &Dead,
        &SpawnPoint,
        &mut Position,
        &mut LinearVelocity,
        &mut Health,
        &mut Gun,
    )>,
    tick: Res<CurrentTick>,
) {
    for (player, dead, spawn, mut position, mut velocity, mut health, mut gun) in &mut players {
        if tick.0 <= dead.until_tick {
            continue;
        }
        position.0 = spawn.0;
        velocity.0 = Vec3::ZERO;
        *health = Health(FULL_HEALTH);
        *gun = Gun::default();
        commands.entity(player).remove::<Dead>();
    }
}

/// Worked out from [`Dead`] every tick, because networking only rewinds [`Dead`].
pub fn disable_dead_bodies(
    mut commands: Commands,
    newly_dead: Query<Entity, (With<Dead>, Without<ColliderDisabled>)>,
    newly_alive: Query<Entity, (With<Player>, With<ColliderDisabled>, Without<Dead>)>,
) {
    for player in &newly_dead {
        commands.entity(player).insert(ColliderDisabled);
    }
    for player in &newly_alive {
        commands.entity(player).remove::<ColliderDisabled>();
    }
}
