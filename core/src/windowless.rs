//! Running without a window, for the server and for tests.

use std::time::Duration;

use bevy::{
    app::{ScheduleRunnerPlugin, TaskPoolOptions, TaskPoolPlugin},
    prelude::*,
};

use crate::simulation::TICK_RATE;

/// The parts of Bevy that the simulation and networking need, and no others.
pub fn plugin(app: &mut App) {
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
        #[cfg(not(target_family = "wasm"))]
        bevy::app::TerminalCtrlCHandlerPlugin,
    ));
}
