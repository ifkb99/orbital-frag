//! The [`Map`] as the simulation sees it: what's solid, what pulls, and what you can stand
//! on. How it looks is up to the client.

use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};

use crate::{
    grapple::Grapple,
    ground::Ground,
    map::{AsteroidSpec, Built, MOST_COVER, Map, MapTrouble},
    maps::Atlas,
    player::{Footing, Player, RADIUS, SpawnPoint},
    rules, shapes,
    tuning::Tuning,
};

pub fn plugin(app: &mut App) {
    // Space has no "down". Boots pull each player individually.
    app.insert_resource(Gravity::ZERO)
        .init_resource::<Map>()
        .init_resource::<MapTrouble>()
        .init_resource::<Atlas>()
        .init_resource::<Rebuilt>()
        .add_systems(Startup, build)
        // Not in a tick, because replays of old ticks shouldn't build anything.
        .add_systems(PreUpdate, build);
}

/// Something round to stand on, and the only thing that boots pull towards.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Asteroid {
    pub ground: Ground,
    pub color: [f32; 3],
}

/// Everything that never moves: asteroids and [`Built`] things.
#[derive(Component)]
pub struct Solid;

/// Marked as changed when there's something new to bump into.
#[derive(Resource, Default)]
pub struct Rebuilt;

fn solid(name: String, collider: Collider, position: Vec3, rotation: Quat) -> impl Bundle {
    (
        Name::new(name),
        Solid,
        RigidBody::Static,
        collider,
        Friction::ZERO,
        Restitution::ZERO,
        Position(position),
        Rotation(rotation),
        Transform::from_translation(position).with_rotation(rotation),
    )
}

/// Asteroids take a while to draw, so they stay when only other things change.
fn build(
    mut commands: Commands,
    map: Res<Map>,
    tuning: Res<Tuning>,
    asteroids: Query<Entity, With<Asteroid>>,
    structures: Query<Entity, With<Built>>,
    mut grapples: Query<&mut Grapple>,
    mut rebuilt: ResMut<Rebuilt>,
    mut last_asteroids: Local<Vec<AsteroidSpec>>,
    mut last_built: Local<Vec<Built>>,
) {
    if !map.is_changed() && !tuning.is_changed() {
        return;
    }
    let cover = tuning.cover.round().clamp(0.0, MOST_COVER.into()) as u8;
    let built: Vec<_> = map.built(cover).collect();
    if *last_asteroids == map.asteroids && *last_built == built {
        return;
    }
    if *last_asteroids != map.asteroids {
        for old in &asteroids {
            commands.entity(old).despawn();
        }
        for spec in &map.asteroids {
            let &AsteroidSpec {
                position, color, ..
            } = spec;
            let ground = spec.ground();
            commands.spawn((
                Asteroid { ground, color },
                solid(
                    spec.name.clone(),
                    ground.collider(),
                    position,
                    Quat::IDENTITY,
                ),
            ));
        }
    }
    for old in &structures {
        commands.entity(old).despawn();
    }
    for it in &built {
        commands.spawn((
            it.clone(),
            solid(
                format!("{:?}", it.kind),
                shapes::collider(&it.parts),
                it.position,
                it.rotation,
            ),
        ));
    }
    // What they were hooked on to may be gone.
    for mut grapple in &mut grapples {
        grapple.set_if_neq(Grapple::default());
    }
    last_asteroids.clone_from(&map.asteroids);
    *last_built = built;
    rebuilt.set_changed();
}

/// Moves whoever is inside something that was just built, or everyone if it's another map, and
/// forgets about places to start that are gone. Only on the host.
pub fn make_room(
    rebuilt: Res<Rebuilt>,
    map: Res<Map>,
    mut atlas: ResMut<Atlas>,
    solids: Query<(&Position, &Rotation, &Collider), (With<Solid>, Without<Player>)>,
    mut players: Query<(&mut Position, &mut LinearVelocity, &mut SpawnPoint), With<Player>>,
) {
    if !rebuilt.is_changed() {
        return;
    }
    let everyone = std::mem::take(&mut atlas.everyone_moves);
    let is_start = |place: Vec3| (0..map.starts.len()).any(|n| map.start(n) == place);
    let mut taken: Vec<Vec3> = players.iter().map(|(position, ..)| position.0).collect();
    for (i, (mut position, mut velocity, mut spawn)) in players.iter_mut().enumerate() {
        if !is_start(spawn.0) {
            spawn.0 = map.start(i);
        }
        let stuck = solids.iter().any(|(at, rotation, collider)| {
            collider.distance_to_point(at.0, *rotation, position.0, true) < RADIUS / 2.0
        });
        if everyone {
            spawn.0 = map.start(i);
            position.0 = spawn.0;
            velocity.0 = Vec3::ZERO;
        } else if stuck {
            let others = (taken.iter().enumerate()).filter(|(other, _)| *other != i);
            let place = rules::safest_place(&map, others.map(|(_, place)| *place));
            position.0 = place.unwrap_or(map.start(i));
            velocity.0 = Vec3::ZERO;
            taken[i] = position.0;
        }
    }
}

