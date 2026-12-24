//! Which map is next. While the results show, everyone picks one of the host's maps
//! (`maps.rs`), and the one with the most votes comes when they end. Bots don't vote.

use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    map::Map,
    maps::{Atlas, Title},
    net::Vote,
    player::Player,
    rules::Phase,
    simulation::CurrentTick,
};

/// As many as there are number keys.
pub const MOST_CHOICES: usize = 9;

/// How the vote stands, with the [`Phase`], for everyone to see. It says what the maps are
/// called, because only the host knows them.
#[derive(Component, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ballot {
    /// Of the map that's on.
    pub title: Title,
    pub open: bool,
    /// Stays the same as long as the vote is open, whatever happens to the host's files.
    pub choices: Vec<Choice>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub title: Title,
    pub votes: u8,
}

/// The names of the [`Ballot`]'s choices, for the host.
#[derive(Component, Debug, Default)]
pub struct Offered(Vec<String>);

/// Which choice someone voted for, on their player, so that it leaves with them. Only on the
/// host.
#[derive(Component, Debug)]
pub struct Voted(pub(crate) usize);

/// Whoever votes again changes their mind.
pub fn hear_votes(
    mut machines: Query<(Entity, &mut MessageReceiver<Vote>)>,
    players: Query<(Entity, &ControlledBy), With<Player>>,
    ballot: Option<Single<&Ballot>>,
    mut commands: Commands,
) {
    let choices = ballot.filter(|it| it.open).map_or(0, |it| it.choices.len());
    for (machine, mut receiver) in &mut machines {
        let Some(Vote { map }) = receiver.receive().last() else {
            continue;
        };
        let voter = players.iter().find(|(_, it)| it.owner == machine);
        if let Some((player, _)) = voter
            && usize::from(map) < choices
        {
            commands.entity(player).insert(Voted(map.into()));
        }
    }
}

/// Opens the vote with the results, counts, and changes the map when they end. Only on the
/// host.
pub fn hold(
    shared: Single<(&Phase, &mut Ballot, &mut Offered)>,
    voted: Query<(Entity, &Voted), With<Player>>,
    mut atlas: ResMut<Atlas>,
    mut map: ResMut<Map>,
    tick: Res<CurrentTick>,
    mut commands: Commands,
) {
    let (phase, mut ballot, mut offered) = shared.into_inner();
    let results = matches!(phase, Phase::Results { .. });
    if results {
        if !ballot.open {
            let labels = atlas.choices(MOST_CHOICES);
            offered.0 = labels.iter().map(|it| it.name.clone()).collect();
            ballot.open = true;
            ballot.choices = (labels.into_iter())
                .map(|it| Choice {
                    title: it.title,
                    votes: 0,
                })
                .collect();
        }
        for i in 0..ballot.choices.len() {
            let votes = voted.iter().filter(|(_, it)| it.0 == i).count() as u8;
            if ballot.choices[i].votes != votes {
                ballot.choices[i].votes = votes;
            }
        }
    } else if ballot.open {
        let chance = (u64::from(tick.0).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as usize;
        let votes: Vec<u8> = ballot.choices.iter().map(|it| it.votes).collect();
        // Its file may be gone in the meantime.
        let chosen = choose(&votes, chance)
            .and_then(|it| atlas.position(offered.0.get(it)?))
            .unwrap_or_else(|| atlas.next_in_turn());
        atlas.switch(chosen, &mut map);
        info!("Next map: {}, votes {votes:?}", atlas.playing().label.title);
        ballot.open = false;
        ballot.choices.clear();
        for (player, _) in &voted {
            commands.entity(player).remove::<Voted>();
        }
    }
    let title = &atlas.playing().label.title;
    if ballot.title != *title {
        ballot.title = title.clone();
    }
}

/// The one with the most votes. A tie is up to chance. None without any votes.
fn choose(votes: &[u8], chance: usize) -> Option<usize> {
    let most = votes.iter().copied().max().filter(|it| *it > 0)?;
    let ahead: Vec<usize> = (0..votes.len()).filter(|it| votes[*it] == most).collect();
    Some(ahead[chance % ahead.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_votes_win() {
        for chance in 0..10 {
            assert_eq!(choose(&[0, 1, 2, 0, 0], chance), Some(2));
            assert_eq!(choose(&[1, 0, 0, 0, 0], chance), Some(0));
            assert!([1, 4].contains(&choose(&[1, 2, 0, 1, 2], chance).unwrap()));
            assert_eq!(choose(&[0, 0, 0], chance), None);
            assert_eq!(choose(&[], chance), None);
        }
        let drawn = [0, 1].map(|it| choose(&[0, 1, 0, 0, 1], it));
        assert_eq!(drawn, [Some(1), Some(4)], "a tie can go either way");
    }
}
