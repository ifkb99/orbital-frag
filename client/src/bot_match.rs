//! A whole match against bots, played without a window by a bot in your place, faster than
//! real time, while the music listens: to hear how it moves between its takes in a real
//! game. `cargo test -p orbifrag record_rounds_with_bots -- --ignored --nocapture`
//!
//! Writes what the music heard to `target/sounds/match.log`, in the form the game writes
//! with `ORBIFRAG_MUSIC_LOG`, and what happened when to `bot-match.txt`. What you'd have
//! heard goes to one file for each way the music could follow the match: `bot-match-a.wav`
//! as it does today, `-b` staying in Peak a while, and `-c` too, with low health
//! muffling it instead of being a reason for Peak. `ORBIFRAG_ROUNDS` and
//! `ORBIFRAG_MATCH_MINUTES` change how much.

use avian3d::prelude::*;
use bevy::{audio::Decodable, prelude::*, time::TimeUpdateStrategy};
use orbifrag_core::{
    bots::{self, Bot},
    combat::Dead,
    config,
    controls::Controls,
    host,
    map::Map,
    player::{EYE_OFFSET, LocalPlayer, Player},
    rules::Phase,
    simulation::{STEPS, TickRate},
    tuning::Tuning,
    windowless,
};

use crate::{
    music::{Conductor, Rules, State},
    play::{Mode, Play},
    settings::LocalSettings,
    sound,
    soundtrack::{self, Heard},
    synth,
    voice::{Desk, Mixing},
};

/// Each way to follow the match: its letter, its rules, what it hears, and whether low
/// health in a fight has a sound of its own.
type Hears = fn(&Heard) -> (f32, f32);
const WAYS: [(&str, Rules, Hears, bool); 3] = [
    ("c", Rules::STICKY, Heard::hurt_muffles, false),
    ("d", Rules::STICKY, Heard::today_earned, true),
    ("e", Rules::CROSSFADE, Heard::today_earned, true),
];

/// Your keys are whatever the bot in your place would press.
fn autopilot(me: Single<&Bot, With<LocalPlayer>>, mut controls: ResMut<Controls>) {
    controls.0 = me.keys.clone();
}

/// What the camera does in the game: your eyes, looking where you aim.
fn follow(
    me: Single<(&Position, &Rotation), With<LocalPlayer>>,
    controls: Res<Controls>,
    mut camera: Single<&mut Transform, (With<Camera3d>, Without<Player>)>,
) {
    let (position, rotation) = *me;
    camera.translation = position.0 + rotation.0 * Vec3::Y * EYE_OFFSET;
    camera.rotation = controls.look;
}

fn number(name: &str, default: f32) -> f32 {
    std::env::var(name)
        .ok()
        .and_then(|it| it.parse().ok())
        .unwrap_or(default)
}

