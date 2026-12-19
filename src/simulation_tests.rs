//! Plays the game without a window and checks that it moves the way it should.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::{prelude::*, time::TimeUpdateStrategy};

use crate::{
    TICK_RATE,
    arena::{ASTEROIDS, Attraction},
    input::PlayerInput,
    movement,
    player::{Grounded, LocalPlayer, RADIUS},
    tuning::Tuning,
};

struct Game {
    app: App,
    player: Entity,
}

impl Game {
    fn new(position: Vec3, velocity: Vec3) -> Self {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::world_serialization::WorldSerializationPlugin,
            crate::simulation,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / TICK_RATE,
        )));
        app.finish();
        app.cleanup();
        app.update();
        let mut players = app
            .world_mut()
            .query_filtered::<Entity, With<LocalPlayer>>();
        let player = players.single(app.world()).unwrap();
        let mut game = Self { app, player };
        // Physics needs a tick to forget that the player was touching the ground at the
        // spawn point. Only then does the given velocity count.
        for velocity in [Vec3::ZERO, velocity] {
            game.run(1.0 / TICK_RATE);
            game.set(Position(position));
            game.set(LinearVelocity(velocity));
        }
        game
    }

    fn set(&mut self, component: impl Component) {
        self.app
            .world_mut()
            .entity_mut(self.player)
            .insert(component);
    }

    fn get<C: Component + Clone>(&self) -> C {
        self.app.world().get::<C>(self.player).unwrap().clone()
    }

    fn input(&mut self, change: impl FnOnce(&mut PlayerInput)) {
        let mut input = self.get::<PlayerInput>();
        change(&mut input);
        self.set(input);
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * TICK_RATE) as usize {
            self.app.update();
        }
    }

    fn position(&self) -> Vec3 {
        self.get::<Position>().0
    }

    fn velocity(&self) -> Vec3 {
        self.get::<LinearVelocity>().0
    }

    /// Distance from the player's feet to an asteroid's surface.
    fn height(&self, asteroid: usize) -> f32 {
        let spec = &ASTEROIDS[asteroid];
        self.position().distance(spec.position) - spec.radius - RADIUS
    }

    /// Level with the ground, facing along the velocity turned by `yaw` radians.
    fn face_along_velocity(&mut self, yaw: f32) {
        let up = self.position().normalize();
        let forward = self.velocity().reject_from(up).normalize_or(Vec3::X);
        let forward = Quat::from_axis_angle(up, yaw) * forward;
        self.input(|input| {
            input.look = Transform::default().looking_to(forward, up).rotation;
        });
    }
}

/// Standing on the far side of the big asteroid, away from the others.
fn standing() -> Game {
    let mut game = Game::new(Vec3::new(0.0, -30.0 - RADIUS, 0.0), Vec3::ZERO);
    game.run(0.5);
    game
}

#[test]
fn standing_still_stays_put() {
    let mut game = standing();
    let start = game.position();
    game.run(5.0);
    assert!(game.get::<Grounded>().0);
    assert!(game.position().distance(start) < 0.01);
    assert!(game.height(0).abs() < 0.05, "height {}", game.height(0));
}

#[test]
fn running_goes_all_the_way_around_at_top_speed() {
    let mut game = standing();
    let start = game.position();
    game.input(|input| input.movement = Vec2::Y);
    let mut furthest = 0.0_f32;
    let mut closest_after = f32::MAX;
    let lap = std::f64::consts::TAU * 30.9 / 9.0;
    for _ in 0..((lap + 1.5) * TICK_RATE) as usize {
        game.face_along_velocity(0.0);
        game.run(1.0 / TICK_RATE);
        let away = game.position().distance(start);
        furthest = furthest.max(away);
        if furthest > 60.0 {
            closest_after = closest_after.min(away);
        }
        assert!(game.height(0) < 0.1, "left the ground");
    }
    assert!(closest_after < 1.0, "missed the start by {closest_after} m");
    assert!(
        (game.velocity().length() - 9.0).abs() < 0.3,
        "{}",
        game.velocity().length()
    );
}

