//! Plays without a window and checks that bots know what they're doing.

use avian3d::prelude::*;
use bevy::{
    ecs::{schedule::ScheduleConfigs, system::ScheduleSystem},
    prelude::*,
    time::TimeUpdateStrategy,
};

use super::{
    AHEAD, Bot, Random,
    foresight::{self, Body, Foresight, Terrain},
    planner::{self, Planner},
};
use crate::{
    combat::{Dead, Health, Hurt},
    controls::PlayerInput,
    grapple::Grapple,
    items::{Item, Items},
    map::Map,
    player::{self, Number, RADIUS},
    rules::{Phase, Practice},
    simulation::{CurrentTick, TickRate},
    simulation_tests::windowless_at,
    tuning::Tuning,
    weapons::{Gun, InFlight, Weapon},
    windowless,
};

/// The map that people play on, because that's where bots have to find their way.
fn the_map() -> Map {
    Map::read(include_str!("../../../map.toml")).unwrap()
}

pub(super) fn arena(rate: TickRate) -> App {
    let mut app = windowless_at(rate);
    app.insert_resource(the_map())
        .init_resource::<Terrain>()
        .add_systems(FixedFirst, foresight::survey);
    app.update();
    app.update();
    app
}

fn body_of(app: &App, player: Entity) -> Body {
    let player = app.world().entity(player);
    Body::new(
        player.get::<Position>().unwrap().0,
        player.get::<LinearVelocity>().unwrap().0,
        *player.get().unwrap(),
        *player.get().unwrap(),
    )
}

/// Random keys for two seconds at a time, from many places. What was foreseen has to be what
/// happens.
#[test]
fn bots_foresee_what_the_game_does() {
    for rate in [64.0, 128.0].map(TickRate::closest_to) {
        let mut app = arena(rate);
        let start = the_map().start(0);
        let player = app.world_mut().spawn(player::body(start)).id();
        app.update();
        let mut random = Random(7);
        let mut off = Vec::new();
        for round in 0..60 {
            app.world_mut().get_mut::<Position>(player).unwrap().0 = the_map().start(round);
            app.world_mut().get_mut::<LinearVelocity>(player).unwrap().0 = Vec3::ZERO;
            app.update();
            let mut foreseen = body_of(&app, player);
            let terrain = app.world().resource::<Terrain>().clone();
            let tuning = app.world().resource::<Tuning>().clone();
            let foresight = Foresight {
                terrain: &terrain,
                tuning: &tuning,
            };
            let mut keys = PlayerInput::default();
            let mut simple = true;
            for tick in 0..(rate.per_second() as u32 * 2) {
                if tick % 32 == 0 {
                    let towards = random.direction();
                    keys = PlayerInput {
                        look: Transform::default().looking_to(towards, Vec3::Y).rotation,
                        movement: Vec2::new(0.0, 1.0),
                        jump: random.chance(0.4),
                        pak: random.chance(0.4),
                        grapple: random.chance(0.3),
                        boots: random.chance(0.6),
                        ..default()
                    };
                }
                app.world_mut().entity_mut(player).insert(keys.clone());
                app.update();
                let now = *app.world().resource::<CurrentTick>();
                foresight.step(&mut foreseen, &keys, now);
                let hooked = app.world().get::<Grapple>(player).unwrap().hook.is_some();
                simple &= !hooked && terrain.is_free(foreseen.position, RADIUS + 0.2);
            }
            let real = body_of(&app, player);
            off.push((real.position.distance(foreseen.position), simple));
        }
        off.sort_by(|a, b| a.0.total_cmp(&b.0));
        println!("m off after 2 s at {rate:?}, and whether nothing was in the way: {off:.2?}");
        assert!(off[off.len() * 8 / 10].0 < 1.0);
        // Ropes and corners can make a small difference large. The rest comes from landings,
        // which the physics engine works out a little differently.
        let simple: Vec<_> = off.iter().filter(|it| it.1).collect();
        // About one in 50 goes further wrong, whatever the pak can do.
        let wrong = simple.iter().filter(|it| it.0 >= 2.0).count();
        assert!(simple.len() > 15 && wrong * 10 <= simple.len());
        assert!(simple[simple.len() * 8 / 10].0 < 1.0);
    }
}

