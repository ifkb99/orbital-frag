//! The asteroids as the simulation sees them. How they look is up to the client.

use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};

pub fn plugin(app: &mut App) {
    // Space has no "down". Boots pull each player individually.
    app.insert_resource(Gravity::ZERO)
        .add_systems(Startup, spawn_asteroids);
}

/// The middle of the arena, for judging how far away something has drifted.
pub const CENTER: Vec3 = Vec3::new(15.0, 25.0, -35.0);

/// A sphere you can stand on.
#[derive(Component, Debug)]
pub struct Asteroid {
    pub radius: f32,
}

pub struct AsteroidSpec {
    pub name: &'static str,
    pub position: Vec3,
    pub radius: f32,
}

pub const ASTEROIDS: [AsteroidSpec; 3] = [
    AsteroidSpec {
        name: "Big asteroid",
        position: Vec3::ZERO,
        radius: 30.0,
    },
    AsteroidSpec {
        name: "Medium asteroid",
        position: Vec3::new(85.0, 25.0, -40.0),
        radius: 20.0,
    },
    AsteroidSpec {
        name: "Small asteroid",
        position: Vec3::new(-35.0, 60.0, -65.0),
        radius: 14.0,
    },
];

fn spawn_asteroids(mut commands: Commands) {
    for spec in &ASTEROIDS {
        commands.spawn((
            Name::new(spec.name),
            Asteroid {
                radius: spec.radius,
            },
            RigidBody::Static,
            Collider::sphere(spec.radius),
            Friction::ZERO,
            Restitution::ZERO,
            Position(spec.position),
            Transform::from_translation(spec.position),
        ));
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
    pub radius: f32,
    /// Directly away from the asteroid's centre.
    pub up: Vec3,
    /// Distance from the surface.
    pub height: f32,
}

impl AsteroidField<'_, '_> {
    /// The asteroid with the closest surface.
    pub fn attraction(&self, from: Vec3) -> Option<Attraction> {
        self.asteroids
            .iter()
            .map(|(asteroid, position, &Asteroid { radius })| {
                let offset = from - position.0;
                Attraction {
                    asteroid,
                    radius,
                    up: offset.try_normalize().unwrap_or(Vec3::Y),
                    height: offset.length() - radius,
                }
            })
            .min_by(|a, b| a.height.total_cmp(&b.height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asteroids_have_room_to_fly_between_them() {
        for (i, a) in ASTEROIDS.iter().enumerate() {
            for b in &ASTEROIDS[i + 1..] {
                let gap = a.position.distance(b.position) - a.radius - b.radius;
                assert!(gap > 30.0, "{} and {} are {gap} m apart", a.name, b.name);
            }
        }
    }
}
