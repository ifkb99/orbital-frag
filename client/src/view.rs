//! The first-person camera.

use avian3d::prelude::*;
use bevy::prelude::*;
use orbifrag_core::{
    arena::CENTER,
    controls::Controls,
    player::{EYE_OFFSET, LocalPlayer},
};

use crate::settings::LocalSettings;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn_camera)
        // Once the body's Transform has been smoothed between ticks for this frame.
        .add_systems(
            PostUpdate,
            follow_player
                .after(PhysicsSystems::Writeback)
                .before(TransformSystems::Propagate),
        );
}

fn spawn_camera(mut commands: Commands, settings: Res<LocalSettings>) {
    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        // The view until there's a player to follow.
        Transform::from_xyz(-60.0, 60.0, 110.0).looking_at(CENTER, Vec3::Y),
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
    body: Single<&Transform, (With<LocalPlayer>, Without<Camera3d>)>,
    controls: Res<Controls>,
) {
    camera.translation = body.translation + body.rotation * Vec3::Y * EYE_OFFSET;
    camera.rotation = controls.look;
}
