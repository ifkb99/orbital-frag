//! The time trial on screen: the checkpoints under the clock, how you do against the ghost,
//! where to go, and the leaderboard while the clock stands still.

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    player::LocalPlayer,
    trial::{MOST_CHECKPOINTS, Trial},
};

use super::{
    marks::turn_towards,
    scores::{CYAN, DIM, PALE, cell, row_node},
};
use crate::{
    input::is_captured,
    keys::{Action, Actions},
    settings::LocalSettings,
    trial::{COLOR, Ghost, Line, Records, Rival, YOUR_BEST, written},
};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn).add_systems(
        Update,
        (
            show_boxes,
            show_gap,
            show_marks,
            show_ghost_mark,
            show_board,
        )
            .chain(),
    );
}

const BEHIND: Color = Color::srgb(1.0, 0.45, 0.35);
/// As the ghost itself.
const GHOST: Color = Color::srgb(0.75, 0.65, 1.0);
const AHEAD: Color = Color::srgb(0.45, 1.0, 0.55);

/// The row under the clock and your health, only there in a time trial.
#[derive(Component)]
struct Boxes;

/// Filled in once you have that checkpoint.
#[derive(Component)]
struct Box(usize);

/// Seconds ahead of or behind the ghost, for a while after each checkpoint.
#[derive(Component, Default)]
struct Gap {
    /// Checkpoints when it last changed.
    of: usize,
    left: f32,
}

/// On the place of a checkpoint, or on a ring around the crosshair pointing there.
#[derive(Component)]
struct Mark(usize);

#[derive(Component)]
struct GhostMark;

#[derive(Component)]
struct Board;

/// What the board is filled from, so that it's only made again when that changes.
#[derive(Component, Default, PartialEq)]
struct Shown {
    lines: Vec<Line>,
    latest: Option<u32>,
    rival: String,
    ghost: bool,
    title: &'static str,
    hint: String,
}

fn color() -> Color {
    COLOR.into()
}

fn spawn(mut commands: Commands) {
    let row = |top: f32| Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: px(top),
        justify_content: JustifyContent::Center,
        column_gap: px(6),
        ..default()
    };
    commands
        .spawn((Boxes, row(86.0), Visibility::Hidden))
        .with_children(|boxes| {
            for which in 0..MOST_CHECKPOINTS {
                boxes.spawn((
                    Box(which),
                    Node {
                        width: px(20),
                        height: px(10),
                        border: UiRect::all(px(2)),
                        ..default()
                    },
                    BorderColor::all(color()),
                    BackgroundColor(Color::NONE),
                ));
            }
        });
    commands.spawn((
        row(100.0),
        children![(
            Gap::default(),
            Text::default(),
            TextFont::from_font_size(22.0),
            TextColor(PALE),
        )],
    ));
    let mark = |shade: Color| {
        (
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Text::default(),
            TextFont::from_font_size(14.0),
            TextColor(shade),
            TextLayout::justify(Justify::Center),
            Visibility::Hidden,
        )
    };
    for which in 0..MOST_CHECKPOINTS {
        commands.spawn((Mark(which), mark(color())));
    }
    commands.spawn((GhostMark, mark(GHOST)));
    commands.spawn((
        Board,
        Shown::default(),
        Node {
            position_type: PositionType::Absolute,
            left: px(24),
            top: percent(24),
            width: px(380),
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(16), px(12)),
            row_gap: px(1),
            border: UiRect::all(px(1)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.03, 0.8)),
        BorderColor::all(color().with_alpha(0.5)),
        Visibility::Hidden,
    ));
}

