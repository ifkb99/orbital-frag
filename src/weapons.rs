//! The rocket launcher and the shotgun.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::{platform::collections::HashMap, prelude::*};

use crate::{
    combat::{Dead, Health, Hit, Hits},
    input::PlayerInput,
    player::{self, EYE_OFFSET, Player},
    tuning::Tuning,
};

pub fn plugin(app: &mut App) {
    app.add_message::<Shot>().add_message::<Exploded>();
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Weapon {
    #[default]
    RocketLauncher,
    Shotgun,
}

/// Ticks until the player can shoot again. Both weapons share it, so switching back
/// and forth is never a way to shoot faster.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct Gun {
    ready_in: u32,
}

#[derive(Component, Debug)]
pub struct Rocket {
    owner: Entity,
    velocity: Vec3,
    ticks_left: u32,
}

/// Someone fired. For showing it on screen; the simulation doesn't listen.
#[derive(Message, Debug, Clone)]
pub struct Shot {
    pub shooter: Entity,
    pub from: Vec3,
    /// Where each pellet ended up. Empty for a rocket.
    pub pellets: Vec<Vec3>,
}

/// A rocket went off. Also only for showing it.
#[derive(Message, Debug, Clone)]
pub struct Exploded {
    pub at: Vec3,
}

const PELLETS: usize = 12;
const PELLET_RANGE: f32 = 200.0;
const ROCKET_LIFETIME: f32 = 8.0;

pub fn fire(
    mut commands: Commands,
    mut players: Query<
        (
            Entity,
            &PlayerInput,
            &Position,
            &Rotation,
            &mut LinearVelocity,
            &mut Gun,
        ),
        (With<Player>, Without<Dead>),
    >,
    targets: Query<(), With<Health>>,
    space: SpatialQuery,
    mut hits: ResMut<Hits>,
    mut shots: MessageWriter<Shot>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    for (shooter, input, position, rotation, mut velocity, mut gun) in &mut players {
        gun.ready_in = gun.ready_in.saturating_sub(1);
        if !input.fire || gun.ready_in > 0 {
            continue;
        }
        let eye = position.0 + rotation.0 * Vec3::Y * EYE_OFFSET;
        let aim = input.look * Vec3::NEG_Z;
        let mut pellets = Vec::new();

        let (recoil, delay) = match input.weapon {
            Weapon::RocketLauncher => {
                // Rockets go exactly where you aim, whatever your own speed, as in Quake.
                commands.spawn((
                    Name::new("Rocket"),
                    Rocket {
                        owner: shooter,
                        velocity: aim * tuning.rocket_speed,
                        ticks_left: (ROCKET_LIFETIME / time.delta_secs()) as u32,
                    },
                    Transform::from_translation(eye).with_rotation(input.look),
                    TransformInterpolation,
                ));
                (tuning.rocket_recoil, tuning.rocket_delay)
            }
            Weapon::Shotgun => {
                let filter = SpatialQueryFilter::from_excluded_entities([shooter]);
                let mut victims = HashMap::<Entity, (f32, Vec3)>::default();
                for direction in pellet_directions(input.look, tuning.shotgun_spread) {
                    let hit = space.cast_ray(eye, direction, PELLET_RANGE, true, &filter);
                    let distance = hit.map_or(PELLET_RANGE, |hit| hit.distance);
                    pellets.push(eye + direction * distance);
                    if let Some(hit) = hit
                        && targets.contains(hit.entity)
                    {
                        let (damage, push) = victims.entry(hit.entity).or_default();
                        *damage += tuning.shotgun_damage;
                        *push += direction * tuning.shotgun_knockback;
                    }
                }
                // A fixed order, so that every machine gets the same result.
                let mut victims: Vec<_> = victims.into_iter().collect();
                victims.sort_by_key(|(victim, _)| *victim);
                for (victim, (damage, push)) in victims {
                    hits.0.push(Hit {
                        victim,
                        attacker: Some(shooter),
                        damage,
                        push,
                    });
                }
                (tuning.shotgun_recoil, tuning.shotgun_delay)
            }
        };

        velocity.0 -= aim * recoil;
        gun.ready_in = (delay / time.delta_secs()).round().max(1.0) as u32;
        shots.write(Shot {
            shooter,
            from: eye,
            pellets,
        });
    }
}

/// The same even pattern every time, so a good aim is always rewarded.
fn pellet_directions(look: Quat, spread_degrees: f32) -> impl Iterator<Item = Dir3> {
    let widest = spread_degrees.clamp(0.0, 80.0).to_radians().tan();
    // Turning by the golden angle each time spreads points evenly over a disc.
    let golden_angle = PI * (3.0 - 5.0_f32.sqrt());
    (0..PELLETS).filter_map(move |i| {
        let out = widest * ((i as f32 + 0.5) / PELLETS as f32).sqrt();
        let (sin, cos) = (i as f32 * golden_angle).sin_cos();
        Dir3::new(look * Vec3::new(out * cos, out * sin, -1.0)).ok()
    })
}

pub fn fly_rockets(
    mut commands: Commands,
    mut rockets: Query<(Entity, &mut Rocket, &mut Transform)>,
    players: Query<(Entity, &Position), (With<Health>, Without<Dead>)>,
    space: SpatialQuery,
    mut hits: ResMut<Hits>,
    mut explosions: MessageWriter<Exploded>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    for (entity, mut rocket, mut transform) in &mut rockets {
        let step = rocket.velocity * time.delta_secs();
        let Ok((direction, distance)) = Dir3::new_and_length(step) else {
            commands.entity(entity).despawn();
            continue;
        };
        // Check the whole path, so that a fast rocket can't skip through anything.
        let filter = SpatialQueryFilter::from_excluded_entities([rocket.owner]);
        let Some(hit) = space.cast_ray(transform.translation, direction, distance, true, &filter)
        else {
            transform.translation += step;
            rocket.ticks_left = rocket.ticks_left.saturating_sub(1);
            if rocket.ticks_left == 0 {
                commands.entity(entity).despawn();
            }
            continue;
        };

        let at = transform.translation + direction * hit.distance;
        commands.entity(entity).despawn();
        explosions.write(Exploded { at });
        for (victim, position) in &players {
            let away = position.0 - at;
            // Measured to the body's surface, so a direct hit is always full strength.
            let gap = (away.length() - player::RADIUS).max(0.0);
            let strength = 1.0 - gap / tuning.rocket_blast_radius.max(0.01);
            if strength <= 0.0 {
                continue;
            }
            let own = if victim == rocket.owner {
                tuning.rocket_self_damage
            } else {
                1.0
            };
            hits.0.push(Hit {
                victim,
                attacker: Some(rocket.owner),
                damage: tuning.rocket_damage * strength * own,
                push: away.normalize_or(-*direction) * tuning.rocket_knockback * strength,
            });
        }
    }
}
