//! What sits at the edges of the screen: health, points and lives at the top, speed and the
//! boots at the bottom left, and the weapon at the bottom right.

use avian3d::prelude::*;
use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    combat::{Armor, Dead, FULL_HEALTH, Health, LOW_HEALTH},
    controls::Controls,
    grapple::Grapple,
    player::{Grounded, LocalPlayer},
    rules::{Phase, Score},
    simulation::CurrentTick,
    trial::Trial,
    tuning::Tuning,
    weapons::Gun,
};

use crate::{input::is_captured, view::Watched};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn).add_systems(
        Update,
        (
            show_panels,
            update_health,
            update_armor,
            update_lives,
            update_speed,
            update_weapon,
        )
            .chain(),
    );
}

/// Everything here, to hide while you aren't playing.
#[derive(Component)]
struct Panel;

#[derive(Component)]
struct HealthNumber;

#[derive(Component)]
struct HealthFill;

/// Health you just lost, which drains away after a moment.
#[derive(Component, Default)]
struct HealthGhost(Ghost);

#[derive(Component)]
struct ArmorNumber;

/// Above the health, on the same scale.
#[derive(Component)]
struct ArmorFill;

#[derive(Component)]
struct LivesText;

#[derive(Component)]
struct SpeedText;

#[derive(Component)]
struct BootsText;

#[derive(Component)]
struct WeaponText;

#[derive(Component)]
struct AmmoText;

/// How far the weapon is raised, while switching.
#[derive(Component)]
struct RaiseFill;

/// In logical pixels.
const HEALTH_WIDTH: f32 = 240.0;
const RAISE_WIDTH: f32 = 140.0;

const ARMOR: Color = Color::srgb(0.35, 0.65, 1.0);

/// The part of the health bar that shows what was just lost.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Ghost {
    shown: f32,
    /// Health last time, to notice a new hit.
    last: f32,
    /// Seconds since the last hit.
    held: f32,
}

impl Ghost {
    /// Seconds before it drains.
    const HOLD: f32 = 0.5;
    /// Health per second.
    const DRAIN: f32 = 80.0;

    /// Healing and coming back show at once.
    fn follow(self, health: f32, dt: f32) -> Self {
        if health >= self.shown {
            return Self {
                shown: health,
                last: health,
                held: 0.0,
            };
        }
        let held = if health < self.last {
            0.0
        } else {
            self.held + dt
        };
        let shown = if held < Self::HOLD {
            self.shown
        } else {
            (self.shown - Self::DRAIN * dt).max(health)
        };
        Self {
            shown,
            last: health,
            held,
        }
    }
}

fn spawn(mut commands: Commands) {
    let bar = |width: f32, height: f32| Node {
        width: px(width),
        height: px(height),
        ..default()
    };
    let fill = || Node {
        position_type: PositionType::Absolute,
        height: percent(100),
        ..default()
    };
    let faint = Color::srgba(1.0, 1.0, 1.0, 0.75);
    // Under the clock.
    commands.spawn((
        Panel,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            top: px(54),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(4),
            ..default()
        },
        children![
            (
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(10),
                    ..default()
                },
                children![
                    (
                        HealthNumber,
                        Text::default(),
                        TextFont::from_font_size(20.0),
                        TextLayout::justify(Justify::Right),
                        Node {
                            width: px(40),
                            ..default()
                        },
                    ),
                    (
                        bar(HEALTH_WIDTH, 12.0),
                        BackgroundColor(Color::srgba(0.0, 0.0, 0.02, 0.55)),
                        children![
                            (
                                HealthGhost::default(),
                                fill(),
                                BackgroundColor(faint.with_alpha(0.35))
                            ),
                            (HealthFill, fill(), BackgroundColor(Color::NONE)),
                            (
                                ArmorFill,
                                Node {
                                    position_type: PositionType::Absolute,
                                    top: px(-6),
                                    height: px(4),
                                    ..default()
                                },
                                BackgroundColor(ARMOR),
                            ),
                        ],
                    ),
                    // As wide as the other number, so the bar stays in the middle.
                    (
                        ArmorNumber,
                        Text::default(),
                        TextFont::from_font_size(20.0),
                        TextColor(ARMOR),
                        Node {
                            width: px(40),
                            ..default()
                        },
                    ),
                ],
            ),
            (
                LivesText,
                Text::default(),
                TextFont::from_font_size(15.0),
                TextColor(faint),
            ),
        ],
    ));
    commands.spawn((
        Panel,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(24),
            left: px(24),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        children![
            (SpeedText, Text::default(), TextFont::from_font_size(28.0)),
            (
                BootsText,
                Text::default(),
                TextFont::from_font_size(15.0),
                TextColor(faint),
            ),
        ],
    ));
    commands.spawn((
        Panel,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(24),
            right: px(24),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            row_gap: px(4),
            ..default()
        },
        children![
            (
                WeaponText,
                Text::default(),
                TextFont::from_font_size(16.0),
                TextColor(faint),
            ),
            (AmmoText, Text::default(), TextFont::from_font_size(30.0)),
            (
                bar(RAISE_WIDTH, 4.0),
                children![(RaiseFill, fill(), BackgroundColor(Color::NONE))],
            ),
        ],
    ));
}

