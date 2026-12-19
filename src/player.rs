//! The player's body, and where it appears.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    arena::{self, ASTEROIDS},
    input::PlayerInput,
    tuning::Tuning,
};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn_local_player)
        .add_systems(FixedUpdate, respawn_lost_players);
}

/// The body is a ball, so turning upright on a curved surface can never push part of
/// it into the ground. Its rotation records which way the player's own "up" is.
#[derive(Component)]
pub struct Player;

/// The player controlled by this machine's keyboard and mouse.
#[derive(Component)]
pub struct LocalPlayer;

pub const RADIUS: f32 = 0.9;
/// How far the eyes are above the middle of the body, inside the ball.
pub const EYE_OFFSET: f32 = 0.7;

/// On top of the big asteroid.
fn spawn_point() -> Vec3 {
    ASTEROIDS[0].position + Vec3::Y * (ASTEROIDS[0].radius + RADIUS)
}

/// Everything the simulation needs, with nothing that needs a window.
pub fn body(position: Vec3) -> impl Bundle {
    (
        Player,
        PlayerInput::default(),
        Grounded::default(),
        Transform::from_translation(position),
        RigidBody::Dynamic,
        Collider::sphere(RADIUS),
        LockedAxes::ROTATION_LOCKED,
        Friction::ZERO.with_combine_rule(CoefficientCombine::Min),
        Restitution::ZERO.with_combine_rule(CoefficientCombine::Min),
        SleepingDisabled,
        TransformInterpolation,
    )
}

/// Whether the boots are holding on to the ground.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct Grounded(pub bool);

fn spawn_local_player(mut commands: Commands) {
    let start = spawn_point();
    // Level, and facing the medium asteroid.
    let toward = (ASTEROIDS[1].position - start).with_y(0.0);
    commands
        .spawn((Name::new("Local player"), LocalPlayer, body(start)))
        .insert(PlayerInput {
            look: Transform::default().looking_to(toward, Vec3::Y).rotation,
            ..default()
        });
}

fn respawn_lost_players(
    mut players: Query<(&mut Position, &mut LinearVelocity), With<Player>>,
    tuning: Res<Tuning>,
) {
    for (mut position, mut velocity) in &mut players {
        if position.distance(arena::CENTER) > tuning.arena_radius {
            info!("A player drifted out of the arena and respawned");
            position.0 = spawn_point();
            velocity.0 = Vec3::ZERO;
        }
    }
}
