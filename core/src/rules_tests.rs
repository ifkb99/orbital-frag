//! Plays matches without a window, with made-up hits instead of weapons.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    combat::{Armor, Dead, FULL_HEALTH, Health, Hit, Hits, Hurt},
    controls::PlayerInput,
    items::{Item, Items},
    map::{Map, Place},
    pak::Pak,
    player::{self, Number},
    rules::{NO_END, Phase, Practice, Restart, Score},
    simulation::CurrentTick,
    simulation_tests::{test_map, windowless},
    tally::Tallies,
    tuning::Tuning,
    weapons::Weapon,
};

struct Match {
    app: App,
    players: Vec<Entity>,
}

impl Match {
    fn new(players: usize, tune: impl FnOnce(&mut Tuning)) -> Self {
        let mut app = windowless();
        let mut tuning = Tuning {
            lives: 2.0,
            match_minutes: 0.1,
            countdown: 1.0,
            results_delay: 2.0,
            respawn_delay: 0.2,
            ..default()
        };
        tune(&mut tuning);
        app.insert_resource(tuning);
        app.world_mut().spawn((Phase::Waiting, Items::default()));
        let mut game = Self {
            app,
            players: vec![],
        };
        for number in 0..players {
            game.add_player(number);
        }
        game
    }

    fn add_player(&mut self, number: usize) {
        let player = self.app.world_mut().spawn((
            Name::new(format!("Player {}", number + 1)),
            Number(number),
            player::body(test_map().start(number)),
        ));
        self.players.push(player.id());
    }

    /// One whose match has just begun.
    fn begun(players: usize, tune: impl FnOnce(&mut Tuning)) -> Self {
        let mut game = Self::new(players, tune);
        game.run(1.1);
        assert!(matches!(game.phase(), Phase::Playing { .. }));
        game
    }

    fn run(&mut self, seconds: f32) {
        let ticks = self.app.world().resource::<CurrentTick>().count(seconds);
        for _ in 0..ticks {
            self.app.update();
        }
    }

    fn phase(&mut self) -> Phase {
        let world = self.app.world_mut();
        *world.query::<&Phase>().single(world).unwrap()
    }

    fn get<C: Component + Clone>(&self, player: usize) -> Option<C> {
        self.app.world().get(self.players[player]).cloned()
    }

    fn score(&self, player: usize) -> (u32, u32) {
        let score: Score = self.get(player).unwrap();
        (score.lives, score.kills)
    }

    fn hit(&mut self, attacker: usize, victim: usize, damage: f32, push: Vec3) {
        let (attacker, victim) = (Some(self.players[attacker]), self.players[victim]);
        self.app.world_mut().resource_mut::<Hits>().0.push(Hit {
            victim,
            attacker,
            weapon: Some(Weapon::Shotgun),
            damage,
            push,
        });
        self.app.update();
    }

    fn kill(&mut self, attacker: usize, victim: usize) {
        self.hit(attacker, victim, 1000.0, Vec3::ZERO);
    }

    fn lose_in_space(&mut self, player: usize) {
        let far = Position(Vec3::Y * 5000.0);
        self.app
            .world_mut()
            .entity_mut(self.players[player])
            .insert(far);
        self.app.update();
    }

    fn place(&self, player: usize) -> Vec3 {
        self.get::<Position>(player).unwrap().0
    }
}

/// Puts a health pack right where this player stands, or far away from everyone.
fn place_pack(game: &mut Match, at: usize) {
    let start = test_map().starts[at].clone();
    game.app.world_mut().resource_mut::<Map>().health = vec![start];
}

fn pack_is_there(game: &mut Match) -> bool {
    let world = game.app.world_mut();
    let tick = *world.resource::<CurrentTick>();
    let packs = world.query::<&Items>().single(world).unwrap();
    packs.is_there(Item::Health, 0, tick)
}