/// Only while you play, and not behind the menu.
fn show_panels(
    mut panels: Query<&mut Visibility, With<Panel>>,
    me: Query<(), (With<LocalPlayer>, Without<Dead>)>,
    watched: Res<Watched>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
) {
    let shown = !me.is_empty() && watched.0.is_none() && is_captured(&cursor);
    let visibility = if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut panel in &mut panels {
        panel.set_if_neq(visibility);
    }
}

fn update_health(
    me: Option<Single<&Health, With<LocalPlayer>>>,
    mut number: Single<&mut Text, With<HealthNumber>>,
    fill: Single<(&mut Node, &mut BackgroundColor), (With<HealthFill>, Without<HealthGhost>)>,
    ghost: Single<(&mut HealthGhost, &mut Node), Without<HealthFill>>,
    time: Res<Time>,
) {
    /// Pulses a second, while low.
    const PULSE: f32 = 1.5;

    let health = me.map_or(FULL_HEALTH, |it| it.0).clamp(0.0, FULL_HEALTH);
    let shown = health.ceil().to_string();
    if number.0 != shown {
        number.0 = shown;
    }
    let part = |health: f32| percent(100.0 * health / FULL_HEALTH);
    let (mut node, mut color) = fill.into_inner();
    if node.width != part(health) {
        node.width = part(health);
    }
    let shade = if health < LOW_HEALTH {
        let beat = (time.elapsed_secs() * PULSE * std::f32::consts::TAU).sin();
        Color::srgba(1.0, 0.22, 0.15, 0.75 + 0.25 * beat)
    } else {
        Color::srgba(0.92, 0.95, 1.0, 0.9)
    };
    color.set_if_neq(BackgroundColor(shade));
    let (mut ghost, mut node) = ghost.into_inner();
    ghost.0 = ghost.0.follow(health, time.delta_secs());
    if node.width != part(ghost.0.shown) {
        node.width = part(ghost.0.shown);
    }
}

/// Nothing at all without any.
fn update_armor(
    me: Option<Single<&Armor, With<LocalPlayer>>>,
    mut number: Single<&mut Text, With<ArmorNumber>>,
    mut fill: Single<&mut Node, With<ArmorFill>>,
) {
    let armor = me.map_or(0.0, |it| it.0).max(0.0);
    let shown = match armor.ceil() {
        0.0 => String::new(),
        armor => armor.to_string(),
    };
    if number.0 != shown {
        number.0 = shown;
    }
    let width = percent(100.0 * (armor / FULL_HEALTH).min(1.0));
    if fill.width != width {
        fill.width = width;
    }
}