/// Rocket jumps from many places, straight up and flatter. Bots have to know beforehand where
/// they take them, and what they cost.
#[test]
fn bots_foresee_rocket_jumps() {
    for rate in [64.0, 128.0].map(TickRate::closest_to) {
        let mut app = arena(rate);
        let player = app.world_mut().spawn(player::body(Vec3::ZERO)).id();
        app.update();
        let (mut off, mut highest) = (Vec::new(), 0.0_f32);
        for round in 0..24 {
            let start = the_map().start(round);
            let full = (Health(100.0), Gun::default(), LinearVelocity::ZERO);
            (app.world_mut().entity_mut(player)).insert((Position(start), full));
            // Every fifth time only the recoil of the shotgun.
            let weapon = match round % 5 {
                4 => Weapon::Shotgun,
                _ => Weapon::RocketLauncher,
            };
            app.world_mut().entity_mut(player).insert(PlayerInput {
                weapon,
                ..default()
            });
            for _ in 0..rate.per_second() as u32 / 4 {
                app.update();
            }
            let mut foreseen = body_of(&app, player);
            let terrain = app.world().resource::<Terrain>().clone();
            let tuning = app.world().resource::<Tuning>().clone();
            let foresight = Foresight {
                terrain: &terrain,
                tuning: &tuning,
            };
            let up = terrain.attraction(start).unwrap().up;
            let lean = (round % 4) as f32 * 0.3;
            let down = -up * lean.cos() + up.any_orthonormal_vector() * lean.sin();
            for tick in 0..rate.per_second() as u32 {
                let keys = PlayerInput {
                    look: Transform::default()
                        .looking_to(down, down.any_orthonormal_vector())
                        .rotation,
                    jump: tick < 8,
                    fire: tick < 8,
                    boots: tick < 8,
                    weapon,
                    ..default()
                };
                app.world_mut().entity_mut(player).insert(keys.clone());
                app.update();
                let now = *app.world().resource::<CurrentTick>();
                foresight.step(&mut foreseen, &keys, now);
            }
            let real = body_of(&app, player);
            let hurt = 100.0 - app.world().get::<Health>(player).unwrap().0;
            assert!(
                (hurt - foreseen.hurt).abs() < 3.0,
                "{hurt}, not {}",
                foreseen.hurt
            );
            off.push(real.position.distance(foreseen.position));
            highest = highest.max(real.position.distance(start));
        }
        off.sort_by(f32::total_cmp);
        println!("m off 1 s after a rocket jump at {rate:?}: {off:.2?}, {highest:.0} m at most");
        assert!(off[off.len() * 8 / 10] < 1.0 && highest > 12.0);
    }
}

/// How a bot did on the way from one place to another.
#[derive(Debug, Clone, Copy)]
struct Trip {
    from: usize,
    to: usize,
    /// None if it never got there.
    seconds: Option<f32>,
    lost: bool,
    /// The longest time it went without getting anywhere else.
    stuck: f32,
    /// Microseconds for each thought.
    thinking: f32,
}

#[derive(Resource)]
struct Stopwatch {
    since: std::time::Instant,
    /// Microseconds that each tick of thinking took.
    took: Vec<f32>,
}

pub(super) fn add_minds(app: &mut App, systems: ScheduleConfigs<ScheduleSystem>) {
    app.insert_resource(Stopwatch {
        since: std::time::Instant::now(),
        took: vec![],
    })
    .add_systems(
        FixedPreUpdate,
        (
            |mut watch: ResMut<Stopwatch>| watch.since = std::time::Instant::now(),
            systems,
            |mut watch: ResMut<Stopwatch>| {
                let took = watch.since.elapsed().as_secs_f32() * 1e6;
                watch.took.push(took);
            },
            press_late,
        )
            .chain(),
    );
}