#[test]
fn health_packs_heal_whoever_is_hurt_and_come_back() {
    let mut game = Match::new(2, |tuning| {
        (tuning.lives, tuning.health_pack_delay) = (0.0, 1.0);
    });
    let health = |game: &Match, player| game.get::<Health>(player).unwrap().0;
    place_pack(&mut game, 0);
    game.run(0.5);
    assert!(pack_is_there(&mut game), "nobody needs it");

    game.hit(1, 0, 70.0, Vec3::ZERO);
    assert_eq!(health(&game, 0), 80.0, "in the same tick");
    game.hit(1, 0, 70.0, Vec3::ZERO);
    game.run(0.8);
    assert!(!pack_is_there(&mut game));
    assert_eq!(health(&game, 0), 10.0, "it's gone for now");
    game.run(0.4);
    assert_eq!(health(&game, 0), 60.0, "and back again");

    // Never more than full.
    game.hit(1, 0, 10.0, Vec3::ZERO);
    game.hit(1, 1, 5.0, Vec3::ZERO);
    place_pack(&mut game, 1);
    game.run(1.2);
    assert_eq!((health(&game, 0), health(&game, 1)), (50.0, FULL_HEALTH));
}

#[test]
fn the_dead_leave_health_packs_alone() {
    let mut game = Match::new(2, |tuning| {
        (tuning.lives, tuning.respawn_delay) = (0.0, 5.0);
    });
    place_pack(&mut game, 0);
    game.kill(1, 0);
    game.run(0.5);
    assert!(pack_is_there(&mut game));
}

#[test]
fn all_health_packs_are_there_when_a_match_begins() {
    let mut game = Match::new(2, |tuning| tuning.health_pack_delay = 100.0);
    place_pack(&mut game, 0);
    game.hit(1, 0, 10.0, Vec3::ZERO);
    game.run(0.5);
    assert!(!pack_is_there(&mut game));
    game.run(0.6);
    assert!(matches!(game.phase(), Phase::Playing { .. }));
    assert!(pack_is_there(&mut game));
}

#[test]
fn health_packs_can_be_turned_off_or_added_during_a_match() {
    let mut game = Match::new(2, |tuning| {
        (tuning.lives, tuning.health_pack) = (0.0, 0.0);
    });
    place_pack(&mut game, 0);
    game.hit(1, 0, 70.0, Vec3::ZERO);
    game.run(0.2);
    assert_eq!(game.get(0), Some(Health(30.0)));
    let world = game.app.world_mut();
    world.resource_mut::<Tuning>().health_pack = 20.0;
    let more = Place {
        on: "Small asteroid".into(),
        at: [0.0, 0.0],
        height: 0.0,
    };
    world.resource_mut::<Map>().health.push(more);
    game.run(0.2);
    assert_eq!(game.get(0), Some(Health(50.0)));
}

/// Puts an item right where this player stands.
fn place_item(game: &mut Match, item: Item, at: usize) {
    let place = vec![test_map().starts[at].clone()];
    let mut map = game.app.world_mut().resource_mut::<Map>();
    match item {
        Item::Health => map.health = place,
        Item::Armor => map.armor = place,
        Item::Charge => map.pak_charge = place,
        Item::Refill => map.pak_refill = place,
    }
}

fn taken(game: &mut Match, item: Item) -> u32 {
    let world = game.app.world_mut();
    let items = world.query::<&Items>().single(world).unwrap();
    items.spots(item)[0].taken
}

