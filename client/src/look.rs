//! The maths of looking around when "up" keeps changing.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

/// How close to straight up or down you can look with the boots on, in radians.
const POLE_MARGIN: f32 = 0.03;
/// How quickly the view rolls level. Higher is quicker.
const LEVEL_RATE: f32 = 7.0;

/// Boots off: turns around the view's own axes. No up, so no limits.
pub fn turn_freely(look: Quat, turn: Vec2, roll: f32) -> Quat {
    let change = Quat::from_rotation_y(turn.x) * Quat::from_rotation_x(turn.y);
    (look * change * Quat::from_rotation_z(roll)).normalize()
}

/// Boots on: turns like a normal first-person game, around `up`.
pub fn turn_upright(look: Quat, up: Vec3, turn: Vec2) -> Quat {
    // While still upside down, "right" on screen is the other way around `up`.
    let sideways = if (look * Vec3::Y).dot(up) < 0.0 {
        -turn.x
    } else {
        turn.x
    };
    let look = Quat::from_axis_angle(up, sideways) * look;
    let pitched = look * Quat::from_rotation_x(turn.y);

    let limit = FRAC_PI_2 - POLE_MARGIN;
    let (before, after) = (elevation(look, up), elevation(pitched, up));
    let past_the_limit = after.abs() > limit && after.abs() > before.abs();
    // Rolling past the top would flip the view over in one go.
    let over_the_top = (look * Vec3::Y).dot(up) > 0.0 && (pitched * Vec3::Y).dot(up) < 0.0;
    if past_the_limit || over_the_top {
        look.normalize()
    } else {
        pitched.normalize()
    }
}

/// Angle of the aim above the horizon.
fn elevation(look: Quat, up: Vec3) -> f32 {
    (look * Vec3::NEG_Z).dot(up).clamp(-1.0, 1.0).asin()
}

/// Takes the view along as the ground curves away under you. Without this, running a
/// quarter of the way around an asteroid would leave you staring at the sky.
///
/// Fades out with height, where your aim should stay on what you're aiming at.
pub fn carried(look: Quat, old_up: Vec3, new_up: Vec3, height: f32) -> Quat {
    const FULL_BELOW: f32 = 6.0;
    const NONE_ABOVE: f32 = 25.0;
    let amount = 1.0 - ((height - FULL_BELOW) / (NONE_ABOVE - FULL_BELOW)).clamp(0.0, 1.0);
    let turn = Quat::IDENTITY.slerp(Quat::from_rotation_arc(old_up, new_up), amount);
    (turn * look).normalize()
}

/// Rolls the view level with `up`, around the aim, so the crosshair never moves.
pub fn leveled(look: Quat, up: Vec3, dt: f32) -> Quat {
    let aim = look * Vec3::NEG_Z;
    let level_right = aim.cross(up);
    // Looking straight up or down, every roll is level. Ease off towards that, or the
    // view would spin.
    let certainty = level_right.length();
    if certainty < 1e-3 {
        return look;
    }
    let right = look * Vec3::X;
    let angle = right
        .cross(level_right)
        .dot(aim)
        .atan2(right.dot(level_right));
    let step = angle * (1.0 - (-LEVEL_RATE * certainty * dt).exp());
    (Quat::from_axis_angle(aim, step) * look).normalize()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{PI, TAU};

    use super::*;

    fn aim(look: Quat) -> Vec3 {
        look * Vec3::NEG_Z
    }

    #[test]
    fn moving_the_mouse_right_and_up_looks_right_and_up() {
        // Mouse right and up arrive here as negative x and positive y turns.
        for turn in [
            turn_freely(Quat::IDENTITY, Vec2::new(-0.1, 0.1), 0.0),
            turn_upright(Quat::IDENTITY, Vec3::Y, Vec2::new(-0.1, 0.1)),
        ] {
            assert!(aim(turn).x > 0.0 && aim(turn).y > 0.0);
        }
    }

    #[test]
    fn boots_off_you_can_loop_over_the_top() {
        let step = Vec2::new(0.0, TAU / 100.0);
        let halfway = (0..50).fold(Quat::IDENTITY, |look, _| turn_freely(look, step, 0.0));
        assert!(aim(halfway).distance(Vec3::Z) < 1e-3);
        assert!((halfway * Vec3::Y).distance(Vec3::NEG_Y) < 1e-3);
    }

    #[test]
    fn boots_on_you_stop_before_straight_up_or_down() {
        for flick in [0.01, 0.5, 2.0] {
            for sign in [1.0, -1.0] {
                let look = (0..500).fold(Quat::IDENTITY, |look, _| {
                    turn_upright(look, Vec3::Y, Vec2::new(0.02, flick * sign))
                });
                assert!((look * Vec3::Y).y > 0.0, "upside down at {flick}");
                assert!((look * Vec3::X).y.abs() < 1e-3, "rolled at {flick}");
            }
        }
    }

    #[test]
    fn leveling_never_moves_the_aim() {
        let start = Quat::from_euler(EulerRot::YXZ, 0.7, 0.4, 2.8);
        let mut look = start;
        for _ in 0..240 {
            look = leveled(look, Vec3::Y, 1.0 / 60.0);
            assert!(aim(look).distance(aim(start)) < 1e-3);
        }
        assert!((look * Vec3::X).y.abs() < 1e-2, "should be level");
        assert!((look * Vec3::Y).y > 0.0, "should be the right way up");
    }

    #[test]
    fn leveling_is_calm_when_looking_almost_straight_down() {
        let look = Quat::from_rotation_x(-FRAC_PI_2 + 0.02) * Quat::from_rotation_z(PI * 0.9);
        let turned = look.angle_between(leveled(look, Vec3::Y, 1.0 / 60.0));
        assert!(turned < 0.02, "spun {turned} radians in one frame");
    }

    #[test]
    fn running_around_an_asteroid_keeps_the_horizon_in_view() {
        let around = |i: i32| Quat::from_rotation_x(-PI * i as f32 / 100.0) * Vec3::Y;
        let halfway = (0..100).fold(Quat::IDENTITY, |look, i| {
            carried(look, around(i), around(i + 1), 0.0)
        });
        assert!(aim(halfway).dot(around(100)).abs() < 1e-3);
        // High up, the aim stays where it was.
        let high = carried(Quat::IDENTITY, around(0), around(10), 50.0);
        assert!(aim(high).distance(Vec3::NEG_Z) < 1e-4);
    }
}
