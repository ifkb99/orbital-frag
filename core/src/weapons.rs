//! The rocket launcher and the shotgun.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::{
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use crate::{
    combat::{Dead, Health, Hit, Hits},
    controls::PlayerInput,
    player::{self, EYE_OFFSET, Player},
    simulation::CurrentTick,
    tuning::Tuning,
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Announced>()
        .add_message::<Shot>()
        .add_message::<Exploded>();
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Reflect)]
pub enum Weapon {
    #[default]
    RocketLauncher,
    Shotgun,
}

/// When the player can shoot again. Both weapons share it, so switching back and
/// forth is never a way to shoot faster.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Gun {
    ready_at_tick: u32,
}

/// A player's rockets in flight. They are notes on the player rather than things of
/// their own, so rewinding a player for networking rewinds their rockets too.
#[derive(Component, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rockets(pub Vec<Rocket>);

/// Never changes in flight: where it is follows from when it was fired.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rocket {
    pub start: Vec3,
    /// The way the player was looking.
    pub aim: Quat,
    pub speed: f32,
    /// Also tells a player's rockets apart, as nobody fires two in one tick.
    pub fired_at: u32,
}

impl Rocket {
    pub fn position_after(&self, seconds: f32) -> Vec3 {
        self.start + self.aim * Vec3::NEG_Z * self.speed * seconds
    }
}

/// Which shots and explosions were already shown, by who fired and when. Networking
/// replays recent ticks to correct mistakes, and that shouldn't flash and bang all over
/// again.
#[derive(Resource, Default)]
pub struct Announced {
    shots: HashSet<(Entity, u32)>,
    /// And where they were.
    explosions: HashMap<(Entity, u32), Vec3>,
}

impl Announced {
    /// Longer than any rocket flies and any replay goes back.
    const REMEMBER_TICKS: u32 = 1000;

    /// Whether this is news. It isn't anymore the next time.
    pub fn is_new_shot(&mut self, shooter: Entity, fired_at: u32, now: u32) -> bool {
        self.shots
            .retain(|(_, fired_at)| now.saturating_sub(*fired_at) < Self::REMEMBER_TICKS);
        self.shots.insert((shooter, fired_at))
    }

    /// Whether this is news. If it turns out that a rocket didn't go off where it was shown
    /// to, then the real explosion is news as well.
    pub fn is_new_explosion(&mut self, explosion: &Exploded, now: u32) -> bool {
        const SAME_PLACE: f32 = 2.0;
        self.explosions
            .retain(|(_, fired_at), _| now.saturating_sub(*fired_at) < Self::REMEMBER_TICKS);
        let rocket = (explosion.shooter, explosion.fired_at);
        match self.explosions.get(&rocket) {
            Some(shown) if shown.distance(explosion.at) < SAME_PLACE => false,
            _ => {
                self.explosions.insert(rocket, explosion.at);
                true
            }
        }
    }
}

/// Someone fired. For showing it on screen; the simulation doesn't listen.
#[derive(Message, Debug, Clone, Serialize, Deserialize)]
pub struct Shot {
    pub shooter: Entity,
    pub fired_at: u32,
    pub from: Vec3,
    /// Where each pellet ended up. Empty for a rocket.
    pub pellets: Vec<Vec3>,
}

/// A rocket went off. Also only for showing it.
#[derive(Message, Debug, Clone, Serialize, Deserialize)]
pub struct Exploded {
    pub shooter: Entity,
    pub fired_at: u32,
    pub at: Vec3,
}

const PELLETS: usize = 12;
const PELLET_RANGE: f32 = 200.0;
const ROCKET_LIFETIME: f32 = 8.0;

