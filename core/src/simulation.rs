//! The game itself: what happens in a tick, and in which order.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::{
    ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use crate::{
    arena, combat, grapple, hammer, items, movement, pak, rules, tally, trial, tuning, vote,
    weapons,
};

/// How often a second machines talk to each other, whatever the [`TickRate`].
pub const STEPS: u32 = 64;

/// How often a second the simulation moves on. The frame rate is independent of this. The
/// host decides it when a match opens, and everyone who joins goes along.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickRate(u32);

impl Default for TickRate {
    fn default() -> Self {
        Self(STEPS)
    }
}

impl TickRate {
    /// Never fewer than [`STEPS`], and only ones that we've tried.
    const CHOICES: [u32; 3] = [64, 96, 128];

    /// The choice that comes closest to what someone asks for.
    pub fn closest_to(wanted: f32) -> Self {
        let off = |rate: &u32| (*rate as f32 - wanted).abs();
        let closest = Self::CHOICES
            .into_iter()
            .min_by(|a, b| off(a).total_cmp(&off(b)));
        closest.map_or_else(default, Self)
    }

    /// For what another machine said, which could be anything.
    pub fn checked(self) -> Self {
        Self::closest_to(self.0 as f32)
    }

    pub fn per_second(self) -> f64 {
        f64::from(self.0)
    }

    pub fn tick_length(self) -> Duration {
        Duration::from_secs_f64(1.0 / self.per_second())
    }

    /// Which of the [`STEPS`] of a second a tick is part of, counted from the start.
    pub fn step(self, tick: u32) -> u32 {
        (u64::from(tick) * u64::from(STEPS) / u64::from(self.0)) as u32
    }
}

pub fn plugin(app: &mut App) {
    // Networking takes care of moving results to Transform and smoothing them between
    // ticks. Nothing here sleeps or stacks, so islands would only complicate replays.
    let physics = PhysicsPlugins::default()
        .build()
        .disable::<PhysicsTransformPlugin>()
        .disable::<PhysicsInterpolationPlugin>()
        .disable::<IslandPlugin>()
        .disable::<IslandSleepingPlugin>();
    // A tick is so little work that handing it out to several threads takes longer than
    // doing it, and replays do many at once.
    fn on_one_thread(app: &mut App, schedule: impl ScheduleLabel) {
        app.edit_schedule(schedule, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
    on_one_thread(app, FixedFirst);
    on_one_thread(app, FixedPreUpdate);
    on_one_thread(app, FixedUpdate);
    on_one_thread(app, FixedPostUpdate);
    on_one_thread(app, FixedLast);
    app.add_plugins(physics)
        .init_resource::<CurrentTick>()
        .insert_resource(Time::<Fixed>::from_hz(TickRate::default().per_second()))
        .add_plugins((
            tuning::plugin,
            arena::plugin,
            combat::plugin,
            weapons::plugin,
            tally::plugin,
            trial::plugin,
        ))
        .add_message::<crate::host::Tell>()
        // In a fixed order, so that the same inputs always give the same result. The
        // physics step follows in FixedPostUpdate.
        .add_systems(
            FixedUpdate,
            (
                (
                    arena::make_room.run_if(rules::decides),
                    rules::advance.run_if(rules::decides),
                    vote::hold.run_if(rules::decides),
                    rules::start_afresh,
                    combat::disable_dead_bodies,
                )
                    .chain(),
                (
                    arena::find_footing,
                    pak::push_players,
                    grapple::hold_players,
                    movement::move_players,
                )
                    .chain(),
                (weapons::fire, weapons::fly, hammer::swing).chain(),
                (
                    combat::forget_landed_hits.run_if(rules::decides),
                    combat::kill_lost_players.run_if(rules::decides),
                    combat::apply_hits,
                    combat::recover.run_if(rules::decides),
                    items::pick_up.run_if(rules::decides),
                    combat::respawn,
                    rules::choose_places.run_if(rules::decides),
                )
                    .chain(),
            )
                .chain()
                .in_set(Simulation),
        );
}

/// Everything that happens to players in a tick, before the physics step.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Simulation;

/// The number of the tick being simulated. Every machine in a match agrees on it, so
/// anything that has to wait notes the tick it's waiting for instead of counting down.
/// Together with how many there are in a second.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct CurrentTick(pub u32, pub TickRate);

impl CurrentTick {
    /// How many ticks these seconds take.
    pub fn count(self, seconds: f32) -> u32 {
        (f64::from(seconds) * self.1.per_second()).round() as u32
    }

    /// The tick that comes this many seconds later.
    pub fn after(self, seconds: f32) -> u32 {
        self.0.saturating_add(self.count(seconds))
    }

    /// 0 if it's over.
    pub fn seconds_until(self, tick: u32) -> f64 {
        f64::from(tick.saturating_sub(self.0)) / self.1.per_second()
    }

    /// Whether the tick before was part of another [step](TickRate::step).
    pub fn begins_step(self) -> bool {
        self.1.step(self.0) != self.1.step(self.0.wrapping_sub(1))
    }
}