/// What the network does in a real match: keys count a while after they were decided.
fn press_late(mut bots: Query<(&mut Bot, &mut PlayerInput)>, tick: Res<CurrentTick>) {
    for (mut bot, mut pressed) in &mut bots {
        if bot.decided.len() >= tick.count(AHEAD) as usize {
            *pressed = bot.decided[0].clone();
        }
        bot.decide(*tick);
    }
}

fn somewhere_on(map: &Map, terrain: &Terrain, asteroid: usize, random: &mut Random) -> Vec3 {
    loop {
        let spec = &map.asteroids[asteroid];
        let place = spec.position + random.direction() * (spec.radius + RADIUS + 0.05);
        if terrain.is_free(place, RADIUS + 0.3) {
            return place;
        }
    }
}

const MOST_SECONDS: f32 = 30.0;

fn take_trip(
    rate: TickRate,
    tuning: &Tuning,
    watched: Option<Vec3>,
    from: usize,
    to: usize,
    seed: u64,
) -> Trip {
    let mut app = arena(rate);
    app.insert_resource(tuning.clone());
    app.update();
    let mut random = Random(seed * 1000 + from as u64 * 10 + to as u64);
    let terrain = app.world().resource::<Terrain>().clone();
    let start = somewhere_on(&the_map(), &terrain, from, &mut random);
    let goal = somewhere_on(&the_map(), &terrain, to, &mut random);
    let mut planner = Planner::new(random.0);
    planner.goal = Some(goal);
    planner.watched = watched;
    add_minds(&mut app, planner::think.into_configs());
    let bot = (Bot::default(), planner, Number(0), player::body(start));
    let bot = app.world_mut().spawn(bot).id();
    let mut trip = Trip {
        from,
        to,
        seconds: None,
        lost: false,
        stuck: 0.0,
        thinking: 0.0,
    };
    let mut been = Vec::new();
    let mut ticks = 0;
    while ticks < (MOST_SECONDS as f64 * rate.per_second()) as u32 {
        app.update();
        ticks += 1;
        let seconds = ticks as f32 / rate.per_second() as f32;
        let world = app.world();
        let position = world.get::<Position>(bot).unwrap().0;
        if world.get::<Dead>(bot).is_some() {
            trip.lost = true;
            break;
        }
        if position.distance(goal) < planner::THERE {
            trip.seconds = Some(seconds);
            break;
        }
        // It's stuck for as long as it's been within 3 m of where it is.
        been.push(position);
        let there = been
            .iter()
            .rev()
            .take_while(|it| it.distance(position) < 3.0);
        trip.stuck = trip
            .stuck
            .max(there.count() as f32 / rate.per_second() as f32);
    }
    let thoughts = ticks as f32 / rate.per_second() as f32 * 8.0;
    trip.thinking = app.world().resource::<Stopwatch>().took.iter().sum::<f32>() / thoughts;
    trip
}

/// From every asteroid to every other, and to other places on the same one.
fn travel(
    rate: TickRate,
    tuning: &Tuning,
    watched: Option<Vec3>,
    seeds: std::ops::Range<u64>,
) -> Vec<Trip> {
    let count = the_map().asteroids.len();
    let trips: Vec<_> = seeds
        .flat_map(|seed| {
            (0..count).flat_map(move |from| (0..count).map(move |to| (from, to, seed)))
        })
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let work = || {
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((from, to, seed)) = trips.get(i) else {
                    return done;
                };
                done.push(take_trip(rate, tuning, watched, *from, *to, *seed));
            }
        };
        let workers: Vec<_> = (0..8).map(|_| scope.spawn(work)).collect();
        (workers.into_iter())
            .flat_map(|it| it.join().unwrap())
            .collect()
    })
}

