//! How long bots take to think, in a match of eight of them without a window, the same
//! every time. Says what every tick took, and a fingerprint of every key the bots pressed:
//! when a change keeps the fingerprint, the bots still do exactly what they did.
//!
//! `cargo test --profile profile -p orbifrag-core bots_think_this_fast -- --ignored --nocapture`
//! Optimized like the game, which a plain `cargo test` isn't. `ORBIFRAG_SECONDS` sets how
//! much of the match (90). With `ORBIFRAG_REAL_TIME` set, it waits for each tick like a server,
//! which leaves other threads the time to make plans, but also lets the processor slow down.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::atomic::Ordering::Relaxed,
    time::Instant,
};

use bevy::{prelude::*, time::TimeUpdateStrategy};

use super::{Bot, planner::LOOKED_AHEAD};
use crate::{
    config,
    host::{self, Host, MOST_PLAYERS},
    map::Map,
    rules::{Phase, Practice},
    simulation::TickRate,
    tuning::Tuning,
    windowless,
};

#[test]
#[ignore = "plays a match, to time it"]
fn bots_think_this_fast() {
    let seconds: f64 = std::env::var("ORBIFRAG_SECONDS")
        .ok()
        .and_then(|it| it.parse().ok())
        .unwrap_or(90.0);
    let mut tuning = Tuning::default();
    let problems = config::read(&mut tuning, include_str!("../../../server.toml"));
    assert!(problems.is_empty(), "{problems:?}");
    let rate = TickRate::closest_to(tuning.tick_rate);
    let mut app = App::new();
    app.add_plugins((windowless::plugin, host::plugin, crate::game))
        .insert_resource(tuning)
        .insert_resource(Map::default())
        .insert_resource(TimeUpdateStrategy::ManualDuration(rate.tick_length()));
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    host::open(
        world,
        Host {
            port: None,
            guests: MOST_PLAYERS,
            trouble: default(),
            key: default(),
        },
    );
    let shared = (world.query_filtered::<Entity, With<Phase>>())
        .single(world)
        .unwrap();
    (world.entity_mut(shared))
        .remove::<Practice>()
        .insert(Phase::Waiting);
    app.update();
    let world = app.world_mut();
    for _ in 0..MOST_PLAYERS {
        world.run_system_cached(host::add_bot).unwrap();
    }
    world.flush();
    let mut bots: Vec<Entity> = (world.query_filtered::<Entity, With<Bot>>())
        .iter(world)
        .collect();
    bots.sort();
    for (i, bot) in bots.iter().enumerate() {
        world.entity_mut(*bot).insert(super::mind(7 + i as u64));
    }

    // Milliseconds for each tick, with what it looked ahead in it.
    let mut ticks: Vec<(f32, [u64; 3])> = Vec::new();
    let mut keys = DefaultHasher::new();
    let mut query = app.world_mut().query::<(Entity, &Bot)>();
    let count = (seconds * rate.per_second()) as usize;
    let real_time = std::env::var_os("ORBIFRAG_REAL_TIME").is_some();
    for _ in 0..count {
        let before = LOOKED_AHEAD.each_ref().map(|it| it.load(Relaxed));
        let started = Instant::now();
        app.update();
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        let after = LOOKED_AHEAD.each_ref().map(|it| it.load(Relaxed));
        if real_time {
            std::thread::sleep(rate.tick_length().saturating_sub(started.elapsed()));
        }
        ticks.push((ms, [0, 1, 2].map(|i| after[i] - before[i])));
        let world = app.world_mut();
        let mut pressed: Vec<_> = query.iter(world).collect();
        pressed.sort_by_key(|(entity, _)| *entity);
        for (_, bot) in pressed {
            format!("{:?}", bot.keys.rounded()).hash(&mut keys);
        }
    }

    let total: f32 = ticks.iter().map(|it| it.0).sum();
    let looked: [u64; 3] = [0, 1, 2].map(|i| ticks.iter().map(|it| it.1[i]).sum());
    let mut sorted: Vec<f32> = ticks.iter().map(|it| it.0).collect();
    sorted.sort_by(f32::total_cmp);
    let at = |part: f32| sorted[((sorted.len() - 1) as f32 * part).round() as usize];
    println!(
        "{count} ticks: {:.3} ms on average, typical {:.3}, p99 {:.3}, worst {:.3}",
        total / count as f32,
        at(0.5),
        at(0.99),
        at(1.0),
    );
    println!(
        "Plans {}, plans tried {}, steps looked ahead {}: {:.0} steps a plan, {:.0} ns a step",
        looked[0],
        looked[1],
        looked[2],
        looked[2] as f64 / looked[0].max(1) as f64,
        total as f64 * 1e6 / looked[2].max(1) as f64,
    );
    ticks.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (ms, [plans, tried, steps]) in ticks.iter().take(5) {
        println!("Slow tick: {ms:.2} ms, {plans} plans, {tried} tried, {steps} steps");
    }
    println!("Fingerprint of the keys: {:016x}", keys.finish());
}