#[test]
fn armor_takes_damage_in_place_of_health() {
    let mut game = Match::new(2, |tuning| {
        (tuning.lives, tuning.armor_pack_delay) = (0.0, 1.0);
        tuning.respawn_delay = 0.2;
    });
    let state = |game: &Match| {
        let armor: Armor = game.get(0).unwrap();
        (armor.0, game.get::<Health>(0).unwrap().0)
    };
    place_item(&mut game, Item::Armor, 0);
    game.run(0.5);
    assert_eq!(state(&game), (25.0, FULL_HEALTH), "also without being hurt");
    game.run(1.0);
    assert_eq!(state(&game), (50.0, FULL_HEALTH));
    game.run(3.0);
    assert_eq!(state(&game), (50.0, FULL_HEALTH), "never more");
    assert_eq!(taken(&mut game, Item::Armor), 2, "nor taken without need");

    game.app.world_mut().resource_mut::<Map>().armor.clear();
    game.hit(1, 0, 30.0, Vec3::ZERO);
    assert_eq!(state(&game), (20.0, FULL_HEALTH));
    game.hit(1, 0, 30.0, Vec3::ZERO);
    assert_eq!(state(&game), (0.0, 90.0));

    // It's gone after dying, and doesn't help in space.
    let give = |game: &mut Match| {
        let player = game.players[0];
        *game.app.world_mut().get_mut::<Armor>(player).unwrap() = Armor(50.0);
    };
    give(&mut game);
    game.lose_in_space(0);
    assert!(game.get::<Dead>(0).is_some());
    game.run(0.4);
    assert_eq!(state(&game), (0.0, FULL_HEALTH));
    give(&mut game);
    game.kill(1, 0);
    game.run(0.4);
    assert_eq!(state(&game), (0.0, FULL_HEALTH));
}

/// Two seconds into the match, and every second after that.
fn with_upgrades(tuning: &mut Tuning) {
    (tuning.pak_item_first, tuning.pak_item_every) = (2.0 / 60.0, 1.0 / 60.0);
    tuning.pak_item_refill = tuning.pak_refill / 2.0;
    tuning.lives = 20.0;
}

#[test]
fn upgrades_come_by_the_clock_and_are_lost_on_death() {
    for item in [Item::Charge, Item::Refill] {
        let mut game = Match::new(2, with_upgrades);
        place_item(&mut game, item, 0);
        // Everyone starts somewhere else in the match.
        let stay = |game: &mut Match, seconds: f32| {
            for _ in 0..(seconds * 64.0) as u32 {
                let player = game.players[0];
                let place = Position(test_map().start(0));
                game.app.world_mut().entity_mut(player).insert(place);
                game.app.update();
            }
        };
        let has = |game: &Match| {
            let pak: Pak = game.get(0).unwrap();
            pak.has_extra() || pak.is_fast()
        };
        stay(&mut game, 0.9);
        assert!(!has(&game), "none while warming up");
        stay(&mut game, 2.0);
        assert!(!has(&game), "{item:?} too early");
        stay(&mut game, 0.4);
        assert!(has(&game), "{item:?} should be there");
        // The next one comes, but it has one already.
        stay(&mut game, 1.2);
        assert_eq!(taken(&mut game, item), 1);
        game.kill(1, 0);
        assert!(game.get::<Dead>(0).is_some());
        game.run(0.4);
        assert!(game.get::<Dead>(0).is_none());
        assert!(!has(&game), "{item:?} stayed after dying");
        // The one that waited goes at once, and the clock decides about the one after it.
        stay(&mut game, 0.1);
        assert_eq!(taken(&mut game, item), 2);
    }
}

#[test]
fn upgrades_can_be_turned_off() {
    let mut game = Match::new(2, |tuning| {
        with_upgrades(tuning);
        (tuning.lives, tuning.pak_item_every) = (0.0, 0.0);
    });
    place_item(&mut game, Item::Charge, 0);
    game.run(1.0);
    assert_eq!(taken(&mut game, Item::Charge), 0);
    // Without an end, they're there from the start.
    let mut tuning = game.app.world_mut().resource_mut::<Tuning>();
    tuning.pak_item_every = 1.0;
    game.run(0.1);
    assert_eq!(taken(&mut game, Item::Charge), 1);
}