fn report(trips: &[Trip]) -> (f32, usize, usize) {
    let count = the_map().asteroids.len();
    let names: Vec<_> = the_map()
        .asteroids
        .iter()
        .map(|it| it.name.clone())
        .collect();
    for (from, name) in names.iter().enumerate() {
        let row = (0..count).map(|to| {
            let these = trips.iter().filter(|it| (it.from, it.to) == (from, to));
            let all = these.clone().count();
            let times: Vec<_> = these.filter_map(|it| it.seconds).collect();
            let average = times.iter().sum::<f32>() / times.len().max(1) as f32;
            format!("{average:5.1} s {:2}/{all:<2}", times.len())
        });
        println!("{:>16}  {}", name, row.collect::<Vec<_>>().join("  "));
    }
    let arrived = trips.iter().filter(|it| it.seconds.is_some()).count();
    let lost = trips.iter().filter(|it| it.lost).count();
    let stuck = trips.iter().filter(|it| it.stuck > 4.0).count();
    let mut times: Vec<_> = trips.iter().filter_map(|it| it.seconds).collect();
    times.sort_by(f32::total_cmp);
    let thinking = trips.iter().map(|it| it.thinking).sum::<f32>() / trips.len() as f32;
    println!(
        "{arrived} of {} got there, {lost} lost, {stuck} stuck, {:.1} s typically, {:.1} s for \
         the slowest tenth, {thinking:.0} µs for each thought",
        trips.len(),
        times[times.len() / 2],
        times[times.len() * 9 / 10],
    );
    for trip in trips
        .iter()
        .filter(|it| it.seconds.is_none() || it.stuck > 4.0)
    {
        println!("{trip:?}");
    }
    (arrived as f32 / trips.len() as f32, lost, stuck)
}

#[test]
fn bots_get_everywhere() {
    let (arrived, lost, stuck) = report(&travel(default(), &default(), None, 0..2));
    assert!(arrived > 0.95 && lost == 0 && stuck == 0);
}

/// From place to place without a rest, with whatever is left in the pak.
/// From asteroid to asteroid with full health. Rocket jumps and the recoil of the shotgun have
/// to get them there sooner, and leave them the health they want to keep.
#[test]
fn bots_shoot_to_get_somewhere_when_it_is_worth_it() {
    let go = |seed: u64, spare: f32, recoil: f32| {
        let mut app = arena(default());
        app.world_mut().resource_mut::<Tuning>().shotgun_recoil = recoil;
        let mut random = Random(seed);
        let terrain = app.world().resource::<Terrain>().clone();
        let (from, to) = (
            seed as usize % 5,
            (seed as usize + 1 + seed as usize / 5) % 5,
        );
        let start = somewhere_on(&the_map(), &terrain, from, &mut random);
        let mut planner = Planner::new(seed);
        planner.goal = Some(somewhere_on(&the_map(), &terrain, to, &mut random));
        planner.tricks.spare = spare;
        planner.weapon = Weapon::Revolver;
        add_minds(&mut app, planner::think.into_configs());
        let bot = (Bot::default(), planner, Number(0), player::body(start));
        let bot = app.world_mut().spawn(bot).id();
        let (mut ticks, mut shots, mut last) = (0, [0; 4], 0);
        while !app.world().get::<Planner>(bot).unwrap().arrived() || ticks < 10 {
            app.update();
            ticks += 1;
            assert!(ticks < 64 * 30, "never got there");
            for volley in &app.world().get::<InFlight>(bot).unwrap().0 {
                shots[volley.weapon as usize] += u32::from(volley.fired_at > last);
                last = last.max(volley.fired_at);
            }
        }
        let health = app.world().get::<Health>(bot).unwrap().0;
        (ticks as f32 / 64.0, shots, health)
    };
    let usual = Tuning::default().shotgun_recoil;
    let ways = [
        ("both", 45.0, usual),
        ("rockets", 45.0, 0.0),
        ("recoil", f32::INFINITY, usual),
        ("neither", f32::INFINITY, 0.0),
    ];
    let went = ways.map(|(name, spare, recoil)| {
        let (mut all, mut rockets, mut shells) = (0.0, 0, 0);
        for seed in 0..20 {
            let (seconds, shots, health) = go(seed, spare, recoil);
            assert!(health > 40.0, "{health} left after {shots:?}");
            all += seconds;
            rockets += shots[Weapon::RocketLauncher as usize];
            shells += shots[Weapon::Shotgun as usize];
        }
        println!("With {name}: {all:.0} s for all trips, {rockets} rockets, {shells} shells");
        (all, rockets, shells)
    });
    let [both, rockets, recoil, neither] = went;
    assert!(both.0 < neither.0 && rockets.0 < neither.0 && recoil.0 < neither.0);
    assert!(rockets.1 >= 5 && recoil.2 >= 5);
    assert_eq!((rockets.2, recoil.1, neither.1 + neither.2), (0, 0, 0));
}

