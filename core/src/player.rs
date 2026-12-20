//! The player's body, and where it appears.

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    arena::ASTEROIDS,
    combat::{FULL_HEALTH, Health},
    controls::PlayerInput,
    grapple::Grapple,
    pak::Pak,
    rules::Score,
    weapons::{Gun, InFlight},
};

/// The body is a ball, so turning upright on a curved surface can never push part of
/// it into the ground. Its rotation records which way the player's own "up" is.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[require(PlayerInput, Grounded, Appeared)]
pub struct Player;

/// The player controlled by this machine's keyboard and mouse.
#[derive(Component)]
pub struct LocalPlayer;

pub const RADIUS: f32 = 0.9;
/// How far the eyes are above the middle of the body, inside the ball.
pub const EYE_OFFSET: f32 = 0.7;

/// From 0. Players get the lowest one that's free. Only the host knows them.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Number(pub usize);

/// Where this player appears next: after dying, or when the match starts.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpawnPoint(pub Vec3);

/// The tick on which they last appeared somewhere. Each machine works it out for itself.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Appeared(pub u32);

/// How many places there are to appear.
pub const PLACES: usize = 8;

/// The places to appear, spread out over the asteroids. The first is on top of the big one.
pub fn spawn_point(number: usize) -> Vec3 {
    let places: [_; PLACES] = [
        (0, Vec3::Y),
        (0, Vec3::new(1.0, -0.2, -0.3)),
        (1, Vec3::new(-0.6, 0.8, 0.2)),
        (2, Vec3::new(0.3, -0.5, 0.9)),
        (0, Vec3::new(-0.9, 0.1, 0.5)),
        (1, Vec3::new(0.2, -0.7, 0.7)),
        (0, Vec3::new(-0.1, -1.0, 0.2)),
        (2, Vec3::new(-0.2, 0.9, -0.4)),
    ];
    let (asteroid, out) = places[number % places.len()];
    let spec = &ASTEROIDS[asteroid];
    spec.position + out.normalize() * (spec.radius + RADIUS)
}

/// Everything the simulation needs, with nothing that needs a window. Without anyone
/// changing its [`PlayerInput`], it just stands there with its boots on.
pub fn body(position: Vec3) -> impl Bundle {
    (
        Player,
        Health(FULL_HEALTH),
        Gun::default(),
        InFlight::default(),
        Pak::default(),
        Grapple::default(),
        SpawnPoint(position),
        Score::default(),
        Position(position),
        Rotation::default(),
        Transform::from_translation(position),
        physics(),
    )
}

/// The part that never changes, so it isn't sent to other machines. They add it
/// themselves.
pub fn physics() -> impl Bundle {
    (
        RigidBody::Dynamic,
        Collider::sphere(RADIUS),
        LockedAxes::ROTATION_LOCKED,
        Friction::ZERO.with_combine_rule(CoefficientCombine::Min),
        Restitution::ZERO.with_combine_rule(CoefficientCombine::Min),
        SleepingDisabled,
    )
}

/// Whether the boots are holding on to the ground.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct Grounded(pub bool);
