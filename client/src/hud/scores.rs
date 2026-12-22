//! The scoreboard: while the scores key is held, and by itself when a match is over.

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    combat::Dead,
    player::{LocalPlayer, Player},
    rules::{self, Phase, Score},
    simulation::CurrentTick,
    trial::Trial,
};

use super::seconds_until;
use crate::{
    input::is_captured,
    keys::{Action, Actions},
};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, show.run_if(not(resource_exists::<Trial>)));
}

pub const CYAN: Color = Color::srgb(0.13, 0.78, 1.0);
pub const PALE: Color = Color::srgb(0.8, 0.83, 0.88);
pub const DIM: Color = Color::srgb(0.5, 0.53, 0.6);
const RED: Color = Color::srgb(1.0, 0.18, 0.39);

const WIDTH: f32 = 520.0;
const PLACE: f32 = 44.0;
const NUMBER: f32 = 80.0;

#[derive(Component)]
struct Board;

/// What the rows are filled from, so that they're only made again when it changes.
#[derive(Component, Default, PartialEq)]
struct Shown(Vec<Row>, String);

#[derive(Clone, PartialEq, Debug)]
struct Row {
    name: String,
    score: Score,
    me: bool,
    dead: bool,
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            top: percent(18),
            justify_content: JustifyContent::Center,
            ..default()
        },
        GlobalZIndex(2),
        children![(
            Board,
            Shown::default(),
            Node {
                width: px(WIDTH),
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(px(20), px(14)),
                row_gap: px(2),
                border: UiRect::all(px(1)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.03, 0.9)),
            BorderColor::all(CYAN.with_alpha(0.5)),
            Visibility::Hidden,
        )],
    ));
}

/// What the header says about the match.
fn describe(phase: &Phase, now: CurrentTick) -> String {
    match *phase {
        Phase::Endless => "Endless".into(),
        Phase::Waiting => "Warming up".into(),
        Phase::Countdown { ends_at } => format!("Starts in {}", seconds_until(ends_at, now)),
        Phase::Playing { ends_at, .. } if ends_at == rules::NO_END => "Match".into(),
        Phase::Playing { ends_at, .. } => {
            let left = seconds_until(ends_at, now);
            format!("Match, {}:{:02} left", left / 60, left % 60)
        }
        Phase::Results { .. } => "Match over".into(),
    }
}

fn show(
    board: Single<(Entity, &mut Shown, &mut Visibility), With<Board>>,
    phase: Option<Single<&Phase>>,
    players: Query<(&Name, &Score, Has<LocalPlayer>, Has<Dead>), With<Player>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    actions: Actions,
    typing: Option<Res<crate::chat::Typing>>,
    now: Res<CurrentTick>,
    mut commands: Commands,
) {
    let (board, mut shown, mut visibility) = board.into_inner();
    let over = matches!(phase.as_deref(), Some(Phase::Results { .. }));
    // Its key may be a letter that's being typed.
    let held = actions.pressed(Action::Scores) && !typing.is_some_and(|it| it.is_open());
    let wanted = phase.is_some() && is_captured(&cursor) && (over || held);
    visibility.set_if_neq(if wanted {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let Some(phase) = phase.filter(|_| wanted) else {
        return;
    };
    let mut rows: Vec<Row> = (players.iter())
        .map(|(name, score, me, dead)| Row {
            name: name.to_string(),
            score: *score,
            me,
            dead,
        })
        .collect();
    rows.sort_by(|a, b| {
        (rules::rank(&a.score).cmp(&rules::rank(&b.score))).then(a.name.cmp(&b.name))
    });
    let next = Shown(rows, describe(&phase, *now));
    if *shown == next {
        return;
    }
    *shown = next;
    let lives = !matches!(**phase, Phase::Endless);
    commands
        .entity(board)
        .despawn_children()
        .with_children(|board| {
            board.spawn(row_node(None)).with_children(|header| {
                cell(header, "SCORES", 22.0, CYAN, Val::Auto, true);
                cell(header, &shown.1, 16.0, PALE, Val::Auto, false);
            });
            let (clear, mut under_line) = row_node(None);
            under_line.margin = UiRect::vertical(px(6));
            under_line.border = UiRect::bottom(px(1));
            board
                .spawn((clear, under_line, BorderColor::all(DIM)))
                .with_children(|labels| {
                    cell(labels, "", 15.0, DIM, px(PLACE), false);
                    cell(labels, "Player", 15.0, DIM, Val::Auto, true);
                    if lives {
                        cell(labels, "Lives", 15.0, DIM, px(NUMBER), false);
                    }
                    cell(labels, "Kills", 15.0, DIM, px(NUMBER), false);
                });
            for (place, row) in shown.0.iter().enumerate() {
                let out = lives && row.score.lives == 0 && matches!(**phase, Phase::Playing { .. });
                let color = match () {
                    _ if out => DIM,
                    _ if row.me => CYAN,
                    _ => Color::WHITE,
                };
                let mark = match () {
                    _ if out => "  out",
                    // Over, everyone waits for the next one.
                    _ if over => "",
                    _ if row.dead => "  dead",
                    _ => "",
                };
                let background = row.me.then_some(CYAN.with_alpha(0.12));
                board.spawn(row_node(background)).with_children(|line| {
                    cell(line, &format!("{}", place + 1), 20.0, DIM, px(PLACE), false);
                    line.spawn((
                        Node {
                            flex_grow: 1.0,
                            ..default()
                        },
                        Text::new(row.name.clone()),
                        TextFont::from_font_size(20.0),
                        TextColor(color),
                        children![(
                            TextSpan::new(mark),
                            TextFont::from_font_size(15.0),
                            TextColor(RED.with_alpha(0.8)),
                        )],
                    ));
                    if lives {
                        cell(
                            line,
                            &row.score.lives.to_string(),
                            20.0,
                            color,
                            px(NUMBER),
                            false,
                        );
                    }
                    cell(
                        line,
                        &row.score.kills.to_string(),
                        20.0,
                        color,
                        px(NUMBER),
                        false,
                    );
                });
            }
        });
}

pub fn row_node(background: Option<Color>) -> (BackgroundColor, Node) {
    (
        BackgroundColor(background.unwrap_or(Color::NONE)),
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Baseline,
            column_gap: px(14),
            padding: UiRect::axes(px(6), px(2)),
            ..default()
        },
    )
}

/// Text in a column. The one that grows takes what's left; numbers are on the right.
pub fn cell(
    row: &mut ChildSpawnerCommands,
    text: &str,
    size: f32,
    color: Color,
    width: Val,
    grows: bool,
) {
    row.spawn((
        Node {
            width,
            flex_grow: if grows { 1.0 } else { 0.0 },
            justify_content: if grows {
                JustifyContent::FlexStart
            } else {
                JustifyContent::FlexEnd
            },
            ..default()
        },
        Text::new(text),
        TextFont::from_font_size(size),
        TextColor(color),
        TextLayout::justify(if grows { Justify::Left } else { Justify::Right }),
    ));
}