fn shown(yes: bool) -> Visibility {
    if yes {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn show_boxes(
    mut row: Single<&mut Visibility, With<Boxes>>,
    mut boxes: Query<(&Box, &mut Node, &mut BackgroundColor)>,
    trial: Option<Res<Trial>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
) {
    row.set_if_neq(shown(trial.is_some() && is_captured(&cursor)));
    let Some(trial) = trial else {
        return;
    };
    for (Box(which), mut node, mut fill) in &mut boxes {
        let display = if *which < trial.places().len() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        let shade = if trial.has(*which) {
            color()
        } else {
            Color::srgba(0.0, 0.0, 0.0, 0.35)
        };
        fill.set_if_neq(BackgroundColor(shade));
    }
}

/// In seconds, less than 0 when you're faster. By how many each of you has, because everyone
/// takes them in another order.
fn gap(trial: &Trial, rival: &Rival) -> Option<f32> {
    let (which, mine) = trial.run.splits.iter().enumerate().next_back()?;
    let theirs = rival.run.splits.get(which)?;
    Some((mine.at as f32 - theirs.at as f32) / 1000.0)
}

fn show_gap(
    line: Single<(&mut Gap, &mut Text, &mut TextColor)>,
    trial: Option<Res<Trial>>,
    rival: Option<Res<Rival>>,
    settings: Res<LocalSettings>,
    time: Res<Time>,
) {
    /// Seconds.
    const STAYS: f32 = 2.5;

    let (mut state, mut text, mut shade) = line.into_inner();
    let count = trial.as_ref().map_or(0, |it| it.run.splits.len());
    if count != state.of {
        state.of = count;
        let gap = (trial.zip(rival))
            .filter(|_| settings.ghost)
            .and_then(|(trial, rival)| gap(&trial, &rival));
        state.left = if gap.is_some() { STAYS } else { 0.0 };
        if let Some(gap) = gap {
            text.0 = format!("{gap:+.2}");
            shade.0 = if gap > 0.0 { BEHIND } else { AHEAD };
        }
    }
    state.left -= time.delta_secs();
    if state.left <= 0.0 && !text.0.is_empty() {
        text.0.clear();
    }
}

/// Where a mark goes, from the middle of what it says. Out of sight it's on a ring.
fn place_on_screen(
    at: Vec3,
    (camera, eyes): (&Camera, &Transform),
    window: &Window,
) -> (Vec2, bool) {
    /// Away from the edges of the screen, in logical pixels.
    const MARGIN: f32 = 40.0;
    const RING: f32 = 200.0;

    let screen = Vec2::new(window.width(), window.height());
    let in_sight = (camera
        .world_to_viewport(&GlobalTransform::from(*eyes), at)
        .ok())
    .filter(|it| it.cmpge(Vec2::splat(MARGIN)).all() && it.cmple(screen - MARGIN).all());
    match in_sight {
        Some(place) => (place, true),
        None => {
            let angle = turn_towards(eyes.rotation, eyes.translation, at).unwrap_or(0.0);
            let ring = RING.min(screen.y * 0.35);
            (
                screen / 2.0 + ring * Vec2::new(angle.sin(), -angle.cos()),
                false,
            )
        }
    }
}

fn move_to(node: &mut Mut<Node>, size: &ComputedNode, middle: Vec2) {
    let half = size.size() * size.inverse_scale_factor() / 2.0;
    let (left, top) = (px(middle.x - half.x), px(middle.y - half.y));
    if node.left != left || node.top != top {
        (node.left, node.top) = (left, top);
    }
}

fn show_marks(
    mut marks: Query<(
        &Mark,
        &mut Node,
        &ComputedNode,
        &mut Text,
        &mut TextColor,
        &mut Visibility,
    )>,
    trial: Option<Res<Trial>>,
    me: Option<Single<&Transform, With<LocalPlayer>>>,
    camera: Single<(&Camera, &Transform), (With<Camera3d>, Without<LocalPlayer>)>,
    window: Single<(&Window, &CursorOptions), With<PrimaryWindow>>,
) {
    let (window, cursor) = *window;
    // Where there are marks already, to keep them apart: places behind you all end up close
    // together on the ring.
    let mut taken: Vec<Vec2> = Vec::new();
    let going = (trial.zip(me)).filter(|(trial, _)| is_captured(cursor) && !trial.finished);
    for (Mark(which), mut node, size, mut text, mut shade, mut visibility) in &mut marks {
        let wanted = going.as_ref().and_then(|(trial, me)| {
            let place = *trial.places().get(*which).filter(|_| !trial.has(*which))?;
            Some((place, me.translation.distance(place)))
        });
        visibility.set_if_neq(shown(wanted.is_some()));
        let Some((place, away)) = wanted else {
            continue;
        };
        let (mut middle, in_sight) = place_on_screen(place, *camera, window);
        while !in_sight
            && (taken.iter()).any(|it| (*it - middle).abs().cmplt(Vec2::new(52.0, 17.0)).all())
        {
            middle.y += 18.0;
        }
        taken.push(middle);
        move_to(&mut node, size, middle);
        text.set_if_neq(Text(format!("{away:.0} m")));
        // Close by you see the thing itself.
        let strength = match in_sight {
            true => ((away - 6.0) / 10.0).clamp(0.0, 1.0),
            false => 0.55,
        };
        shade.set_if_neq(TextColor(color().with_alpha(strength)));
    }
}

/// So that you find it far away. Only when it's in front of you: it's no goal.
fn show_ghost_mark(
    mark: Single<(&mut Node, &ComputedNode, &mut Text, &mut Visibility), With<GhostMark>>,
    ghost: Option<Single<(&Ghost, &Transform)>>,
    rival: Option<Res<Rival>>,
    camera: Single<(&Camera, &Transform), (With<Camera3d>, Without<Ghost>)>,
    window: Single<(&Window, &CursorOptions), With<PrimaryWindow>>,
) {
    /// In m. Closer than this you see the ghost itself.
    const CLOSE: f32 = 12.0;

    let (mut node, size, mut text, mut visibility) = mark.into_inner();
    let (window, cursor) = *window;
    let place = (ghost
        .filter(|it| it.0.flies && is_captured(cursor))
        .zip(rival))
    .and_then(|(ghost, rival)| {
        let (camera, eyes) = *camera;
        let at = ghost.1.translation;
        let above = at + eyes.rotation * Vec3::Y * 1.6;
        let (middle, in_sight) = place_on_screen(above, (camera, eyes), window);
        let away = eyes.translation.distance(at);
        (in_sight && away > CLOSE).then_some((middle, rival))
    });
    visibility.set_if_neq(shown(place.is_some()));
    if let Some((middle, rival)) = place {
        text.set_if_neq(Text(rival.name.clone()));
        move_to(&mut node, size, middle);
    }
}

/// Before the start and after the finish, and while the scores key is held.
fn show_board(
    board: Single<(Entity, &mut Shown, &mut Visibility), With<Board>>,
    trial: Option<Res<Trial>>,
    records: Option<Res<Records>>,
    rival: Option<Res<Rival>>,
    settings: Res<LocalSettings>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    actions: Actions,
    typing: Option<Res<crate::chat::Typing>>,
    mut commands: Commands,
) {
    let (board, mut before, mut visibility) = board.into_inner();
    let held = actions.pressed(Action::Scores) && !typing.is_some_and(|it| it.is_open());
    let wanted = (trial.zip(records)).filter(|(trial, _)| {
        is_captured(&cursor) && (trial.began().is_none() || trial.finished || held)
    });
    visibility.set_if_neq(shown(wanted.is_some()));
    let Some((trial, records)) = wanted else {
        return;
    };
    let latest = records.latest.filter(|_| trial.finished);
    let title = match latest {
        Some(latest) if records.best() == Some(latest) => "NEW BEST TIME",
        _ => "TIME TRIAL",
    };
    let restart = settings.keys.names(Action::Restart);
    let toggle = settings.keys.names(Action::Ghost);
    let hint = match (trial.finished, trial.began()) {
        (true, _) => format!("{restart}: try again"),
        (_, Some(_)) => format!("{restart}: start again"),
        _ => "Touch every checkpoint, in any order.\nThe clock starts when you move.".into(),
    };
    let on = if settings.ghost { "on" } else { "off" };
    let next = Shown {
        lines: records.lines(&settings.name),
        latest,
        rival: rival.map_or_else(String::new, |it| it.name.clone()),
        ghost: settings.ghost,
        title,
        hint: format!("{hint}\n{toggle}: ghost {on}"),
    };
    if *before == next {
        return;
    }
    *before = next;
    let now = &*before;
    commands
        .entity(board)
        .despawn_children()
        .with_children(|board| {
            board.spawn((
                Text::new(now.title),
                TextFont::from_font_size(20.0),
                TextColor(color()),
                Node {
                    margin: UiRect::bottom(px(6)),
                    ..default()
                },
            ));
            let best = now.lines.iter().position(|it| it.yours);
            for (place, line) in now.lines.iter().enumerate() {
                let new = line.yours && Some(line.time) == now.latest;
                let shade = match line.yours {
                    true if new => Color::WHITE,
                    true => CYAN,
                    false => PALE,
                };
                let background = new.then_some(color().with_alpha(0.3));
                board.spawn(row_node(background)).with_children(|row| {
                    cell(row, &(place + 1).to_string(), 17.0, DIM, px(22), false);
                    cell(row, &line.name, 17.0, shade, Val::Auto, true);
                    if now.ghost
                        && match line.yours {
                            true => now.rival == YOUR_BEST && best == Some(place),
                            false => now.rival == line.name,
                        }
                    {
                        cell(row, "ghost", 14.0, GHOST, px(50), false);
                    }
                    cell(row, &written(line.time), 17.0, shade, px(80), false);
                });
            }
            if let Some(latest) = now.latest
                && !now.lines.iter().any(|it| it.yours && it.time == latest)
            {
                let text = format!("This time: {}", written(latest));
                board.spawn((
                    Text::new(text),
                    TextFont::from_font_size(17.0),
                    TextColor(Color::WHITE),
                ));
            }
            board.spawn((
                Text::new(now.hint.clone()),
                TextFont::from_font_size(14.0),
                TextColor(PALE),
                Node {
                    margin: UiRect::top(px(8)),
                    ..default()
                },
            ));
        });
}
