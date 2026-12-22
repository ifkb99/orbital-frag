//! Checks the map that comes with the game, and that the things on it work: standing on
//! them, hiding behind them and holding on to them.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    arena::Solid,
    combat::{FULL_HEALTH, Health},
    grapple::Grapple,
    items::Item,
    map::{Built, FOR_TESTS, MOST_COVER, Map, Structure},
    player::{Grounded, RADIUS},
    shapes::{self, Kind, Shape},
    simulation_tests::{Game, TICK_RATE, test_map},
    tuning::Tuning,
    weapons::Weapon,
};

// ---- The file ----

#[test]
fn mistakes_in_the_file_are_explained() {
    for (right, wrong, hint) in [
        ("radius = 14", "radius = -1", "Small asteroid"),
        ("radius = 14", "radius = nan", "Small asteroid"),
        ("radius = 14", "radios = 14", "radios"),
        (
            "radius = 14",
            "radius = 14, stretch = [9, 1, 1]",
            "stretched",
        ),
        (
            "radius = 14",
            "radius = 14, stretch = [1, nan, 1]",
            "stretched",
        ),
        ("name = \"Small", "name = \"Tiny", "no such asteroid"),
        ("at = [5.5, -60.9]", "at = [95.5, -60.9]", "latitude"),
        ("{ on = \"Big asteroid\", at = [90, 0] },", "", "at least 8"),
        ("starts = [", "starts = ", ""),
    ] {
        assert!(FOR_TESTS.contains(right), "{right}");
        let problem = Map::read(&FOR_TESTS.replacen(right, wrong, 1)).unwrap_err();
        assert!(problem.contains(hint), "{wrong} gives: {problem}");
    }
    let mut map = Map::default();
    map.structures[0].size.y = 0.0;
    map.floating[0].cover = 4;
    assert_eq!(map.problems().len(), 2, "{:?}", map.problems());
}

#[test]
fn places_can_be_written_down_the_way_they_are_read() {
    for (file, map) in every_map() {
        for place in map.starts.iter().chain(&map.dummies) {
            let again = map.describe(map.standing(place));
            assert_eq!(again.on, place.on);
            let off = map.standing(&again).distance(map.standing(place));
            assert!(
                off < 0.01,
                "{file}: {place:?} becomes {again:?}, {off} m away"
            );
            assert!(again.height.abs() < 0.01);
        }
    }
}

/// The one that comes with the game, and the ones in the maps folder.
fn every_map() -> Vec<(String, Map)> {
    let mut maps = vec![("map.toml".to_owned(), Map::default())];
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../maps");
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.ends_with(".toml") {
            let text = std::fs::read_to_string(file.path()).unwrap();
            let map = Map::read(&text).unwrap_or_else(|why| panic!("{name}: {why}"));
            maps.push((name, map));
        }
    }
    maps
}

// ---- The maps ----

fn distance_to(built: &Built, point: Vec3) -> f32 {
    shapes::collider(&built.parts).distance_to_point(built.position, built.rotation, point, true)
}

#[test]
fn there_is_room_to_fly_between_the_asteroids() {
    let map = Map::default();
    for (i, a) in map.asteroids.iter().enumerate() {
        let gaps = (map.asteroids.iter().enumerate())
            .filter(|(j, _)| *j != i)
            .map(|(_, b)| a.position.distance(b.position) - a.radius - b.radius);
        let nearest = gaps.fold(f32::MAX, f32::min);
        assert!((30.0..55.0).contains(&nearest), "{}: {nearest} m", a.name);
        let starts = map.starts.iter().filter(|it| it.on == a.name).count();
        assert!(starts > 0, "nobody starts on {}", a.name);
    }
}

#[test]
fn nobody_starts_in_a_wall_or_next_to_someone() {
    for (file, map) in every_map() {
        for (i, place) in map.starts.iter().chain(&map.dummies).enumerate() {
            let here = map.standing(place);
            for built in map.built(MOST_COVER) {
                let gap = distance_to(&built, here) - RADIUS;
                assert!(
                    gap > 1.0,
                    "{file}: {place:?} is {gap} m from {:?}",
                    built.kind
                );
            }
            if i < map.starts.len() {
                for other in 0..i {
                    let gap = here.distance(map.start(other));
                    assert!(
                        gap > 12.0,
                        "{file}: {place:?} is {gap} m from start {other}"
                    );
                }
            }
        }
    }
}