#[test]
fn letting_go_of_the_keys_stops_you() {
    let mut game = standing();
    game.input(|input| input.movement = Vec2::Y);
    game.run(1.0);
    game.input(|input| input.movement = Vec2::ZERO);
    game.run(1.0);
    assert!(game.velocity().length() < 0.01);
}

#[test]
fn jumping_lands_again() {
    let mut game = standing();
    game.input(|input| input.jump = true);
    game.run(1.0 / TICK_RATE);
    game.input(|input| input.jump = false);
    game.run(0.35);
    let top = game.height(0);
    assert!((1.2..2.0).contains(&top), "jumped {top} m");
    game.run(1.0);
    assert!(game.get::<Grounded>().0);
}

/// Runs, then hops while strafing and turning into the strafe, like a Quake player.
fn bunny_hop(seconds: f64) -> Game {
    let mut game = standing();
    game.input(|input| input.movement = Vec2::Y);
    game.run(1.0);
    game.input(|input| input.jump = true);
    for tick in 0..(seconds * TICK_RATE) as usize {
        // Swap sides every half second. Steering goes nearly square to the velocity.
        let side = if (tick / 32).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        game.input(|input| input.movement = Vec2::new(side, 0.0));
        game.face_along_velocity(-side * 0.03);
        game.run(1.0 / TICK_RATE);
    }
    game
}

#[test]
fn bunny_hopping_beats_running() {
    let speed = bunny_hop(6.0).velocity().length();
    assert!(speed > 12.0, "only reached {speed} m/s");
}

#[test]
fn the_same_inputs_give_the_same_result() {
    assert_eq!(bunny_hop(3.0).position(), bunny_hop(3.0).position());
}

#[test]
fn boots_off_nothing_changes_your_momentum() {
    let velocity = Vec3::new(3.0, -12.0, 5.0);
    let start = Vec3::new(0.0, -60.0, 0.0);
    let mut game = Game::new(start, velocity);
    game.input(|input| {
        input.boots = false;
        input.movement = Vec2::ONE;
        input.jump = true;
    });
    game.run(5.0);
    assert_eq!(game.velocity(), velocity);
    assert!(game.position().distance(start + velocity * 5.0) < 0.05);
}

#[test]
fn boots_always_bring_you_back_without_steering() {
    // Drifting past at every angle, from close by to the far reaches of the arena.
    for distance in [45.0, 80.0, 150.0] {
        for velocity in [
            Vec3::ZERO,
            Vec3::X * 12.0,
            Vec3::X * 25.0,
            Vec3::new(10.0, -20.0, 5.0),
        ] {
            let mut game = Game::new(Vec3::NEG_Y * distance, velocity);
            let mut seconds = 0.0;
            while !game.get::<Grounded>().0 {
                game.run(0.25);
                seconds += 0.25;
                assert!(seconds < 25.0, "still up from {distance} m at {velocity}");
            }
        }
    }
}

#[test]
fn drifting_out_of_the_arena_respawns_you() {
    let mut game = Game::new(Vec3::NEG_Y * 250.0, Vec3::NEG_Y * 60.0);
    game.input(|input| input.boots = false);
    game.run(3.0);
    assert!(game.height(0) < 1.0, "{} m up", game.height(0));
}

#[test]
fn pull_fades_with_height_as_the_config_file_says() {
    let pull = |height: f32, gravity_falloff: f32| {
        let attraction = Attraction {
            asteroid: Entity::PLACEHOLDER,
            radius: 30.0,
            up: Vec3::Y,
            height: height + RADIUS,
        };
        let tuning = Tuning {
            gravity: 18.0,
            gravity_minimum: 1.0,
            gravity_falloff,
            ..default()
        };
        movement::pull(&attraction, &tuning)
    };
    for falloff in [0.0, 1.0, 1.4, 2.0] {
        assert_eq!(pull(0.0, falloff), 18.0, "full strength on the ground");
    }
    assert_eq!(pull(60.0, 0.0), 18.0);
    assert!((pull(60.0, 1.0) - 6.0).abs() < 1e-3);
    assert!((pull(60.0, 2.0) - 2.0).abs() < 1e-3);
    assert_eq!(pull(5000.0, 2.0), 1.0, "never below the minimum");
}
