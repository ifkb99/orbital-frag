//! Bots run the time trial, for the times and the ghosts that people race against.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

use bevy::prelude::*;

use super::{
    Bot, Random,
    planner::{self, Planner, Tricks},
    tests::{add_minds, arena},
};
use crate::{
    combat::Dead,
    items::Items,
    map::Map,
    player::{self, Number},
    rules::{Phase, Practice},
    trial::{self, GHOSTS, Run, Trial, course},
    tuning::Tuning,
};

/// A bot that goes to the checkpoints in this order. None if it takes longer than that, in
/// seconds, or gets lost.
fn run_the_course(order: &[usize], seed: u64, longest: f32) -> Option<Run> {
    let mut app = arena(default());
    let map = app.world().resource::<Map>().clone();
    let tuning = app.world().resource::<Tuning>().clone();
    app.insert_resource(Trial::new(&map, &tuning));
    add_minds(&mut app, planner::think.into_configs());
    app.world_mut()
        .spawn((Phase::Endless, Practice, Items::default()));
    let mut planner = Planner::new(seed);
    // A little further in than it has to be, so that it surely touches them.
    planner.there = trial::REACH - 0.4;
    // Nobody shoots at it, so it can spend all the health it has.
    // Half of them only run, jump and use the pak and the grapple, so that some ghosts are for
    // beginners.
    let tricks = seed.is_multiple_of(2);
    planner.tricks = Tricks {
        price: 0.0,
        spare: if tricks { 3.0 } else { f32::INFINITY },
        recoil: tricks,
        drifting: 0.0,
    };
    let bot = (
        Bot::default(),
        planner,
        Number(0),
        player::body(map.start(0)),
    );
    let bot = app.world_mut().spawn(bot).id();
    for _ in 0..(longest * 64.0) as u32 {
        let world = app.world();
        let trial = world.resource::<Trial>();
        let foreseen = world.get::<Planner>(bot).unwrap().foreseen;
        let mut left = (order.iter())
            .filter(|it| !trial.has(**it))
            .map(|it| trial.places()[*it]);
        let mut goal = left.next();
        // What it decides now counts later, when it already has this one.
        if goal.is_some_and(|it| it.distance(foreseen) < trial::REACH - 0.4) {
            goal = left.next().or(goal);
        }
        app.world_mut().get_mut::<Planner>(bot).unwrap().goal = goal;
        app.update();
        let world = app.world();
        if world.get::<Dead>(bot).is_some() {
            return None;
        }
        let trial = world.resource::<Trial>();
        if trial.finished {
            return Some(trial.run.clone());
        }
    }
    None
}

/// All of them on a few threads, in the same order.
fn run_all(tries: &[(Vec<usize>, u64)], longest: f32) -> Vec<Option<Run>> {
    let next = AtomicUsize::new(0);
    let mut runs: Vec<_> = std::thread::scope(|scope| {
        let work = || {
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, Relaxed);
                let Some((order, seed)) = tries.get(i) else {
                    return done;
                };
                done.push((i, run_the_course(order, *seed, longest)));
            }
        };
        let workers: Vec<_> = (0..16).map(|_| scope.spawn(work)).collect();
        (workers.into_iter())
            .flat_map(|it| it.join().unwrap())
            .collect()
    });
    runs.sort_by_key(|(i, _)| *i);
    runs.into_iter().map(|(_, run)| run).collect()
}

fn shuffled(count: usize, random: &mut Random) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    for i in (1..count).rev() {
        order.swap(i, (random.part() * (i + 1) as f32) as usize);
    }
    order
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("ghosts")
}

/// Tries many orders, then the best ones a few more times. `ORBIFRAG_WRITE_GHOSTS=1` keeps the
/// runs that people race against.
#[test]
#[ignore = "takes a minute, and is only for a new course"]
fn bots_run_the_course() {
    const LONGEST: f32 = 90.0;
    let count = Map::default().checkpoints.len();
    let mut random = Random(11);
    let seconds = |run: &Run| run.time().unwrap() as f32 / 1000.0;
    let first: Vec<_> = (0..160)
        .map(|i| (shuffled(count, &mut random), i))
        .collect();
    let runs = run_all(&first, LONGEST);
    let mut all: Vec<(Vec<usize>, Run)> = (first.iter().zip(runs))
        .filter_map(|((order, _), run)| Some((order.clone(), run?)))
        .collect();
    println!("{} of {} got them all", all.len(), first.len());
    assert!(all.len() * 10 > first.len() * 9, "it's too hard for bots");
    all.sort_by_key(|(_, run)| run.time());
    let again: Vec<_> = (all.iter().take(10))
        .flat_map(|(order, _)| (0..10).map(move |i| (order.clone(), 1000 + 2 * i)))
        .collect();
    let runs = run_all(&again, LONGEST);
    all.extend(
        (again.iter().zip(runs)).filter_map(|((order, _), run)| Some((order.clone(), run?))),
    );
    all.sort_by_key(|(_, run)| run.time());
    for (order, run) in all.iter().take(8) {
        let splits: Vec<f32> = run.splits.iter().map(|it| it.at as f32 / 1000.0).collect();
        println!("{:.2} s: {order:?} {splits:.1?}", seconds(run));
    }
    let times: Vec<f32> = all.iter().map(|(_, run)| seconds(run)).collect();
    let part = |part: f32| times[((times.len() - 1) as f32 * part) as usize];
    println!(
        "best {:.1} s, a tenth under {:.1}, half under {:.1}, all under {:.1}",
        part(0.0),
        part(0.1),
        part(0.5),
        part(1.0)
    );
    // From the best one to one that beginners can beat, in even steps.
    let (best, usual) = (part(0.0), part(0.98));
    for (i, (name, file)) in GHOSTS.iter().enumerate() {
        let wanted = best + (usual - best) * i as f32 / (GHOSTS.len() - 1) as f32;
        let off = |run: &Run| (seconds(run) - wanted).abs();
        let (_, run) = (all.iter())
            .min_by(|a, b| off(&a.1).total_cmp(&off(&b.1)))
            .unwrap();
        let bytes = run.to_bytes();
        println!("{name}: {:.2} s, {} bytes", seconds(run), bytes.len());
        if std::env::var("ORBIFRAG_WRITE_GHOSTS").is_ok() {
            std::fs::create_dir_all(folder()).unwrap();
            std::fs::write(folder().join(file), bytes).unwrap();
        }
    }
}

/// The ones that come with the game fit the map and the settings, and are fair.
#[test]
fn the_ghosts_ran_this_course() {
    let (map, tuning) = (Map::default(), Tuning::default());
    let mut last = 0;
    for (name, file) in GHOSTS {
        let run = Run::from_bytes(&std::fs::read(folder().join(file)).unwrap()).unwrap();
        assert_eq!(
            run.course,
            course(&map, &tuning),
            "{name} ran another course. Let the bots run this one with\n\
             ORBIFRAG_WRITE_GHOSTS=1 cargo test --profile profile -p orbifrag-core \
             bots_run_the_course -- --ignored --nocapture"
        );
        assert_eq!(run.splits.len(), map.checkpoints.len());
        for split in &run.splits {
            let place = map.standing(&map.checkpoints[usize::from(split.checkpoint)]);
            let (there, _) = run.at(split.at as f32 / 1000.0).unwrap();
            // It notes where it is only half as often as the game moves on.
            assert!(
                there.position.distance(place) < trial::REACH + 1.0,
                "{name}"
            );
        }
        assert!(
            run.time().unwrap() > last,
            "{name} isn't slower than the one before"
        );
        last = run.time().unwrap();
    }
}