#[test]
fn there_is_health_on_every_asteroid() {
    let map = Map::default();
    for asteroid in &map.asteroids {
        let packs = map.health.iter().filter(|it| it.on == asteroid.name);
        assert!(packs.count() > 0, "nothing on {}", asteroid.name);
    }
}

/// In the open or under a roof, and never where someone appears.
#[test]
fn everyone_can_get_to_the_items() {
    for (file, map) in every_map() {
        for place in Item::ALL.into_iter().flat_map(|it| map.places(it)) {
            let here = map.standing(place);
            // Some lie on top of something.
            let least = if place.height > 0.0 { -0.01 } else { 0.5 };
            for built in map.built(MOST_COVER) {
                let gap = distance_to(&built, here) - RADIUS;
                assert!(
                    gap > least,
                    "{file}: {place:?} is {gap} m from {:?}",
                    built.kind
                );
            }
            let nearest = (map.built(MOST_COVER))
                .map(|built| distance_to(&built, here) - RADIUS)
                .fold(f32::MAX, f32::min);
            assert!(
                place.height == 0.0 || nearest < 0.2,
                "{file}: {place:?} floats"
            );
            for start in 0..map.starts.len() {
                let gap = here.distance(map.start(start));
                assert!(gap > 8.0, "{file}: {place:?} is {gap} m from start {start}");
            }
        }
    }
}

/// Also the ones on top of something, where nothing may be in the way either.
#[test]
fn everyone_can_get_to_the_checkpoints() {
    for (file, map) in every_map() {
        for place in &map.checkpoints {
            let here = map.standing(place);
            let gaps = map
                .built(MOST_COVER)
                .map(|it| distance_to(&it, here) - RADIUS);
            let nearest = gaps.fold(f32::MAX, f32::min);
            assert!(nearest > -0.05, "{file}: {place:?} is in a wall");
            assert!(
                place.height == 0.0 || nearest < 0.5,
                "{file}: {place:?} floats"
            );
            let from_start = here.distance(map.start(0));
            assert!(from_start > 15.0, "{file}: {place:?} is at the start");
        }
    }
}

#[test]
fn floating_pieces_float() {
    for (file, map) in every_map() {
        for built in map.built(MOST_COVER).filter(|it| it.floating) {
            for asteroid in &map.asteroids {
                let gap = distance_to(&built, asteroid.position) - asteroid.ground().reach();
                assert!(
                    gap > 8.0,
                    "{file}: {:?} is {gap} m from {}",
                    built.kind,
                    asteroid.name
                );
            }
        }
    }
}

#[test]
fn nothing_on_the_ground_has_a_gap_below_it() {
    for (file, map) in every_map() {
        for built in map.built(MOST_COVER).filter(|it| !it.floating) {
            let nearest = map.describe(built.position);
            let asteroid = (map.asteroids.iter())
                .find(|it| it.name == nearest.on)
                .unwrap();
            if nearest.height + RADIUS > 0.1 {
                // On top of something else.
                continue;
            }
            for part in &built.parts {
                let half = match part.shape {
                    Shape::Block(size) | Shape::Wedge(size) => size / 2.0,
                    Shape::Pillar { radius, height } => Vec3::new(radius, height / 2.0, radius),
                };
                if part.at.y - half.y > 0.0 {
                    // A roof.
                    continue;
                }
                for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let foot = match part.shape {
                        Shape::Wedge(_) if z > 0.0 => continue,
                        _ => part.at + half * Vec3::new(x, -1.0, z),
                    };
                    let foot = built.position + built.rotation * foot;
                    let height = asteroid.ground().height(foot - asteroid.position);
                    assert!(
                        height < 0.0,
                        "{file}: {:?} at {:?} is {height} m too high",
                        built.kind,
                        nearest.at
                    );
                }
            }
        }
    }
}

