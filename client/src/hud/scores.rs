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
    vote::{Ballot, Choice, MOST_CHOICES},
};

use super::seconds_until;
use crate::{
    input::is_captured,
    keys::{Action, Actions},
    vote::MyVote,
};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, show.run_if(not(resource_exists::<Trial>)));
}

pub const CYAN: Color = Color::srgb(0.13, 0.78, 1.0);
pub const PALE: Color = Color::srgb(0.8, 0.83, 0.88);
pub const DIM: Color = Color::srgb(0.5, 0.53, 0.6);
const RED: Color = Color::srgb(1.0, 0.18, 0.39);
const GOLD: Color = Color::srgb(1.0, 0.75, 0.2);

const WIDTH: f32 = 580.0;
const PLACE: f32 = 44.0;
const NUMBER: f32 = 66.0;
/// From this many kills in a row on, it says so.
const STREAK: u32 = 3;

#[derive(Component)]
struct Board;

/// What the rows are filled from, so that they're only made again when it changes.
#[derive(Component, Default, PartialEq)]
struct Shown(Vec<Row>, String, Option<(Ballot, Option<usize>)>);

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
            // Under your health. With eight players and a vote, it ends just above who won on a
            // screen that's 720 high.
            top: px(84),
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
    (ballot, mine): (Option<Single<&Ballot>>, Option<Res<MyVote>>),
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
    let vote = ballot
        .filter(|it| it.open)
        .map(|it| ((**it).clone(), mine.and_then(|it| it.0)));
    let next = Shown(rows, describe(&phase, *now), vote);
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
                    // What decides who wins comes first.
                    cell(labels, "Points", 15.0, DIM, px(NUMBER), false);
                    cell(labels, "Kills", 15.0, DIM, px(NUMBER), false);
                    if lives {
                        cell(labels, "Lives", 15.0, DIM, px(NUMBER), false);
                    }
                });
            for (place, row) in shown.0.iter().enumerate() {
                let out = lives && row.score.lives == 0 && matches!(**phase, Phase::Playing { .. });
                let color = match () {
                    _ if out => DIM,
                    _ if row.me => CYAN,
                    _ => Color::WHITE,
                };
                let streak = row.score.streak;
                let (mark, shade) = match () {
                    _ if out => ("  out".into(), RED),
                    // Over, everyone waits for the next one.
                    _ if over => (String::new(), RED),
                    _ if row.dead => ("  dead".into(), RED),
                    _ if streak >= STREAK => (format!("  {streak} in a row"), GOLD),
                    _ => (String::new(), RED),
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
                            TextColor(shade.with_alpha(0.8)),
                        )],
                    ));
                    let lives = lives.then_some(row.score.lives);
                    let numbers = [Some(row.score.points), Some(row.score.kills), lives];
                    for number in numbers.into_iter().flatten() {
                        cell(line, &number.to_string(), 20.0, color, px(NUMBER), false);
                    }
                });
            }
            if let Some((ballot, mine)) = &shown.2 {
                show_vote(board, ballot, *mine);
            }
        });
}

/// Each map with its key and its votes: in a box, or with many maps, three in a row, or with
/// long titles, two. It can't be much higher than the boxes, or it would cover who won.
fn show_vote(board: &mut ChildSpawnerCommands, ballot: &Ballot, mine: Option<usize>) {
    let (clear, mut line) = row_node(None);
    line.margin = UiRect::top(px(8));
    line.padding = UiRect::new(px(6), px(6), px(6), px(2));
    line.border = UiRect::top(px(1));
    board
        .spawn((clear, line, BorderColor::all(DIM)))
        .with_children(|header| {
            cell(header, "NEXT MAP", 18.0, CYAN, Val::Auto, true);
            let last = ballot.choices.len().min(MOST_CHOICES);
            let how = match ballot.takes_keys() {
                // They know how now.
                _ if mine.is_some() => String::new(),
                true => format!("Press a number, or type /1 to /{last}"),
                false => format!("Type /1 to /{last}"),
            };
            cell(header, &how, 15.0, PALE, Val::Auto, false);
        });
    // Whoever hosts decides how many there are, and may be a stranger.
    let choices = || ballot.choices.iter().take(MOST_CHOICES).enumerate();
    let most = choices().map(|(_, it)| it.votes).max().unwrap_or_default();
    let longest = choices().map(|(_, it)| it.describe().chars().count()).max();
    let boxes = choices().count() <= 5 && longest <= Some(10);
    let short = longest <= Some(12);
    let (columns, size) = if short { (3.0, 14.0) } else { (2.0, 12.0) };
    let row = Node {
        column_gap: px(6),
        row_gap: px(if short { 2 } else { 1 }),
        flex_wrap: FlexWrap::Wrap,
        ..default()
    };
    board.spawn(row).with_children(|row| {
        for (i, choice) in choices() {
            let Choice { votes, .. } = choice;
            let picked = mine == Some(i);
            let mut node = Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(2), px(3)),
                border: UiRect::all(px(1)),
                ..default()
            };
            if !boxes {
                node.flex_grow = 0.0;
                node.flex_basis = px((WIDTH - 2.0 * 21.0 - (columns - 1.0) * 6.0) / columns);
                node.flex_direction = FlexDirection::Row;
                node.column_gap = px(8);
                node.padding = UiRect::axes(px(6), px(0));
            }
            row.spawn((
                node,
                BorderColor::all(if picked { CYAN } else { DIM.with_alpha(0.5) }),
                BackgroundColor(CYAN.with_alpha(if picked { 0.18 } else { 0.0 })),
            ))
            .with_children(|card| {
                let mut line = |text: String, size: f32, color: Color, last: bool| {
                    card.spawn((
                        Text::new(text),
                        TextLayout::no_wrap(),
                        TextFont::from_font_size(size),
                        TextColor(color),
                        Node {
                            margin: UiRect {
                                left: if last && !boxes { auto() } else { px(0) },
                                ..default()
                            },
                            ..default()
                        },
                    ));
                };
                let number = if boxes { 20.0 } else { size };
                let key = if picked { CYAN } else { PALE };
                line((i + 1).to_string(), number, key, false);
                line(choice.describe(), size, Color::WHITE, false);
                let count = match votes {
                    0 => "-".into(),
                    _ if !boxes => votes.to_string(),
                    1 => "1 vote".into(),
                    _ => format!("{votes} votes"),
                };
                let leads = *votes > 0 && *votes == most;
                line(count, size, if leads { CYAN } else { DIM }, true);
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
