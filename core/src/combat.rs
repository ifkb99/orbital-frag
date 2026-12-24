//! Health, damage, knockback, death and respawning.

use avian3d::prelude::*;
use bevy::prelude::*;

use serde::{Deserialize, Serialize};

use crate::{
    grapple::Grapple,
    hammer::Hammer,
    map::Map,
    pak::Pak,
    player::{Appeared, Grounded, Player, SpawnPoint},
    rules::{Phase, Score},
    simulation::CurrentTick,
    tuning::Tuning,
    weapons::{Gun, Weapon},
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Hits>()
        .add_message::<Hurt>()
        .add_message::<crate::items::Taken>();
}

pub const FULL_HEALTH: f32 = 100.0;
/// Below this, the health bar and the music warn you.
pub const LOW_HEALTH: f32 = 35.0;

/// Present on the machine that decides who gets hurt: the host. Players who joined
/// predict movement, shots and knockback, but wait for the host's word on health.
#[derive(Resource, Default)]
pub struct Referee;

#[derive(Component, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Health(pub f32);

/// Takes damage in place of health for as long as there's any. Gone after dying.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Armor(pub f32);

/// Waiting to respawn. Until then the player can't move, shoot or be hit.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dead {
    /// Until the next match, if there's none.
    pub until_tick: Option<u32>,
}

/// The last other player who hit this one, until they land. If they get lost in space
/// before that, it counts as a kill. Only the host keeps it.
#[derive(Component)]
pub struct HitBy {
    attacker: Entity,
    tick: u32,
}

/// Everything that hit someone this tick. Weapons add to it and [`apply_hits`] empties
/// it, so damage and knockback are only ever applied in one place.
#[derive(Resource, Default)]
pub struct Hits(pub Vec<Hit>);

pub struct Hit {
    pub victim: Entity,
    /// Nobody, if they drifted out of the arena.
    pub attacker: Option<Entity>,
    pub weapon: Option<Weapon>,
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
    /// None if space did it.
    pub weapon: Option<Weapon>,
    /// How much health and armor it took.
    pub damage: f32,
    pub killed: bool,
    /// They drifted out of the arena. Then the attacker is whoever knocked them off.
    pub lost: bool,
    /// For a kill that counts.
    pub reward: Option<Reward>,
}

/// What a kill was worth to whoever did it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reward {
    pub points: u32,
    /// How many that makes since they last died, with this one.
    pub streak: u32,
}

pub fn kill_lost_players(
    players: Query<(Entity, &Position), (With<Player>, Without<Dead>)>,
    map: Res<Map>,
    tuning: Res<Tuning>,
    mut hits: ResMut<Hits>,
) {
    for (victim, position) in &players {
        if position.distance(map.middle) > tuning.arena_radius {
            hits.0.push(Hit {
                victim,
                attacker: None,
                weapon: None,
                damage: f32::INFINITY,
                push: Vec3::ZERO,
            });
        }
    }
}

pub fn forget_landed_hits(
    mut commands: Commands,
    players: Query<(Entity, &Grounded, &HitBy)>,
    tick: Res<CurrentTick>,
) {
    /// Seconds it can take for someone to be pushed off the ground.
    const TAKEOFF: f32 = 0.5;

    for (player, grounded, hit) in &players {
        if grounded.0 && tick.0 > hit.tick + tick.count(TAKEOFF) {
            commands.entity(player).remove::<HitBy>();
        }
    }
}