/// Answers "what is pulling this player?", and nothing else in the game decides that.
#[derive(SystemParam)]
pub struct AsteroidField<'w, 's> {
    asteroids: Query<'w, 's, (Entity, &'static Position, &'static Asteroid)>,
}

#[derive(Debug, Clone, Copy)]
pub struct Attraction {
    pub asteroid: Entity,
    /// Of a ball as big as the asteroid.
    pub radius: f32,
    /// Directly away from the nearest point of the ground.
    pub up: Vec3,
    /// Distance from the surface.
    pub height: f32,
}

impl AsteroidField<'_, '_> {
    /// The asteroid with the closest surface.
    pub fn attraction(&self, from: Vec3) -> Option<Attraction> {
        let asteroids = self.asteroids.iter();
        strongest(
            asteroids.map(|(it, at, asteroid)| (it, at.0, asteroid.ground)),
            from,
        )
    }
}

/// Of asteroids with their middle and their ground. Bots ask it about places where they
/// aren't yet.
pub fn strongest(
    asteroids: impl Iterator<Item = (Entity, Vec3, Ground)>,
    from: Vec3,
) -> Option<Attraction> {
    // Bots ask this thousands of times a tick. So only the nearest one gets its way up, which
    // takes a division, and stretched ones are only looked at if they could be the nearest.
    let mut nearest: Option<(Entity, Ground, Vec3, Option<Vec3>, f32)> = None;
    for (asteroid, position, ground) in asteroids {
        let offset = from - position;
        let distance = offset.length();
        let least = nearest.map_or(f32::INFINITY, |it| it.4);
        if ground.is_ball() {
            let height = distance - ground.radius;
            if height < least {
                nearest = Some((asteroid, ground, offset, None, height));
            }
        } else if distance - ground.reach() < least {
            let (up, height) = ground.above(offset);
            if height < least {
                nearest = Some((asteroid, ground, offset, Some(up), height));
            }
        }
    }
    let (asteroid, ground, offset, up, height) = nearest?;
    Some(Attraction {
        asteroid,
        radius: ground.radius,
        up: up.unwrap_or_else(|| offset.try_normalize().unwrap_or(Vec3::Y)),
        height,
    })
}

/// Feet closer than this to the ground, in m, count as standing on it.
pub const REACH: f32 = 0.1;
/// Anything steeper is a wall. The cosine of 46 degrees.
pub const FLAT_ENOUGH: f32 = 0.695;

/// Finds out what everyone is standing on. It has to run in every tick before anything
/// that reads [`Footing`], so that there's nothing to rewind.
pub fn find_footing(
    mut players: Query<(&Position, &mut Footing), With<Player>>,
    field: AsteroidField,
    structures: Query<(), With<Built>>,
    space: SpatialQuery,
) {
    /// A little smaller than the body, so that it doesn't start out touching the ground, or
    /// the wall next to it.
    const SMALLER: f32 = 0.05;

    let feet = Collider::sphere(RADIUS - SMALLER);
    let reach = ShapeCastConfig::from_max_distance(REACH + SMALLER);
    let anyone = SpatialQueryFilter::default();
    for (position, mut footing) in &mut players {
        footing.0 = field.attraction(position.0).and_then(|attraction| {
            let up = attraction.up;
            if attraction.height - RADIUS < REACH {
                return Some(up);
            }
            let down = Dir3::new(-up).ok()?;
            let built = |entity| structures.contains(entity);
            let hit = space.cast_shape_predicate(
                &feet,
                position.0,
                Quat::IDENTITY,
                down,
                &reach,
                &anyone,
                &built,
            )?;
            (hit.normal1.dot(up) > FLAT_ENOUGH).then_some(hit.normal1)
        });
    }
}
