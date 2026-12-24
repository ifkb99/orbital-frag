//! Which work runs on which threads.
//!
//! The game and drawing each have a thread of their own, and bots make their plans on others.
//! Beyond that there's little to share out. A frame is hundreds of systems, and most take less
//! than 0.01 ms: handing one to another thread and hearing back takes longer than that.

use bevy::{
    app::{TaskPoolOptions, TaskPoolPlugin},
    ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
    prelude::*,
    render::{Render, RenderApp},
};

/// Bevy gives most of the computer's threads to the game's systems: 24 of the 32 on the
/// computer this was measured on. Waking that many in every frame took longer than the work
/// itself: 490 frames a second against 990 with 4, on 21 December 2026, while joined to a match
/// of eight. Since the systems run [in order](InOrder), a single one does as well as 4, and
/// everything together takes a tenth less of the processor.
const GAME_THREADS: usize = 1;

pub fn pools() -> TaskPoolPlugin {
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

/// Runs the systems of each schedule one after the other, as browsers always do. A system that
/// goes through many things can still share those out.
///
/// Measured on 23 December 2026, joined to a match of eight at 60 frames a second: all threads of
/// the game together took 103% of a core instead of 120%, and woke up 3,000 times a second
/// instead of 43,000. A frame took as long as before.
pub struct InOrder;

impl Plugin for InOrder {
    fn build(&self, _: &mut App) {}

    /// By now every plugin has added its schedules.
    fn finish(&self, app: &mut App) {
        // To compare.
        #[cfg(feature = "bench")]
        if std::env::var_os("ORBIFRAG_AT_ONCE").is_some() {
            return;
        }
        in_order(app.world_mut());
        if let Some(drawing) = app.get_sub_app_mut(RenderApp) {
            in_order(drawing.world_mut());
        }
    }
}

fn in_order(world: &mut World) {
    for (label, schedule) in world.resource_mut::<Schedules>().iter_mut() {
        if !needs_the_main_thread(label, cfg!(target_os = "macos")) {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
    }
}

/// On a Mac only the main thread may open a window's surface, which is a part of this schedule,
/// and drawing has a thread of its own. Bevy's usual way sends that one system over.
fn needs_the_main_thread(schedule: &dyn ScheduleLabel, mac: bool) -> bool {
    mac && schedule.dyn_eq(&Render)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::render::ExtractSchedule;

    #[test]
    fn only_drawing_on_a_mac_stays_as_it_is() {
        let mut schedules = Schedules::new();
        for schedule in [
            Schedule::new(Update),
            Schedule::new(ExtractSchedule),
            Schedule::new(Render),
        ] {
            schedules.insert(schedule);
        }
        let kept = |mac| -> Vec<String> {
            (schedules.iter())
                .filter(|(label, _)| needs_the_main_thread(*label, mac))
                .map(|(label, _)| format!("{label:?}"))
                .collect()
        };
        assert_eq!(kept(true), ["Render"]);
        assert!(kept(false).is_empty());
    }
}