/// Boots pull towards the nearest asteroid. If that changed halfway across a piece, walking
/// over it would throw you off.
#[test]
fn down_stays_the_same_all_over_a_floating_piece() {
    for (file, map) in every_map() {
        let mut unclear = vec![];
        for built in map.built(MOST_COVER).filter(|it| it.floating) {
            let collider = shapes::collider(&built.parts);
            let bounds = collider.aabb(Vec3::ZERO, Quat::IDENTITY, RADIUS);
            // Where someone's body could be who walks along its edges.
            let (low, high) = (bounds.min, bounds.max);
            // How much closer the nearest one is than the next, at each corner.
            let mut leads = std::collections::BTreeMap::<String, f32>::new();
            for i in 0..8 {
                let pick = |bit: usize, low: f32, high: f32| if i & bit == 0 { low } else { high };
                let corner = Vec3::new(
                    pick(1, low.x, high.x),
                    pick(2, low.y, high.y),
                    pick(4, low.z, high.z),
                );
                let corner = built.position + built.rotation * corner;
                let mut heights: Vec<_> = (map.asteroids.iter())
                    .map(|it| (it.ground().height(corner - it.position), &it.name))
                    .collect();
                heights.sort_by(|a, b| a.0.total_cmp(&b.0));
                let lead = leads.entry(heights[0].1.clone()).or_insert(f32::MAX);
                *lead = lead.min(heights[1].0 - heights[0].0);
            }
            if leads.len() != 1 || leads.values().any(|lead| *lead < 1.0) {
                unclear.push(format!(
                    "{:?} at {}: {leads:.1?}",
                    built.kind, built.position
                ));
            }
        }
        assert!(unclear.is_empty(), "{file}: {unclear:#?}");
    }
}

/// People run up at the foot and down from the top, and both have to count as ground.
#[test]
fn ramps_are_not_too_steep() {
    for (file, map) in every_map() {
        for built in map.built(MOST_COVER).filter(|it| !it.floating) {
            let asteroid = map.describe(built.position).on;
            let middle = (map.asteroids.iter())
                .find(|it| it.name == asteroid)
                .unwrap();
            for part in &built.parts {
                let Shape::Wedge(size) = part.shape else {
                    continue;
                };
                let normal = built.rotation * Vec3::new(0.0, size.z, size.y).normalize();
                let top = part.at + Vec3::new(0.0, size.y, -size.z) / 2.0;
                let top = built.position + built.rotation * top - middle.position;
                let (up, _) = middle.ground().above(top);
                let steepness = normal.angle_between(up).to_degrees();
                assert!(
                    steepness < 43.0,
                    "{file}: {steepness} degrees on {asteroid}"
                );
            }
        }
    }
}

/// Every version of it, as the slider switches between them.
#[test]
fn cover_decides_how_much_is_there() {
    let mut game = Game::on_map(Map::default(), Map::default().start(0), Vec3::ZERO);
    let mut counts = vec![];
    for cover in [0.0, 1.0, 2.0, 3.0, 0.0] {
        game.app.world_mut().resource_mut::<Tuning>().cover = cover;
        game.run(0.1);
        let world = game.app.world_mut();
        counts.push(world.query::<&Built>().iter(world).count());
        // And the asteroids are there each time.
        let solid = world
            .query_filtered::<(), With<Solid>>()
            .iter(world)
            .count();
        assert_eq!(solid, counts.last().unwrap() + 5);
    }
    assert_eq!((counts[0], counts[4]), (0, 0));
    assert!(counts[..4].is_sorted_by(|a, b| a < b), "{counts:?}");
}

// ---- What's on it ----

/// Below the big asteroid, where nothing else is.
fn map_with(kind: Kind, size: Vec3, at: f32) -> Map {
    let mut map = test_map();
    map.structures.push(Structure {
        kind,
        on: "Big asteroid".into(),
        at: [at, 0.0],
        height: 0.0,
        turn: 0.0,
        size,
        cover: 1,
    });
    map
}

/// Standing this far above the ground, at this latitude.
fn standing_at(map: Map, latitude: f32, height: f32) -> Game {
    let (sin, cos) = latitude.to_radians().sin_cos();
    let out = Vec3::new(0.0, sin, cos);
    let mut game = Game::on_map(map, out * (30.0 + height + RADIUS + 0.02), Vec3::ZERO);
    game.run(1.0);
    game
}

fn height(game: &Game) -> f32 {
    game.position().length() - 30.0 - RADIUS
}

/// Level, and towards the north.
fn face_north(game: &mut Game) {
    let up = game.position().normalize();
    let look = Transform::default().looking_to(Vec3::Y, up).rotation;
    game.input(|input| input.look = look);
}

