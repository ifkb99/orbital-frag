//! Turns keyboard and mouse into [`Controls`]. Nothing else in the game reads the
//! devices, so a networked player's input can be filled in the same way.

use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused},
};
use bevy_egui::input::egui_wants_any_pointer_input;

use orbifrag_core::{
    arena::AsteroidField,
    controls::Controls,
    map::Map,
    player::{Appeared, LocalPlayer, Player, RADIUS, SpawnPoint},
    simulation::CurrentTick,
    weapons::Weapon,
};

use crate::{look, settings::LocalSettings, view::Watched};

/// The local player's devices. The simulation doesn't need this plugin.
pub fn plugin(app: &mut App) {
    // Before Update and the fixed ticks, so both see this frame's input.
    app.init_resource::<Controls>().add_systems(
        PreUpdate,
        (
            #[cfg(target_family = "wasm")]
            notice_browser_release,
            crate::chat::type_line,
            release_mouse,
            capture_mouse
                .run_if(not(egui_wants_any_pointer_input))
                .run_if(any_with_component::<LocalPlayer>),
            read_keys,
            look_around,
        )
            .chain()
            .after(bevy::input::InputSystems),
    );
}

pub fn set_captured(cursor: &mut CursorOptions, captured: bool) {
    cursor.visible = !captured;
    cursor.grab_mode = if captured {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
}

pub fn is_captured(cursor: &CursorOptions) -> bool {
    // A bench plays as if the mouse were captured, without taking it from whoever sits there.
    #[cfg(feature = "bench")]
    if crate::bench::RUNNING.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    cursor.grab_mode != CursorGrabMode::None
}

fn release_mouse(
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut focus_changes: MessageReader<WindowFocused>,
    player: Option<Single<(), With<LocalPlayer>>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    let lost_focus = focus_changes.read().any(|change| !change.focused);
    let wanted = keys.just_pressed(KeyCode::Escape) || lost_focus || player.is_none();
    if is_captured(&cursor) && wanted {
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
fn towards_the_middle(place: Vec3, up: Vec3, middle: Vec3) -> Quat {
    let ahead = (middle - place).reject_from(up);
    Transform::default().looking_to(ahead, up).rotation
}

pub fn read_keys(
    mut input: ResMut<Controls>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    typing: Option<Res<crate::chat::Typing>>,
    mut may_fire: Local<bool>,
) {
    // While typing, the keys are for the line.
    if !is_captured(&cursor) || typing.is_some_and(|it| it.is_open()) {
        input.movement = Vec2::ZERO;
        input.jump = false;
        input.pak = false;
        input.grapple = false;
        input.fire = false;
        input.reload = false;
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
    if keys.just_pressed(KeyCode::Digit3) {
        input.weapon = Weapon::MachineGun;
    }
    input.reload = keys.pressed(KeyCode::KeyR) || keys.just_pressed(KeyCode::KeyR);
    input.movement = Vec2::new(
        axis(&keys, KeyCode::KeyA, KeyCode::KeyD),
        axis(&keys, KeyCode::KeyS, KeyCode::KeyW),
    );
    input.jump = keys.pressed(KeyCode::Space) || keys.just_pressed(KeyCode::Space);
    let shift = [KeyCode::ShiftLeft, KeyCode::ShiftRight];
    input.pak = keys.any_pressed(shift) || keys.any_just_pressed(shift);
    input.grapple = keys.pressed(KeyCode::KeyC)
        || keys.just_pressed(KeyCode::KeyC)
        || mouse.pressed(MouseButton::Middle)
        || mouse.just_pressed(MouseButton::Middle);
    if mouse.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::KeyF) {
        input.boots = !input.boots;
    }
}

fn look_around(
    player: Single<(Entity, &Transform, &SpawnPoint, &Appeared), With<LocalPlayer>>,
    others: Query<&Transform, (With<Player>, Without<LocalPlayer>)>,
    watched: Res<Watched>,
    mut input: ResMut<Controls>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    field: AsteroidField,
    map: Res<Map>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    settings: Res<LocalSettings>,
    time: Res<Time>,
    tick: Res<CurrentTick>,
    mut last_up: Local<Option<(Entity, Vec3)>>,
    mut last_appeared: Local<Option<(Entity, Appeared)>>,
    typing: Option<Res<crate::chat::Typing>>,
) {
    /// Ticks it takes until the body is no longer smoothed between its old and new place.
    const SETTLED: u32 = 2;

    let (player, body, spawn, appeared) = *player;
    let settling = (appeared.0..=appeared.0 + SETTLED).contains(&tick.0);
    if settling || *last_appeared != Some((player, *appeared)) {
        if *last_appeared != Some((player, *appeared)) {
            // Everyone comes back with the boots on, whatever they had when they died.
            input.boots = true;
        }
        *last_appeared = Some((player, *appeared));
        *last_up = None;
        if let Some(here) = field.attraction(spawn.0) {
            input.look = towards_the_middle(spawn.0, here.up, map.middle);
        }
        return;
    }
    let watched = watched.0.and_then(|watched| others.get(watched).ok());
    let boots = input.boots || watched.is_some();
    let body = watched.unwrap_or(body);
    let captured = is_captured(&cursor);
    let turn = if captured {
        -mouse_motion.delta * settings.mouse_sensitivity.to_radians() / 100.0
    } else {
        Vec2::ZERO
    };

    let attraction = field.attraction(body.translation).filter(|_| boots);
    let Some(attraction) = attraction else {
        *last_up = None;
        let roll = if captured && !typing.is_some_and(|it| it.is_open()) {
            axis(&keys, KeyCode::KeyE, KeyCode::KeyQ)
                * settings.roll_speed.to_radians()
                * time.delta_secs()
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

    #[test]
    fn keys_type_instead_of_play_while_chat_is_open() {
        let mut app = App::new();
        app.init_resource::<Controls>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(crate::chat::Typing(Some(String::new())))
            .add_systems(Update, read_keys);
        let mut cursor = CursorOptions::default();
        set_captured(&mut cursor, true);
        app.world_mut().spawn((PrimaryWindow, cursor));
        let keys = [
            KeyCode::KeyW,
            KeyCode::KeyR,
            KeyCode::KeyF,
            KeyCode::KeyC,
            KeyCode::Space,
            KeyCode::Digit1,
        ];
        let mut pressed = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for key in keys {
            pressed.press(key);
        }
        app.update();
        let controls = app.world().resource::<Controls>();
        assert_eq!(controls.movement, Vec2::ZERO);
        assert!(!controls.reload && !controls.grapple && !controls.jump);
        assert_eq!(controls.weapon, Controls::default().weapon);
        assert_eq!(controls.boots, Controls::default().boots);

        // Closed, the same keys play.
        app.insert_resource(crate::chat::Typing(None));
        app.update();
        let controls = app.world().resource::<Controls>();
        assert_eq!(controls.movement, Vec2::Y);
        assert!(controls.reload && controls.grapple && controls.jump);
    }

    #[test]
    fn players_come_back_with_their_boots_on() {
        let mut app = App::new();
        app.init_resource::<Controls>()
            .init_resource::<Watched>()
            .init_resource::<Map>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<LocalSettings>()
            .init_resource::<Time>()
            .init_resource::<CurrentTick>()
            .add_systems(Update, look_around);
        app.world_mut()
            .spawn((PrimaryWindow, CursorOptions::default()));
        let player = app
            .world_mut()
            .spawn((
                LocalPlayer,
                Transform::default(),
                SpawnPoint(Vec3::ZERO),
                Appeared(0),
            ))
            .id();
        let boots = |app: &mut App, tick: u32| {
            app.world_mut().resource_mut::<CurrentTick>().0 = tick;
            app.update();
            app.world().resource::<Controls>().boots
        };

        assert!(boots(&mut app, 0));
        app.world_mut().resource_mut::<Controls>().boots = false;
        // Turning them off sticks while alive.
        assert!(!boots(&mut app, 10));
        assert!(!boots(&mut app, 20));
        app.world_mut().entity_mut(player).insert(Appeared(30));
        assert!(boots(&mut app, 30));
    }
}
