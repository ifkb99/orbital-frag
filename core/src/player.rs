//! The player's body, and where it appears.

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    combat::{Armor, FULL_HEALTH, Health},
    controls::PlayerInput,
    grapple::Grapple,
    hammer::Hammer,
    pak::Pak,
    rules::Score,
    weapons::{Gun, InFlight},
};

/// The body is a ball, so turning upright on a curved surface can never push part of
/// it into the ground. Its rotation records which way the player's own "up" is.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[require(PlayerInput, Footing, Grounded, Appeared)]
pub struct Player;

/// The player controlled by this machine's keyboard and mouse.
#[derive(Component)]
pub struct LocalPlayer;

pub const RADIUS: f32 = 0.9;
/// How far the eyes are above the middle of the body, inside the ball.
pub const EYE_OFFSET: f32 = 0.7;

/// Half of the box that shots and blasts hit, which turns with where someone looks. It holds
/// the whole astronaut but the gun and the hands: from shoulder to shoulder, from the boots to
/// the top of the helmet, and from the visor to the back of the jump pak. Moving and bumping
/// into things is still up to the ball, which rolls over a curved surface without catching.
pub const HITBOX: Vec3 = Vec3::new(0.5, 0.89, 0.42);
/// Where its middle is, seen from the middle of the ball as the player faces. A little
/// backwards, because of the jump pak.
const HITBOX_MIDDLE: Vec3 = Vec3::new(0.0, 0.0, 0.06);

/// Upright on `up`, and turned the way someone looks. Builds on "right", like steering does,
/// which stays level when looking straight up or down.
pub fn facing(look: Quat, up: Vec3) -> Quat {
    let right = (look * Vec3::X)
        .reject_from(up)
        .try_normalize()
        .unwrap_or_else(|| up.any_orthonormal_vector());
    Quat::from_mat3(&Mat3::from_cols(right, up, right.cross(up)))
}

/// Where someone can be hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hitbox {
    pub middle: Vec3,
    pub rotation: Quat,
}

impl Hitbox {
    /// Of a body at this position, whose rotation says where its "up" is.
    pub fn new(position: Vec3, rotation: Quat, look: Quat) -> Self {
        let rotation = facing(look, rotation * Vec3::Y);
        Self {
            middle: position + rotation * HITBOX_MIDDLE,
            rotation,
        }
    }

    /// How far along the line it's hit first, if it is. 0 from inside.
    pub fn hit(&self, from: Vec3, direction: Vec3, range: f32) -> Option<f32> {
        let turn_back = self.rotation.inverse();
        let from = turn_back * (from - self.middle);
        let direction = turn_back * direction;
        let (mut enter, mut leave) = (0.0_f32, range);
        for axis in 0..3 {
            let (start, way, half) = (from[axis], direction[axis], HITBOX[axis]);
            if way.abs() < 1e-9 {
                if start.abs() > half {
                    return None;
                }
                continue;
            }
            let (a, b) = ((-half - start) / way, (half - start) / way);
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
            if enter > leave {
                return None;
            }
        }
        Some(enter)
    }

    /// The part of it that's closest to a place.
    pub fn closest(&self, to: Vec3) -> Vec3 {
        let inside = self.rotation.inverse() * (to - self.middle);
        self.middle + self.rotation * inside.clamp(-HITBOX, HITBOX)
    }
}

/// From 0. Players get the lowest one that's free. Only the host knows them.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Number(pub usize);

/// Where this player appears next: after dying, or when the match starts.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpawnPoint(pub Vec3);

/// The tick on which they last appeared somewhere. Each machine works it out for itself.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Appeared(pub u32);

/// Everything the simulation needs, with nothing that needs a window. Without anyone
/// changing its [`PlayerInput`], it just stands there with its boots on.
pub fn body(position: Vec3) -> impl Bundle {
    (
        Player,
        Health(FULL_HEALTH),
        Armor::default(),
        Gun::default(),
        InFlight::default(),
        Pak::default(),
        Grapple::default(),
        Hammer::default(),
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

/// Which way the ground under their feet faces, if they touch any.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct Footing(pub Option<Vec3>);

/// Whether the boots are holding on to the ground.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct Grounded(pub bool);

#[cfg(test)]
mod tests {
    use super::*;

    /// Looking north, upright on top of the world.
    fn north() -> Hitbox {
        Hitbox::new(Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY)
    }

    #[test]
    fn the_hitbox_holds_the_astronaut_and_not_the_air_beside_it() {
        let shot = |from: Vec3, to: Vec3| north().hit(from, (to - from).normalize(), 100.0);
        let from_ahead = |x: f32, y: f32| shot(Vec3::new(x, y, -20.0), Vec3::new(x, y, 0.0));
        // The chest, the helmet and the boots.
        for y in [0.1, 0.8, -0.85] {
            assert!(from_ahead(0.0, y).is_some_and(|it| (it - 19.64).abs() < 0.01));
        }
        // Where the ball was, beside the shoulders.
        assert_eq!(from_ahead(0.7, 0.0), None);
        // From the side it's narrower, and the jump pak is part of it.
        assert!(shot(Vec3::new(20.0, 0.0, 0.4), Vec3::new(0.0, 0.0, 0.4)).is_some());
        assert_eq!(
            shot(Vec3::new(20.0, 0.0, 0.6), Vec3::new(0.0, 0.0, 0.6)),
            None
        );
        // From inside it's hit at once.
        assert_eq!(shot(Vec3::ZERO, Vec3::X), Some(0.0));
    }

    #[test]
    fn the_hitbox_turns_with_the_look_but_stays_upright() {
        let up = Quat::from_rotation_z(0.5);
        let looking = Quat::from_rotation_y(0.4) * Quat::from_rotation_x(1.2);
        let hitbox = Hitbox::new(Vec3::ONE, up, up * looking);
        let upright = hitbox.rotation * Vec3::Y;
        assert!(upright.distance(up * Vec3::Y) < 1e-4);
        let ahead = hitbox.rotation * Vec3::NEG_Z;
        assert!(ahead.distance(up * Quat::from_rotation_y(0.4) * Vec3::NEG_Z) < 1e-4);
        // Straight up or down too.
        let straight_up = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let hitbox = Hitbox::new(Vec3::ZERO, Quat::IDENTITY, straight_up);
        assert!((hitbox.rotation * Vec3::Y).distance(Vec3::Y) < 1e-4);
    }

    #[test]
    fn the_closest_part_of_the_hitbox_is_on_its_surface() {
        let hitbox = north();
        let near_the_pack = Vec3::new(0.0, 0.0, 5.0);
        let back = HITBOX_MIDDLE.z + HITBOX.z;
        assert!(
            hitbox
                .closest(near_the_pack)
                .distance(Vec3::new(0.0, 0.0, back))
                < 1e-4
        );
        assert_eq!(hitbox.closest(Vec3::ZERO), Vec3::ZERO);
    }
}
