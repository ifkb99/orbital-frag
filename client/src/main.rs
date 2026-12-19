#[cfg(not(target_family = "wasm"))]
mod command_line;
mod dummies;
mod effects;
mod hud;
mod input;
mod join;
mod look;
#[cfg(test)]
mod net_tests;
#[cfg(not(target_family = "wasm"))]
mod pacing;
mod panel;
mod perf;
mod play;
mod scenery;
mod settings;
mod view;
#[cfg(target_family = "wasm")]
mod web_page;

use bevy::{prelude::*, window::PresentMode};
use orbifrag_core::logging;

use play::Mode;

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
    let mode = play.mode.clone();

    let mut app = App::new();
    app.add_plugins((window, logging::plugin, perf::plugin, play));
    if mode == Mode::Solo {
        app.add_plugins(dummies::plugin);
    }
    app.add_plugins(presentation);
    #[cfg(not(target_family = "wasm"))]
    if mode.decides() {
        app.add_plugins(orbifrag_core::config::plugin);
    }
    app.run()
}

fn window(app: &mut App) {
    app.add_plugins(DefaultPlugins.set(logging::log_plugin()).set(WindowPlugin {
        primary_window: Some(Window {
            title: "Orbifrag".into(),
            // Smoother than vsync when the system is busy. See pacing.rs.
            present_mode: PresentMode::Mailbox,
            // Browser only: draw into the page's canvas and fill the tab.
            canvas: Some("#game".into()),
            fit_canvas_to_parent: true,
            ..default()
        }),
        ..default()
    }));
}

/// Everything you see and touch.
fn presentation(app: &mut App) {
    app.add_plugins((
        input::plugin,
        view::plugin,
        scenery::plugin,
        effects::plugin,
        hud::plugin,
        panel::plugin,
        #[cfg(not(target_family = "wasm"))]
        pacing::plugin,
    ));
}
