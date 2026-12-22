//! What the music hears of the game: how much is going on around you, from nothing to the
//! worst of it, as one number from 0 to 1. `music.rs` decides what that sounds like.
//!
//! Someone in sight builds it up, being shot at and hitting heats it, and that heat cools off
//! over seconds. A fight alone tops out below the peak: it takes being low on health, kill
//! after kill, or the last minute to get there.

use bevy::{platform::time::Instant, prelude::*};
use orbifrag_core::{
    bots::foresight::{self, Terrain},
    combat::{Dead, Health, Hurt, LOW_HEALTH},
    controls::PlayerInput,
    player::{LocalPlayer, Player},
    rules::{NO_END, Phase},
    simulation::CurrentTick,
    tuning::Tuning,
    weapons::{Shot, Struck},
};

use crate::{
    dummies::Dummy,
    effects::RocketModel,
    music::{Conductor, Style},
    play::Mode,
    sound::{aimed_at, coming},
    voice::Desk,
};

/// The map's own take, for when it's calm. There's only one map so far.
pub const CALM: Style = Style::Drift;

pub fn plugin(app: &mut App) {
    app.add_plugins(listening)
        .add_systems(Startup, start)
        // The bots only look at the terrain on the host.
        .add_systems(Update, foresight::survey);
    #[cfg(not(target_family = "wasm"))]
    app.add_systems(PostUpdate, record.after(listen));
}

/// What the music was last told, to write down.
#[derive(Resource, Default)]
#[cfg_attr(
    target_family = "wasm",
    expect(dead_code, reason = "only desktops write it down")
)]
pub struct Heard {
    wanted: f32,
    muffled: f32,
    stage: &'static str,
    heat: f32,
    streak: usize,
    in_sight: usize,
    /// What would be wanted if being low on health didn't count.
    earned: f32,
    /// Low on health.
    hurt: bool,
}

impl Heard {
    /// What the music would hear if low health muffled it a little instead of counting towards
    /// [`State::Peak`](crate::music::State): what's wanted, and how muffled.
    #[cfg(test)]
    pub fn hurt_muffles(&self) -> (f32, f32) {
        const HURT: f32 = 0.35;
        let muffled = if self.hurt {
            self.muffled.max(HURT)
        } else {
            self.muffled
        };
        (self.earned, muffled)
    }

    /// Low on health while there's a fight, as being low counted towards Peak before.
    #[cfg(test)]
    pub fn in_danger(&self) -> bool {
        in_danger(self.hurt, self.earned)
    }

    /// As in the game, but being low on health is no reason for Peak.
    #[cfg(test)]
    pub fn today_earned(&self) -> (f32, f32) {
        (self.earned, self.muffled)
    }

    /// One line of the file: the time, then each of these.
    #[cfg_attr(target_family = "wasm", expect(dead_code))]
    pub fn line(&self, seconds: f32) -> String {
        format!(
            "{seconds:.3} {:.3} {:.0} {} {:.3} {} {} {:.3} {}",
            self.wanted,
            self.muffled,
            self.stage,
            self.heat,
            self.streak,
            self.in_sight,
            self.earned,
            u8::from(self.hurt),
        )
    }
}

/// With `ORBIFRAG_MUSIC_LOG` set to a file, writes down what the music hears every frame,
/// so a match can be played back into the music as often as needed: `cargo test -p
/// orbifrag replay_a_match -- --ignored` does, from the same file.
#[cfg(not(target_family = "wasm"))]
fn record(
    heard: Res<Heard>,
    time: Res<Time<Real>>,
    mut file: Local<Option<std::io::BufWriter<std::fs::File>>>,
    mut tried: Local<bool>,
) {
    use std::io::Write;
    if !*tried {
        *tried = true;
        if let Some(path) = std::env::var_os("ORBIFRAG_MUSIC_LOG") {
            match std::fs::File::create(&path) {
                Ok(it) => {
                    info!("Writing what the music hears to {}", path.display());
                    *file = Some(std::io::BufWriter::new(it));
                }
                Err(it) => warn!(
                    "Can't write what the music hears to {}: {it}",
                    path.display()
                ),
            }
        }
    }
    let Some(out) = file.as_mut() else {
        return;
    };
    let line = writeln!(out, "{}", heard.line(time.elapsed_secs()));
    if line.and_then(|()| out.flush()).is_err() {
        *file = None;
    }
}