fn update_lives(
    me: Option<Single<&Score, With<LocalPlayer>>>,
    phase: Option<Single<&Phase>>,
    mut text: Single<&mut Text, With<LivesText>>,
    trial: Option<Res<Trial>>,
) {
    let streak = |score: &Score| match score.streak {
        0 | 1 => String::new(),
        streak => format!("    {streak} in a row"),
    };
    let line = match (me, phase.as_deref()) {
        // Nobody is there.
        _ if trial.is_some() => String::new(),
        (Some(score), Some(Phase::Playing { .. })) => {
            let streak = streak(&score);
            format!("Points {}    Lives {}{streak}", score.points, score.lives)
        }
        (Some(score), Some(Phase::Endless)) => {
            format!("Points {}{}", score.points, streak(&score))
        }
        _ => String::new(),
    };
    if text.0 != line {
        text.0 = line;
    }
}

fn update_speed(
    me: Option<Single<(&LinearVelocity, &Grounded, &Grapple), With<LocalPlayer>>>,
    controls: Res<Controls>,
    speed: Single<&mut Text, (With<SpeedText>, Without<BootsText>)>,
    boots: Single<&mut Text, (With<BootsText>, Without<SpeedText>)>,
) {
    let Some(me) = me else {
        return;
    };
    let (velocity, grounded, grapple) = *me;
    let fast = format!("{:.0} m/s", velocity.length());
    let boots_are = match (controls.boots, grounded.0) {
        (false, _) => "Boots off",
        (true, false) if grapple.hook.is_some() => "Boots waiting",
        (true, false) => "Boots pulling",
        (true, true) => "Boots on the ground",
    };
    for (mut text, new) in [
        (speed.into_inner(), fast),
        (boots.into_inner(), boots_are.into()),
    ] {
        if text.0 != new {
            text.0 = new;
        }
    }
}

fn update_weapon(
    me: Option<Single<&Gun, With<LocalPlayer>>>,
    controls: Res<Controls>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    name: Single<&mut Text, (With<WeaponText>, Without<AmmoText>)>,
    ammo: Single<&mut Text, (With<AmmoText>, Without<WeaponText>)>,
    raise: Single<(&mut Node, &mut BackgroundColor), With<RaiseFill>>,
) {
    let Some(gun) = me else {
        return;
    };
    let weapon = controls.weapon;
    let loaded = (gun.loaded(weapon, &tuning))
        .map_or_else(String::new, |(left, fit)| format!("{left} / {fit}"));
    for (mut text, new) in [
        (name.into_inner(), weapon.name().to_string()),
        (ammo.into_inner(), loaded),
    ] {
        if text.0 != new {
            text.0 = new;
        }
    }
    let raised = gun.raised(weapon, tick.0).clamp(0.0, 1.0);
    let (mut node, mut color) = raise.into_inner();
    let (width, shade) = if raised < 1.0 {
        (RAISE_WIDTH * raised, Color::srgba(1.0, 1.0, 1.0, 0.6))
    } else {
        (0.0, Color::NONE)
    };
    if node.width != px(width) {
        node.width = px(width);
    }
    color.set_if_neq(BackgroundColor(shade));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_just_lost_lingers_then_drains_and_healing_shows_at_once() {
        let step = 0.1;
        let mut ghost = Ghost::default().follow(100.0, step);
        ghost = ghost.follow(60.0, step);
        assert_eq!(ghost.shown, 100.0, "the hit");
        for _ in 0..4 {
            ghost = ghost.follow(60.0, step);
        }
        assert_eq!(ghost.shown, 100.0, "still there");
        for _ in 0..20 {
            ghost = ghost.follow(60.0, step);
        }
        assert_eq!(ghost.shown, 60.0, "drained");
        // Another hit holds it again.
        ghost = ghost.follow(30.0, step);
        assert_eq!(ghost.shown, 60.0);
        ghost = ghost.follow(100.0, step);
        assert_eq!(ghost.shown, 100.0, "healed");
    }
}
