//! Voting for the next map: with the number keys while the results show, or with `/3` in the
//! chat at any time. The core's `vote.rs` has the rest. `hud/scores.rs` shows how the vote after
//! a match stands, and `hud/ballot.rs` asks for yours during one.

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use lightyear::prelude::{Client, MessageSender};
use orbifrag_core::{
    net::{Chat, Vote, VoteChannel},
    vote::{Ballot, MOST_CHOICES},
};

use crate::{chat::Typing, input::is_captured};

pub fn plugin(app: &mut App) {
    app.init_resource::<MyVote>().add_message::<Pick>();
}

/// What this player picked, until the vote is over.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct MyVote(pub Option<usize>);

/// Always the numbers, whatever they're for in a match. No weapon changes in the meantime.
/// During a match, they stay for the weapons.
const KEYS: [[KeyCode; 2]; MOST_CHOICES] = [
    [KeyCode::Digit1, KeyCode::Numpad1],
    [KeyCode::Digit2, KeyCode::Numpad2],
    [KeyCode::Digit3, KeyCode::Numpad3],
    [KeyCode::Digit4, KeyCode::Numpad4],
    [KeyCode::Digit5, KeyCode::Numpad5],
    [KeyCode::Digit6, KeyCode::Numpad6],
    [KeyCode::Digit7, KeyCode::Numpad7],
    [KeyCode::Digit8, KeyCode::Numpad8],
    [KeyCode::Digit9, KeyCode::Numpad9],
];

/// From `/3` in the chat, so counted from 1.
#[derive(Message)]
pub struct Pick(pub usize);

/// Runs with the rest of the chat, which has the answers.
pub fn vote(
    ballot: Option<Single<&Ballot>>,
    keys: Res<ButtonInput<KeyCode>>,
    typing: Option<Res<Typing>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    mut typed: MessageReader<Pick>,
    mut connections: Query<&mut MessageSender<Vote>, With<Client>>,
    mut mine: ResMut<MyVote>,
    mut chat: MessageWriter<Chat>,
) {
    let mut tell = |text: String| {
        chat.write(Chat { from: None, text });
    };
    let typed = typed.read().last();
    let Some(ballot) = ballot.filter(|it| it.open) else {
        mine.set_if_neq(MyVote(None));
        if typed.is_some() {
            tell("There's no vote right now. /rtv asks for one.".into());
        }
        return;
    };
    let choices = &ballot.choices;
    let picked = if let Some(Pick(number)) = typed {
        let picked = number.checked_sub(1).filter(|it| *it < choices.len());
        tell(match picked {
            Some(picked) => format!("You voted for {}.", choices[picked].title),
            None => format!("Type /1 to /{}.", choices.len()),
        });
        picked
    } else if ballot.takes_keys() && is_captured(&cursor) && !typing.is_some_and(|it| it.is_open())
    {
        (KEYS.iter().take(choices.len())).position(|it| keys.any_just_pressed(*it))
    } else {
        None
    };
    let Some(picked) = picked.filter(|it| mine.0 != Some(*it)) else {
        return;
    };
    mine.0 = Some(picked);
    for mut sender in &mut connections {
        sender.send::<VoteChannel>(Vote { map: picked as u8 });
    }
}
