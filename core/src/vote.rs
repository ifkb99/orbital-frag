//! Which map is next. While the results show, everyone picks one of the host's maps
//! (`maps.rs`), and the one with the most votes comes when they end. Bots don't vote.
//!
//! During a match, `/rtv` in the chat asks for a vote. Once half of the people have, there is
//! one while everyone plays on. If more than half of them want another map, a new match begins
//! there at once.

use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    bots::Bot,
    host::{self, Dedicated, Tell},
    map::Map,
    maps::{Atlas, Title},
    net::Vote,
    player::Player,
    rules::{Absent, Phase, Restart},
    simulation::CurrentTick,
    trial::Trial,
    tuning::Tuning,
};

/// As many as there are number keys.
pub const MOST_CHOICES: usize = 9;

/// Seconds that a vote during a match takes, unless everyone has voted before.
pub const LENGTH: f32 = 20.0;
/// Seconds after one until people can ask for another, or someone could keep one open all
/// the time.
const PAUSE: f32 = 60.0;

/// How the vote stands, with the [`Phase`], for everyone to see. It says what the maps are
/// called, because only the host knows them.
#[derive(Component, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ballot {
    /// Of the map that's on.
    pub title: Title,
    pub open: bool,
    /// Only for a vote during a match. The one after a match closes with the results.
    pub closes_at: Option<u32>,
    /// Stays the same as long as the vote is open, whatever happens to the host's files.
    pub choices: Vec<Choice>,
}