#[test]
fn bots_keep_going() {
    const MINUTES: f32 = 1.0;
    let trip = |seed: u64| {
        let mut app = arena(default());
        add_minds(&mut app, super::think());
        let start = the_map().start(seed as usize);
        let bot = (super::mind(seed), Number(0), player::body(start));
        let bot = app.world_mut().spawn(bot).id();
        let mut goals = 0;
        let mut last_goal = None;
        let mut been: Vec<Vec3> = Vec::new();
        let mut stuck = 0;
        for _ in 0..(MINUTES * 60.0 * 64.0) as u32 {
            app.update();
            assert!(app.world().get::<Dead>(bot).is_none(), "{seed} got lost");
            let goal = app.world().get::<Planner>(bot).unwrap().goal;
            goals += u32::from(goal != last_goal);
            last_goal = goal;
            let position = app.world().get::<Position>(bot).unwrap().0;
            been.push(position);
            let there = been
                .iter()
                .rev()
                .take_while(|it| it.distance(position) < 3.0);
            stuck = stuck.max(there.count());
        }
        let mut took = app.world().resource::<Stopwatch>().took.clone();
        took.sort_by(f32::total_cmp);
        (
            goals - 1,
            stuck as f32 / 64.0,
            took[took.len() - 1],
            took[took.len() * 99 / 100],
        )
    };
    let results: Vec<_> = std::thread::scope(|scope| {
        let trips: Vec<_> = (0..8).map(|seed| scope.spawn(move || trip(seed))).collect();
        trips.into_iter().map(|it| it.join().unwrap()).collect()
    });
    println!(
        "goals, seconds in one place, µs for the slowest tick and the slowest 1%: {results:.1?}"
    );
    assert!(
        results
            .iter()
            .all(|(goals, stuck, ..)| *goals >= 5 && *stuck < 4.0)
    );
}

/// Wherever they are, hurt bots find a health pack and really touch it.
#[test]
fn hurt_bots_get_health_packs() {
    bots_get(Item::Health);
}

#[test]
fn bots_get_armor() {
    bots_get(Item::Armor);
}

#[test]
fn bots_get_upgrades() {
    bots_get(Item::Charge);
    bots_get(Item::Refill);
}

