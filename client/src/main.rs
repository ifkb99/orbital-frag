// The finished game shouldn't open a terminal next to its window.
#![cfg_attr(
    all(target_family = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod astronaut;
#[cfg(test)]
mod bot_match;
mod chat;
#[cfg(not(target_family = "wasm"))]
mod command_line;
mod dummies;
mod effects;
mod health_packs;
mod hud;
mod input;
mod join;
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
mod scenery;
mod settings;
mod sound;
#[cfg(test)]
mod sound_scenes;
mod soundtrack;
mod structures;
mod synth;
mod update;
mod view;
mod voice;
#[cfg(target_family = "wasm")]
mod web_page;

use bevy::{
    app::PluginGroup,
    prelude::*,
    window::{PresentMode, WindowResolution},
};
use orbifrag_core::logging;

use settings::LocalSettings;

fn main() -> AppExit {
    #[cfg(not(target_family = "wasm"))]
    let play = match command_line::read() {
        Ok(play) => play,
        Err(exit) => return exit,
    };
    #[cfg(target_family = "wasm")]
    let play = play::Play {
        mode: web_page::mode(),
        trouble: default(),
    };

    #[cfg_attr(not(target_family = "wasm"), expect(unused_mut))]
    let mut settings = LocalSettings::load();
    #[cfg(target_family = "wasm")]
    if let Some(name) = web_page::name() {
        settings.name = name;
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
    app.add_plugins(orbifrag_core::config::plugin);
    app.run()
}

fn window(settings: &LocalSettings) -> impl PluginGroup {
    let (width, height) = settings.resolution.unwrap_or(view::WINDOW_SIZE);
    DefaultPlugins.set(logging::log_plugin()).set(WindowPlugin {
        primary_window: Some(Window {
            // view.rs takes care of fullscreen.
            resolution: WindowResolution::new(width, height),
            title: "Orbifrag".into(),
            // Smoother than vsync when the system is busy. See pacing.rs.
            present_mode: PresentMode::Mailbox,
            // Browser only: draw into the page's canvas and fill the tab.
            canvas: Some("#game".into()),
            fit_canvas_to_parent: true,
            ..default()
        }),
        ..default()
    })
}

/// Everything you see and touch.
fn presentation(app: &mut App) {
    app.add_plugins((
        (input::plugin, chat::plugin),
        view::plugin,
        scenery::plugin,
        structures::plugin,
        astronaut::plugin,
        health_packs::plugin,
        effects::plugin,
        sound::plugin,
        soundtrack::plugin,
        hud::plugin,
        panel::plugin,
        update::plugin,
        menu::plugin,
        settings::plugin,
        #[cfg(not(target_family = "wasm"))]
        pacing::plugin,
        #[cfg(target_family = "wasm")]
        web_page::plugin,
    ));
}
