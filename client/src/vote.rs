//! Voting for the next map with the number keys, while the results show. The core's `vote.rs`
//! has the rest, and `hud/scores.rs` shows how it stands.

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use lightyear::prelude::{Client, MessageSender};
use orbifrag_core::{
    net::{Vote, VoteChannel},
    vote::{Ballot, MAPS},
};

use crate::{chat::Typing, input::is_captured};

pub fn plugin(app: &mut App) {
    app.init_resource::<MyVote>().add_systems(Update, vote);
}

/// What this player picked, until the vote is over.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct MyVote(pub Option<usize>);

/// Always the numbers, whatever they're for in a match. No weapon changes in the meantime.
const KEYS: [[KeyCode; 2]; MAPS.len()] = [
    [KeyCode::Digit1, KeyCode::Numpad1],
    [KeyCode::Digit2, KeyCode::Numpad2],
    [KeyCode::Digit3, KeyCode::Numpad3],
    [KeyCode::Digit4, KeyCode::Numpad4],
    [KeyCode::Digit5, KeyCode::Numpad5],
];

fn vote(
    ballot: Option<Single<&Ballot>>,
    keys: Res<ButtonInput<KeyCode>>,
    typing: Option<Res<Typing>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    mut connections: Query<&mut MessageSender<Vote>, With<Client>>,
    mut mine: ResMut<MyVote>,
) {
    if !ballot.is_some_and(|it| it.open) {
        mine.set_if_neq(MyVote(None));
        return;
    }
    if !is_captured(&cursor) || typing.is_some_and(|it| it.is_open()) {
        return;
    }
    let Some(picked) = KEYS.iter().position(|it| keys.any_just_pressed(*it)) else {
        return;
    };
    if mine.0 == Some(picked) {
        return;
    }
    mine.0 = Some(picked);
    for mut sender in &mut connections {
        sender.send::<VoteChannel>(Vote { map: picked as u8 });
    }
}