fn bots_get(item: Item) {
    let trip = |seed: u64| {
        let mut app = arena(default());
        add_minds(&mut app, super::think());
        app.world_mut()
            .spawn((Phase::Endless, Practice, Items::default()));
        // With only one of them, each gets its turn.
        let places = the_map().places(item).to_vec();
        let only = vec![places[seed as usize % places.len()].clone()];
        let mut map = app.world_mut().resource_mut::<Map>();
        (map.health, map.armor) = default();
        (map.pak_charge, map.pak_refill) = default();
        match item {
            Item::Health => map.health = only,
            Item::Armor => map.armor = only,
            Item::Charge => map.pak_charge = only,
            Item::Refill => map.pak_refill = only,
        }
        let mut random = Random(seed);
        let terrain = app.world().resource::<Terrain>().clone();
        let asteroid = (random.part() * the_map().asteroids.len() as f32) as usize;
        let start = somewhere_on(&the_map(), &terrain, asteroid, &mut random);
        let bot = (super::mind(seed), Number(0), player::body(start));
        app.world_mut().spawn(bot).insert(Health(30.0));
        let ticks = (0..64 * 30).find(|_| {
            app.update();
            let world = app.world_mut();
            let items = world.query::<&Items>().single(world).unwrap();
            items.spots(item).iter().any(|it| it.taken > 0)
        });
        ticks.map(|it| it as f32 / 64.0)
    };
    let times: Vec<_> = std::thread::scope(|scope| {
        let trip = &trip;
        let workers = (0..8).map(|worker| {
            scope.spawn(move || {
                let mine = (0..6).map(|i| trip(worker * 6 + i));
                mine.collect::<Vec<_>>()
            })
        });
        let workers: Vec<_> = workers.collect();
        (workers.into_iter())
            .flat_map(|it| it.join().unwrap())
            .collect()
    });
    println!("{item:?}, seconds: {times:.1?}");
    assert!(times.iter().all(Option::is_some));
}

/// A closer look, for when something about planning changes.
#[test]
#[ignore = "takes a while"]
fn bots_get_everywhere_a_thousand_times() {
    let usual = Tuning::default();
    report(&travel(default(), &usual, None, 0..40));
    println!("\nwithout taking their eyes off the middle of the map");
    report(&travel(default(), &usual, Some(the_map().middle), 0..20));
    let others: [(&str, f64, fn(&mut Tuning)); 7] = [
        ("128 ticks", 128.0, |_| ()),
        ("no pak", 64.0, |it| it.pak_charges = 0.0),
        ("weak boots", 64.0, |it| it.gravity = 8.0),
        ("strong boots", 64.0, |it| it.gravity = 50.0),
        ("low jumps", 64.0, |it| it.jump_speed = 4.0),
        ("crowded", 64.0, |it| it.cover = 3.0),
        ("nothing but asteroids", 64.0, |it| it.cover = 0.0),
    ];
    for (what, rate, change) in others {
        let mut tuning = usual.clone();
        change(&mut tuning);
        println!("\n{what}");
        let rate = TickRate::closest_to(rate as f32);
        report(&travel(rate, &tuning, None, 0..6));
    }
}

/// Someone for a bot to shoot at, and what came of it.
struct Duel {
    app: App,
    bot: Entity,
    other: Entity,
}

impl Duel {
    fn new(seed: u64, distance: f32, other: impl Bundle) -> Self {
        let mut app = arena(default());
        add_minds(&mut app, super::think());
        // With health packs, as in a real match.
        app.world_mut()
            .spawn((Phase::Endless, Practice, Items::default()));
        app.insert_resource(Damage::default()).add_systems(
            FixedLast,
            |mut hurt: MessageReader<Hurt>, mut sum: ResMut<Damage>| {
                for hurt in hurt.read() {
                    if let Some(weapon) = hurt.weapon {
                        *sum.0.entry((hurt.victim, weapon)).or_default() += hurt.damage;
                    }
                }
            },
        );
        let terrain = app.world().resource::<Terrain>().clone();
        let mut random = Random(seed);
        // Where they can see each other.
        let (here, there) = loop {
            let here = somewhere_on(&the_map(), &terrain, 0, &mut random);
            let there = terrain.ground_near(here + random.direction() * distance);
            let away = here.distance(there);
            let up = terrain.attraction(there).unwrap().up;
            if (away - distance).abs() < distance * 0.2
                && terrain.is_free(there, RADIUS + 0.2)
                && terrain.sees(here + up, there + up)
            {
                break (here, there);
            }
        };
        let bot = (super::mind(seed), Number(0), player::body(here));
        let bot = app.world_mut().spawn(bot).id();
        let other = (player::body(there), Number(1), other);
        let other = app.world_mut().spawn(other).id();
        Self { app, bot, other }
    }
}

#[derive(Resource, Default)]
struct Damage(bevy::platform::collections::HashMap<(Entity, Weapon), f32>);

