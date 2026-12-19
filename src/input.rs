//! Turns keyboard and mouse into [`Controls`]. Nothing else in the game reads the
//! devices, so a networked player's input can be filled in the same way.

use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused},
};
use bevy_egui::input::egui_wants_any_pointer_input;
use serde::{Deserialize, Serialize};

use crate::{
    arena::{ASTEROIDS, AsteroidField},
    look,
    player::{LocalPlayer, RADIUS},
    tuning::LocalSettings,
    weapons::Weapon,
};

/// The local player's devices. The simulation doesn't need this plugin.
pub fn plugin(app: &mut App) {
    // Before Update and the fixed ticks, so both see this frame's input.
    app.init_resource::<LocalSettings>()
        .init_resource::<Controls>()
        .add_systems(
            PreUpdate,
            (
                look_at_the_arena,
                #[cfg(target_family = "wasm")]
                notice_browser_release,
                release_mouse,
                capture_mouse.run_if(not(egui_wants_any_pointer_input)),
                read_keys,
                look_around,
            )
                .chain()
                .after(bevy::input::InputSystems),
        );
}

/// What a player wants to do. Everything here is a state rather than an event, so a
/// lost or repeated network packet does no harm, and quick key presses between
/// simulation ticks aren't missed.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize, Reflect)]
pub struct PlayerInput {
    /// Where the player is looking, in world space.
    pub look: Quat,
    /// Right and forward, each from -1 to 1, relative to `look`.
    pub movement: Vec2,
    /// Held down: jumps again on every landing.
    pub jump: bool,
    /// Whether the mag boots are on.
    pub boots: bool,
    /// Held down: shoots as often as the weapon allows.
    pub fire: bool,
    pub weapon: Weapon,
}

impl Default for PlayerInput {
    fn default() -> Self {
        Self {
            look: Quat::IDENTITY,
            movement: Vec2::ZERO,
            jump: false,
            boots: true,
            fire: false,
            weapon: Weapon::default(),
        }
    }
}

/// What the local player wants right now, updated every frame. Each tick takes a copy as
/// that player's [`PlayerInput`]. They are separate because networking rewinds
/// [`PlayerInput`] to replay old ticks, and that must never move the view.
#[derive(Resource, Debug, Default, Deref, DerefMut)]
pub struct Controls(pub PlayerInput);

