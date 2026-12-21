//! Marks around the crosshair: where hits came from, where the boots would pull you, and
//! kills.

use std::f32::consts::{FRAC_PI_4, PI};

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    arena::AsteroidField,
    combat::{Dead, Hurt},
    controls::Controls,
    player::{Grounded, LocalPlayer, Player},
};

use super::Crosshair;
use crate::{input::is_captured, view::Watched};

pub fn plugin(app: &mut App) {
    app.init_resource::<HitsFrom>()
        .add_systems(Startup, spawn)
        .add_systems(Update, (note_hits, show_hits, show_pull, show_kill).chain());
}

/// Which way to turn to face something, as an angle on screen in radians, clockwise from
/// straight up. Up on screen is up for you, whichever way that is in space. None when it's
/// straight ahead.
pub fn turn_towards(look: Quat, from: Vec3, to: Vec3) -> Option<f32> {
    let towards = look.inverse() * (to - from);
    let across = towards.truncate();
    if across.length() <= 0.02 * towards.length() {
        // Right behind you: either way round will do.
        return (towards.z > 0.0).then_some(PI);
    }
    Some(across.x.atan2(across.y))
}

/// Puts a mark on a circle around the crosshair, turned to lie along it.
fn on_ring(angle: f32, radius: f32) -> UiTransform {
    UiTransform {
        translation: Val2::px(radius * angle.sin(), -radius * angle.cos()),
        rotation: Rot2::radians(angle),
        ..UiTransform::IDENTITY
    }
}

/// Where each recent hit on you came from, newest last.
#[derive(Resource, Default)]
struct HitsFrom(Vec<HitFrom>);

struct HitFrom {
    attacker: Entity,
    /// Where they were when it hit.
    at: Vec3,
    /// From 0 to 1, by how much it took.
    strength: f32,
    /// Seconds.
    left: f32,
}

impl HitsFrom {
    /// At most this many at once.
    const MOST: usize = 4;
    /// Seconds each stays.
    const SHOWN: f32 = 1.5;
    /// Seconds it takes to fade at the end.
    const FADES: f32 = 0.5;
}

/// One arc on the ring, for the hit of the same number.
#[derive(Component)]
struct HitArc(usize);

/// Where the boots would pull you: on the spot itself when it's in sight, or on a ring
/// around the crosshair pointing the way.
#[derive(Component)]
struct PullMark;

#[derive(Component)]
struct PullDiamond;

#[derive(Component)]
struct PullLabel;

/// One of the four strokes of an X around the crosshair, for a kill.
#[derive(Component)]
struct KillStroke;

const HIT_RING: f32 = 90.0;
const PULL_RING: f32 = 140.0;
const PULL_COLOR: Color = Color::srgb(0.55, 1.0, 0.6);

fn spawn(mut commands: Commands) {
    let middle = || Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    for i in 0..HitsFrom::MOST {
        commands.spawn((
            middle(),
            children![(
                HitArc(i),
                Node {
                    position_type: PositionType::Absolute,
                    width: px(64),
                    height: px(6),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                UiTransform::IDENTITY,
                BackgroundColor(Color::NONE),
            )],
        ));
    }
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        commands.spawn((
            middle(),
            children![(
                KillStroke,
                Node {
                    position_type: PositionType::Absolute,
                    width: px(11),
                    height: px(3),
                    ..default()
                },
                UiTransform {
                    translation: Val2::px(12.0 * x, 12.0 * y),
                    rotation: Rot2::radians(FRAC_PI_4 * x * y),
                    ..UiTransform::IDENTITY
                },
                BackgroundColor(Color::NONE),
                Visibility::Hidden,
            )],
        ));
    }
    // A diamond with how high you are under it.
    commands.spawn((
        PullMark,
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(6),
            ..default()
        },
        Visibility::Hidden,
        children![
            (
                PullDiamond,
                Node {
                    width: px(12),
                    height: px(12),
                    border: UiRect::all(px(2)),
                    ..default()
                },
                UiTransform {
                    rotation: Rot2::radians(FRAC_PI_4),
                    ..UiTransform::IDENTITY
                },
                BorderColor::all(PULL_COLOR),
            ),
            (
                PullLabel,
                Text::default(),
                TextFont::from_font_size(13.0),
                TextColor(PULL_COLOR),
            ),
        ],
    ));
}

fn note_hits(
    mut hurt: MessageReader<Hurt>,
    me: Option<Single<Entity, With<LocalPlayer>>>,
    players: Query<&Transform, With<Player>>,
    mut hits: ResMut<HitsFrom>,
) {
    for event in hurt.read() {
        let Some(me) = me.as_deref().filter(|me| event.victim == **me) else {
            continue;
        };
        // Your own rockets come from where you are.
        let Some(attacker) = event.attacker.filter(|it| it != me) else {
            continue;
        };
        let Ok(at) = players.get(attacker) else {
            continue;
        };
        // The same one again only renews its mark.
        hits.0.retain(|it| it.attacker != attacker);
        hits.0.push(HitFrom {
            attacker,
            at: at.translation,
            strength: (event.damage / 40.0).clamp(0.4, 1.0),
            left: HitsFrom::SHOWN,
        });
        let extra = hits.0.len().saturating_sub(HitsFrom::MOST);
        hits.0.drain(..extra);
    }
}

