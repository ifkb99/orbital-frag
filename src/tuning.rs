//! Every number we expect to tweak lives here.

use std::ops::RangeInclusive;

use bevy::prelude::*;

pub fn plugin(app: &mut App) {
    app.init_resource::<Tuning>();
}

/// How the game plays. In multiplayer these come from the server.
/// Each one is explained in [`Tuning::settings`].
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct Tuning {
    pub gravity: f32,
    pub gravity_falloff: f32,
    pub gravity_minimum: f32,
    pub orbit_drag: f32,
    pub run_speed: f32,
    pub run_acceleration: f32,
    pub friction: f32,
    pub stop_speed: f32,
    pub jump_speed: f32,
    pub air_speed: f32,
    pub air_acceleration: f32,
    pub arena_radius: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            gravity: 25.0,
            gravity_falloff: 1.0,
            gravity_minimum: 4.0,
            orbit_drag: 0.5,
            run_speed: 9.0,
            run_acceleration: 10.0,
            friction: 5.0,
            stop_speed: 3.0,
            jump_speed: 8.0,
            air_speed: 0.9,
            air_acceleration: 10.0,
            arena_radius: 300.0,
        }
    }
}

/// One adjustable number, described once for both the sliders and the config file.
pub struct Setting<'a> {
    pub name: &'static str,
    pub help: &'static str,
    /// What the slider covers. Typing a number or editing the file can go further.
    pub range: RangeInclusive<f32>,
    pub value: &'a mut f32,
}

impl Tuning {
    #[rustfmt::skip]
    pub fn settings(&mut self) -> Vec<Setting<'_>> {
        let setting = |name, range, value, help| Setting { name, help, range, value };
        vec![
            setting("gravity", 0.0..=60.0, &mut self.gravity,
                "How hard the boots pull at ground level, in m/s2."),
            setting("gravity_falloff", 0.0..=4.0, &mut self.gravity_falloff,
                "How quickly the pull fades with height. Any number from 0 up.\n\
                 0.0  constant: the same pull at every height\n\
                 1.0  gentle: a third of the pull, 60 m above a 30 m asteroid\n\
                 2.0  realistic: a ninth of the pull, 60 m above a 30 m asteroid"),
            setting("gravity_minimum", 0.0..=20.0, &mut self.gravity_minimum,
                "The pull never fades below this, in m/s2, so the boots always bring you back."),
            setting("orbit_drag", 0.0..=3.0, &mut self.orbit_drag,
                "Slows sideways drifting high above an asteroid, so you land instead of\n\
                 circling forever. Has almost no effect near the ground. 0 allows orbits."),
            setting("run_speed", 1.0..=30.0, &mut self.run_speed,
                "Top speed on the ground without bunny hopping, in m/s."),
            setting("run_acceleration", 0.0..=30.0, &mut self.run_acceleration,
                "How quickly you reach run_speed."),
            setting("friction", 0.0..=20.0, &mut self.friction,
                "How quickly you slow down on the ground."),
            setting("stop_speed", 0.0..=10.0, &mut self.stop_speed,
                "Below this speed, in m/s, friction stops you briskly instead of gradually."),
            setting("jump_speed", 0.0..=30.0, &mut self.jump_speed,
                "How fast you leave the ground when jumping, in m/s."),
            setting("air_speed", 0.0..=5.0, &mut self.air_speed,
                "How much speed air strafing can add in the direction you steer, in m/s.\n\
                 Small values are what make bunny hopping a skill."),
            setting("air_acceleration", 0.0..=100.0, &mut self.air_acceleration,
                "How sharply you can steer in the air. Fades along with the pull."),
            setting("arena_radius", 150.0..=1000.0, &mut self.arena_radius,
                "Drift further than this from the middle of the arena, in m, and you respawn."),
        ]
    }
}

/// One player's own preferences. Never sent over the network.
#[derive(Resource, Debug, Clone)]
pub struct LocalSettings {
    /// Radians turned per pixel of mouse movement.
    pub mouse_sensitivity: f32,
    /// Radians rolled per second while holding a roll key.
    pub roll_speed: f32,
    pub vertical_fov_degrees: f32,
    /// Frame rate cap. 0 means no cap. Browsers ignore it and follow the screen.
    #[cfg_attr(
        target_family = "wasm",
        expect(dead_code, reason = "browsers pace frames")
    )]
    pub max_fps: f32,
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self {
            mouse_sensitivity: 0.0015,
            roll_speed: 1.5,
            vertical_fov_degrees: 75.0,
            max_fps: 240.0,
        }
    }
}