fn set_captured(cursor: &mut CursorOptions, captured: bool) {
    cursor.visible = !captured;
    cursor.grab_mode = if captured {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
}

pub fn is_captured(cursor: &CursorOptions) -> bool {
    cursor.grab_mode != CursorGrabMode::None
}

fn release_mouse(
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut focus_changes: MessageReader<WindowFocused>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    let lost_focus = focus_changes.read().any(|change| !change.focused);
    if is_captured(&cursor) && (keys.just_pressed(KeyCode::Escape) || lost_focus) {
        set_captured(&mut cursor, false);
    }
}

fn capture_mouse(
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
) {
    if !is_captured(&cursor) && mouse.just_pressed(MouseButton::Left) {
        set_captured(&mut cursor, true);
    }
}

/// Browsers release the mouse on Esc by themselves, without telling the game. They
/// can also refuse to capture it, as Chrome does for a moment after Esc. Either way,
/// admit we don't have it, so that the next click tries again.
#[cfg(target_family = "wasm")]
fn notice_browser_release(
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut was_locked: Local<bool>,
    mut waited: Local<f32>,
    time: Res<Time<Real>>,
) {
    /// Seconds a browser gets to grant a capture before we call it refused.
    const PATIENCE: f32 = 0.5;

    let locked = web_sys::window()
        .and_then(|window| window.document())
        .is_some_and(|document| document.pointer_lock_element().is_some());
    if locked || !is_captured(&cursor) {
        *waited = 0.0;
    } else {
        *waited += time.delta_secs();
        if *was_locked || *waited > PATIENCE {
            set_captured(&mut cursor, false);
        }
    }
    *was_locked = locked;
}

fn axis(keys: &ButtonInput<KeyCode>, negative: KeyCode, positive: KeyCode) -> f32 {
    f32::from(keys.pressed(positive)) - f32::from(keys.pressed(negative))
}

/// Level, and facing the middle of things.
fn look_at_the_arena(
    new: Query<&Transform, Added<LocalPlayer>>,
    field: AsteroidField,
    mut controls: ResMut<Controls>,
) {
    for body in &new {
        let Some(here) = field.attraction(body.translation) else {
            continue;
        };
        let on_medium = here.radius == ASTEROIDS[1].radius;
        let target = ASTEROIDS[if on_medium { 0 } else { 1 }].position;
        let ahead = (target - body.translation).reject_from(here.up);
        controls.look = Transform::default().looking_to(ahead, here.up).rotation;
    }
}

fn read_keys(
    mut input: ResMut<Controls>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut may_fire: Local<bool>,
) {
    if !is_captured(&cursor) {
        input.movement = Vec2::ZERO;
        input.jump = false;
        input.fire = false;
        *may_fire = false;
        return;
    }
    // At a low frame rate, a quick click or tap can start and end within one frame.
    let clicked = mouse.pressed(MouseButton::Left) || mouse.just_pressed(MouseButton::Left);
    // The click that starts the game shouldn't also shoot, so wait for it to end.
    *may_fire |= !clicked;
    input.fire = *may_fire && clicked;
    if keys.just_pressed(KeyCode::Digit1) {
        input.weapon = Weapon::RocketLauncher;
    }
    if keys.just_pressed(KeyCode::Digit2) {
        input.weapon = Weapon::Shotgun;
    }
    input.movement = Vec2::new(
        axis(&keys, KeyCode::KeyA, KeyCode::KeyD),
        axis(&keys, KeyCode::KeyS, KeyCode::KeyW),
    );
    input.jump = keys.pressed(KeyCode::Space) || keys.just_pressed(KeyCode::Space);
    if mouse.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::KeyF) {
        input.boots = !input.boots;
    }
}

fn look_around(
    body: Single<&Transform, With<LocalPlayer>>,
    mut input: ResMut<Controls>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    field: AsteroidField,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    settings: Res<LocalSettings>,
    time: Res<Time>,
    mut last_up: Local<Option<(Entity, Vec3)>>,
) {
    let captured = is_captured(&cursor);
    let turn = if captured {
        -mouse_motion.delta * settings.mouse_sensitivity
    } else {
        Vec2::ZERO
    };

    let attraction = field.attraction(body.translation).filter(|_| input.boots);
    let Some(attraction) = attraction else {
        *last_up = None;
        let roll = if captured {
            axis(&keys, KeyCode::KeyE, KeyCode::KeyQ) * settings.roll_speed * time.delta_secs()
        } else {
            0.0
        };
        input.look = look::turn_freely(input.look, turn, roll);
        return;
    };

    let up = attraction.up;
    if let Some((asteroid, old_up)) = *last_up
        && asteroid == attraction.asteroid
    {
        input.look = look::carried(input.look, old_up, up, attraction.height - RADIUS);
    }
    *last_up = Some((attraction.asteroid, up));
    input.look = look::turn_upright(input.look, up, turn);
    input.look = look::leveled(input.look, up, time.delta_secs());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One frame of the mouse button going down and up, then whether that fires.
    fn frame(app: &mut App, down: bool, up: bool) -> bool {
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        if down {
            mouse.press(MouseButton::Left);
        }
        if up {
            mouse.release(MouseButton::Left);
        }
        app.update();
        app.world().resource::<Controls>().fire
    }

    #[test]
    fn the_click_that_starts_the_game_does_not_shoot() {
        // A slow click, and one that fits within a single frame.
        for quick in [false, true] {
            let mut app = App::new();
            app.init_resource::<Controls>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .add_systems(Update, (capture_mouse, read_keys).chain());
            app.world_mut()
                .spawn((PrimaryWindow, CursorOptions::default()));

            assert!(!frame(&mut app, true, quick));
            assert!(!frame(&mut app, false, !quick));
            assert!(!frame(&mut app, false, false));
            // The next one does.
            assert!(frame(&mut app, true, quick));
        }
    }
}