fn show_hits(
    mut arcs: Query<(&HitArc, &mut UiTransform, &mut BackgroundColor)>,
    mut hits: ResMut<HitsFrom>,
    camera: Single<&Transform, With<Camera3d>>,
    alive: Query<(), (With<LocalPlayer>, Without<Dead>)>,
    watched: Res<Watched>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    hits.0.retain_mut(|hit| {
        hit.left -= dt;
        hit.left > 0.0
    });
    if alive.is_empty() {
        hits.0.clear();
    }
    let showing = watched.0.is_none() && is_captured(&cursor);
    for (arc, mut place, mut color) in &mut arcs {
        let mark = (hits.0.get(arc.0)).filter(|_| showing).and_then(|hit| {
            Some((
                hit,
                turn_towards(camera.rotation, camera.translation, hit.at)?,
            ))
        });
        let Some((hit, angle)) = mark else {
            color.set_if_neq(BackgroundColor(Color::NONE));
            continue;
        };
        let fade = (hit.left / HitsFrom::FADES).min(1.0);
        place.set_if_neq(on_ring(angle, HIT_RING));
        color.set_if_neq(BackgroundColor(Color::srgba(
            1.0,
            0.15,
            0.1,
            0.9 * hit.strength * fade,
        )));
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "where you are, where you look, and the screen"
)]
fn show_pull(
    mark: Single<(&mut Node, &mut Visibility, &ComputedNode), With<PullMark>>,
    mut label: Single<(&mut Text, &mut TextColor), With<PullLabel>>,
    mut diamond: Single<&mut BorderColor, With<PullDiamond>>,
    me: Option<Single<(&Transform, &Grounded), (With<LocalPlayer>, Without<Dead>)>>,
    camera: Single<(&Camera, &Transform), (With<Camera3d>, Without<LocalPlayer>)>,
    window: Single<(&Window, &CursorOptions), With<PrimaryWindow>>,
    field: AsteroidField,
    watched: Res<Watched>,
    controls: Res<Controls>,
) {
    /// Away from the edges of the screen, in logical pixels.
    const MARGIN: f32 = 40.0;

    let (mut node, mut visibility, size) = mark.into_inner();
    let (window, cursor) = *window;
    let pull = me
        .filter(|me| !me.1.0 && watched.0.is_none() && is_captured(cursor))
        .and_then(|me| Some((me.0.translation, field.attraction(me.0.translation)?)));
    let Some((at, attraction)) = pull else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    let (camera, eyes) = *camera;
    let spot = at - attraction.up * attraction.height;
    let screen = Vec2::new(window.width(), window.height());
    let in_sight = (camera
        .world_to_viewport(&GlobalTransform::from(*eyes), spot)
        .ok())
    .filter(|it| it.cmpge(Vec2::splat(MARGIN)).all() && it.cmple(screen - MARGIN).all());
    let place = in_sight.unwrap_or_else(|| {
        let angle = turn_towards(eyes.rotation, eyes.translation, spot).unwrap_or(0.0);
        screen / 2.0 + PULL_RING * Vec2::new(angle.sin(), -angle.cos())
    });
    // The diamond's middle on the spot.
    let half = size.size() * size.inverse_scale_factor() / 2.0;
    let (left, top) = (px(place.x - half.x), px(place.y - 6.0));
    if node.left != left || node.top != top {
        (node.left, node.top) = (left, top);
    }
    // Fainter while they're off, as where they would pull you.
    let shade = PULL_COLOR.with_alpha(if controls.boots { 0.9 } else { 0.35 });
    diamond.set_if_neq(BorderColor::all(shade));
    label.1.set_if_neq(TextColor(shade));
    let height = format!("{:.0} m", attraction.height.max(0.0));
    if label.0.0 != height {
        label.0.0 = height;
    }
}

fn show_kill(
    crosshair: Single<&Crosshair>,
    mut strokes: Query<(&mut Visibility, &mut BackgroundColor), With<KillStroke>>,
) {
    let killed = crosshair.killed && crosshair.hit > 0.0;
    for (mut visibility, mut color) in &mut strokes {
        let (shown, shade) = if killed {
            (Visibility::Inherited, Color::srgba(1.0, 0.2, 0.15, 0.95))
        } else {
            (Visibility::Hidden, Color::NONE)
        };
        visibility.set_if_neq(shown);
        color.set_if_neq(BackgroundColor(shade));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Degrees clockwise from straight up on screen.
    fn turn(look: Quat, to: Vec3) -> Option<f32> {
        let degrees = turn_towards(look, Vec3::ZERO, to)?.to_degrees().round();
        // Half way round is the same either way.
        Some(if degrees == -180.0 { 180.0 } else { degrees })
    }

    #[test]
    fn marks_point_the_way_to_turn() {
        let ahead = Quat::IDENTITY;
        assert_eq!(turn(ahead, Vec3::NEG_Z), None, "straight ahead");
        assert_eq!(turn(ahead, Vec3::X), Some(90.0), "to the right");
        assert_eq!(turn(ahead, Vec3::NEG_X), Some(-90.0), "to the left");
        assert_eq!(turn(ahead, Vec3::Y), Some(0.0), "above");
        assert_eq!(turn(ahead, Vec3::Z), Some(180.0), "right behind");
        // Behind and a little to the right: turning right is shortest.
        assert_eq!(turn(ahead, Vec3::new(0.5, 0.0, 1.0)), Some(90.0));
        // Upside down, what's above in space is below on screen.
        let flipped = Quat::from_rotation_z(PI);
        assert_eq!(turn(flipped, Vec3::Y), Some(180.0));
        // Looking right, something ahead in space is to the left.
        let right = Quat::from_rotation_y(-PI / 2.0);
        assert_eq!(turn(right, Vec3::NEG_Z), Some(-90.0));
    }
}
