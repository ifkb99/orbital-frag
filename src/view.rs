//! The first-person camera.

use bevy::prelude::*;

use crate::{
    input::PlayerInput,
    player::{EYE_OFFSET, LocalPlayer},
    tuning::LocalSettings,
};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn_camera)
        // The body's Transform has been smoothed between ticks by the time Update runs.
        .add_systems(Update, follow_player);
}

fn spawn_camera(mut commands: Commands, settings: Res<LocalSettings>) {
    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        // The gun hangs off the camera.
        Visibility::default(),
        Projection::from(PerspectiveProjection {
            fov: settings.vertical_fov_degrees.to_radians(),
            far: 2000.0,
            ..default()
        }),
    ));
}

pub fn follow_player(
    mut camera: Single<&mut Transform, With<Camera3d>>,
    player: Single<(&Transform, &PlayerInput), (With<LocalPlayer>, Without<Camera3d>)>,
) {
    let (body, input) = *player;
    camera.translation = body.translation + body.rotation * Vec3::Y * EYE_OFFSET;
    camera.rotation = input.look;
}