impl Ballot {
    /// Whether the number keys are for voting. During a match, they're for the weapons.
    pub fn takes_keys(&self) -> bool {
        self.open && self.closes_at.is_none()
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub title: Title,
    /// How many it's made for, if it's fewer than usual.
    pub players: Option<u8>,
    pub votes: u8,
}

impl Choice {
    /// The title, and for how many it is: "Perigee 1v1".
    pub fn describe(&self) -> String {
        match self.players {
            None => self.title.to_string(),
            Some(2) => format!("{} 1v1", self.title),
            Some(players) => format!("{} (max {players})", self.title),
        }
    }
}

/// What only the host has to know about the [`Ballot`].
#[derive(Component, Debug, Default)]
pub struct Offered {
    /// The names of the choices.
    names: Vec<String>,
    /// Not before this tick can people ask for another vote.
    again_at: u32,
}

/// Which choice someone voted for, on their player, so that it leaves with them. Only on the
/// host.
#[derive(Component, Debug)]
pub struct Voted(pub(crate) usize);

/// On players who asked for a vote with `/rtv`, until there is one. Only on the host.
#[derive(Component, Debug)]
pub struct WantsVote;

/// Someone typed `/rtv`.
#[derive(Message, Debug)]
pub struct Asked {
    pub player: Entity,
    pub machine: Entity,
}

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

/// How many of this many people have to ask for a vote: half of them.
fn needed(people: usize) -> usize {
    people.div_ceil(2).max(1)
}

/// How many the next map has to have room for. Bots who come and go by themselves make room.
fn crowd(people: usize, bots: usize, by_themselves: bool) -> usize {
    if by_themselves { people } else { people + bots }
}

/// Answers `/rtv`. Only on the host.
pub fn hear_asking(
    mut asked: MessageReader<Asked>,
    shared: Option<Single<(&Ballot, &Offered)>>,
    people: Query<(Entity, &Name, Has<WantsVote>, Has<Absent>), (With<Player>, Without<Bot>)>,
    atlas: Res<Atlas>,
    trial: Option<Res<Trial>>,
    tick: Res<CurrentTick>,
    mut tell: MessageWriter<Tell>,
    mut commands: Commands,
) {
    let Some(shared) = shared else {
        return;
    };
    let (ballot, offered) = *shared;
    let mut wanting = (people.iter())
        .filter(|(.., wants, absent)| *wants && !absent)
        .count();
    let needed = needed(people.iter().filter(|(.., absent)| !absent).count());
    let mut new = Vec::new();
    for Asked { player, machine } in asked.read() {
        let Ok((_, name, wants, _)) = people.get(*player) else {
            continue;
        };
        let refusal = if trial.is_some() {
            Some("The time trial is always on this map.".to_owned())
        } else if ballot.open {
            let choices = ballot.choices.len();
            Some(format!("There's a vote right now. Type /1 to /{choices}."))
        } else if tick.0 < offered.again_at {
            let wait = tick.seconds_until(offered.again_at).ceil();
            Some(format!("There was a vote just now. Ask again in {wait} s."))
        } else if atlas.maps().filter(|(_, in_vote)| *in_vote).count() < 2 {
            Some("There's no other map to vote for.".to_owned())
        } else if wants || new.contains(player) {
            let missing = needed.saturating_sub(wanting);
            Some(format!("You did already. It takes {missing} more."))
        } else {
            None
        };
        if let Some(text) = refusal {
            tell.write(Tell::one(*machine, text));
            continue;
        }
        commands.entity(*player).insert(WantsVote);
        new.push(*player);
        wanting += 1;
        if wanting < needed {
            tell.write(Tell::all(format!(
                "{name} wants another map: {wanting} of {needed}. Type /rtv if you do too."
            )));
        }
    }
}

/// Opens the vote with the results, or when enough people ask for it. Counts, and changes the
/// map when it's over. Only on the host.
pub fn hold(
    shared: Single<(Entity, &Phase, &mut Ballot, &mut Offered)>,
    voted: Query<(Entity, &Voted), With<Player>>,
    wanting: Query<Entity, With<WantsVote>>,
    people: Query<(Has<WantsVote>, Has<Voted>, Has<Absent>), (With<Player>, Without<Bot>)>,
    bots: Query<(), (With<Player>, With<Bot>)>,
    mut atlas: ResMut<Atlas>,
    mut map: ResMut<Map>,
    (tick, tuning, dedicated): (Res<CurrentTick>, Res<Tuning>, Option<Res<Dedicated>>),
    mut tell: MessageWriter<Tell>,
    mut commands: Commands,
) {
    let (shared, phase, mut ballot, mut offered) = shared.into_inner();
    let results = matches!(phase, Phase::Results { .. });
    let present = || people.iter().filter(|(.., absent)| !absent);
    let by_themselves = dedicated.is_some() && host::bots_come_and_go(&tuning);
    let crowd = crowd(people.iter().len(), bots.iter().len(), by_themselves);
    if !ballot.open {
        let asked = present().filter(|(wants, ..)| *wants).count();
        let called = !results && asked > 0 && asked >= needed(present().count());
        if results || called {
            let maps = match called {
                true => atlas.choices_to_leave(MOST_CHOICES, crowd),
                false => atlas.choices(MOST_CHOICES, crowd),
            };
            offered.names = maps.iter().map(|it| it.label.name.clone()).collect();
            ballot.open = true;
            ballot.closes_at = called.then(|| tick.after(LENGTH));
            ballot.choices = (maps.into_iter())
                .map(|it| Choice {
                    title: it.label.title.clone(),
                    players: it.players.map(|it| it as u8),
                    votes: 0,
                })
                .collect();
            for player in &wanting {
                commands.entity(player).remove::<WantsVote>();
            }
            if called {
                info!("Enough people asked for a vote");
                tell.write(Tell::all(format!(
                    "Vote for a map: type /1 to /{}. It takes more than half of you to leave.",
                    ballot.choices.len()
                )));
            }
        }
    } else if results && ballot.closes_at.is_some() {
        // The match is over before the vote is. Then it goes on as the one after the match.
        ballot.closes_at = None;
    }
    if ballot.open {
        for i in 0..ballot.choices.len() {
            let votes = voted.iter().filter(|(_, it)| it.0 == i).count() as u8;
            if ballot.choices[i].votes != votes {
                ballot.choices[i].votes = votes;
            }
        }
        let everyone = present().count() > 0 && present().all(|(_, voted, _)| voted);
        let during_match = ballot.closes_at.is_some();
        let over = match ballot.closes_at {
            Some(end) => tick.0 >= end || everyone,
            None => !results,
        };
        if over {
            let chance = (u64::from(tick.0).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as usize;
            let mut votes: Vec<u8> = ballot.choices.iter().map(|it| it.votes).collect();
            info!("Votes: {votes:?}");
            if during_match {
                let here = &atlas.playing().label.name;
                if let Some(here) = offered.names.iter().position(|it| it == here) {
                    votes[here] = 0;
                }
                // Whoever voted counts, even if the host hasn't heard from them lately.
                let count = (people.iter())
                    .filter(|(_, voted, absent)| *voted || !absent)
                    .count();
                if !enough_to_leave(&votes, count) {
                    votes.fill(0);
                }
            }
            // Its file may be gone in the meantime.
            let chosen = choose(&votes, chance)
                .and_then(|it| atlas.position(offered.names.get(it)?))
                .or_else(|| (!during_match).then(|| atlas.next_in_turn(crowd)));
            let before = atlas.playing().label.name.clone();
            if let Some(chosen) = chosen {
                atlas.switch(chosen, &mut map);
            }
            let title = &atlas.playing().label.title;
            info!("Next map: {title}");
            if during_match {
                offered.again_at = tick.after(PAUSE);
                if atlas.playing().label.name == before {
                    tell.write(Tell::all(format!(
                        "Too few want to leave {title}. The match goes on."
                    )));
                } else {
                    tell.write(Tell::all(format!("On to {title}.")));
                    commands.entity(shared).insert(Restart);
                }
            }
            ballot.open = false;
            ballot.closes_at = None;
            ballot.choices.clear();
            for (player, _) in &voted {
                commands.entity(player).remove::<Voted>();
            }
        }
    }
    let title = &atlas.playing().label.title;
    if ballot.title != *title {
        ballot.title = title.clone();
    }
}

/// Whether more than half of the `people` voted for one of the other maps, whichever it is. So
/// whoever doesn't vote is for staying, and nobody can move a duel alone.
fn enough_to_leave(others: &[u8], people: usize) -> bool {
    let leaving: usize = others.iter().map(|it| usize::from(*it)).sum();
    leaving * 2 > people
}

/// The one with the most votes, and a tie is up to chance. None without any votes.
fn choose(votes: &[u8], chance: usize) -> Option<usize> {
    let most = votes.iter().copied().max().filter(|it| *it > 0)?;
    let ahead: Vec<usize> = (0..votes.len()).filter(|it| votes[*it] == most).collect();
    Some(ahead[chance % ahead.len()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::NO_END;

    const PLAYING: Phase = Phase::Playing {
        began_at: 0,
        ends_at: NO_END,
    };

    /// A match on Arch without anything but the vote.
    struct Room {
        app: App,
        people: Vec<Entity>,
    }

    impl Room {
        fn new(people: usize, bots: usize) -> Self {
            let mut app = App::new();
            app.init_resource::<Atlas>()
                .init_resource::<Map>()
                .init_resource::<Tuning>()
                .init_resource::<CurrentTick>()
                .insert_resource(Dedicated)
                .add_message::<Tell>()
                .add_systems(Update, hold);
            let world = app.world_mut();
            world.spawn((PLAYING, Ballot::default(), Offered::default()));
            for _ in 0..bots {
                world.spawn((Player, Bot::default()));
            }
            let people = (0..people).map(|_| world.spawn(Player).id()).collect();
            Self { app, people }
        }

        fn ask(&mut self, person: usize) {
            let person = self.people[person];
            self.app.world_mut().entity_mut(person).insert(WantsVote);
            self.pass(0.0);
        }

        /// By the name of the map.
        fn vote(&mut self, person: usize, map: &str) {
            let person = self.people[person];
            let choices = self.ballot().choices;
            let choice = (choices.iter()).position(|it| &*it.title == map).unwrap();
            let world = self.app.world_mut();
            world.entity_mut(person).insert(Voted(choice));
            self.pass(0.0);
        }

        fn pass(&mut self, seconds: f32) {
            let mut tick = self.app.world_mut().resource_mut::<CurrentTick>();
            tick.0 = tick.after(seconds).max(tick.0 + 1);
            self.app.update();
        }

        fn ballot(&mut self) -> Ballot {
            let world = self.app.world_mut();
            world.query::<&Ballot>().single(world).unwrap().clone()
        }

        fn go_to(&mut self, next: Phase) {
            let world = self.app.world_mut();
            *world.query::<&mut Phase>().single_mut(world).unwrap() = next;
            self.pass(0.0);
        }

        /// Whether a new match has to begin.
        fn starts_again(&mut self) -> bool {
            let world = self.app.world_mut();
            !world.query::<&Restart>().query(world).is_empty()
        }
    }

    #[test]
    fn half_of_the_people_can_ask_for_a_vote() {
        assert_eq!([0, 1, 2, 3, 4, 5, 8].map(needed), [1, 1, 1, 2, 2, 3, 4]);
        // Bots don't count.
        let mut room = Room::new(4, 4);
        room.ask(0);
        assert!(!room.ballot().open);
        room.ask(1);
        let ballot = room.ballot();
        assert!(ballot.open && !ballot.takes_keys());
        // Someone who leaves doesn't count either.
        let mut room = Room::new(3, 0);
        room.ask(0);
        assert!(!room.ballot().open);
        let gone = room.people[2];
        room.app.world_mut().despawn(gone);
        room.pass(0.0);
        assert!(room.ballot().open);
    }

    #[test]
    fn a_vote_during_a_match_changes_the_map_at_once() {
        let mut room = Room::new(2, 0);
        room.ask(0);
        room.vote(0, "Shoal");
        assert!(room.ballot().open, "the other one has time");
        room.vote(1, "Shoal");
        let ballot = room.ballot();
        assert_eq!((ballot.open, &*ballot.title), (false, "Shoal"));
        assert!(room.starts_again());
        // Not again right away.
        let world = room.app.world_mut();
        let offered = world.query::<&Offered>().single(world).unwrap().again_at;
        assert!(offered > world.resource::<CurrentTick>().after(PAUSE - 1.0));
    }

    #[test]
    fn nobody_can_move_a_duel_alone() {
        for stays in [true, false] {
            let mut room = Room::new(2, 0);
            room.ask(0);
            room.vote(0, "Shoal");
            if stays {
                room.vote(1, "Arch");
            } else {
                room.pass(LENGTH);
            }
            let ballot = room.ballot();
            assert_eq!((ballot.open, &*ballot.title), (false, "Arch"));
            assert!(!room.starts_again());
        }
    }

    /// Two want to stay, and three to leave, each to another map: the most votes are for
    /// staying, but more than half want to leave.
    #[test]
    fn leaving_takes_more_than_half_whatever_the_other_map() {
        let mut went = Vec::new();
        for wait in 0..30 {
            let mut room = Room::new(5, 0);
            room.pass(wait as f32);
            (0..3).for_each(|it| room.ask(it));
            for (person, map) in ["Arch", "Arch", "Shoal", "Leviathan"].iter().enumerate() {
                room.vote(person, map);
            }
            room.vote(4, "Slingshot");
            assert!(room.starts_again());
            went.push(room.ballot().title.to_string());
        }
        went.sort();
        went.dedup();
        assert_eq!(went, ["Leviathan", "Shoal", "Slingshot"], "a tie is drawn");
        assert!(!enough_to_leave(&[0, 1, 1], 4) && enough_to_leave(&[0, 2, 1], 4));
        assert!(enough_to_leave(&[0, 1], 1) && !enough_to_leave(&[0, 0], 0));
    }

    #[test]
    fn without_votes_or_with_votes_to_stay_the_match_goes_on() {
        for stay in [false, true] {
            let mut room = Room::new(3, 0);
            room.ask(0);
            room.ask(1);
            if stay {
                room.vote(0, "Arch");
            }
            room.pass(LENGTH - 1.0);
            assert!(room.ballot().open);
            room.pass(1.1);
            let ballot = room.ballot();
            assert_eq!((ballot.open, &*ballot.title), (false, "Arch"));
            assert!(!room.starts_again());
        }
    }

    #[test]
    fn a_match_that_ends_during_a_vote_keeps_the_votes() {
        let mut room = Room::new(3, 0);
        room.ask(0);
        room.ask(1);
        room.vote(0, "Leviathan");
        room.go_to(Phase::Results { ends_at: NO_END });
        room.pass(LENGTH + 1.0);
        let ballot = room.ballot();
        assert!(ballot.takes_keys());
        assert_eq!(ballot.choices.iter().map(|it| it.votes).sum::<u8>(), 1);
        room.go_to(Phase::Waiting);
        assert_eq!(&*room.ballot().title, "Leviathan");
        assert!(!room.starts_again());
    }

    #[test]
    fn a_duel_is_only_for_as_many_as_fit() {
        let offers_it = |people, bots, come_and_go: bool| {
            let mut room = Room::new(people, bots);
            if !come_and_go {
                room.app.world_mut().remove_resource::<Dedicated>();
            }
            room.go_to(Phase::Results { ends_at: NO_END });
            let choices = room.ballot().choices;
            choices.iter().any(|it| it.describe() == "Perigee 1v1")
        };
        assert!(offers_it(1, 3, true), "three bots make room for one");
        assert!(offers_it(2, 0, true) && !offers_it(3, 0, true));
        // Bots that someone added stay.
        assert!(offers_it(1, 1, false) && !offers_it(1, 3, false));
    }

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