#[test]
fn a_roof_is_not_ice() {
    for (kind, height_) in [(Kind::Block, 3.0), (Kind::Platform, 3.0), (Kind::Deck, 3.0)] {
        let map = map_with(kind, Vec3::new(12.0, height_, 12.0), -40.0);
        // Off the middle, where the roof isn't level for someone whose feet point to the
        // middle of the asteroid.
        for latitude in [-40.0, -33.0] {
            let mut game = standing_at(map.clone(), latitude, height_ + 0.3);
            let start = game.position();
            assert!(game.get::<Grounded>().0, "{kind:?}");
            game.run(3.0);
            let slid = game.position().distance(start);
            assert!(slid < 0.02, "slid {slid} m on a {kind:?}");
            // Running gets up to speed and stops again, like on the ground.
            face_north(&mut game);
            game.input(|input| input.movement = Vec2::NEG_Y);
            game.run(0.4);
            let speed = game.velocity().length();
            assert!(speed > 6.0, "only {speed} m/s on a {kind:?}");
            game.input(|input| input.movement = Vec2::ZERO);
            game.run(0.7);
            assert!(game.velocity().length() < 0.1);
            assert!(height(&game) > height_ - 0.3, "fell off a {kind:?}");
            // And jumping works.
            game.input(|input| input.jump = true);
            game.run(2.0 / TICK_RATE);
            let up = game.position().normalize();
            assert!(game.velocity().dot(up) > 7.0);
        }
    }
}

#[test]
fn standing_on_a_ramp_stays_put() {
    // 27 and 40 degrees.
    for size in [Vec3::new(6.0, 4.0, 8.0), Vec3::new(6.0, 5.0, 6.0)] {
        let mut game = standing_at(map_with(Kind::Ramp, size, -40.0), -40.0, size.y / 2.0 + 0.4);
        assert!(game.get::<Grounded>().0);
        assert!(height(&game) > 1.0);
        let start = game.position();
        game.run(3.0);
        let slid = game.position().distance(start);
        assert!(slid < 0.02, "slid {slid} m");
    }
}

#[test]
fn you_can_run_up_onto_every_deck() {
    let map = map_with(Kind::Deck, Vec3::new(8.0, 4.0, 8.0), -30.0);
    // Its ramp is to the south.
    let mut game = standing_at(map, -65.0, 0.0);
    assert!(height(&game) < 0.1);
    game.input(|input| input.movement = Vec2::Y);
    let mut highest = 0.0_f32;
    for _ in 0..(3.0 * TICK_RATE) as usize {
        face_north(&mut game);
        game.run(1.0 / TICK_RATE);
        highest = highest.max(height(&game));
    }
    assert!(highest > 3.8, "only got {highest} m up");
}

#[test]
fn walls_stop_you_but_are_not_ground() {
    let mut game = standing_at(
        map_with(Kind::Block, Vec3::new(10.0, 6.0, 1.0), -40.0),
        -50.0,
        0.0,
    );
    face_north(&mut game);
    game.input(|input| {
        input.movement = Vec2::Y;
        input.jump = true;
    });
    let mut in_the_air = 0;
    for _ in 0..(3.0 * TICK_RATE) as usize {
        game.run(1.0 / TICK_RATE);
        in_the_air += u32::from(!game.get::<Grounded>().0);
        assert!(height(&game) < 1.6, "climbed the wall");
    }
    // Each jump takes its time, instead of finding a foothold on the wall.
    assert!(in_the_air > 150, "{in_the_air}");
    let latitude = (game.position().y / game.position().length())
        .asin()
        .to_degrees();
    assert!(latitude < -41.0, "went through it, to {latitude}");
}

#[test]
fn floating_pieces_do_not_pull_but_you_can_stand_on_them() {
    let mut map = test_map();
    let piece = "{ kind = 'block', position = [0, -60, 0], size = [6, 1, 6] }";
    let text = format!("{FOR_TESTS}\nfloating = [{piece}]");
    map.floating = Map::read(&text).unwrap().floating;
    // Between it and the asteroid, you fall to the asteroid.
    let mut game = Game::on_map(map.clone(), Vec3::new(0.0, -56.0, 0.0), Vec3::ZERO);
    game.run(6.0);
    assert!(height(&game).abs() < 0.1);
    // On its far side, it's in the way.
    let mut game = Game::on_map(map, Vec3::new(0.0, -63.0, 0.0), Vec3::ZERO);
    game.run(3.0);
    assert!(game.get::<Grounded>().0);
    assert!((game.position().y + 60.0 + RADIUS).abs() < 0.05);
}