pub fn fire(
    mut players: Query<
        (
            Entity,
            &PlayerInput,
            &Position,
            &Rotation,
            &mut LinearVelocity,
            &mut Gun,
            &mut Rockets,
        ),
        (With<Player>, Without<Dead>),
    >,
    targets: Query<(), With<Health>>,
    space: SpatialQuery,
    mut hits: ResMut<Hits>,
    mut shots: MessageWriter<Shot>,
    mut announced: ResMut<Announced>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    for (shooter, input, position, rotation, mut velocity, mut gun, mut rockets) in &mut players {
        if !input.fire || tick.0 < gun.ready_at_tick {
            continue;
        }
        let eye = position.0 + rotation.0 * Vec3::Y * EYE_OFFSET;
        let aim = input.look * Vec3::NEG_Z;
        let mut pellets = Vec::new();

        let (recoil, delay) = match input.weapon {
            Weapon::RocketLauncher => {
                // Rockets go exactly where you aim, whatever your own speed, as in Quake.
                rockets.0.push(Rocket {
                    start: eye,
                    aim: input.look,
                    speed: tuning.rocket_speed,
                    fired_at: tick.0,
                });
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
                        weapon: Some(Weapon::Shotgun),
                        damage,
                        push,
                    });
                }
                (tuning.shotgun_recoil, tuning.shotgun_delay)
            }
        };

        velocity.0 -= aim * recoil;
        gun.ready_at_tick = tick.0 + (delay / time.delta_secs()).round().max(1.0) as u32;
        if announced.is_new_shot(shooter, tick.0, tick.0) {
            shots.write(Shot {
                shooter,
                fired_at: tick.0,
                from: eye,
                pellets,
            });
        }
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
    mut shooters: Query<(Entity, &mut Rockets)>,
    players: Query<(Entity, &Position), (With<Health>, Without<Dead>)>,
    space: SpatialQuery,
    mut hits: ResMut<Hits>,
    mut explosions: MessageWriter<Exploded>,
    mut announced: ResMut<Announced>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    for (owner, mut rockets) in &mut shooters {
        let mut gone = Vec::new();
        for rocket in &rockets.0 {
            let age = tick.0.saturating_sub(rocket.fired_at) as f32 * dt;
            let from = rocket.position_after(age);
            let step = rocket.position_after(age + dt) - from;
            let Ok((direction, distance)) = Dir3::new_and_length(step) else {
                gone.push(rocket.fired_at);
                continue;
            };
            // Check the whole path, so that a fast rocket can't skip through anything.
            let filter = SpatialQueryFilter::from_excluded_entities([owner]);
            let Some(hit) = space.cast_ray(from, direction, distance, true, &filter) else {
                if age > ROCKET_LIFETIME {
                    gone.push(rocket.fired_at);
                }
                continue;
            };

            let at = from + direction * hit.distance;
            gone.push(rocket.fired_at);
            let explosion = Exploded {
                shooter: owner,
                fired_at: rocket.fired_at,
                at,
            };
            if announced.is_new_explosion(&explosion, tick.0) {
                explosions.write(explosion);
            }
            for (victim, position) in &players {
                let away = position.0 - at;
                // Measured to the body's surface, so a direct hit is always full strength.
                let gap = (away.length() - player::RADIUS).max(0.0);
                let strength = 1.0 - gap / tuning.rocket_blast_radius.max(0.01);
                if strength <= 0.0 {
                    continue;
                }
                let own = if victim == owner {
                    tuning.rocket_self_damage
                } else {
                    1.0
                };
                hits.0.push(Hit {
                    victim,
                    attacker: Some(owner),
                    weapon: Some(Weapon::RocketLauncher),
                    damage: tuning.rocket_damage * strength * own,
                    push: away.normalize_or(-*direction) * tuning.rocket_knockback * strength,
                });
            }
        }
        // Only touch the list when it changes, so that it's only sent when it changes.
        if !gone.is_empty() {
            rockets.0.retain(|rocket| !gone.contains(&rocket.fired_at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explosion_is_shown_once_unless_it_was_really_elsewhere() {
        let mut announced = Announced::default();
        let mut is_new = |fired_at, at| {
            let explosion = Exploded {
                shooter: Entity::PLACEHOLDER,
                fired_at,
                at,
            };
            announced.is_new_explosion(&explosion, 100)
        };
        assert!(is_new(90, Vec3::ZERO));
        assert!(!is_new(90, Vec3::X * 0.3));
        assert!(is_new(90, Vec3::X * 20.0));
        assert!(!is_new(90, Vec3::X * 20.0));
        assert!(is_new(91, Vec3::ZERO));
    }
}