#[test]
fn a_match_waits_counts_down_plays_and_starts_again() {
    let mut game = Match::new(1, |_| {});
    game.run(3.0);
    assert_eq!(game.phase(), Phase::Waiting);

    game.add_player(1);
    game.run(0.5);
    assert!(matches!(game.phase(), Phase::Countdown { .. }));
    // Warming up costs nothing.
    game.kill(0, 1);
    assert_eq!((game.score(0), game.score(1)), ((0, 0), (0, 0)));
    game.run(0.6);
    assert!(matches!(game.phase(), Phase::Playing { .. }));
    assert_eq!((game.score(0), game.score(1)), ((2, 0), (2, 0)));
    assert_eq!(game.get(1), Some(Health(FULL_HEALTH)));

    game.kill(0, 1);
    assert_eq!((game.score(0), game.score(1)), ((2, 1), (1, 0)));
    game.run(0.3);
    assert!(game.get::<Dead>(1).is_none(), "should be back");
    game.kill(0, 1);
    game.run(0.3);
    assert!(matches!(game.phase(), Phase::Results { .. }));
    // Out, and nobody can hurt the winner any more.
    assert_eq!(game.get(1), Some(Dead { until_tick: None }));
    game.kill(0, 0);
    assert_eq!((game.score(0), game.score(1)), ((2, 2), (0, 0)));
    assert!(game.get::<Dead>(0).is_none());

    game.run(2.0);
    assert!(matches!(game.phase(), Phase::Countdown { .. }));
    assert!(game.get::<Dead>(1).is_none(), "should be warming up");
    game.run(1.0);
    assert!(matches!(game.phase(), Phase::Playing { .. }));
    assert_eq!((game.score(0), game.score(1)), ((2, 0), (2, 0)));
}

/// How someone stands who began with 20 lives: a kill for each `x`, a death for each `.`.
fn after(what: &str) -> Score {
    let tuning = Tuning::default();
    let mut score = Score::with_lives(20, &tuning);
    for c in what.chars() {
        match c {
            'x' => {
                score.count_kill(&tuning);
            }
            _ => score.count_death(true, &tuning),
        }
    }
    score
}

#[test]
fn kills_streaks_and_lives_make_points() {
    let points = |what: &str| after(what).points;
    assert_eq!(points(""), 1000, "half a kill for each life");
    assert_eq!(points("x"), 1100);
    assert_eq!(points("."), 950);
    assert_eq!(points("xxx"), 1000 + 100 + 125 + 150);
    assert_eq!(points("xx.x"), 950 + 100 + 125 + 100, "a new streak");
    let all: u32 = (0..10).map(|it| 100 + 25 * it).sum();
    assert_eq!(points(&"x".repeat(10)), 1000 + all, "there's no limit");
    assert_eq!((after("xx.x").streak, after("xx.x").kills), (1, 3));
    assert_eq!(
        points(&".".repeat(25)),
        0,
        "there are only 20 lives to lose"
    );
}

/// Someone who hides keeps every life and gets nothing else.
#[test]
fn hiding_loses_to_fighting() {
    let order = [
        &after("xxxxx.....xxxx....."),
        // Three kills in a row, and then not.
        &after("xxx"),
        &after("x.x.x"),
        // Two deaths for each kill make as many points as hiding, but the kills decide.
        &after("x..x..x.."),
        &after(""),
        &after("x....."),
        &after("....."),
    ];
    assert!(order.is_sorted_by_key(|it| crate::rules::rank(it)));
    let points: Vec<u32> = order.iter().map(|it| it.points).collect();
    assert_eq!(points, [1800, 1375, 1200, 1000, 1000, 850, 750]);
}

#[test]
fn a_streak_ends_with_any_death() {
    let streak = |game: &Match, player| game.get::<Score>(player).unwrap().streak;
    let mut game = Match::begun(3, |tuning| tuning.lives = 9.0);
    game.kill(0, 1);
    game.kill(0, 2);
    assert_eq!((streak(&game, 0), streak(&game, 1)), (2, 0));
    let rewards: Vec<_> = (game.app.world_mut())
        .resource_mut::<Messages<Hurt>>()
        .drain()
        .filter_map(|it| it.reward.map(|it| (it.points, it.streak)))
        .collect();
    assert_eq!(rewards, [(100, 1), (125, 2)]);
    game.lose_in_space(0);
    assert_eq!(streak(&game, 0), 0);
    let score: Score = game.get(0).unwrap();
    assert_eq!(
        (score.points, score.kills, score.lives),
        (8 * 50 + 225, 2, 8)
    );
    // Without matches, streaks count too, but there are no lives.
    let mut game = Match::new(2, |tuning| tuning.lives = 0.0);
    game.kill(0, 1);
    game.run(0.3);
    game.kill(0, 1);
    assert_eq!(game.get::<Score>(0).unwrap().points, 225);
    game.run(0.3);
    game.kill(1, 0);
    let score: Score = game.get(0).unwrap();
    assert_eq!((score.points, score.streak), (225, 0));
}

