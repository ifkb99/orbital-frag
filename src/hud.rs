//! On-screen text.

use avian3d::prelude::*;
use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};

use crate::{
    arena::AsteroidField,
    input::{PlayerInput, is_captured},
    player::{Grounded, LocalPlayer, RADIUS},
};

pub fn plugin(app: &mut App) {
    app.add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_systems(Startup, spawn_hud)
        .add_systems(Update, (update_help, update_status));
}

#[derive(Component)]
struct HelpText;

#[derive(Component)]
struct StatusText;

fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        HelpText,
        Text::default(),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
    ));
    commands.spawn((
        StatusText,
        Text::default(),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(24),
            left: px(24),
            ..default()
        },
    ));
    const CROSSHAIR: f32 = 4.0;
    commands.spawn((
        Name::new("Crosshair"),
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(CROSSHAIR),
            height: px(CROSSHAIR),
            margin: UiRect {
                left: px(-CROSSHAIR / 2.0),
                top: px(-CROSSHAIR / 2.0),
                ..default()
            },
            ..default()
        },
        BackgroundColor(Color::WHITE.with_alpha(0.8)),
    ));
}

fn update_help(
    mut text: Single<&mut Text, With<HelpText>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    diagnostics: Res<DiagnosticsStore>,
) {
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|fps| fps.smoothed())
        .unwrap_or_default();
    let help = if is_captured(&cursor) {
        "Esc: tuning"
    } else {
        "Click to play\n\n\
         WASD: move\n\
         Space: jump (hold to keep hopping)\n\
         Right click or F: mag boots on/off\n\
         Q/E: roll, boots off"
    };
    text.set_if_neq(Text(format!("{fps:.0} fps\n{help}")));
}

fn update_status(
    mut text: Single<&mut Text, With<StatusText>>,
    player: Single<(&Transform, &LinearVelocity, &PlayerInput, &Grounded), With<LocalPlayer>>,
    field: AsteroidField,
    names: Query<&Name>,
) {
    let (body, velocity, input, grounded) = *player;
    let boots = match (input.boots, grounded.0) {
        (false, _) => "off",
        (true, false) => "pulling",
        (true, true) => "on the ground",
    };
    let nearest = field
        .attraction(body.translation)
        .map_or_else(String::new, |attraction| {
            let name = names
                .get(attraction.asteroid)
                .map_or("Asteroid", Name::as_str);
            let height = (attraction.height - RADIUS).max(0.0);
            format!("{name}: {height:.0} m")
        });
    text.set_if_neq(Text(format!(
        "{:.1} m/s\nBoots {boots}\n{nearest}",
        velocity.length()
    )));
}
