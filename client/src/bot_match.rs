//! A whole match against bots, played without a window by a bot in your place, faster than
//! real time, while the music listens: to hear how it moves between its takes in a real
//! game. `cargo test -p orbifrag record_rounds_with_bots -- --ignored --nocapture`
//!
//! Writes what the music heard to `target/sounds/match.log`, in the form the game writes
//! with `ORBIFRAG_MUSIC_LOG`, what you'd have heard to `bot-match.wav`, and what happened
//! when to `bot-match.txt`. `ORBIFRAG_ROUNDS` and `ORBIFRAG_MATCH_MINUTES` change how much.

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
    music::Conductor,
    play::{Mode, Play},
    settings::LocalSettings,
    sound,
    soundtrack::{self, Heard},
    synth,
    voice::{Desk, Mixing},
};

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
    app.world()
        .resource::<Desk>()
        .start_music(Conductor::new(soundtrack::CALM));
    let mut ears: Mixing = app.world().resource::<Desk>().decoder();

    let mut seconds = 0.0_f64;
    // A tick of the game, and the sound of it.
    let step = |app: &mut App, ears: &mut Mixing, heard: &mut Vec<f32>, seconds: &mut f64| {
        app.update();
        *seconds += tick.as_secs_f64();
        let wanted = (*seconds * f64::from(synth::RATE)).round() as usize * 2;
        while heard.len() < wanted {
            heard.extend(ears.both_ears());
        }
    };
    let mut heard = Vec::new();
    // The host and you.
    for _ in 0..(5.0 * STEPS as f32) as usize {
        step(&mut app, &mut ears, &mut heard, &mut seconds);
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
    let (mut phase, mut state, mut dead) = (String::new(), None, false);
    let mut results = 0;
    let longest = f64::from(tuning.match_minutes + 1.0) * 60.0 * rounds as f64 + 120.0;
    let started = std::time::Instant::now();
    while seconds < longest {
        step(&mut app, &mut ears, &mut heard, &mut seconds);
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
        let music = ears.music_state();
        if music.is_some() && music != state {
            state = music;
            list += &format!("{seconds:7.1} s    music: {:?}\n", state.unwrap());
        }
    }
    println!(
        "{:.0} s of play in {:.0} s",
        seconds,
        started.elapsed().as_secs_f32()
    );
    let folder = std::path::Path::new("../target/sounds");
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("match.log"), log).unwrap();
    std::fs::write(folder.join("bot-match.txt"), &list).unwrap();
    std::fs::write(folder.join("bot-match.wav"), synth::wave_file(&heard, 2)).unwrap();
    print!("{list}");
}
