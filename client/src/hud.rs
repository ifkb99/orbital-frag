//! On-screen text.

use avian3d::prelude::*;
use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    arena::AsteroidField,
    combat::{Dead, Health, Hurt},
    controls::Controls,
    net::ConnectionStatus,
    player::{Grounded, LocalPlayer, RADIUS},
    weapons::Weapon,
};

use crate::{input::is_captured, play::Mode};

pub fn plugin(app: &mut App) {
    app.add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_systems(Startup, spawn_hud)
        .add_systems(
            Update,
            (
                update_help,
                update_connection,
                update_status,
                react_to_hurt,
                fade_reactions,
            )
                .chain(),
        );
}

#[derive(Component)]
struct HelpText;

#[derive(Component)]
struct StatusText;

#[derive(Component)]
struct ConnectionText;

/// Grows and changes colour for a moment when you hit someone.
#[derive(Component, Default)]
struct Crosshair {
    /// Seconds left to show the hit.
    hit: f32,
    killed: bool,
}

/// Tints the whole screen when you get hurt. From 1 down to 0.
#[derive(Component, Default)]
struct HurtTint(f32);

/// Announces kills and deaths.
#[derive(Component, Default)]
struct Announcement {
    seconds_left: f32,
}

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
    let fill_screen = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn((
        HurtTint::default(),
        BackgroundColor(Color::NONE),
        fill_screen.clone(),
    ));
    commands.spawn((
        fill_screen,
        children![(
            Crosshair::default(),
            Node::default(),
            BackgroundColor::default(),
        )],
    ));
    let centered = |top| Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: percent(top),
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn((
        centered(30),
        children![(Announcement::default(), Text::default())],
    ));
    commands.spawn((
        centered(18),
        children![(
            ConnectionText,
            Text::default(),
            TextLayout::justify(Justify::Center),
        )],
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
         Left click: shoot\n\
         1/2: rocket launcher/shotgun\n\
         Q/E: roll, boots off"
    };
    text.set_if_neq(Text(format!("{fps:.0} fps\n{help}")));
}

fn update_connection(
    mut text: Single<&mut Text, With<ConnectionText>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    mode: Res<Mode>,
    status: Res<ConnectionStatus>,
) {
    // For the host it says how to join, which would only be in the way of playing.
    let hide = mode.decides() && is_captured(&cursor);
    let status = if hide { "" } else { &status.0 };
    text.set_if_neq(Text::new(status));
}

fn update_status(
    mut text: Single<&mut Text, With<StatusText>>,
    player: Single<(&Transform, &LinearVelocity, &Grounded, &Health), With<LocalPlayer>>,
    input: Res<Controls>,
    field: AsteroidField,
    names: Query<&Name>,
) {
    let (body, velocity, grounded, health) = *player;
    let weapon = match input.weapon {
        Weapon::RocketLauncher => "Rocket launcher",
        Weapon::Shotgun => "Shotgun",
    };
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
        "{:.1} m/s\nBoots {boots}\n{nearest}\n\nHealth {:.0}\n{weapon}",
        velocity.length(),
        health.0.ceil()
    )));
}

fn react_to_hurt(
    mut hurt: MessageReader<Hurt>,
    player: Single<Entity, With<LocalPlayer>>,
    names: Query<&Name>,
    mut crosshair: Single<&mut Crosshair>,
    mut tint: Single<&mut HurtTint>,
    announcement: Single<(&mut Announcement, &mut Text)>,
) {
    let (mut announcement, mut text) = announcement.into_inner();
    let name = |who| names.get(who).map_or("someone", Name::as_str);
    for event in hurt.read() {
        let mine = event.attacker == Some(*player);
        let to_me = event.victim == *player;
        if to_me {
            // Stronger for worse hits, so that a rocket jump is only a flicker.
            tint.0 = (event.damage / 50.0).clamp(0.15, 1.0).max(tint.0);
        } else if mine {
            // A kill shouldn't be hidden by a smaller hit in the same moment.
            crosshair.killed = event.killed || (crosshair.killed && crosshair.hit > 0.0);
            crosshair.hit = if event.killed { 0.4 } else { 0.15 };
        }
        let news = match event.attacker {
            _ if !event.killed => continue,
            Some(_) if mine && to_me => "You blew yourself up".to_string(),
            Some(_) if mine => format!("You destroyed {}", name(event.victim)),
            Some(attacker) if to_me => format!("{} destroyed you", name(attacker)),
            None if to_me => "You were lost in space".to_string(),
            _ => continue,
        };
        info!("{news}");
        text.0 = news;
        announcement.seconds_left = 2.0;
    }
}

fn fade_reactions(
    crosshair: Single<(&mut Crosshair, &mut Node, &mut BackgroundColor), Without<HurtTint>>,
    tint: Single<(&mut HurtTint, &mut BackgroundColor), Without<Crosshair>>,
    announcement: Single<(&mut Announcement, &mut Text)>,
    dead: Query<(), (With<LocalPlayer>, With<Dead>)>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();

    let (mut crosshair, mut node, mut color) = crosshair.into_inner();
    crosshair.hit = (crosshair.hit - dt).max(0.0);
    let (size, shade) = match (crosshair.hit > 0.0, crosshair.killed) {
        (false, _) => (4.0, Color::WHITE.with_alpha(0.8)),
        (true, false) => (10.0, Color::srgb(1.0, 0.75, 0.2)),
        (true, true) => (16.0, Color::srgb(1.0, 0.2, 0.15)),
    };
    (node.width, node.height) = (px(size), px(size));
    color.0 = shade;

    let (mut tint, mut color) = tint.into_inner();
    // Stays red until you respawn.
    tint.0 = if dead.is_empty() {
        tint.0 * (-5.0 * dt).exp()
    } else {
        1.0
    };
    color.0 = Color::srgba(0.8, 0.05, 0.0, 0.3 * tint.0);

    let (mut announcement, mut text) = announcement.into_inner();
    if announcement.seconds_left > 0.0 {
        announcement.seconds_left -= dt;
        if announcement.seconds_left <= 0.0 {
            text.0.clear();
        }
    }
}
