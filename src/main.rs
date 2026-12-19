mod arena;
#[cfg(not(target_family = "wasm"))]
mod config;
mod hud;
mod input;
mod logging;
mod look;
mod movement;
#[cfg(not(target_family = "wasm"))]
mod pacing;
mod panel;
mod perf;
mod player;
mod scenery;
#[cfg(test)]
mod simulation_tests;
mod tuning;
mod view;

use avian3d::prelude::*;
use bevy::{prelude::*, window::PresentMode};

/// Simulation ticks per second. The frame rate is independent of this.
const TICK_RATE: f64 = 64.0;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(logging::log_plugin()).set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Orbital Frag".into(),
                    // Smoother than vsync when the system is busy. See pacing.rs.
                    present_mode: PresentMode::Mailbox,
                    // Browser only: draw into the page's canvas and fill the tab.
                    canvas: Some("#game".into()),
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            }),
            logging::plugin,
            perf::plugin,
        ))
        .add_plugins((
            simulation,
            input::plugin,
            view::plugin,
            scenery::plugin,
            hud::plugin,
            panel::plugin,
        ))
        .add_plugins((
            #[cfg(not(target_family = "wasm"))]
            (config::plugin, pacing::plugin),
        ))
        .run();
}

/// The game itself, with nothing that needs a window. Tests run just this, and so
/// will a dedicated server.
fn simulation(app: &mut App) {
    app.add_plugins(PhysicsPlugins::default())
        .insert_resource(Time::<Fixed>::from_hz(TICK_RATE))
        .add_plugins((
            tuning::plugin,
            arena::plugin,
            player::plugin,
            movement::plugin,
        ));
}
