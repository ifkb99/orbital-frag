//! Quake-style movement, with "down" wherever the boots are pulling.
//!
//! Runs once per simulation tick and depends only on [`PlayerInput`] and the player's
//! own components, so that networking can replay it.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    arena::{AsteroidField, Attraction},
    combat::Dead,
    controls::PlayerInput,
    grapple::Grapple,
    pak::Pak,
    player::{self, Footing, Grounded, Player},
    simulation::{CurrentTick, STEPS},
    tuning::Tuning,
};

/// Moving away from the ground faster than this, in m/s, is leaving it.
const LEAVING_SPEED: f32 = 2.0;
/// How fast the body turns upright when the boots catch something, in radians/s.
const UPRIGHT_SPEED: f32 = 8.0;

pub fn move_players(
    mut players: Query<
        (
            &PlayerInput,
            &Position,
            &mut Rotation,
            &mut LinearVelocity,
            &Footing,
            &mut Grounded,
            &Pak,
            &Grapple,
        ),
        (With<Player>, Without<Dead>),
    >,
    field: AsteroidField,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    for (input, position, mut rotation, mut velocity, footing, mut grounded, pak, grapple) in
        &mut players
    {
        // With the boots off nothing touches your momentum.
        grounded.0 = false;
        if !input.boots {
            continue;
        }
        let Some(attraction) = field.attraction(position.0) else {
            continue;
        };
        let up = attraction.up;
        rotation.0 = turned_upright(rotation.0, up, UPRIGHT_SPEED * dt);
        if grapple.hook.is_some() && footing.0.is_none() {
            // The boots would only work against the rope.
            continue;
        }
        let pushed = pak.pushing(*tick, &tuning).is_some();
        (velocity.0, grounded.0) = with_boots(
            input,
            velocity.0,
            footing.0,
            &attraction,
            pushed,
            *tick,
            &tuning,
            dt,
        );
    }
}

/// The velocity after a tick with the boots on, and whether they're holding on to the
/// ground. Bots look ahead with this too, so they always know the rules as they are now.
pub fn with_boots(
    input: &PlayerInput,
    velocity: Vec3,
    footing: Option<Vec3>,
    attraction: &Attraction,
    pushed: bool,
    tick: CurrentTick,
    tuning: &Tuning,
    dt: f32,
) -> (Vec3, bool) {
    let up = attraction.up;
    let pull = pull(attraction, tuning);
    let mut grounded = false;

    let standing = footing.filter(|floor| velocity.dot(*floor) < LEAVING_SPEED);
    // On a ramp you run along it, and the boots hold on to it, so that you don't slide
    // down. Jumps go straight up from everywhere.
    let up = standing.filter(|_| !input.jump).unwrap_or(up);
    let standing = standing.is_some();

    // Split the velocity, so that climbing and falling never affect steering.
    let mut rising = velocity.dot(up);
    let mut sliding = velocity - up * rising;
    let steer = steering(input, up);

    if standing && input.jump {
        // Skipping friction on this tick is what lets bunny hopping keep its speed.
        rising = tuning.jump_speed;
    } else if standing {
        grounded = true;
        // The jump pak pushes you over the ground, not against it.
        if !pushed {
            sliding = slowed_by_friction(sliding, tuning, dt);
        }
        let top_speed = tuning.run_speed * steer.length();
        let gain = tuning.run_acceleration * tuning.run_speed * dt;
        sliding = accelerated(sliding, steer, top_speed, gain);
    }
    if !grounded {
        // The boots steer by pushing against the asteroid, so they lose grip with height.
        let grip = if tuning.gravity > 0.0 {
            (pull / tuning.gravity).min(1.0)
        } else {
            0.0
        };
        // As often as at the slowest rate. How much speed strafe jumping gives depends
        // on it, so otherwise every rate would need another way of turning.
        if tick.begins_step() {
            let gain = tuning.air_acceleration * tuning.run_speed * grip / STEPS as f32;
            sliding = accelerated(sliding, steer, tuning.air_speed * steer.length(), gain);
        }

        // Only on the way up. Every orbit has one, so none lasts forever, but falling past
        // an asteroid costs nothing. Letting go at the closest point makes it a slingshot.
        if rising >= 0.0 {
            let altitude = attraction.height.max(0.0);
            let far = altitude / (attraction.radius + altitude);
            sliding *= (1.0 - tuning.orbit_drag * far * dt).max(0.0);
        }
    }
    rising -= pull * dt;

    (sliding + up * rising, grounded)
}

/// How hard the boots pull, in m/s².
pub fn pull(attraction: &Attraction, tuning: &Tuning) -> f32 {
    // Measured where you stand, so that "ground level" really is full strength.
    let height = (attraction.height - player::RADIUS).max(0.0);
    let fade = (attraction.radius / (attraction.radius + height)).powf(tuning.gravity_falloff);
    (tuning.gravity * fade).max(tuning.gravity_minimum.min(tuning.gravity))
}

/// Which way the player wants to go along the ground. At most 1 long.
fn steering(input: &PlayerInput, up: Vec3) -> Vec3 {
    // Built from "right", which stays level even when looking straight up or down.
    let right = (input.look * Vec3::X)
        .reject_from(up)
        .try_normalize()
        .unwrap_or_else(|| up.any_orthonormal_vector());
    let forward = up.cross(right);
    (right * input.movement.x + forward * input.movement.y).clamp_length_max(1.0)
}

fn slowed_by_friction(sliding: Vec3, tuning: &Tuning, dt: f32) -> Vec3 {
    let speed = sliding.length();
    if speed < 1e-3 {
        return Vec3::ZERO;
    }
    let loss = speed.max(tuning.stop_speed) * tuning.friction * dt;
    sliding * ((speed - loss).max(0.0) / speed)
}

/// Quake's acceleration rule: `top_speed` only limits speed in the direction you
/// steer. Steering sideways while turning still adds speed, and that is strafe jumping.
fn accelerated(velocity: Vec3, steer: Vec3, top_speed: f32, gain: f32) -> Vec3 {
    let direction = steer.normalize_or_zero();
    let missing = top_speed - velocity.dot(direction);
    velocity + direction * missing.clamp(0.0, gain)
}

fn turned_upright(rotation: Quat, up: Vec3, step: f32) -> Quat {
    let needed = Quat::from_rotation_arc(rotation * Vec3::Y, up);
    let (axis, angle) = needed.to_axis_angle();
    (Quat::from_axis_angle(axis, angle.min(step)) * rotation).normalize()
}