/// How a fight went for the first bot, up to the first kill.
#[derive(Debug, Default, Clone, Copy)]
struct Outcome {
    seconds: f32,
    won: bool,
    /// Seconds that the other one was in view, and how many of these it held the trigger.
    visible: f32,
    firing: f32,
    /// For each weapon.
    /// By weapon. The hammer has no shots.
    shots: [f32; Weapon::ALL.len()],
    damage: [f32; Weapon::ALL.len()],
    switches: f32,
}

fn duel(seed: u64, distance: f32, how: fn(&mut Duel, u32)) -> Outcome {
    let mut duel = Duel::new(seed, distance, ());
    let mut went = Outcome::default();
    let mut last_shot = 0;
    let mut held = None;
    for tick in 0..64 * 60 {
        how(&mut duel, tick);
        duel.app.update();
        went.seconds = tick as f32 / 64.0;
        let world = duel.app.world();
        let keys = world.get::<PlayerInput>(duel.bot).unwrap();
        let senses = world.get::<super::senses::Senses>(duel.bot).unwrap();
        if senses.others.iter().any(|it| it.in_view > 0.0) {
            went.visible += 1.0 / 64.0;
            went.firing += if keys.fire { 1.0 / 64.0 } else { 0.0 };
        }
        went.switches += f32::from(held.is_some_and(|it| it != keys.weapon));
        held = Some(keys.weapon);
        for volley in &world.get::<InFlight>(duel.bot).unwrap().0 {
            if volley.fired_at > last_shot {
                last_shot = volley.fired_at;
                went.shots[volley.weapon as usize] += 1.0;
            }
        }
        for weapon in Weapon::ALL {
            let all = &world.resource::<Damage>().0;
            let damage = all.get(&(duel.other, weapon)).copied();
            went.damage[weapon as usize] = damage.unwrap_or_default();
        }
        let dead = |it| world.get::<Dead>(it).is_some();
        if dead(duel.other) || dead(duel.bot) {
            went.won = dead(duel.other);
            break;
        }
    }
    went
}

#[test]
#[ignore = "for tuning"]
fn how_good_bots_are() {
    let ways: [(&str, fn(&mut Duel, u32)); 4] = [
        ("stands still", |_, _| ()),
        ("runs in circles", |duel, _| {
            let mut other = duel.app.world_mut().entity_mut(duel.other);
            other.get_mut::<PlayerInput>().unwrap().movement = Vec2::new(0.0, 1.0);
        }),
        ("strafes and jumps", |duel, tick| {
            let mut other = duel.app.world_mut().entity_mut(duel.other);
            let mut keys = other.get_mut::<PlayerInput>().unwrap();
            keys.movement.x = if tick / 45 % 2 == 0 { 1.0 } else { -1.0 };
            keys.jump = true;
        }),
        ("is a bot too", |duel, tick| {
            if tick == 0 {
                let other = duel.other;
                duel.app
                    .world_mut()
                    .entity_mut(other)
                    .insert(super::mind(999));
            }
        }),
    ];
    for distance in [12.0, 30.0, 60.0] {
        for (what, how) in ways {
            let duels: Vec<_> = std::thread::scope(|scope| {
                let duels: Vec<_> = (0..16)
                    .map(|seed| scope.spawn(move || duel(seed, distance, how)))
                    .collect();
                duels.into_iter().map(|it| it.join().unwrap()).collect()
            });
            let mut times: Vec<_> = duels.iter().map(|it| it.seconds).collect();
            times.sort_by(f32::total_cmp);
            let sum = |of: &dyn Fn(&Outcome) -> f32| duels.iter().map(of).sum::<f32>();
            let tuning = Tuning::default();
            // The most that each shot can do.
            let most = [
                tuning.rocket_damage,
                tuning.shotgun_damage * 12.0,
                tuning.revolver_damage,
            ];
            let weapons = [0, 1, 2].map(|i| {
                let shots = sum(&|it| it.shots[i]);
                let hits = sum(&|it| it.damage[i]) / most[i] / shots.max(1.0);
                format!("{shots:.0} {:.0}%", hits * 100.0)
            });
            println!(
                "{distance} m, {what:>17}: {:4.1} s ({:4.1} to {:4.1}), won {:2}/16, sees {:3.0}%, fires \
                 {:3.0}% of that, switches every {:4.1} s, rockets {}, shotgun {}, revolver {}, hammer {:.0} damage",
                times[8],
                times[1],
                times[14],
                duels.iter().filter(|it| it.won).count(),
                sum(&|it| it.visible) / sum(&|it| it.seconds) * 100.0,
                sum(&|it| it.firing) / sum(&|it| it.visible) * 100.0,
                sum(&|it| it.seconds) / sum(&|it| it.switches).max(1.0),
                weapons[0],
                weapons[1],
                weapons[2],
                sum(&|it| it.damage[Weapon::Hammer as usize]),
            );
        }
    }
}

