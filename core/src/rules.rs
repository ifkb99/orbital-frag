//! The course of a match: waiting, countdown, playing, results, and again.
//!
//! The host decides when each [`Phase`] begins and says so ahead of time, as a tick. So
//! every machine starts the match on the same tick, without waiting for a message.

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    combat::{Armor, Dead, FULL_HEALTH, Health, Referee},
    grapple::Grapple,
    hammer::Hammer,
    map::Map,
    pak::Pak,
    player::{self, Appeared, Player, SpawnPoint},
    simulation::CurrentTick,
    trial::Trial,
    tuning::Tuning,
    weapons::{Gun, InFlight},
};

/// Fewer than this, and there's nobody to play against.
pub const FEWEST_PLAYERS: usize = 2;

/// How many seconds ahead the host settles where someone will appear, so that everyone
/// knows in time even on a slow connection.
const NOTICE: f32 = 0.5;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// No lives, no clock and no winner. For practice, and for servers that want it.
    Endless,
    /// For enough players. Until then they can warm up.
    Waiting,
    /// Still warming up, but everyone starts afresh on this tick.
    Countdown { ends_at: u32 },
    /// [`NO_END`] if there's no time limit.
    Playing { began_at: u32, ends_at: u32 },
    /// Nobody can get hurt.
    Results { ends_at: u32 },
}

pub const NO_END: u32 = u32::MAX;

impl Phase {
    /// Whether every player starts afresh on this tick.
    pub fn starts_on(self, tick: u32) -> bool {
        match self {
            // The host's word that the countdown is over may still be on its way.
            Phase::Countdown { ends_at } => tick == ends_at,
            Phase::Playing { began_at, .. } => tick == began_at,
            _ => false,
        }
    }

    pub fn ends_at(self) -> Option<u32> {
        match self {
            Phase::Countdown { ends_at }
            | Phase::Playing { ends_at, .. }
            | Phase::Results { ends_at } => Some(ends_at).filter(|end| *end != NO_END),
            Phase::Endless | Phase::Waiting => None,
        }
    }
}

/// On the [`Phase`]'s entity when playing alone. Keeps it [`Phase::Endless`].
#[derive(Component)]
pub struct Practice;

/// On the [`Phase`]'s entity when an admin wants a new match: it ends the current one as if
/// it was over, without results.
#[derive(Component)]
pub struct Restart;

/// On players who just joined, or whom the host hasn't heard from lately. Nobody starts a
/// match with them. Only exists on the host.
#[derive(Component)]
pub struct Absent;

#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    /// Only count during a match. Without any, you're out until the next one, but your kills
    /// still count.
    pub lives: u32,
    pub kills: u32,
    /// What decides who wins: for kills, more for several in a row, and for each life left.
    pub points: u32,
    /// Kills since they last died.
    pub streak: u32,
}

/// What a kill is worth, without a streak.
pub const KILL_POINTS: u32 = 100;

impl Score {
    /// At the start of a match, or for someone who joins one.
    pub fn with_lives(lives: u32, tuning: &Tuning) -> Self {
        Self {
            lives,
            points: lives * whole(tuning.life_points),
            ..default()
        }
    }

    /// Returns the points for it.
    pub fn count_kill(&mut self, tuning: &Tuning) -> u32 {
        let points = KILL_POINTS + self.streak * whole(tuning.streak_points);
        self.kills += 1;
        self.streak += 1;
        self.points += points;
        points
    }

    /// Without a match, there are no lives to lose.
    pub fn count_death(&mut self, costs_a_life: bool, tuning: &Tuning) {
        self.streak = 0;
        if costs_a_life && self.lives > 0 {
            self.lives -= 1;
            self.points = self.points.saturating_sub(whole(tuning.life_points));
        }
    }
}

/// Points are whole numbers, whatever the setting says.
fn whole(points: f32) -> u32 {
    points.max(0.0).round() as u32
}

/// Who's ahead: the most points, then the most kills. A life is worth half a kill, so even
/// someone who dies as often as they kill gains on someone who hides.
pub fn rank(score: &Score) -> impl Ord + use<> {
    std::cmp::Reverse((score.points, score.kills))
}

/// The lives of someone who joins a match that's already going: as many as whoever has the
/// fewest, so that they can play right away without being ahead of anyone.
pub fn lives_for_latecomer(scores: impl Iterator<Item = Score>) -> u32 {
    scores
        .map(|score| score.lives)
        .filter(|lives| *lives > 0)
        .min()
        .unwrap_or_default()
}