/// An admin can start a new match whenever: scores go, and whoever was out plays again.
#[test]
fn a_restart_ends_the_match_without_results() {
    let mut game = Match::begun(3, |tuning| tuning.lives = 1.0);
    game.kill(0, 1);
    game.run(0.3);
    assert_eq!(game.get(1), Some(Dead { until_tick: None }));
    let world = game.app.world_mut();
    let shared = world
        .query_filtered::<Entity, With<Phase>>()
        .single(world)
        .unwrap();
    world.entity_mut(shared).insert(Restart);
    game.app.update();
    assert_eq!(game.phase(), Phase::Waiting);
    assert_eq!((game.score(0), game.score(1)), ((0, 0), (0, 0)));
    game.run(0.3);
    assert!(game.get::<Dead>(1).is_none(), "should be warming up");
    game.run(1.0);
    assert!(matches!(game.phase(), Phase::Playing { .. }));
    assert_eq!((game.score(0), game.score(1)), ((1, 0), (1, 0)));
}

#[test]
fn a_match_ends_when_time_is_up() {
    let mut game = Match::begun(2, |_| {});
    game.run(5.7);
    assert!(matches!(game.phase(), Phase::Playing { .. }));
    game.run(0.4);
    assert!(matches!(game.phase(), Phase::Results { .. }));

    let mut game = Match::begun(2, |tuning| tuning.match_minutes = 0.0);
    game.run(20.0);
    assert!(matches!(
        game.phase(),
        Phase::Playing {
            ends_at: NO_END,
            ..
        }
    ));
}

#[test]
fn everyone_starts_in_a_place_of_their_own_and_another_one_next_time() {
    let mut game = Match::begun(8, |tuning| {
        (tuning.match_minutes, tuning.results_delay) = (0.02, 0.5)
    });
    let mut before = vec![];
    for _ in 0..2 {
        let places: Vec<_> = (0..8).map(|player| game.place(player)).collect();
        for (i, a) in places.iter().enumerate() {
            for b in &places[..i] {
                assert!(a.distance(*b) > 10.0, "{a} and {b}");
            }
        }
        assert_ne!(places, before);
        before = places;
        game.run(0.5);
        while !matches!(game.phase(), Phase::Playing { .. }) {
            game.app.update();
        }
        game.run(0.1);
    }
}

#[test]
fn you_come_back_far_from_everyone_else() {
    let mut game = Match::begun(3, |tuning| {
        (tuning.lives, tuning.respawn_delay) = (9.0, 1.0)
    });
    for _ in 0..4 {
        let (a, b) = (game.place(0), game.place(1));
        game.kill(0, 2);
        game.run(1.1);
        let here = game.place(2);
        assert!(game.get::<Dead>(2).is_none());
        let room = |place: Vec3| place.distance(a).min(place.distance(b));
        let best = (0..8).map(|n| room(test_map().start(n)));
        let best = best.max_by(f32::total_cmp).unwrap();
        assert!(room(here) > best - 1.0, "{} of {best} m", room(here));
        // Follow them.
        let close = Position(here + (here - test_map().start(0)).normalize() * 8.0);
        let player = game.players[0];
        game.app.world_mut().entity_mut(player).insert(close);
    }
}