// ---- Hiding and holding on ----

#[test]
fn walls_shelter_from_blasts() {
    let hurt = |wall: bool| {
        let mut map = map_with(Kind::Block, Vec3::new(8.0, 4.0, 0.5), -50.0);
        if !wall {
            map.structures.clear();
        }
        // The rocket hits the ground right in front of the wall, with someone behind it.
        let mut game = standing_at(map, -70.0, 0.0);
        let at = |latitude: f32, radius: f32| {
            let (sin, cos) = latitude.to_radians().sin_cos();
            Vec3::new(0.0, sin, cos) * radius
        };
        let dummy = game.add_dummy(at(-46.5, 30.0 + RADIUS));
        game.run(0.5);
        game.aim(at(-51.5, 30.0) - game.eye());
        game.input(|input| input.fire = true);
        game.run(0.1);
        game.input(|input| input.fire = false);
        game.run(1.0);
        FULL_HEALTH - game.app.world().get::<Health>(dummy).unwrap().0
    };
    let (open, sheltered) = (hurt(false), hurt(true));
    assert!(open > 20.0, "{open}");
    assert_eq!(sheltered, 0.0);
}

#[test]
fn shots_do_not_go_through_walls() {
    for (weapon, wall) in Weapon::ALL
        .into_iter()
        .flat_map(|it| [(it, false), (it, true)])
    {
        let mut map = map_with(Kind::Block, Vec3::new(8.0, 5.0, 0.5), -50.0);
        if !wall {
            map.structures.clear();
        }
        let mut game = standing_at(map, -60.0, 0.0);
        let dummy = game.add_dummy(Vec3::new(0.0, -0.64279, 0.76604) * (30.0 + RADIUS));
        game.run(0.5);
        let target = *game.app.world().get::<Position>(dummy).unwrap();
        game.aim(target.0 - game.eye());
        // Long enough for a hammer to get there too, if nothing were in the way.
        game.tune(|tuning| tuning.hammer_reach = 20.0);
        game.input(|input| (input.fire, input.weapon) = (true, weapon));
        game.run(1.5);
        let health = game.app.world().get::<Health>(dummy).unwrap().0;
        assert_eq!(health == FULL_HEALTH, wall, "{weapon:?}");
    }
}

#[test]
fn the_rope_holds_on_to_structures_and_other_ones_cut_it() {
    let mut map = map_with(Kind::Pillar, Vec3::new(2.0, 12.0, 2.0), -90.0);
    let top = Vec3::new(0.0, -41.0, 0.0);
    let start = Vec3::new(15.0, -41.0, 0.0);
    let hook = |map: &Map, velocity: Vec3| {
        let mut game = Game::on_map(map.clone(), start, velocity);
        game.input(|input| input.boots = false);
        game.aim(top - game.eye());
        game.input(|input| input.grapple = true);
        game.run(0.1);
        game
    };
    let mut game = hook(&map, Vec3::Z * 15.0);
    let at = game.get::<Grapple>().hook.expect("should hook on").at;
    assert!((at - Vec3::new(1.0, -41.0, 0.0)).length() < 0.2, "{at}");
    // All the way around it, even though the rope then goes through the pillar.
    let mut behind = false;
    for _ in 0..(4.0 * TICK_RATE) as usize {
        game.run(1.0 / TICK_RATE);
        behind |= game.position().x < -8.0;
    }
    assert!(behind && game.get::<Grapple>().hook.is_some());

    // Something floats into the rope's way.
    let piece = "{ kind = 'block', position = [8, -42, 6], size = [4, 4, 2] }";
    let text = format!("{FOR_TESTS}\nfloating = [{piece}]");
    map.floating = Map::read(&text).unwrap().floating;
    let mut game = hook(&map, Vec3::Z * 15.0);
    assert!(game.get::<Grapple>().hook.is_some());
    game.run(1.0);
    assert!(game.get::<Grapple>().hook.is_none());
}

