//! Targets to practise on. To the rest of the game they are ordinary players.

use crate::astronaut::Paint;
use avian3d::prelude::*;
use bevy::prelude::*;
use orbifrag_core::{bots::Bot, controls::PlayerInput, map::Map, player, simulation::Simulation};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, make_way_for_bots)
        .add_systems(FixedUpdate, run_laps.before(Simulation));
}

#[derive(Component)]
pub struct Dummy;

/// With someone who shoots back there's no need for them, and bots would only shoot at them.
fn make_way_for_bots(
    mut commands: Commands,
    bots: Query<(), With<Bot>>,
    dummies: Query<Entity, With<Dummy>>,
) {
    if !bots.is_empty() {
        for dummy in &dummies {
            commands.entity(dummy).despawn();
        }
    }
}

/// Runs around its asteroid, on the circle around this axis.
#[derive(Component)]
struct Runner {
    around: Vec3,
    center: Vec3,
}

pub fn spawn(mut commands: Commands, map: Res<Map>) {
    for (i, place) in map.dummies.iter().enumerate() {
        commands.spawn((
            Dummy,
            Name::new(format!("Dummy {}", i + 1)),
            // To tell them apart, and to see that every team colour works.
            Paint::TEAMS[i % Paint::TEAMS.len()],
            player::body(map.standing(place)),
        ));
    }
    if let Some(place) = &map.runner {
        let around = map.up(place);
        let (center, ground) = map.asteroid_of(place);
        let height = ground.height(map.standing(place) - center);
        let start = ground.point(around.any_orthonormal_vector());
        let start = start + ground.up_at(start) * height;
        commands.spawn((
            Dummy,
            Name::new("Runner"),
            Runner { around, center },
            player::body(center + start),
        ));
    }
}

fn run_laps(mut runners: Query<(&Runner, &Position, &Rotation, &mut PlayerInput)>) {
    for (runner, position, rotation, mut input) in &mut runners {
        let up = rotation.0 * Vec3::Y;
        // Along the circle, easing back towards it after being knocked off course.
        let off_course = (position.0 - runner.center).dot(runner.around);
        let along = runner.around.cross(up) - runner.around * off_course * 0.1;
        input.look = Transform::default().looking_to(along, up).rotation;
        input.movement = Vec2::Y;
    }
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;
    use orbifrag_core::{
        combat::Referee,
        simulation::{self, CurrentTick, TickRate},
        tuning::Tuning,
        windowless,
    };

    use super::*;

    /// With every amount of cover, as it must not run into any.
    #[test]
    fn the_runner_keeps_running_around_its_asteroid() {
        for cover in 0..=3 {
            let mut app = App::new();
            app.add_plugins((windowless::plugin, simulation::plugin, plugin))
                .add_systems(Startup, spawn)
                .init_resource::<Referee>()
                .add_systems(FixedFirst, |mut tick: ResMut<CurrentTick>| tick.0 += 1)
                // Every update is exactly one tick.
                .insert_resource(TimeUpdateStrategy::ManualDuration(
                    TickRate::default().tick_length(),
                ));
            app.world_mut().resource_mut::<Tuning>().cover = cover as f32;
            app.finish();
            app.cleanup();
            // A lap takes 22 seconds.
            for tick in 0..TickRate::default().per_second() as usize * 25 {
                app.update();
                let world = app.world_mut();
                let mut runners = world.query::<(&Runner, &Position, &LinearVelocity)>();
                let (runner, position, velocity) = runners.single(world).unwrap();
                let from_centre = position.0 - runner.center;
                assert!((30.0..32.0).contains(&from_centre.length()));
                assert!(from_centre.dot(runner.around).abs() < 2.0);
                let speed = velocity.length();
                assert!(tick < 64 || speed > 7.0, "{speed} m/s with cover {cover}");
            }
        }
    }
}
