//! Which map is next. While the results show, everyone picks one of [`MAPS`], and the one with
//! the most votes comes when they end. Bots don't vote.

use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    map::{BUILT_IN, Map},
    net::Vote,
    player::Player,
    rules::Phase,
    simulation::CurrentTick,
};

/// A map that comes with the game.
pub struct Listed {
    /// For `map NAME`.
    pub name: &'static str,
    pub title: &'static str,
    text: &'static str,
}

/// In the order they come when nobody votes. The same on every machine with the same
/// [`PROTOCOL`](crate::net::PROTOCOL), so machines only tell each other the number.
pub const MAPS: [Listed; 5] = [
    // The one from the map file, when there is one.
    Listed {
        name: "arch",
        title: "Arch",
        text: BUILT_IN,
    },
    Listed {
        name: "slingshot",
        title: "Slingshot",
        text: include_str!("../../maps/slingshot.toml"),
    },
    Listed {
        name: "leviathan",
        title: "Leviathan",
        text: include_str!("../../maps/leviathan.toml"),
    },
    Listed {
        name: "shoal",
        title: "Shoal",
        text: include_str!("../../maps/shoal.toml"),
    },
    Listed {
        name: "two_worlds",
        title: "Two Worlds",
        text: include_str!("../../maps/two_worlds.toml"),
    },
];

impl Listed {
    pub fn read(&self) -> Map {
        Map::read(self.text).expect("a test reads them all")
    }
}

/// Which of [`MAPS`] is on, for whoever decides.
#[derive(Resource, Debug, Default)]
pub struct Atlas {
    playing: usize,
    /// The first one, as it was when another took its place. It may come from a file.
    first: Option<Map>,
    /// Nobody can stay where they are, because it was a place on another map.
    pub everyone_moves: bool,
}

impl Atlas {
    pub fn playing(&self) -> usize {
        self.playing
    }

    pub fn switch(&mut self, to: usize, map: &mut Map) {
        if to == self.playing {
            return;
        }
        let next = match to {
            0 => self.first.take().unwrap_or_default(),
            _ => MAPS[to].read(),
        };
        let last = std::mem::replace(map, next);
        if self.playing == 0 {
            self.first = Some(last);
        }
        self.playing = to;
        self.everyone_moves = true;
    }

    /// The file with the first one was read again, so that's the one that counts now.
    pub fn first_changed(&mut self) {
        self.everyone_moves |= self.playing != 0;
        self.playing = 0;
        self.first = None;
    }
}

/// How the vote stands, with the [`Phase`], for everyone to see.
#[derive(Component, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ballot {
    pub open: bool,
    /// Which of [`MAPS`] is on.
    pub playing: u8,
    pub votes: [u8; MAPS.len()],
}

impl Ballot {
    /// What the map that's on is called.
    pub fn title(&self) -> &'static str {
        MAPS.get(usize::from(self.playing))
            .map_or("", |it| it.title)
    }
}

/// What someone voted for, on their player, so that it leaves with them. Only on the host.
#[derive(Component, Debug)]
pub struct Voted(pub(crate) usize);

/// Whoever votes again changes their mind.
pub fn hear_votes(
    mut machines: Query<(Entity, &mut MessageReceiver<Vote>)>,
    players: Query<(Entity, &ControlledBy), With<Player>>,
    ballot: Option<Single<&Ballot>>,
    mut commands: Commands,
) {
    let open = ballot.is_some_and(|it| it.open);
    for (machine, mut receiver) in &mut machines {
        let Some(Vote { map }) = receiver.receive().last() else {
            continue;
        };
        let voter = players.iter().find(|(_, it)| it.owner == machine);
        if let Some((player, _)) = voter
            && open
            && usize::from(map) < MAPS.len()
        {
            commands.entity(player).insert(Voted(map.into()));
        }
    }
}

/// Opens the vote with the results, counts, and changes the map when they end. Only on the
/// host.
pub fn hold(
    shared: Single<(&Phase, &mut Ballot)>,
    voted: Query<(Entity, &Voted), With<Player>>,
    mut atlas: ResMut<Atlas>,
    mut map: ResMut<Map>,
    tick: Res<CurrentTick>,
    mut commands: Commands,
) {
    let (phase, mut ballot) = shared.into_inner();
    let results = matches!(phase, Phase::Results { .. });
    let mut next = ballot.clone();
    if results {
        next.votes = default();
        for (_, Voted(map)) in &voted {
            next.votes[*map] += 1;
        }
    } else if ballot.open {
        let chance = (u64::from(tick.0).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as usize;
        let chosen = choose(&ballot.votes, atlas.playing, chance);
        info!("Next map: {}, votes {:?}", MAPS[chosen].title, ballot.votes);
        if chosen != atlas.playing {
            atlas.switch(chosen, &mut map);
        }
        next.votes = default();
        for (player, _) in &voted {
            commands.entity(player).remove::<Voted>();
        }
    }
    next.open = results;
    next.playing = atlas.playing as u8;
    ballot.set_if_neq(next);
}

/// The one with the most votes. A tie is up to chance, and without any votes it's the one
/// after this.
fn choose(votes: &[u8; MAPS.len()], playing: usize, chance: usize) -> usize {
    let most = votes.iter().copied().max().unwrap_or_default();
    if most == 0 {
        return (playing + 1) % MAPS.len();
    }
    let ahead: Vec<usize> = (0..MAPS.len()).filter(|it| votes[*it] == most).collect();
    ahead[chance % ahead.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_votes_win() {
        for chance in 0..10 {
            assert_eq!(choose(&[0, 1, 2, 0, 0], 2, chance), 2, "again is fine");
            assert_eq!(choose(&[1, 0, 0, 0, 0], 3, chance), 0);
            assert!([1, 4].contains(&choose(&[1, 2, 0, 1, 2], 0, chance)));
        }
        let drawn: Vec<_> = (0..2).map(|it| choose(&[0, 1, 0, 0, 1], 0, it)).collect();
        assert_eq!(drawn, [1, 4], "a tie can go either way");
        let mut on = 0;
        for next in [1, 2, 3, 4, 0] {
            on = choose(&[0; MAPS.len()], on, 7);
            assert_eq!(on, next, "without votes, they all get their turn");
        }
    }

    #[test]
    fn the_first_map_comes_back_as_it_was() {
        let mut own = Map::default();
        own.middle.x += 1.0;
        let (mut atlas, mut map) = (Atlas::default(), own.clone());
        atlas.switch(1, &mut map);
        assert_eq!(map, MAPS[1].read());
        atlas.switch(4, &mut map);
        assert_eq!(map, MAPS[4].read());
        atlas.switch(0, &mut map);
        assert_eq!(map, own);
        assert!(atlas.everyone_moves);
    }

    #[test]
    fn every_map_can_be_played_and_told_apart() {
        for (i, listed) in MAPS.iter().enumerate() {
            let map = listed.read();
            assert!(
                map.starts.len() >= crate::host::MOST_PLAYERS,
                "{}",
                listed.name
            );
            for other in &MAPS[..i] {
                assert_ne!(other.name, listed.name);
                assert_ne!(other.read(), map);
            }
        }
    }
}