/// Everything but making the music, which tests do themselves.
pub fn listening(app: &mut App) {
    app.init_resource::<Terrain>()
        .init_resource::<Heat>()
        .init_resource::<Heard>()
        .add_systems(
            PostUpdate,
            (heat_up, listen).chain().after(crate::view::follow_player),
        );
}

fn start(desk: Res<Desk>) {
    let started = Instant::now();
    desk.start_music(Conductor::new(CALM));
    info!("The music took {:.0?} to get ready", started.elapsed());
}

/// What's happened to you just now, which cools off over seconds.
#[derive(Resource, Default)]
struct Heat {
    now: f32,
    /// When you killed someone, in seconds since the start.
    kills: Vec<f32>,
}

/// Seconds to cool to about a third.
const COOLING: f32 = 5.0;
/// So that a fight on its own never reaches the peak.
const HOTTEST: f32 = 0.6;
/// Seconds that kills count as one streak.
const STREAK: f32 = 15.0;

#[expect(
    clippy::too_many_arguments,
    reason = "everything that heats a fight up"
)]
fn heat_up(
    time: Res<Time>,
    mut heat: ResMut<Heat>,
    mut hurt: MessageReader<Hurt>,
    mut shots: MessageReader<Shot>,
    mut strikes: MessageReader<Struck>,
    local: Option<Single<(Entity, &Transform), With<LocalPlayer>>>,
    players: Query<&PlayerInput, With<Player>>,
    rockets: Query<(&RocketModel, &Transform)>,
    tuning: Res<Tuning>,
) {
    /// In m, from you.
    const CLOSE: f32 = 6.0;

    let now = time.elapsed_secs();
    let heat = &mut *heat;
    heat.now *= (-time.delta_secs() / COOLING).exp();
    heat.kills.retain(|it| now - it < STREAK);
    let Some((me, body)) = local.map(|it| *it) else {
        hurt.clear();
        shots.clear();
        strikes.clear();
        return;
    };
    let me_at = body.translation;
    let mut add = 0.0;
    for event in hurt.read() {
        if event.victim == me {
            add += (event.damage / 100.0).max(0.15);
        } else if event.attacker == Some(me) {
            if event.killed {
                add += 0.3;
                heat.kills.push(now);
            } else {
                add += 0.1;
            }
        }
    }
    for shot in shots.read() {
        if shot.shooter != me
            && let Ok(input) = players.get(shot.shooter)
        {
            add += 0.08 * aimed_at(shot.from, input.look, me_at);
        }
    }
    let close = |it: &Struck| it.at.distance(me_at) < CLOSE;
    add += 0.04 * strikes.read().filter(|it| close(it)).count() as f32;
    heat.now = (heat.now + add).min(HOTTEST);
    for (rocket, place) in &rockets {
        if rocket.shooter != me {
            let (danger, _) = coming(place, tuning.rocket_speed, me_at);
            heat.now = heat.now.max(0.5 * danger);
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "everything the music listens to")]
fn listen(
    mode: Res<Mode>,
    phase: Option<Single<&Phase>>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    me: Option<Single<(&Health, Has<Dead>), With<LocalPlayer>>>,
    eyes: Option<Single<&Transform, With<Camera3d>>>,
    // Practice dummies would keep a fight going forever. Hitting them still counts.
    others: Query<
        &Transform,
        (
            With<Player>,
            Without<LocalPlayer>,
            Without<Dead>,
            Without<Dummy>,
        ),
    >,
    terrain: Res<Terrain>,
    heat: Res<Heat>,
    desk: Res<Desk>,
    mut heard: ResMut<Heard>,
) {
    /// In degrees from where you look.
    const IN_VIEW: f32 = 55.0;

    let seconds = |ends_at: u32| tick.seconds_until(ends_at) as f32;
    let in_menu = matches!(*mode, Mode::Menu);
    let stage = match (in_menu, phase.map(|it| **it)) {
        (true, _) => Stage::Menu,
        (_, Some(Phase::Countdown { ends_at })) => Stage::Countdown {
            left: seconds(ends_at),
            of: tuning.countdown,
        },
        (_, Some(Phase::Results { .. })) => Stage::Results,
        (_, Some(Phase::Playing { ends_at, .. })) => Stage::Playing {
            left: (ends_at != NO_END).then(|| seconds(ends_at)),
        },
        // Just joined, before the host has said.
        (_, Some(Phase::Waiting | Phase::Endless) | None) => Stage::Playing { left: None },
    };
    let others = match eyes {
        Some(eyes) => (others.iter())
            .map(|body| {
                let towards = body.translation - eyes.translation;
                let off = eyes.forward().angle_between(towards).to_degrees();
                let seen = off < IN_VIEW && terrain.sees(eyes.translation, body.translation);
                (towards.length(), seen)
            })
            .collect(),
        None => Vec::new(),
    };
    let alive = me.as_ref().filter(|it| !it.1).map(|it| it.0.0);
    let situation = Situation {
        stage,
        others,
        heat: heat.now,
        health: alive,
        streak: heat.kills.len(),
    };
    let dead = me.is_some() && alive.is_none();
    // Being low on health has a sound of its own, instead of being a reason for the peak.
    let earned = intensity_of(&situation, false);
    let muffled = if dead { 1.0 } else { 0.0 };
    desk.set_mood(earned, muffled, in_danger(hurt(&situation), earned));
    // As it was before, to compare in tests.
    let wanted = intensity(&situation);
    *heard = Heard {
        wanted,
        muffled,
        stage: match situation.stage {
            Stage::Menu => "menu",
            Stage::Countdown { .. } => "countdown",
            Stage::Results => "results",
            Stage::Playing { .. } => "playing",
        },
        heat: situation.heat,
        streak: situation.streak,
        in_sight: situation.others.iter().filter(|it| it.1).count(),
        earned,
        hurt: hurt(&situation),
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Menu,
    /// With seconds left, of how many.
    Countdown {
        left: f32,
        of: f32,
    },
    /// With seconds left, if there's a limit.
    Playing {
        left: Option<f32>,
    },
    Results,
}

/// Low on health while a fight is going on.
fn in_danger(hurt: bool, earned: f32) -> bool {
    /// From the music's beat tier on.
    const FIGHTING: f32 = 0.4;
    hurt && earned > FIGHTING
}

fn hurt(situation: &Situation) -> bool {
    situation.health.is_some_and(|it| it < LOW_HEALTH)
}

#[derive(Debug, Clone, PartialEq)]
struct Situation {
    stage: Stage,
    /// Everyone else alive: how far away in m, and whether you can see them.
    others: Vec<(f32, bool)>,
    heat: f32,
    /// None while dead.
    health: Option<f32>,
    /// Kills just now, one after another.
    streak: usize,
}

/// How much is going on, from 0 to 1. Against the music's tiers: below 0.1 a drone, from
/// 0.3 the beat, from 0.55 the fight's take, from 0.8 all of it, and from 0.9 the peak's.
fn intensity(situation: &Situation) -> f32 {
    intensity_of(situation, true)
}

/// Where being low on health counts as a reason for [`State::Peak`](crate::music::State), or
/// not.
fn intensity_of(situation: &Situation, low_health_peaks: bool) -> f32 {
    /// In m. Further away, nobody matters yet.
    const FAR: f32 = 80.0;
    /// Where a fight alone tops out.
    const FIGHT: f32 = 0.85;
    /// Seconds.
    const LAST_MINUTE: f32 = 60.0;

    let left = match situation.stage {
        Stage::Menu => return 0.2,
        Stage::Results => return 0.15,
        // Builds up to the start.
        Stage::Countdown { left, of } => {
            return 0.2 + 0.35 * (1.0 - left / of.max(1.0)).clamp(0.0, 1.0);
        }
        Stage::Playing { left } => left,
    };
    let presence = |&(away, seen): &(f32, bool)| {
        let close = (1.0 - away / FAR).clamp(0.0, 1.0);
        if seen {
            0.3 + 0.35 * close
        } else {
            0.2 * close
        }
    };
    let presence = situation.others.iter().map(presence).fold(0.0, f32::max);
    let mut level = (presence + situation.heat).min(FIGHT);
    if low_health_peaks && hurt(situation) && level > 0.4 {
        level += 0.3;
    }
    level += 0.15 * situation.streak.saturating_sub(1).min(2) as f32;
    if left.is_some_and(|it| it < LAST_MINUTE) {
        level = level.max(0.3) + 0.1;
    }
    level.min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::State;

    /// Where each would end up, as the music's state and tier.
    fn heard(level: f32) -> (State, u8) {
        let tier = [0.1, 0.3, 0.55, 0.8]
            .iter()
            .filter(|it| level >= **it)
            .count() as u8;
        let state = if level >= 0.9 {
            State::Peak
        } else if level >= 0.55 {
            State::Fight
        } else {
            State::Calm
        };
        (state, tier)
    }

    /// In the game, low health in a fight is danger: its own layer, not the peak.
    #[test]
    fn low_health_in_a_fight_is_danger_not_the_peak() {
        let fighting = Situation {
            stage: Stage::Playing { left: Some(300.0) },
            others: vec![(15.0, true)],
            heat: 0.3,
            health: Some(30.0),
            streak: 0,
        };
        let alone = Situation {
            others: vec![],
            heat: 0.0,
            ..fighting.clone()
        };
        let earned = intensity_of(&fighting, false);
        assert_eq!(heard(earned).0, State::Fight);
        assert!(in_danger(hurt(&fighting), earned));
        assert!(!in_danger(hurt(&alone), intensity_of(&alone, false)));
        let healthy = Situation {
            health: Some(80.0),
            ..fighting.clone()
        };
        assert!(!in_danger(hurt(&healthy), intensity_of(&healthy, false)));
    }

    #[test]
    fn each_moment_sounds_like_it_should() {
        let playing = Stage::Playing { left: Some(300.0) };
        let alone = Situation {
            stage: playing,
            others: Vec::new(),
            heat: 0.0,
            health: Some(100.0),
            streak: 0,
        };
        let seen_at = |away| Situation {
            others: vec![(away, true)],
            ..alone.clone()
        };
        let fighting = |heat| Situation {
            heat,
            ..seen_at(25.0)
        };
        let cases = [
            (
                "the menu",
                Situation {
                    stage: Stage::Menu,
                    ..alone.clone()
                },
                (State::Calm, 1),
            ),
            (
                "the countdown begins",
                Situation {
                    stage: Stage::Countdown {
                        left: 10.0,
                        of: 10.0,
                    },
                    ..alone.clone()
                },
                (State::Calm, 1),
            ),
            (
                "the countdown ends",
                Situation {
                    stage: Stage::Countdown {
                        left: 0.0,
                        of: 10.0,
                    },
                    ..alone.clone()
                },
                (State::Fight, 3),
            ),
            ("nobody around", alone.clone(), (State::Calm, 0)),
            (
                "someone close behind a rock",
                Situation {
                    others: vec![(20.0, false)],
                    ..alone.clone()
                },
                (State::Calm, 1),
            ),
            ("someone far off in sight", seen_at(70.0), (State::Calm, 2)),
            ("someone close in sight", seen_at(15.0), (State::Fight, 3)),
            ("trading shots", fighting(0.3), (State::Fight, 4)),
            ("a hard fight", fighting(0.6), (State::Fight, 4)),
            (
                "low on health in a fight",
                Situation {
                    health: Some(30.0),
                    ..fighting(0.3)
                },
                (State::Peak, 4),
            ),
            (
                "low on health, alone",
                Situation {
                    health: Some(30.0),
                    ..alone.clone()
                },
                (State::Calm, 0),
            ),
            (
                "a second kill",
                Situation {
                    streak: 2,
                    ..fighting(0.3)
                },
                (State::Peak, 4),
            ),
            (
                "the last minute, alone",
                Situation {
                    stage: Stage::Playing { left: Some(50.0) },
                    ..alone.clone()
                },
                (State::Calm, 2),
            ),
            (
                "the last minute, fighting",
                Situation {
                    stage: Stage::Playing { left: Some(50.0) },
                    ..fighting(0.3)
                },
                (State::Peak, 4),
            ),
            (
                "dead, after a fight",
                Situation {
                    health: None,
                    ..fighting(0.3)
                },
                (State::Fight, 4),
            ),
            (
                "results",
                Situation {
                    stage: Stage::Results,
                    ..fighting(0.6)
                },
                (State::Calm, 1),
            ),
        ];
        for (what, situation, wanted) in cases {
            let level = intensity(&situation);
            assert_eq!(heard(level), wanted, "{what}: {level}");
        }
    }
}