#[test]
fn knocking_someone_into_space_is_a_kill_until_they_land() {
    let credited = |wait: f32| {
        let mut game = Match::begun(2, |_| {});
        let up = game.place(1).normalize();
        game.hit(0, 1, 1.0, up * 3.0);
        game.run(wait);
        game.lose_in_space(1);
        let lost: Vec<_> = game
            .app
            .world_mut()
            .resource_mut::<Messages<Hurt>>()
            .drain()
            .filter(|hurt| hurt.killed)
            .map(|hurt| (hurt.attacker, hurt.lost))
            .collect();
        assert_eq!(game.score(1).0, 1, "it always costs a life");
        assert!(lost.iter().all(|(_, lost)| *lost) && lost.len() == 1);
        (game.score(0).1, lost[0].0.is_some())
    };
    assert_eq!(credited(0.2), (1, true), "still in the air");
    assert_eq!(credited(4.0), (0, false), "landed long ago");
}

#[test]
fn blowing_yourself_up_costs_a_life_but_is_no_kill() {
    let mut game = Match::begun(2, |_| {});
    game.kill(0, 0);
    assert_eq!((game.score(0), game.score(1)), ((1, 0), (2, 0)));
}

#[test]
fn coming_and_going_during_a_match() {
    let mut game = Match::begun(3, |tuning| tuning.lives = 3.0);
    game.kill(0, 1);
    // Someone leaves. The others play on.
    let gone = game.players.pop().unwrap();
    game.app.world_mut().despawn(gone);
    game.run(0.5);
    assert!(matches!(game.phase(), Phase::Playing { .. }));
    // The last one left has won.
    let gone = game.players.pop().unwrap();
    game.app.world_mut().despawn(gone);
    game.run(0.1);
    assert!(matches!(game.phase(), Phase::Results { .. }));
    assert_eq!(game.score(0), (3, 1));
    // Nobody to play against.
    game.run(2.1);
    assert_eq!(game.phase(), Phase::Waiting);
    // And nobody at all.
    let mut game = Match::begun(2, |_| {});
    for gone in std::mem::take(&mut game.players) {
        game.app.world_mut().despawn(gone);
    }
    game.run(0.1);
    assert_eq!(game.phase(), Phase::Waiting);
}

#[test]
fn practice_and_servers_without_lives_never_end() {
    let mut game = Match::new(2, |tuning| tuning.lives = 0.0);
    game.run(2.0);
    assert_eq!(game.phase(), Phase::Endless);
    for kills in 1..4 {
        game.kill(0, 1);
        assert_eq!((game.score(0), game.score(1)), ((0, kills), (0, 0)));
        game.run(0.5);
        assert!(game.get::<Dead>(1).is_none());
    }

    let mut game = Match::new(0, |_| {});
    let world = game.app.world_mut();
    let shared = world
        .query_filtered::<Entity, With<Phase>>()
        .single(world)
        .unwrap();
    world.entity_mut(shared).insert(Practice);
    (0..2).for_each(|number| game.add_player(number));
    game.run(2.0);
    assert_eq!(game.phase(), Phase::Endless);
}

#[test]
fn turning_matches_off_lets_everyone_play_again() {
    let mut game = Match::begun(3, |_| {});
    for _ in 0..2 {
        game.kill(0, 1);
        game.run(0.3);
    }
    assert_eq!(game.get(1), Some(Dead { until_tick: None }));
    game.app.world_mut().resource_mut::<Tuning>().lives = 0.0;
    game.run(0.2);
    assert_eq!(game.phase(), Phase::Endless);
    assert!(game.get::<Dead>(1).is_none());
}

