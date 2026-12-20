//! The game itself: what happens in a tick, and in which order.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{arena, combat, grapple, movement, pak, rules, tally, tuning, weapons};

/// Simulation ticks per second. The frame rate is independent of this.
pub const TICK_RATE: f64 = 64.0;

pub fn plugin(app: &mut App) {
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
            tally::plugin,
        ))
        // In a fixed order, so that the same inputs always give the same result. The
        // physics step follows in FixedPostUpdate.
        .add_systems(
            FixedUpdate,
            (
                (
                    arena::make_room.run_if(rules::decides),
                    rules::advance.run_if(rules::decides),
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
                (weapons::fire, weapons::fly).chain(),
                (
                    combat::forget_landed_hits.run_if(rules::decides),
                    combat::kill_lost_players.run_if(rules::decides),
                    combat::apply_hits,
                    combat::recover.run_if(rules::decides),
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
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct CurrentTick(pub u32);