#[test]
fn a_wall_built_where_someone_stands_moves_them() {
    let mut game = standing_at(test_map(), -90.0, 0.0);
    let before = game.position();
    let map = map_with(Kind::Block, Vec3::new(8.0, 5.0, 8.0), -90.0);
    game.app.insert_resource(map.clone());
    game.run(0.2);
    let moved = game.position();
    let nearest = (0..map.starts.len()).map(|n| map.start(n).distance(moved));
    assert!(moved.distance(before) > 5.0);
    assert!(nearest.fold(f32::MAX, f32::min) < 0.2, "at {moved}");
    // Someone who isn't in the way stays.
    let mut game = standing_at(test_map(), -50.0, 0.0);
    let before = game.position();
    game.app.insert_resource(map);
    game.run(0.2);
    assert!(game.position().distance(before) < 0.01);
}

// ---- Asteroids that aren't round ----

fn one_long_flat_asteroid() -> Map {
    let mut map = Map::default();
    map.structures.clear();
    map.floating.clear();
    map.asteroids.truncate(1);
    map.asteroids[0].position = Vec3::ZERO;
    map.asteroids[0].radius = 20.0;
    map.asteroids[0].stretch = Vec3::new(3.1, 1.0, 1.9);
    map
}

/// Along it, across it and around its edge, on foot and hopping. Nothing drops away under
/// you, and nothing lets you sink in.
#[test]
fn a_long_flat_asteroid_holds_whoever_runs_over_it() {
    let map = one_long_flat_asteroid();
    let ground = map.asteroids[0].ground();
    for around in [Vec3::X, Vec3::Y, Vec3::Z] {
        for hops in [false, true] {
            let start = ground.point(around.any_orthonormal_vector());
            let start = start + ground.up_at(start) * RADIUS;
            let mut game = Game::on_map(map.clone(), start, Vec3::ZERO);
            let mut way = 0.0;
            for tick in 0..20 * TICK_RATE as usize {
                let (up, _) = ground.above(game.position());
                game.input(|input| {
                    let ahead = around.cross(up);
                    input.look = Transform::default().looking_to(ahead, up).rotation;
                    input.movement = Vec2::Y;
                    input.jump = hops;
                });
                let before = game.position();
                game.run(1.0 / TICK_RATE);
                way += before.distance(game.position());
                let height = ground.height(game.position()) - RADIUS;
                let most = if hops { 1.6 } else { 0.02 };
                assert!(
                    (-0.05..most).contains(&height),
                    "{height} m up after {tick} ticks around {around}"
                );
            }
            // Holding the key without steering is slow, as on a ball.
            let least = if hops { 70.0 } else { 170.0 };
            assert!(way > least, "only {way} m around {around}");
        }
    }
}

/// Everything else that touches the ground: shots, the grapple, and falling back to it.
#[test]
fn shots_hooks_and_falls_find_the_ground_of_a_long_flat_asteroid() {
    let map = one_long_flat_asteroid();
    let ground = map.asteroids[0].ground();
    // On a face, near the long edge, and near a tip.
    for on_ball in [Vec3::Y, Vec3::new(0.0, 0.3, 1.0), Vec3::new(1.0, -0.3, 0.1)] {
        let point = ground.point(on_ball.normalize());
        let up = ground.up_at(point);
        let mut game = Game::on_map(map.clone(), point + up * RADIUS, Vec3::ZERO);
        game.run(0.2);

        // A rocket at the feet throws you up.
        game.aim(-up);
        game.input(|input| {
            input.weapon = Weapon::RocketLauncher;
            input.fire = true;
        });
        game.run(1.0 / TICK_RATE);
        game.input(|input| input.fire = false);
        game.run(0.3);
        let height = ground.height(game.position());
        assert!(height > 3.0, "only {height} m up at {on_ball}");
        assert!(game.get::<Health>().0 < FULL_HEALTH);
        // And then you fall back.
        game.run(12.0);
        let height = ground.height(game.position()) - RADIUS;
        assert!(height.abs() < 0.05, "{height} m up at {on_ball}");

        // A hook lands on the ground, not above or below it.
        let mut game = Game::on_map(map.clone(), point + up * 15.0, Vec3::ZERO);
        game.input(|input| input.boots = false);
        game.aim(-up);
        game.input(|input| input.grapple = true);
        game.run(0.2);
        let hook = game.get::<Grapple>().hook.expect("the ground is in reach");
        assert!(ground.height(hook.at).abs() < 0.05, "{:?}", hook.at);
    }
}