#[test]
fn health_comes_back_only_if_the_server_wants_it() {
    let health_after = |recovery: f32, for_kill: f32| {
        let mut game = Match::begun(3, |tuning| {
            (tuning.health_recovery, tuning.health_for_kill) = (recovery, for_kill)
        });
        game.hit(1, 0, 50.0, Vec3::ZERO);
        game.run(2.0);
        let recovered = game.get::<Health>(0).unwrap().0;
        game.kill(0, 1);
        (recovered, game.get::<Health>(0).unwrap().0)
    };
    assert_eq!(health_after(0.0, 0.0), (50.0, 50.0));
    let (recovered, after) = health_after(4.0, 0.0);
    assert!((57.0..=59.0).contains(&recovered) && after < 60.0);
    assert_eq!(health_after(0.0, 30.0), (50.0, 80.0));
    // Never more than full.
    assert_eq!(health_after(40.0, 70.0), (FULL_HEALTH, FULL_HEALTH));
}

#[test]
fn killing_yourself_or_each_other_gives_no_health() {
    let mut game = Match::begun(2, |tuning| {
        (tuning.health_recovery, tuning.health_for_kill) = (20.0, 50.0)
    });
    game.kill(0, 0);
    assert_eq!(game.get(0), Some(Health(0.0)));
    game.run(0.3);
    // Both in the same tick.
    let (a, b) = (game.players[0], game.players[1]);
    for (attacker, victim) in [(a, b), (b, a)] {
        game.app.world_mut().resource_mut::<Hits>().0.push(Hit {
            victim,
            attacker: Some(attacker),
            weapon: Some(Weapon::RocketLauncher),
            damage: 1000.0,
            push: Vec3::ZERO,
        });
    }
    game.app.update();
    for player in 0..2 {
        assert_eq!(game.get(player), Some(Health(0.0)));
        assert!(game.get::<Dead>(player).is_some());
    }
}

#[test]
fn the_host_counts_what_everyone_did_in_a_match() {
    let mut game = Match::new(2, |tuning| (tuning.lives, tuning.pak_charges) = (3.0, 2.0));
    game.run(0.5);
    // The warm-up doesn't count.
    game.hit(0, 1, 10.0, Vec3::ZERO);
    game.run(0.6);
    game.hit(0, 1, 30.0, Vec3::ZERO);
    game.hit(1, 1, 20.0, Vec3::ZERO);
    game.kill(0, 1);
    for pressed in [true, false, true, false] {
        let player = game.players[0];
        let mut input = game.app.world_mut().get_mut::<PlayerInput>(player).unwrap();
        input.pak = pressed;
        game.run(0.075);
    }
    let player = game.players[0];
    game.app
        .world_mut()
        .entity_mut(player)
        .insert(Position(Vec3::Y * 45.0));
    for grapple in [false, true] {
        let mut input = game.app.world_mut().get_mut::<PlayerInput>(player).unwrap();
        input.grapple = grapple;
        input.look = Transform::default()
            .looking_to(Vec3::NEG_Y, Vec3::X)
            .rotation;
        game.run(0.05);
    }
    game.lose_in_space(1);
    game.run(0.3);
    game.kill(1, 1);
    game.run(0.1);
    assert!(matches!(game.phase(), Phase::Results { .. }));
    // Nor does what comes after it.
    game.hit(0, 1, 10.0, Vec3::ZERO);

    let tallies = &game.app.world().resource::<Tallies>().0;
    let (first, second) = (&tallies[&game.players[0]], &tallies[&game.players[1]]);
    assert_eq!((first.shotgun.damage, first.shotgun.kills), (80.0, 1));
    assert_eq!((first.rockets.damage, first.killed), (0.0, 0));
    assert_eq!((first.bursts, second.bursts), (2, 0));
    assert_eq!((first.hooks, second.hooks), (1, 0));
    assert!(first.on_the_rope > 0.0 && first.on_the_rope < first.alive);
    assert_eq!((second.shotgun.damage, second.rocket_jumps), (0.0, 1));
    let deaths = (
        second.killed,
        second.lost_in_space,
        second.blew_themselves_up,
    );
    assert_eq!(deaths, (1, 1, 1));
    assert!(second.alive < first.alive && first.alive < 1.0);
    let line = first.to_string();
    assert!(
        line.starts_with("Player 1: alive for 1 s") && line.contains("80 damage, 1 kills"),
        "{line}"
    );
}