#[test]
#[ignore = "plays whole matches"]
fn record_rounds_with_bots() {
    let rounds = number("ORBIFRAG_ROUNDS", 2.0) as usize;
    let mut tuning = Tuning::default();
    let problems = config::read(&mut tuning, include_str!("../../server.toml"));
    assert!(problems.is_empty(), "{problems:?}");
    tuning.match_minutes = number("ORBIFRAG_MATCH_MINUTES", tuning.match_minutes);
    let tick = TickRate::default().tick_length();

    let mut app = App::new();
    app.add_plugins((
        windowless::plugin,
        AssetPlugin::default(),
        Play {
            mode: Mode::Host { port: 0 },
            trouble: default(),
        },
        sound::listening,
        soundtrack::listening,
    ))
    .insert_resource(tuning.clone())
    .insert_resource(Map::default())
    .insert_resource(LocalSettings::default())
    // As fast as the computer goes, a tick at a time.
    .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
    .add_systems(FixedPreUpdate, autopilot)
    .add_systems(Update, follow);
    app.finish();
    app.cleanup();
    app.world_mut()
        .spawn((Camera3d::default(), Transform::default()));
    let mut ears: Mixing = app.world().resource::<Desk>().decoder();
    let music_volume = LocalSettings::default().music.powi(2);
    let mut bands = WAYS.map(|(_, rules, ..)| Conductor::new(soundtrack::CALM).with_rules(rules));

    let mut seconds = 0.0_f64;
    // A tick of the game, and the sound of it.
    let mut step = |app: &mut App, heard: &mut [Vec<f32>; 3], seconds: &mut f64| {
        app.update();
        *seconds += tick.as_secs_f64();
        let wanted = (*seconds * f64::from(synth::RATE)).round() as usize * 2;
        let now = app.world().resource::<Heard>();
        let hears = WAYS.map(|(_, _, hears, _)| hears(now));
        let danger = now.in_danger();
        for (band, (.., has_danger)) in bands.iter_mut().zip(WAYS) {
            band.in_danger(has_danger && danger);
        }
        while heard[0].len() < wanted {
            let mut i = 0;
            let musics = bands.each_mut().map(|band| {
                let (wanted, muffled) = hears[i];
                i += 1;
                band.next(wanted, muffled).map(|it| it * music_volume)
            });
            for (heard, mixed) in heard.iter_mut().zip(ears.mix(musics)) {
                heard.extend(mixed);
            }
        }
        bands.each_ref().map(Conductor::state)
    };
    let mut heard = [Vec::new(), Vec::new(), Vec::new()];
    // The host and you.
    for _ in 0..(5.0 * STEPS as f32) as usize {
        step(&mut app, &mut heard, &mut seconds);
        let world = app.world_mut();
        if world
            .query_filtered::<(), With<LocalPlayer>>()
            .iter(world)
            .count()
            == 1
        {
            break;
        }
    }
    let world = app.world_mut();
    let me = world
        .query_filtered::<Entity, With<LocalPlayer>>()
        .single(world)
        .expect("no player of our own");
    world.entity_mut(me).insert(bots::mind(7));
    // As many bots as the server keeps it at.
    for _ in 1..tuning.bots as usize {
        world.run_system_cached(host::add_bot).unwrap();
    }

    let mut log = String::new();
    let mut list = String::new();
    let (mut phase, mut states, mut dead) = (String::new(), [State::Calm; 3], false);
    // How long each stayed in each state, in seconds.
    let mut stays: [Vec<(State, f64)>; 3] = Default::default();
    let mut since = [0.0; 3];
    let mut results = 0;
    let longest = f64::from(tuning.match_minutes + 1.0) * 60.0 * rounds as f64 + 120.0;
    let started = std::time::Instant::now();
    while seconds < longest {
        let now_states = step(&mut app, &mut heard, &mut seconds);
        for (i, (now, was)) in now_states.iter().zip(&mut states).enumerate() {
            if now != was {
                let letter = WAYS[i].0;
                list += &format!("{seconds:7.1} s    {letter}: {now:?}\n");
                stays[i].push((*was, seconds - since[i]));
                since[i] = seconds;
                *was = *now;
            }
        }
        let world = app.world_mut();
        let now = world
            .query::<&Phase>()
            .iter(world)
            .next()
            .map(|it| {
                format!("{it:?}")
                    .split([' ', '{'])
                    .next()
                    .unwrap_or("")
                    .to_owned()
            })
            .unwrap_or_default();
        if now != phase {
            if phase == "Results" {
                results += 1;
                if results == rounds {
                    break;
                }
            }
            list += &format!("{seconds:7.1} s  {now}\n");
            phase = now;
        }
        let is_dead = world
            .query_filtered::<(), (With<LocalPlayer>, With<Dead>)>()
            .iter(world)
            .count()
            > 0;
        if is_dead != dead {
            dead = is_dead;
            list += &format!(
                "{seconds:7.1} s    {}\n",
                if dead { "you die" } else { "you're back" }
            );
        }
        log += &world.resource::<Heard>().line(seconds as f32);
        log.push('\n');
    }
    let mut summary = String::new();
    for (i, stays) in stays.iter_mut().enumerate() {
        stays.push((states[i], seconds - since[i]));
        summary += &format!("{}: {} changes\n", WAYS[i].0, stays.len() - 1);
        for state in [State::Calm, State::Fight, State::Peak] {
            let mut each: Vec<f64> = (stays.iter())
                .filter(|it| it.0 == state)
                .map(|it| it.1)
                .collect();
            each.sort_by(f64::total_cmp);
            let Some(shortest) = each.first() else {
                continue;
            };
            summary += &format!(
                "  {:5} {:5.0} s in all, {:3} times, half of them under {:5.1} s, shortest {:4.1} s\n",
                format!("{state:?}"),
                each.iter().sum::<f64>(),
                each.len(),
                each[each.len() / 2],
                shortest,
            );
        }
    }
    list = summary + "\n" + &list;
    println!(
        "{:.0} s of play in {:.0} s",
        seconds,
        started.elapsed().as_secs_f32()
    );
    let folder = std::path::Path::new("../target/sounds");
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("match.log"), log).unwrap();
    std::fs::write(folder.join("bot-match.txt"), &list).unwrap();
    for ((letter, ..), heard) in WAYS.iter().zip(&heard) {
        let file = folder.join(format!("bot-match-{letter}.wav"));
        std::fs::write(file, synth::wave_file(heard, 2)).unwrap();
    }
    print!("{list}");
}
