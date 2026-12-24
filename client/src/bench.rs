//! `orbifrag bench`: a bot plays in your place against bots, as fast as the computer can
//! draw, and the game says how fast that was. Only in builds with the `bench` feature, such
//! as `cargo fps` and `cargo profile bench`.
//!
//! `bench join ADDRESS` joins a server instead. Bots only think on the machine that hosts,
//! so there the player just runs in circles and shoots.

use std::{
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};

use bevy::{app::AppExit, platform::time::Instant, prelude::*, window::PrimaryWindow};
use lightyear::prelude::client::input::InputSystems;
use orbifrag_core::{
    bots::{self, Bot},
    combat::Referee,
    controls::Controls,
    host::{self, MOST_PLAYERS},
    player::LocalPlayer,
    rules::Phase,
};

use crate::settings::LocalSettings;

/// Whether this is a bench. Then the game acts as if the mouse were captured, which it never
/// is: there's no menu, and the HUD is as it is when playing.
pub static RUNNING: AtomicBool = AtomicBool::new(false);

/// Seconds at least before measuring starts, while everything loads and the bots join. It
/// also waits for the match to be on.
const WARM_UP: f32 = 5.0;

fn number(name: &str, default: f32) -> f32 {
    std::env::var(name)
        .ok()
        .and_then(|it| it.parse().ok())
        .unwrap_or(default)
}

/// The same picture for every run, whatever the settings say, as far as the window manager
/// lets it: a tiling one decides the size itself. None of it is saved.
pub fn adjust(settings: &mut LocalSettings) {
    settings.max_fps = number("ORBIFRAG_BENCH_CAP", 0.0);
    settings.vsync = false;
    settings.comfort = false;
    settings.fullscreen = false;
    let size = |name, default| number(name, default) as u32;
    settings.resolution = Some((
        size("ORBIFRAG_BENCH_WIDTH", 1920.0),
        size("ORBIFRAG_BENCH_HEIGHT", 1080.0),
    ));
    // Heard, so that the sound still costs what it does, but quietly.
    settings.volume = settings.volume.min(0.05);
}

pub fn plugin(app: &mut App) {
    RUNNING.store(true, Relaxed);
    app.insert_resource(Measured {
        seconds: number("ORBIFRAG_BENCH_SECONDS", 30.0),
        frames: Vec::new(),
        started: None,
    })
    .add_observer(take_the_seat)
    .add_systems(
        FixedPreUpdate,
        autopilot.before(InputSystems::WriteClientInputs),
    )
    .add_systems(Update, measure);
    #[cfg(feature = "profile")]
    if std::env::var_os("ORBIFRAG_MOVING").is_some() {
        app.add_systems(
            PostUpdate,
            moving.before(bevy::transform::TransformSystems::Propagate),
        );
    }
}

/// A bot of the middle level in your place, and as many others as fit, when hosting.
fn take_the_seat(new: On<Add<LocalPlayer>>, referee: Option<Res<Referee>>, mut commands: Commands) {
    if referee.is_none() {
        return;
    }
    commands.entity(new.entity).insert(bots::mind(7));
    let bots = number("ORBIFRAG_BENCH_BOTS", (MOST_PLAYERS - 1) as f32) as usize;
    for _ in 0..bots.min(MOST_PLAYERS - 1) {
        commands.run_system_cached(host::add_bot);
    }
}

/// Your keys are whatever the bot in your place would press.
fn autopilot(
    me: Option<Single<&Bot, With<LocalPlayer>>>,
    mut controls: ResMut<Controls>,
    time: Res<Time>,
) {
    if let Some(bot) = me {
        controls.0 = bot.keys.clone();
        return;
    }
    let t = time.elapsed_secs();
    controls.look = Quat::from_rotation_y(t * 0.7) * Quat::from_rotation_x((t * 0.4).sin() * 0.4);
    controls.movement = Vec2::new((t * 0.3).sin(), 1.0);
    controls.fire = true;
    controls.jump = (t % 4.0) < 0.2;
}

#[derive(Resource)]
struct Measured {
    seconds: f32,
    /// Milliseconds from one frame to the next.
    frames: Vec<f32>,
    started: Option<Instant>,
}

fn measure(
    mut measured: ResMut<Measured>,
    time: Res<Time<Real>>,
    phase: Option<Single<&Phase>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
) {
    let on = phase.is_some_and(|it| matches!(**it, Phase::Playing { .. } | Phase::Endless));
    let Some(started) = measured.started else {
        if time.elapsed_secs() >= WARM_UP && on {
            measured.started = Some(Instant::now());
            info!("Measuring for {} seconds", measured.seconds);
            #[cfg(feature = "profile")]
            orbifrag_core::profiler::table(1, Duration::from_secs(1));
        }
        return;
    };
    measured.frames.push(time.delta_secs() * 1000.0);
    let over = started.elapsed();
    if over < Duration::from_secs_f32(measured.seconds) {
        return;
    }
    let frames = &mut measured.frames;
    let count = frames.len();
    frames.sort_by(f32::total_cmp);
    let at = |part: f32| frames[((count - 1) as f32 * part).round() as usize];
    info!(
        "Bench: {:.0} fps over {count} frames. Frame ms: typical {:.2}, p99 {:.2}, worst {:.2}. \
         {}x{} pixels",
        count as f32 / over.as_secs_f32(),
        at(0.5),
        at(0.99),
        at(1.0),
        window.physical_width(),
        window.physical_height(),
    );
    #[cfg(feature = "profile")]
    info!("{}", orbifrag_core::profiler::table(count as u64, over));
    exit.write(AppExit::Success);
}

/// Which things move, by the name of what they're part of, every 5 seconds. Everything that
/// moves costs time to place its parts. With `ORBIFRAG_MOVING` set.
#[cfg(feature = "profile")]
fn moving(
    moved: Query<Entity, Changed<Transform>>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    time: Res<Time<Real>>,
    mut counts: Local<(std::collections::BTreeMap<String, usize>, usize, f32)>,
) {
    let (by_root, frames, since) = &mut *counts;
    for entity in &moved {
        let root = parents.root_ancestor(entity);
        let name = (names.get(root)).map_or_else(|_| "(no name)".into(), |it| it.to_string());
        *by_root.entry(name).or_default() += 1;
    }
    *frames += 1;
    *since += time.delta_secs();
    if *since < 5.0 {
        return;
    }
    let mut list: Vec<_> = by_root.iter().collect();
    list.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
    let list: Vec<String> = (list.iter().take(25))
        .map(|(name, count)| format!("{name} {:.1}", **count as f32 / *frames as f32))
        .collect();
    info!(
        "Moved each frame, by what it's part of: {}",
        list.join(", ")
    );
    *counts = default();
}
