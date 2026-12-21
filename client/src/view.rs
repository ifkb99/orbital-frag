//! The first-person camera, and the window it's shown in.

use avian3d::prelude::*;
#[cfg(not(target_family = "wasm"))]
use bevy::window::{Monitor, MonitorSelection, VideoModeSelection, WindowMode};
use bevy::{prelude::*, window::PrimaryWindow};
use orbifrag_core::{
    combat::Dead,
    controls::Controls,
    map::{Built, Map},
    player::{EYE_OFFSET, LocalPlayer, Player},
    rules::{Phase, Score},
};

use crate::settings::LocalSettings;

pub fn plugin(app: &mut App) {
    app.init_resource::<Watched>()
        .add_systems(Startup, spawn_camera)
        .add_systems(
            PreUpdate,
            choose_whom_to_watch.after(crate::input::read_keys),
        )
        .add_systems(
            Update,
            (
                set_field_of_view,
                set_window,
                #[cfg(not(target_family = "wasm"))]
                fullscreen_key,
                // A new one each time, as if nobody had been watched before.
                rest_in_the_menu.run_if(not(any_with_component::<LocalPlayer>)),
            ),
        )
        // Once the body's Transform has been smoothed between ticks for this frame.
        .add_systems(
            PostUpdate,
            follow_player
                .after(PhysicsSystems::Writeback)
                .before(TransformSystems::Propagate),
        );
}

/// Whoever we're watching instead of playing, after losing our last life.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Watched(pub Option<Entity>);

/// The view until there's a player to follow.
fn overview(map: &Map) -> Transform {
    Transform::from_xyz(-60.0, 60.0, 110.0).looking_at(map.middle, Vec3::Y)
}

fn spawn_camera(mut commands: Commands, map: Res<Map>) {
    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        overview(&map),
        // The gun hangs off the camera.
        Visibility::default(),
        Projection::from(PerspectiveProjection {
            far: 2000.0,
            ..default()
        }),
    ));
}

fn rest_in_the_menu(mut camera: Single<&mut Transform, With<Camera3d>>, map: Res<Map>) {
    camera.set_if_neq(overview(&map));
}

fn set_field_of_view(
    settings: Res<LocalSettings>,
    mut camera: Single<&mut Projection, With<Camera3d>>,
) {
    if settings.is_changed()
        && let Projection::Perspective(perspective) = &mut **camera
    {
        perspective.fov = settings.field_of_view.to_radians();
    }
}

pub const WINDOW_SIZE: (u32, u32) = (1280, 720);

/// F11, as in most programs. In a browser the page does it, see web/index.html.
#[cfg(not(target_family = "wasm"))]
fn fullscreen_key(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<LocalSettings>) {
    if keys.just_pressed(KeyCode::F11) {
        settings.fullscreen = !settings.fullscreen;
    }
}

#[cfg(not(target_family = "wasm"))]
fn set_window(
    settings: Res<LocalSettings>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
    mut last: Local<Option<(bool, Option<(u32, u32)>)>>,
) {
    let wanted = (settings.fullscreen, settings.resolution);
    // Leaves a window alone that the player has resized by hand.
    if *last == Some(wanted) {
        return;
    }
    *last = Some(wanted);
    if !settings.fullscreen {
        window.mode = WindowMode::Windowed;
        let (width, height) = settings.resolution.unwrap_or(WINDOW_SIZE);
        window.resolution.set_physical_resolution(width, height);
        return;
    }
    let mode = settings.resolution.and_then(|(width, height)| {
        (monitors.iter())
            .flat_map(|monitor| &monitor.video_modes)
            .filter(|mode| mode.physical_size == UVec2::new(width, height))
            .max_by_key(|mode| (mode.refresh_rate_millihertz, mode.bit_depth))
    });
    window.mode = match mode {
        Some(mode) => WindowMode::Fullscreen(
            MonitorSelection::Current,
            VideoModeSelection::Specific(*mode),
        ),
        None => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
    };
}

/// The page decides the size, so all that's left is how many pixels to draw for it. The
/// page stretches them.
#[cfg(target_family = "wasm")]
fn set_window(settings: Res<LocalSettings>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    if settings.is_changed() {
        crate::web_page::set_sharpness(settings.sharpness);
    }
    // So that text and menus stay the same size.
    let wanted = Some(crate::web_page::pixel_ratio() * settings.sharpness);
    if window.resolution.scale_factor_override() != wanted {
        window.resolution.set_scale_factor_override(wanted);
    }
}

/// Once you're out, shooting goes on to the next player.
fn choose_whom_to_watch(
    mut watched: ResMut<Watched>,
    me: Option<Single<&Dead, With<LocalPlayer>>>,
    others: Query<(Entity, &Score), (With<Player>, Without<LocalPlayer>)>,
    phase: Option<Single<&Phase>>,
    controls: Res<Controls>,
    mut was_firing: Local<bool>,
) {
    let clicked = controls.fire && !*was_firing;
    *was_firing = controls.fire;
    let out = me.is_some_and(|dead| dead.until_tick.is_none()) && phase.is_some();
    if !out {
        watched.set_if_neq(Watched(None));
        return;
    }
    let mut playing: Vec<Entity> = (others.iter())
        .filter(|(_, score)| score.lives > 0)
        .map(|(player, _)| player)
        .collect();
    playing.sort();
    let current = (watched.0).and_then(|old| playing.iter().position(|it| *it == old));
    let next = match current {
        Some(current) if clicked => playing.get((current + 1) % playing.len()),
        Some(current) => playing.get(current),
        None => playing.first(),
    };
    watched.set_if_neq(Watched(next.copied()));
}

pub fn follow_player(
    mut camera: Single<&mut Transform, With<Camera3d>>,
    body: Single<&Transform, (With<LocalPlayer>, Without<Camera3d>)>,
    others: Query<&Transform, (With<Player>, Without<LocalPlayer>, Without<Camera3d>)>,
    watched: Res<Watched>,
    controls: Res<Controls>,
    map: Res<Map>,
    space: SpatialQuery,
    structures: Query<(), With<Built>>,
) {
    /// How far behind someone we watch them from, in m.
    const BEHIND: f32 = 9.0;

    camera.rotation = controls.look;
    if let Some(target) = watched.0.and_then(|watched| others.get(watched).ok()) {
        let place = target.translation + controls.look * Vec3::new(0.0, 1.5, BEHIND);
        camera.translation = out_of_the_ground(&map, place);
        if camera.translation != place {
            camera.look_at(target.translation, controls.look * Vec3::Y);
        }
        // Nor behind a wall.
        let from = target.translation;
        if let Ok((direction, distance)) = Dir3::new_and_length(camera.translation - from)
            && let Some(hit) = space.cast_ray_predicate(
                from,
                direction,
                distance,
                true,
                &SpatialQueryFilter::default(),
                &|entity| structures.contains(entity),
            )
        {
            camera.translation = from + direction * (hit.distance - 0.3).max(0.0);
        }
        return;
    }
    camera.translation = body.translation + body.rotation * Vec3::Y * EYE_OFFSET;
}

fn out_of_the_ground(map: &Map, place: Vec3) -> Vec3 {
    const ROOM: f32 = 0.8;

    for asteroid in &map.asteroids {
        let out = place - asteroid.position;
        let least = asteroid.radius + ROOM;
        if out.length() < least {
            return asteroid.position + out.normalize_or(Vec3::Y) * least;
        }
    }
    place
}
