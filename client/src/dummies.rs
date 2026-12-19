//! Targets to practise on. To the rest of the game they are ordinary players.

use avian3d::prelude::*;
use bevy::prelude::*;
use orbifrag_core::{
    arena::ASTEROIDS,
    controls::PlayerInput,
    player::{self, RADIUS},
    simulation::Simulation,
};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn_dummies)
        .add_systems(FixedUpdate, run_laps.before(Simulation));
}

/// Runs around its asteroid, on the circle around this axis.
#[derive(Component)]
struct Runner {
    around: Vec3,
}

fn spawn_dummies(mut commands: Commands) {
    // Which asteroid, and which way out from its centre. The player starts on top of the
    // first one, looking towards the second.
    let standing = [
        (0, Vec3::new(0.12, 1.0, -0.22)),
        (0, Vec3::new(0.5, 1.0, -0.1)),
        (0, Vec3::new(0.2, 0.2, 1.0)),
        (1, Vec3::new(-0.8, 0.6, 0.3)),
        (2, Vec3::new(0.6, -0.3, 0.8)),
    ];
    for (i, (asteroid, out)) in standing.into_iter().enumerate() {
        commands.spawn((
            Name::new(format!("Dummy {}", i + 1)),
            player::body(on_surface(asteroid, out)),
        ));
    }
    commands.spawn((
        Name::new("Runner"),
        Runner {
            around: Vec3::new(1.0, 0.3, -0.4).normalize(),
        },
        player::body(on_surface(0, Vec3::new(0.4, 0.0, 1.0))),
    ));
}

fn on_surface(asteroid: usize, out: Vec3) -> Vec3 {
    let spec = &ASTEROIDS[asteroid];
    spec.position + out.normalize() * (spec.radius + RADIUS)
}

fn run_laps(mut runners: Query<(&Runner, &Position, &Rotation, &mut PlayerInput)>) {
    for (runner, position, rotation, mut input) in &mut runners {
        let up = rotation.0 * Vec3::Y;
        // Along the circle, easing back towards it after being knocked off course.
        let off_course = (position.0 - ASTEROIDS[0].position).dot(runner.around);
        let along = runner.around.cross(up) - runner.around * off_course * 0.1;
        input.look = Transform::default().looking_to(along, up).rotation;
        input.movement = Vec2::Y;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;
    use orbifrag_core::{
        combat::Referee,
        simulation::{self, CurrentTick, TICK_RATE},
        windowless,
    };

    use super::*;

    #[test]
    fn the_runner_keeps_running_around_its_asteroid() {
        let mut app = App::new();
        app.add_plugins((windowless::plugin, simulation::plugin, plugin))
            .init_resource::<Referee>()
            .add_systems(FixedFirst, |mut tick: ResMut<CurrentTick>| tick.0 += 1)
            // Every update is exactly one tick.
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / TICK_RATE,
            )));
        app.finish();
        app.cleanup();
        for _ in 0..(10.0 * TICK_RATE) as usize {
            app.update();
        }
        let world = app.world_mut();
        let mut runners = world.query::<(&Runner, &Position, &LinearVelocity)>();
        let (runner, position, velocity) = runners.single(world).unwrap();
        let from_centre = position.0 - ASTEROIDS[0].position;
        assert!(from_centre.length() < ASTEROIDS[0].radius + 2.0);
        assert!(from_centre.dot(runner.around).abs() < 5.0);
        assert!(velocity.length() > 7.0, "only {} m/s", velocity.length());
    }
}
