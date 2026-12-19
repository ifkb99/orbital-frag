mod arena;
mod combat;
#[cfg(not(target_family = "wasm"))]
mod command_line;
#[cfg(not(target_family = "wasm"))]
mod config;
mod dummies;
mod effects;
mod hud;
mod input;
mod logging;
mod look;
mod movement;
mod net;
#[cfg(test)]
mod net_tests;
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
mod weapons;
#[cfg(target_family = "wasm")]
mod web_page;

use std::time::Duration;

use avian3d::prelude::*;
use bevy::{
    app::{ScheduleRunnerPlugin, TaskPoolOptions, TaskPoolPlugin},
    prelude::*,
    window::PresentMode,
};

use net::{Mode, NetPlugin};

/// Simulation ticks per second. The frame rate is independent of this.
const TICK_RATE: f64 = 64.0;

fn main() -> AppExit {
    #[cfg(not(target_family = "wasm"))]
    let (mode, trouble) = {
        let words: Vec<String> = std::env::args().skip(1).collect();
        if words.iter().any(|word| word == "--help" || word == "-h") {
            println!("{}", command_line::USAGE);
            return AppExit::Success;
        }
        let (mode, trouble) = match command_line::parse(words.into_iter()) {
            Ok(choice) => choice,
            Err(problem) => {
                eprintln!("{problem}\n\n{}", command_line::USAGE);
                return AppExit::error();
            }
        };
        if let Err(problem) = command_line::check(&mode) {
            eprintln!("{problem}");
            return AppExit::error();
        }
        (mode, trouble)
    };
    #[cfg(target_family = "wasm")]
    let (mode, trouble) = (web_page::mode(), net::Trouble::default());

    let mut app = App::new();
    if let Mode::Server { web, .. } = mode {
        app.add_plugins((logging::log_plugin(web), logging::plugin, windowless));
    } else {
        app.add_plugins((window, logging::plugin, perf::plugin));
    }
    let net = NetPlugin {
        mode: mode.clone(),
        trouble,
    };
    app.add_plugins((net, simulation));
    if mode == Mode::Solo {
        app.add_plugins(dummies::plugin);
    }
    if !matches!(mode, Mode::Server { .. }) {
        app.add_plugins(presentation);
    }
    #[cfg(not(target_family = "wasm"))]
    if mode.decides() {
        app.add_plugins(config::plugin);
    }
    app.run()
}

fn window(app: &mut App) {
    app.add_plugins(
        DefaultPlugins
            .set(logging::log_plugin(false))
            .set(WindowPlugin {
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
    );
}

/// The parts of Bevy that the simulation and networking need, and no others.
fn windowless(app: &mut App) {
    app.add_plugins((
        MinimalPlugins
            // Often enough to never be late for a tick.
            .set(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
                0.25 / TICK_RATE,
            )))
            // Spreading this little work over more threads takes longer than doing it.
            .set(TaskPoolPlugin {
                task_pool_options: TaskPoolOptions::with_num_threads(1),
            }),
        TransformPlugin,
        bevy::state::app::StatesPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::world_serialization::WorldSerializationPlugin,
        #[cfg(not(target_family = "wasm"))]
        bevy::app::TerminalCtrlCHandlerPlugin,
    ));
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

/// The game itself, with nothing that needs a window.
fn simulation(app: &mut App) {
    // Networking takes care of moving results to Transform and smoothing them between
    // ticks. Nothing here sleeps or stacks, so islands would only complicate replays.
    let physics = PhysicsPlugins::default()
        .build()
        .disable::<PhysicsTransformPlugin>()
        .disable::<PhysicsInterpolationPlugin>()
        .disable::<IslandPlugin>()
        .disable::<IslandSleepingPlugin>();
    app.add_plugins(physics)
        .init_resource::<CurrentTick>()
        .insert_resource(Time::<Fixed>::from_hz(TICK_RATE))
        .add_plugins((
            tuning::plugin,
            arena::plugin,
            combat::plugin,
            weapons::plugin,
        ))
        // In a fixed order, so that the same inputs always give the same result. The
        // physics step follows in FixedPostUpdate.
        .add_systems(
            FixedUpdate,
            (
                combat::disable_dead_bodies,
                movement::move_players,
                weapons::fire,
                weapons::fly_rockets,
                combat::kill_lost_players.run_if(resource_exists::<combat::Referee>),
                combat::apply_hits,
                combat::respawn,
            )
                .chain()
                .in_set(Simulation),
        );
}

/// Everything that happens to players in a tick, before the physics step.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
struct Simulation;

/// The number of the tick being simulated. Every machine in a match agrees on it, so
/// anything that has to wait notes the tick it's waiting for instead of counting down.
#[derive(Resource, Debug, Default, Clone, Copy)]
struct CurrentTick(u32);
