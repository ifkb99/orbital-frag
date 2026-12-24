//! The question which map comes next, during a match: at the bottom, until you've answered it.
//! After a match, the scoreboard has it (`scores.rs`).

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    simulation::CurrentTick,
    vote::{Ballot, MOST_CHOICES},
};

use super::{
    scores::{CYAN, DIM, PALE},
    seconds_until,
};
use crate::{input::is_captured, keys::Action, settings::LocalSettings, vote::MyVote};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, ask);
}

/// With what it says, so that it's only made again when that changes.
#[derive(Component, Default)]
pub struct Question(Option<Asked>);

#[derive(Clone, PartialEq, Debug)]
struct Asked {
    seconds: u32,
    /// What each choice is called.
    choices: Vec<String>,
    how: String,
}

pub fn question() -> impl Bundle {
    (
        Question::default(),
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            padding: UiRect::axes(px(14), px(6)),
            row_gap: px(2),
            border: UiRect::all(px(1)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.03, 0.8)),
        BorderColor::all(CYAN.with_alpha(0.5)),
        Visibility::Hidden,
    )
}

/// None once you've voted, and while there's nothing to vote for.
fn what_to_ask(
    ballot: &Ballot,
    mine: Option<usize>,
    now: CurrentTick,
    chat_key: &str,
) -> Option<Asked> {
    let closes_at = ballot.closes_at.filter(|_| ballot.open && mine.is_none())?;
    // Whoever hosts decides how many there are, and may be a stranger.
    let choices = ballot.choices.iter().take(MOST_CHOICES);
    let choices: Vec<String> = choices
        .map(|it| {
            let stay = if it.title == ballot.title {
                " (stay)"
            } else {
                ""
            };
            it.describe() + stay
        })
        .collect();
    let open = match chat_key {
        "" => String::new(),
        key => format!("Press {key}, "),
    };
    let how = format!("{open}type /1 to /{}, press Enter", choices.len());
    Some(Asked {
        seconds: seconds_until(closes_at, now),
        choices,
        how,
    })
}

fn ask(
    question: Single<(Entity, &mut Question, &mut Visibility)>,
    ballot: Option<Single<&Ballot>>,
    mine: Res<MyVote>,
    now: Res<CurrentTick>,
    settings: Res<LocalSettings>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    let (question, mut shown, mut visibility) = question.into_inner();
    let asked = ballot.filter(|_| is_captured(&cursor)).and_then(|it| {
        let keys = settings.keys.names(Action::Chat);
        let key = keys.split(", ").next().unwrap_or_default();
        what_to_ask(&it, mine.0, *now, key)
    });
    visibility.set_if_neq(match asked {
        Some(_) => Visibility::Inherited,
        None => Visibility::Hidden,
    });
    if shown.0 == asked {
        return;
    }
    shown.0 = asked;
    let mut question = commands.entity(question);
    question.despawn_children();
    let Some(asked) = &shown.0 else {
        return;
    };
    let text = |text: String, size: f32, color: Color| {
        (
            Text::new(text),
            TextFont::from_font_size(size),
            TextColor(color),
        )
    };
    question.with_children(|question| {
        let title = format!("NEXT MAP?   {} s", asked.seconds);
        question.spawn(text(title, 16.0, CYAN));
        let row = Node {
            flex_wrap: FlexWrap::Wrap,
            justify_content: JustifyContent::Center,
            column_gap: px(16),
            ..default()
        };
        question.spawn(row).with_children(|row| {
            for (i, choice) in asked.choices.iter().enumerate() {
                row.spawn((
                    text(format!("/{}", i + 1), 16.0, CYAN),
                    TextLayout::no_wrap(),
                    children![(
                        TextSpan::new(format!(" {choice}")),
                        TextFont::from_font_size(16.0),
                        TextColor(if choice.ends_with("(stay)") {
                            DIM
                        } else {
                            PALE
                        }),
                    )],
                ));
            }
        });
        question.spawn(text(asked.how.clone(), 14.0, PALE));
        let rule = "More than half have to want another map";
        question.spawn(text(rule.to_owned(), 13.0, DIM));
    });
}

#[cfg(test)]
mod tests {
    use orbifrag_core::vote::Choice;

    use super::*;

    #[test]
    fn it_asks_during_a_match_until_you_have_voted() {
        let choice = |title: &str, players| Choice {
            title: title.to_owned().into(),
            players,
            votes: 0,
        };
        let mut ballot = Ballot {
            title: "Arch".to_owned().into(),
            open: true,
            closes_at: Some(640),
            choices: vec![choice("Arch", None), choice("Perigee", Some(2))],
        };
        let now = CurrentTick(0, default());
        let asked = what_to_ask(&ballot, None, now, "T").unwrap();
        assert_eq!(asked.seconds, 10);
        assert_eq!(asked.choices, ["Arch (stay)", "Perigee 1v1"]);
        assert_eq!(asked.how, "Press T, type /1 to /2, press Enter");
        assert_eq!(what_to_ask(&ballot, Some(1), now, "T"), None);
        // After a match, the scoreboard asks.
        ballot.closes_at = None;
        assert_eq!(what_to_ask(&ballot, None, now, "T"), None);
    }
}