/// Three bots at once, as on a full server.
#[test]
#[ignore = "for tuning"]
fn how_long_bots_think() {
    let mut duel = Duel::new(3, 30.0, super::mind(1));
    for number in 2..4 {
        let place = the_map().start(number);
        let bot = (
            super::mind(number as u64),
            Number(number),
            player::body(place),
        );
        duel.app.world_mut().spawn(bot);
    }
    for _ in 0..64 * 60 {
        duel.app.update();
    }
    let mut took = duel.app.world().resource::<Stopwatch>().took.clone();
    let slow: Vec<_> = took
        .iter()
        .enumerate()
        .filter(|it| *it.1 > 3000.0)
        .take(12)
        .collect();
    println!("slow ones: {slow:.0?}");
    let all: f32 = took.iter().sum();
    took.sort_by(f32::total_cmp);
    let at = |part: f32| took[((took.len() - 1) as f32 * part) as usize];
    println!(
        "four bots: {:.1}% of the time, ticks take {:.0} µs typically, {:.0} in the worst 1%, {:.0} at worst",
        all / 60e6 * 100.0,
        at(0.5),
        at(0.99),
        at(1.0)
    );
}

/// Four bots play the first minute of a match on each map that people can vote for. They find
/// each other, and nobody gets lost in space.
#[test]
fn bots_play_on_every_map() {
    let play = |listed: crate::maps::Listed| {
        let mut app = App::new();
        app.add_plugins((windowless::plugin, crate::host::plugin, crate::game))
            .insert_resource(listed.map)
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                TickRate::default().tick_length(),
            ));
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        crate::host::open(
            world,
            crate::host::Host {
                port: None,
                guests: 0,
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
        for _ in 0..4 {
            (app.world_mut())
                .run_system_cached(crate::host::add_bot)
                .unwrap();
        }
        for _ in 0..64 * 65 {
            app.update();
        }
        let world = app.world_mut();
        let mut scores = world.query::<&crate::rules::Score>();
        let scores: Vec<_> = scores.iter(world).copied().collect();
        let kills: u32 = scores.iter().map(|it| it.kills).sum();
        let lost: u32 = (scores.iter())
            .map(|it| Tuning::default().lives as u32 - it.lives)
            .sum();
        (listed.label.title, kills, lost)
    };
    let results: Vec<_> = std::thread::scope(|scope| {
        let games: Vec<_> = (crate::maps::built_in().into_iter())
            .map(|it| {
                (std::thread::Builder::new().stack_size(64 << 20))
                    .spawn_scoped(scope, move || play(it))
                    .unwrap()
            })
            .collect();
        games.into_iter().map(|it| it.join().unwrap()).collect()
    });
    println!("map, kills, lives lost: {results:?}");
    for (map, kills, lost) in results {
        assert!(kills >= 2, "{map}: only {kills} kills in a minute");
        assert!(
            lost <= kills + 1,
            "{map}: {lost} lives lost for {kills} kills"
        );
    }
}
