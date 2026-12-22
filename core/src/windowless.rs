//! Running without a window, for the server and for tests.

use std::time::Duration;

use bevy::{
    app::{ScheduleRunnerPlugin, TaskPoolOptions, TaskPoolPlugin},
    ecs::schedule::SingleThreadedExecutor,
    prelude::*,
};

use crate::simulation::STEPS;

/// The parts of Bevy that the simulation and networking need, and no others.
pub fn plugin(app: &mut App) {
    app.add_plugins((
        MinimalPlugins
            // Often enough to never be late for a tick.
            .set(ScheduleRunnerPlugin::run_loop(
                Duration::from_secs(1) / STEPS / 4,
            ))
            // Spreading this little work over more threads takes longer than doing it.
            .set(TaskPoolPlugin {
                task_pool_options: TaskPoolOptions::with_num_threads(1),
            }),
        TransformPlugin,
        bevy::state::app::StatesPlugin,
        #[cfg(not(target_family = "wasm"))]
        bevy::app::TerminalCtrlCHandlerPlugin,
        OneAfterTheOther,
    ));
}

/// Runs every system one after the other, without the bookkeeping that running several at
/// once needs. With one thread that bookkeeping is all there is to it: an empty server took
/// 16% of a core with it and 4% without, on 21 December 2026, and a match of eight bots
/// 17% and 14%.
struct OneAfterTheOther;

impl Plugin for OneAfterTheOther {
    fn build(&self, _: &mut App) {}

    /// By now every plugin has added its schedules.
    fn finish(&self, app: &mut App) {
        let mut schedules = app.world_mut().resource_mut::<Schedules>();
        for (_, schedule) in schedules.iter_mut() {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
    }
}