/// Moves on to the next phase when it's time. Only on the host.
pub fn advance(
    mut commands: Commands,
    phase: Single<(Entity, &mut Phase, Has<Practice>, Has<Restart>)>,
    mut players: Query<(&Name, &mut Score, Option<&mut Dead>), With<Player>>,
    present: Query<(), (With<Player>, Without<Absent>)>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
) {
    let (shared, mut phase, practice, restart) = phase.into_inner();
    if restart {
        commands.entity(shared).remove::<Restart>();
    }
    let now = tick.0;
    let count = players.iter().len();
    let enough = present.iter().len() >= FEWEST_PLAYERS;
    let lives = tuning.lives.round() as u32;
    let next = match *phase {
        _ if practice || lives == 0 => Phase::Endless,
        Phase::Endless => Phase::Waiting,
        _ if restart => Phase::Waiting,
        Phase::Waiting | Phase::Countdown { .. } if !enough => Phase::Waiting,
        Phase::Waiting => Phase::Countdown {
            ends_at: tick.after(tuning.countdown).max(now + 1),
        },
        Phase::Countdown { ends_at } if now >= ends_at => Phase::Playing {
            began_at: now,
            ends_at: match tick.count(tuning.match_minutes * 60.0) {
                0 => NO_END,
                length => now.saturating_add(length),
            },
        },
        Phase::Playing { .. } if count == 0 => Phase::Waiting,
        Phase::Playing { ends_at, .. }
            if now >= ends_at
                || (players.iter())
                    .filter(|(_, score, _)| score.lives > 0)
                    .count()
                    < FEWEST_PLAYERS =>
        {
            Phase::Results {
                ends_at: tick.after(tuning.results_delay).max(now + 1),
            }
        }
        Phase::Results { ends_at } if now >= ends_at => Phase::Waiting,
        same => same,
    };
    if next == *phase {
        return;
    }
    let ended = matches!(*phase, Phase::Playing { .. } | Phase::Results { .. })
        && !matches!(next, Phase::Results { .. });
    for (_, mut score, dead) in &mut players {
        if matches!(next, Phase::Playing { .. }) {
            *score = Score::with_lives(lives, &tuning);
        } else if ended {
            *score = Score::default();
            // Whoever was out of the match can warm up for the next one.
            if let Some(mut dead) = dead
                && dead.until_tick.is_none()
            {
                dead.until_tick = Some(now);
            }
        }
    }
    match next {
        _ if restart => info!("The match starts again"),
        Phase::Playing { .. } => info!("The match begins, with {count} players"),
        Phase::Results { .. } => {
            let mut standings: Vec<_> = (players.iter())
                .map(|(name, score, _)| (name.as_str(), *score))
                .collect();
            standings.sort_by_key(|(_, score)| rank(score));
            info!("The match is over: {standings:?}");
        }
        _ => {}
    }
    *phase = next;
}

/// Puts everyone at their starting place with everything they need. On every machine.
pub fn start_afresh(
    mut commands: Commands,
    phase: Single<&Phase>,
    mut players: Query<
        (
            Entity,
            &SpawnPoint,
            &mut Position,
            &mut LinearVelocity,
            (&mut Health, &mut Armor),
            &mut Gun,
            &mut InFlight,
            &mut Pak,
            &mut Grapple,
            &mut Hammer,
            &mut Appeared,
        ),
        With<Player>,
    >,
    tick: Res<CurrentTick>,
    trial: Option<Res<Trial>>,
) {
    if !phase.starts_on(tick.0) && !trial.is_some_and(|it| it.is_starting()) {
        return;
    }
    for (
        player,
        spawn,
        mut position,
        mut velocity,
        (mut health, mut armor),
        mut gun,
        mut in_flight,
        mut pak,
        mut grapple,
        mut hammer,
        mut seen,
    ) in &mut players
    {
        position.0 = spawn.0;
        velocity.0 = Vec3::ZERO;
        *health = Health(FULL_HEALTH);
        *armor = Armor::default();
        *gun = Gun::default();
        *in_flight = InFlight::default();
        *pak = Pak::default();
        *grapple = Grapple::default();
        *hammer = Hammer::default();
        seen.0 = tick.0;
        commands.entity(player).remove::<Dead>();
    }
}

/// Decides where everyone will appear next. Only on the host.
pub fn choose_places(
    phase: Option<Single<&Phase>>,
    newly_dead: Query<(), Added<Dead>>,
    mut players: Query<(
        Entity,
        &player::Number,
        &Position,
        &mut SpawnPoint,
        Option<&Dead>,
    )>,
    map: Res<Map>,
    tick: Res<CurrentTick>,
) {
    if let Some(Phase::Countdown { ends_at }) = phase.as_deref() {
        let left = ends_at.saturating_sub(tick.0);
        if left <= tick.count(NOTICE) {
            // Everyone somewhere else, and not in the same place as last time. Once is
            // enough, but someone may have joined.
            let turn = (*ends_at / tick.count(NOTICE)) as usize;
            for (_, number, _, mut spawn, _) in &mut players {
                spawn.set_if_neq(SpawnPoint(map.start(number.0 + turn)));
            }
            return;
        }
    }
    let waiting: Vec<_> = (players.iter())
        .filter_map(|(player, _, _, _, dead)| Some((player, dead?.until_tick?)))
        .collect();
    for (player, until_tick) in waiting {
        let in_time = until_tick >= tick.after(NOTICE);
        if !in_time && !newly_dead.contains(player) {
            continue;
        }
        let others = (players.iter()).filter(|(other, ..)| *other != player).map(
            |(_, _, position, spawn, dead)| match dead {
                Some(_) => spawn.0,
                None => position.0,
            },
        );
        if let Some(place) = safest_place(&map, others)
            && let Ok((_, _, _, mut spawn, _)) = players.get_mut(player)
        {
            spawn.set_if_neq(SpawnPoint(place));
        }
    }
}

/// The starting place furthest from everyone else. They're all the same if nobody's there.
pub fn safest_place(map: &Map, others: impl Iterator<Item = Vec3>) -> Option<Vec3> {
    let others: Vec<Vec3> = others.collect();
    let room =
        |place: &Vec3| (others.iter().map(|other| other.distance(*place))).min_by(f32::total_cmp);
    (0..map.starts.len())
        .map(|number| map.start(number))
        .filter_map(|place| Some((room(&place)?, place)))
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, place)| place)
}

/// For `run_if`.
pub fn decides(referee: Option<Res<Referee>>) -> bool {
    referee.is_some()
}
