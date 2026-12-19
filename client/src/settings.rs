//! One player's own preferences. Never sent over the network.

use bevy::prelude::*;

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
