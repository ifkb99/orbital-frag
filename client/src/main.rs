// The finished game shouldn't open a terminal next to its window.
#![cfg_attr(
    all(target_family = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod astronaut;
#[cfg(feature = "bench")]
mod bench;
#[cfg(test)]
mod bot_match;
mod chat;
#[cfg(not(target_family = "wasm"))]
mod clicked;
mod comfort;
#[cfg(not(target_family = "wasm"))]
mod command_line;
mod dummies;
mod effects;
mod gun_models;
mod hud;
mod input;
mod items;
mod join;
mod keys;
#[cfg(not(target_family = "wasm"))]
mod link;
mod logo;
mod look;
mod menu;
mod music;
#[cfg(test)]
mod net_tests;
mod notation;
#[cfg(not(target_family = "wasm"))]
mod pacing;
mod panel;
mod perf;
mod play;
#[cfg(not(target_family = "wasm"))]
mod register;
mod rooms;
mod scenery;
mod settings;
mod sound;
#[cfg(test)]
mod sound_scenes;
mod soundtrack;
mod structures;
mod synth;
mod trails;
mod trial;
mod update;
mod view;
mod voice;
mod vote;
#[cfg(target_family = "wasm")]
mod web_page;
#[cfg(not(target_family = "wasm"))]
mod website;

use bevy::{
    app::{PluginGroup, TaskPoolOptions, TaskPoolPlugin},
    prelude::*,
    window::WindowResolution,
};
use orbifrag_core::logging;

use settings::LocalSettings;

fn main() -> AppExit {
    #[cfg(not(target_family = "wasm"))]
    let command_line::Start {
        play,
        find,
        clicked,
        port,
        bench,
    } = match command_line::read() {
        Ok(read) => read,
        Err(exit) => return exit,
    };
    // A bench runs next to a game without getting in its way.
    #[cfg(not(target_family = "wasm"))]
    let links = match bench {
        true => None,
        false => match clicked::arrive(clicked) {
            clicked::Arrival::Done => return AppExit::Success,
            clicked::Arrival::Start(plugin) => Some(plugin),
        },
    };
    #[cfg(target_family = "wasm")]
    let (play, bench) = (
        play::Play {
            mode: web_page::mode(),
            trouble: default(),
        },
        false,
    );

    #[cfg_attr(
        not(any(target_family = "wasm", feature = "bench")),
        expect(unused_mut)
    )]
    let mut settings = LocalSettings::load();
    #[cfg(target_family = "wasm")]
    if let Some(name) = web_page::name() {
        settings.name = name;
    }
    #[cfg(feature = "bench")]
    if bench {
        bench::adjust(&mut settings);
    }
    let mut app = App::new();
    app.add_plugins((
        window(&settings),
        logging::plugin,
        perf::plugin,
        play,
        presentation,
    ))
    .insert_resource(settings);
    #[cfg(not(target_family = "wasm"))]
    {
        app.add_plugins(orbifrag_core::config::plugin);
        if let Some(place) = find {
            app.insert_resource(menu::Going { place, port });
        }
        if let Some(links) = links {
            app.add_plugins((links, register::plugin));
        }
    }
    #[cfg(feature = "bench")]
    if bench {
        app.add_plugins(bench::plugin);
    }
    // A bench logs one table of its own at the end.
    #[cfg(feature = "profile")]
    if !bench {
        app.add_plugins(orbifrag_core::profiler::plugin);
    }
    #[cfg(not(feature = "bench"))]
    let _ = bench;
    app.run()
}

fn window(settings: &LocalSettings) -> impl PluginGroup {
    let (width, height) = settings.resolution.unwrap_or(view::WINDOW_SIZE);
    DefaultPlugins
        .set(logging::log_plugin())
        .set(WindowPlugin {
            primary_window: Some(Window {
                // view.rs takes care of fullscreen.
                resolution: WindowResolution::new(width, height),
                title: "Orbifrag".into(),
                #[cfg(not(target_family = "wasm"))]
                present_mode: pacing::present_mode(settings),
                // Browser only: draw into the page's canvas and fill the tab.
                canvas: Some("#game".into()),
                fit_canvas_to_parent: true,
                ..default()
            }),
            ..default()
        })
        .set(threads())
}

/// Bevy gives most of the computer's threads to the game's systems: 24 of the 32 on the
/// computer this was measured on. The game has too little to do for that. Waking that many
/// threads in every frame took longer than the work itself: 490 frames a second against 990
/// with 3 or 4, on 21 December 2026, while joined to a match of eight. More than 6 was
/// slower again, and 1 was slower too.
const GAME_THREADS: usize = 4;

fn threads() -> TaskPoolPlugin {
    let mut options = TaskPoolOptions::default();
    #[cfg_attr(not(feature = "bench"), expect(unused_mut))]
    let mut most = GAME_THREADS;
    // To try other numbers.
    #[cfg(feature = "bench")]
    if let Some(threads) = std::env::var("ORBIFRAG_THREADS")
        .ok()
        .and_then(|it| it.parse().ok())
    {
        most = threads;
    }
    options.compute.max_threads = most;
    TaskPoolPlugin {
        task_pool_options: options,
    }
}

/// Everything you see and touch.
fn presentation(app: &mut App) {
    app.add_plugins((
        (input::plugin, chat::plugin, vote::plugin),
        (view::plugin, comfort::plugin),
        scenery::plugin,
        structures::plugin,
        astronaut::plugin,
        (items::plugin, trial::plugin),
        (effects::plugin, trails::plugin),
        sound::plugin,
        soundtrack::plugin,
        hud::plugin,
        panel::plugin,
        (update::plugin, rooms::plugin),
        menu::plugin,
        settings::plugin,
        #[cfg(not(target_family = "wasm"))]
        pacing::plugin,
        #[cfg(target_family = "wasm")]
        web_page::plugin,
    ));
}