pub fn apply_hits(
    mut commands: Commands,
    mut hits: ResMut<Hits>,
    mut players: Query<
        (&mut Health, &mut Armor, &mut LinearVelocity, Option<&HitBy>),
        Without<Dead>,
    >,
    mut scores: Query<&mut Score>,
    phase: Option<Single<&Phase>>,
    mut hurt: MessageWriter<Hurt>,
    referee: Option<Res<Referee>>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
) {
    let phase = phase.map_or(Phase::Endless, |phase| **phase);
    let mut killers = Vec::new();
    for hit in hits.0.drain(..) {
        let Ok((mut health, mut armor, mut velocity, hit_by)) = players.get_mut(hit.victim) else {
            continue;
        };
        if health.0 <= 0.0 {
            // Already killed by an earlier hit this tick.
            continue;
        }
        velocity.0 += hit.push;
        let lost = hit.attacker.is_none();
        let safe = matches!(phase, Phase::Results { .. }) && !lost;
        if referee.is_none() || safe {
            continue;
        }
        let attacker = hit.attacker.or(hit_by.map(|hit| hit.attacker));
        let other = attacker.filter(|attacker| *attacker != hit.victim);
        if let (Some(attacker), false) = (other, lost) {
            let tick = tick.0;
            commands.entity(hit.victim).insert(HitBy { attacker, tick });
        }
        // Nothing helps against space.
        let absorbed = if lost { 0.0 } else { hit.damage.min(armor.0) };
        if absorbed > 0.0 {
            armor.0 -= absorbed;
        }
        let wound = (hit.damage - absorbed).min(health.0);
        if wound > 0.0 {
            health.0 -= wound;
        }
        let killed = health.0 <= 0.0;
        let mut reward = None;
        if killed {
            velocity.0 = Vec3::ZERO;
            killers.extend(other);
            let playing = matches!(phase, Phase::Playing { .. });
            let counts = playing || phase == Phase::Endless;
            if counts && let Some(mut score) = other.and_then(|it| scores.get_mut(it).ok()) {
                reward = Some(Reward {
                    points: score.count_kill(&tuning),
                    streak: score.streak,
                });
            }
            let mut out = false;
            if counts && let Ok(mut score) = scores.get_mut(hit.victim) {
                score.count_death(playing, &tuning);
                out = playing && score.lives == 0;
            }
            let until_tick = (!out).then(|| tick.after(tuning.respawn_delay));
            commands
                .entity(hit.victim)
                .insert(Dead { until_tick })
                .remove::<HitBy>();
        }
        hurt.write(Hurt {
            victim: hit.victim,
            attacker,
            weapon: hit.weapon,
            damage: absorbed + wound,
            killed,
            lost,
            reward,
        });
    }
    for killer in killers {
        if let Ok((mut health, ..)) = players.get_mut(killer) {
            heal(&mut health, tuning.health_for_kill);
        }
    }
}

/// Only the living: whoever died in the same moment stays dead.
pub fn heal(health: &mut Mut<Health>, amount: f32) {
    if health.0 > 0.0 {
        let healed = Health((health.0 + amount).min(FULL_HEALTH));
        health.set_if_neq(healed);
    }
}

pub fn recover(
    mut players: Query<&mut Health, (With<Player>, Without<Dead>)>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
) {
    /// Seconds between two times, because every change has to be sent to everyone.
    const EVERY: f32 = 0.25;

    if tuning.health_recovery > 0.0 && tick.0.is_multiple_of(tick.count(EVERY)) {
        for mut health in &mut players {
            heal(&mut health, tuning.health_recovery * EVERY);
        }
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
        (&mut Health, &mut Armor),
        &mut Gun,
        &mut Pak,
        &mut Grapple,
        &mut Hammer,
        &mut Appeared,
    )>,
    tick: Res<CurrentTick>,
) {
    for (
        player,
        dead,
        spawn,
        mut position,
        mut velocity,
        (mut health, mut armor),
        mut gun,
        mut pak,
        mut grapple,
        mut hammer,
        mut seen,
    ) in &mut players
    {
        if dead.until_tick.is_none_or(|until| tick.0 <= until) {
            continue;
        }
        seen.0 = tick.0;
        position.0 = spawn.0;
        velocity.0 = Vec3::ZERO;
        *health = Health(FULL_HEALTH);
        *armor = Armor::default();
        *gun = Gun::default();
        *pak = Pak::default();
        *grapple = Grapple::default();
        *hammer = Hammer::default();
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
