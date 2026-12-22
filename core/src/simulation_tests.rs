//! Plays the game without a window and checks that it moves the way it should.

use avian3d::prelude::*;
use bevy::{prelude::*, time::TimeUpdateStrategy};

use crate::{
    arena::Attraction,
    combat::{Dead, FULL_HEALTH, Health, Referee},
    controls::PlayerInput,
    grapple::Grapple,
    map::{FOR_TESTS, Map},
    movement,
    pak::Pak,
    player::{self, Grounded, LocalPlayer, RADIUS},
    simulation::{CurrentTick, STEPS, TickRate},
    tuning::Tuning,
    weapons::{Gun, InFlight, Weapon},
};

pub fn test_map() -> Map {
    Map::read(FOR_TESTS).unwrap()
}

/// What most tests run at.
pub const TICK_RATE: f64 = STEPS as f64;

/// The simulation without a window, where every update is exactly one tick.
pub fn windowless() -> App {
    windowless_at(TickRate::default())
}

pub fn windowless_at(rate: TickRate) -> App {
    let mut app = App::new();
    app.add_plugins((crate::windowless::plugin, crate::simulation::plugin))
        .init_resource::<Referee>()
        .insert_resource(test_map())
        // Networking does this in the real game.
        .add_systems(FixedFirst, |mut tick: ResMut<CurrentTick>| tick.0 += 1)
        .insert_resource(CurrentTick(0, rate))
        .insert_resource(Time::<Fixed>::from_duration(rate.tick_length()))
        .insert_resource(TimeUpdateStrategy::ManualDuration(rate.tick_length()));
    app.finish();
    app.cleanup();
    app.update();
    app
}

pub struct Game {
    pub app: App,
    player: Entity,
}

impl Game {
    fn new(position: Vec3, velocity: Vec3) -> Self {
        Self::on_map(test_map(), position, velocity)
    }

    pub fn on_map(map: Map, position: Vec3, velocity: Vec3) -> Self {
        Self::at(TickRate::default(), map, position, velocity)
    }

    fn at(rate: TickRate, map: Map, position: Vec3, velocity: Vec3) -> Self {
        let mut app = windowless_at(rate);
        app.insert_resource(map);
        // Most tests switch weapons just to get the one they're about.
        app.world_mut().resource_mut::<Tuning>().weapon_switch = 0.0;
        let player = app
            .world_mut()
            .spawn((LocalPlayer, player::body(test_map().start(0))))
            .id();
        app.update();
        let mut game = Self { app, player };
        // Physics needs a tick to forget that the player was touching the ground at the
        // spawn point. Only then does the given velocity count.
        for velocity in [Vec3::ZERO, velocity] {
            game.app.update();
            game.set(Position(position));
            game.set(LinearVelocity(velocity));
        }
        game
    }

    pub fn set(&mut self, component: impl Component) {
        self.app
            .world_mut()
            .entity_mut(self.player)
            .insert(component);
    }

    pub fn get<C: Component + Clone>(&self) -> C {
        self.app.world().get::<C>(self.player).unwrap().clone()
    }

    pub fn input(&mut self, change: impl FnOnce(&mut PlayerInput)) {
        let mut input = self.get::<PlayerInput>();
        change(&mut input);
        self.set(input);
    }

    pub fn run(&mut self, seconds: f64) {
        let rate = self.app.world().resource::<CurrentTick>().1;
        for _ in 0..(seconds * rate.per_second()) as usize {
            self.app.update();
        }
    }

    pub fn position(&self) -> Vec3 {
        self.get::<Position>().0
    }

    pub fn eye(&self) -> Vec3 {
        self.position() + self.get::<Rotation>().0 * Vec3::Y * player::EYE_OFFSET
    }

    pub fn velocity(&self) -> Vec3 {
        self.get::<LinearVelocity>().0
    }

    /// Distance from the player's feet to an asteroid's surface.
    fn height(&self, asteroid: usize) -> f32 {
        let spec = &test_map().asteroids[asteroid];
        self.position().distance(spec.position) - spec.radius - RADIUS
    }

    /// Level with the ground, facing along the velocity turned by `yaw` radians.
    fn face_along_velocity(&mut self, yaw: f32) {
        let up = self.position().normalize();
        let forward = self.velocity().reject_from(up).normalize_or(Vec3::X);
        let forward = Quat::from_axis_angle(up, yaw) * forward;
        self.input(|input| {
            input.look = Transform::default().looking_to(forward, up).rotation;
        });
    }
}

/// Standing on the far side of the big asteroid, away from the others.
fn standing() -> Game {
    let mut game = Game::new(Vec3::new(0.0, -30.0 - RADIUS, 0.0), Vec3::ZERO);
    game.run(0.5);
    game
}

/// A changed game can send any 8 bytes as its input, every tick. Whatever they are, the
/// player stays somewhere real, and the world goes on.
#[test]
fn nonsense_inputs_keep_everything_real() {
    let mut game = standing();
    let mut state = 0x2545_f491_4f6c_dd1d;
    for _ in 0..30 * 64 {
        let nonsense =
            crate::controls::unpacked(crate::controls::scrambled(&mut state).to_le_bytes());
        game.input(|input| *input = nonsense);
        game.run(1.0 / 64.0);
        let world = game.app.world_mut();
        let mut bodies = world.query::<(&Position, &LinearVelocity)>();
        for (position, velocity) in bodies.iter(world) {
            assert!(position.0.is_finite() && velocity.0.is_finite());
        }
        assert!(game.velocity().length() < 1000.0, "{}", game.velocity());
    }
}

#[test]
fn standing_still_stays_put() {
    let mut game = standing();
    let start = game.position();
    game.run(5.0);
    assert!(game.get::<Grounded>().0);
    assert!(game.position().distance(start) < 0.01);
    assert!(game.height(0).abs() < 0.05, "height {}", game.height(0));
}

#[test]
fn running_goes_all_the_way_around_at_top_speed() {
    let mut game = standing();
    let start = game.position();
    game.input(|input| input.movement = Vec2::Y);
    let mut furthest = 0.0_f32;
    let mut closest_after = f32::MAX;
    let lap = std::f64::consts::TAU * 30.9 / 9.0;
    for _ in 0..((lap + 1.5) * TICK_RATE) as usize {
        game.face_along_velocity(0.0);
        game.run(1.0 / TICK_RATE);
        let away = game.position().distance(start);
        furthest = furthest.max(away);
        if furthest > 60.0 {
            closest_after = closest_after.min(away);
        }
        assert!(game.height(0) < 0.1, "left the ground");
    }
    assert!(closest_after < 1.0, "missed the start by {closest_after} m");
    assert!(
        (game.velocity().length() - 9.0).abs() < 0.3,
        "{}",
        game.velocity().length()
    );
}

#[test]
fn letting_go_of_the_keys_stops_you() {
    let mut game = standing();
    game.input(|input| input.movement = Vec2::Y);
    game.run(1.0);
    game.input(|input| input.movement = Vec2::ZERO);
    game.run(1.0);
    assert!(game.velocity().length() < 0.01);
}

#[test]
fn jumping_lands_again() {
    let mut game = standing();
    game.input(|input| input.jump = true);
    game.run(1.0 / TICK_RATE);
    game.input(|input| input.jump = false);
    game.run(0.35);
    let top = game.height(0);
    assert!((1.2..2.0).contains(&top), "jumped {top} m");
    game.run(1.0);
    assert!(game.get::<Grounded>().0);
}

/// What the same player gets out of the game at some tick rate, doing the same things at
/// the same times.
fn played_at(rate: f32) -> Vec<(String, f32)> {
    let rate = TickRate::closest_to(rate);
    let per_second = rate.per_second();
    let game = |position, velocity| Game::at(rate, test_map(), position, velocity);
    let standing = || {
        let mut game = game(Vec3::new(0.0, -30.0 - RADIUS, 0.0), Vec3::ZERO);
        game.run(0.5);
        game
    };
    let floating = || {
        let mut game = game(Vec3::new(0.0, -100.0, 0.0), Vec3::ZERO);
        game.input(|input| input.boots = false);
        game.aim(Vec3::NEG_Y);
        game
    };
    let mut results = Vec::new();
    let mut note = |what: &str, result: f32| results.push((what.to_owned(), result));

    let mut runner = standing();
    runner.input(|input| input.movement = Vec2::Y);
    runner.run(0.25);
    note(
        "speed after a quarter of a second, m/s",
        runner.velocity().length(),
    );
    runner.run(0.75);
    note("running, m/s", runner.velocity().length());
    let from = runner.position();
    runner.input(|input| input.movement = Vec2::ZERO);
    runner.run(1.0);
    note("stopping, m", runner.position().distance(from));

    let mut jumper = standing();
    jumper.input(|input| input.jump = true);
    let highest = (0..per_second as usize).map(|_| {
        jumper.app.update();
        jumper.input(|input| input.jump = false);
        jumper.height(0)
    });
    note("jumping, m", highest.fold(0.0, f32::max));

    for yaw in [0.01, 0.03, 0.05, 0.08] {
        let mut hopper = standing();
        hopper.input(|input| input.movement = Vec2::Y);
        hopper.run(1.0);
        hopper.input(|input| input.jump = true);
        for half in 0..8 {
            let side = if half % 2 == 0 { 1.0 } else { -1.0 };
            hopper.input(|input| input.movement = Vec2::new(side, 0.0));
            for _ in 0..per_second as usize / 2 {
                hopper.face_along_velocity(-side * yaw);
                hopper.app.update();
            }
        }
        let what = format!("hopping at {yaw} rad, m/s");
        note(&what, hopper.velocity().length());
    }

    let mut faller = game(Vec3::new(0.0, -60.0, 0.0), Vec3::X * 12.0);
    faller.run(1.0);
    note("falling for a second, m/s", faller.velocity().length());

    let mut pusher = floating();
    pusher.input(|input| input.pak = true);
    pusher.run(1.0);
    note("a burst, m/s", pusher.velocity().length());
    note(
        "a burst, m",
        pusher.position().distance(Vec3::NEG_Y * 100.0),
    );

    for weapon in [Weapon::RocketLauncher, Weapon::Shotgun, Weapon::Revolver] {
        let mut shooter = floating();
        shooter.input(|input| (input.weapon, input.fire) = (weapon, true));
        let mut shots = Vec::new();
        for tick in 0..20 * per_second as usize {
            shooter.app.update();
            if shooter.has_just_fired() {
                shots.push(tick as f32 / per_second as f32);
            }
        }
        let shots_in = |seconds: f32| shots.iter().filter(|at| **at < seconds).count() as f32;
        note(&format!("{weapon:?}, shots in 20 s"), shots_in(20.0));
        note(&format!("{weapon:?}, second shot, s"), shots[1]);
    }
    results
}

#[test]
fn every_tick_rate_plays_the_same() {
    let usual = played_at(64.0);
    let [faster, fastest] = [96.0, 128.0].map(played_at);
    for (((what, usual), (_, faster)), (_, fastest)) in usual.iter().zip(&faster).zip(&fastest) {
        println!("{what:45} {usual:7.3} {faster:7.3} {fastest:7.3}");
        for result in [faster, fastest] {
            assert!((result / usual - 1.0).abs() < 0.05, "{what}");
        }
    }
}

/// Runs, then hops while strafing and turning into the strafe, like a Quake player.
fn bunny_hop(seconds: f64) -> Game {
    let mut game = standing();
    game.input(|input| input.movement = Vec2::Y);
    game.run(1.0);
    game.input(|input| input.jump = true);
    for tick in 0..(seconds * TICK_RATE) as usize {
        // Swap sides every half second. Steering goes nearly square to the velocity.
        let side = if (tick / 32).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        game.input(|input| input.movement = Vec2::new(side, 0.0));
        game.face_along_velocity(-side * 0.03);
        game.run(1.0 / TICK_RATE);
    }
    game
}

#[test]
fn bunny_hopping_beats_running() {
    let speed = bunny_hop(6.0).velocity().length();
    assert!(speed > 12.0, "only reached {speed} m/s");
}

#[test]
fn the_same_inputs_give_the_same_result() {
    assert_eq!(bunny_hop(3.0).position(), bunny_hop(3.0).position());
}

#[test]
fn boots_off_nothing_changes_your_momentum() {
    let velocity = Vec3::new(3.0, -12.0, 5.0);
    let start = Vec3::new(0.0, -60.0, 0.0);
    let mut game = Game::new(start, velocity);
    game.input(|input| {
        input.boots = false;
        input.movement = Vec2::ONE;
        input.jump = true;
    });
    game.run(5.0);
    assert_eq!(game.velocity(), velocity);
    assert!(game.position().distance(start + velocity * 5.0) < 0.05);
}

#[test]
fn boots_always_bring_you_back_without_steering() {
    // Drifting past at every angle, from close by to the far reaches of the arena.
    for distance in [45.0, 80.0, 150.0] {
        for velocity in [
            Vec3::ZERO,
            Vec3::X * 12.0,
            Vec3::X * 25.0,
            Vec3::new(10.0, -20.0, 5.0),
        ] {
            let mut game = Game::new(Vec3::NEG_Y * distance, velocity);
            let mut seconds = 0.0;
            while !game.get::<Grounded>().0 {
                game.run(0.25);
                seconds += 0.25;
                assert!(seconds < 25.0, "still up from {distance} m at {velocity}");
            }
        }
    }
}

/// Flies past the far side of the big asteroid with the boots on until the closest point,
/// and off from there. Gives the speed at the closest point, the height there, and how far
/// it turned you, in degrees.
fn slingshot(aside: f32, speed: f32, orbit_drag: f32) -> (f32, f32, f32) {
    let mut game = Game::new(Vec3::new(-45.0, -30.0 - aside, 0.0), Vec3::X * speed);
    game.app.world_mut().resource_mut::<Tuning>().orbit_drag = orbit_drag;
    for _ in 0..(8.0 * TICK_RATE) as usize {
        game.run(1.0 / TICK_RATE);
        if game.velocity().dot(game.position()) >= 0.0 {
            break;
        }
    }
    let closest = game.velocity();
    let height = game.height(0);
    game.input(|input| input.boots = false);
    game.run(0.5);
    let turned = game.velocity().angle_between(Vec3::X).to_degrees();
    assert!((game.velocity().length() - closest.length()).abs() < 0.1);
    (closest.length(), height, turned)
}

#[test]
fn falling_past_an_asteroid_is_a_slingshot() {
    let drag = Tuning::default().orbit_drag;
    for (aside, speed) in [(15.0, 20.0), (25.0, 25.0), (30.0, 35.0)] {
        let (fastest, _, turned) = slingshot(aside, speed, drag);
        assert!(fastest > speed * 1.2, "{speed} m/s only became {fastest}");
        assert!(turned > 5.0, "turned {turned} degrees");
        // All the speed that the pull can give.
        let (ideal, ..) = slingshot(aside, speed, 0.0);
        assert!((fastest - ideal).abs() < 0.1, "{fastest} of {ideal} m/s");
    }
}

#[test]
fn drifting_out_of_the_arena_kills_you() {
    let mut game = Game::new(Vec3::NEG_Y * 250.0, Vec3::NEG_Y * 60.0);
    game.input(|input| input.boots = false);
    game.run(1.0);
    assert!(game.app.world().get::<Dead>(game.player).is_some());
    game.run(f64::from(Tuning::default().respawn_delay) + 0.5);
    assert!(game.height(0) < 1.0, "{} m up", game.height(0));
}

#[test]
fn pull_fades_with_height_as_the_config_file_says() {
    let pull = |height: f32, gravity_falloff: f32| {
        let attraction = Attraction {
            asteroid: Entity::PLACEHOLDER,
            radius: 30.0,
            up: Vec3::Y,
            height: height + RADIUS,
        };
        let tuning = Tuning {
            gravity: 18.0,
            gravity_minimum: 1.0,
            gravity_falloff,
            ..default()
        };
        movement::pull(&attraction, &tuning)
    };
    for falloff in [0.0, 1.0, 1.4, 2.0] {
        assert_eq!(pull(0.0, falloff), 18.0, "full strength on the ground");
    }
    assert_eq!(pull(60.0, 0.0), 18.0);
    assert!((pull(60.0, 1.0) - 6.0).abs() < 1e-3);
    assert!((pull(60.0, 2.0) - 2.0).abs() < 1e-3);
    assert_eq!(pull(5000.0, 2.0), 1.0, "never below the minimum");
}

impl Game {
    /// Another player with nobody at the controls.
    pub fn add_dummy(&mut self, position: Vec3) -> Entity {
        let dummy = self.app.world_mut().spawn(player::body(position)).id();
        self.run(2.0 / TICK_RATE);
        dummy
    }

    /// Someone floating there who faces us, as people do in a fight. Its hitbox stays turned
    /// the way it is.
    fn add_target(&mut self, position: Vec3) -> Entity {
        let dummy = self.add_dummy(position);
        let us = self.app.world().get::<Position>(self.player).unwrap().0;
        let world = self.app.world_mut();
        let mut input = world.get_mut::<PlayerInput>(dummy).unwrap();
        input.boots = false;
        input.look = Transform::from_translation(position)
            .looking_at(us, Vec3::Y)
            .rotation;
        world.get_mut::<Rotation>(dummy).unwrap().0 = Quat::IDENTITY;
        world.get_mut::<LinearVelocity>(dummy).unwrap().0 = Vec3::ZERO;
        dummy
    }

    fn health(&self, player: Entity) -> f32 {
        self.app.world().get::<Health>(player).unwrap().0
    }

    fn speed_of(&self, player: Entity) -> f32 {
        self.app
            .world()
            .get::<LinearVelocity>(player)
            .unwrap()
            .length()
    }

    /// In the last tick, and not with the hammer.
    fn has_just_fired(&self) -> bool {
        let now = self.app.world().resource::<CurrentTick>().0;
        let volleys = self.get::<InFlight>().0;
        volleys.iter().any(|it| it.fired_at == now)
    }

    /// Rockets, bullets and flying pellets.
    fn in_flight(&mut self) -> usize {
        let world = self.app.world_mut();
        let mut shooters = world.query::<&InFlight>();
        shooters
            .iter(world)
            .flat_map(|it| &it.0)
            .map(|volley| volley.flying.count_ones() as usize)
            .sum()
    }

    pub fn tune(&mut self, change: impl FnOnce(&mut Tuning)) {
        change(&mut self.app.world_mut().resource_mut::<Tuning>());
    }

    pub fn aim(&mut self, direction: Vec3) {
        let up = direction.any_orthonormal_vector();
        self.input(|input| {
            input.look = Transform::default().looking_to(direction, up).rotation;
        });
    }

    /// Aims from the eyes, where shots come from.
    fn aim_at(&mut self, target: Entity) {
        let eye = self.position() + self.get::<Rotation>().0 * Vec3::Y * player::EYE_OFFSET;
        let target = self.app.world().get::<Position>(target).unwrap().0;
        self.aim(target - eye);
    }

    /// Fires once, on the next tick.
    fn shoot(&mut self, weapon: Weapon) {
        self.input(|input| {
            input.weapon = weapon;
            input.fire = true;
        });
        self.run(1.0 / TICK_RATE);
        self.input(|input| input.fire = false);
    }
}

/// Floating in empty space with the boots off, far from every asteroid.
fn floating() -> Game {
    let mut game = Game::new(Vec3::new(0.0, -100.0, 0.0), Vec3::ZERO);
    game.input(|input| input.boots = false);
    game
}

#[test]
fn recoil_pushes_you_by_exactly_the_set_speed() {
    for (weapon, recoil) in [
        (Weapon::RocketLauncher, 0.0),
        (Weapon::Shotgun, Tuning::default().shotgun_recoil),
        (Weapon::Revolver, Tuning::default().revolver_recoil),
    ] {
        let mut game = floating();
        game.aim(Vec3::X);
        game.shoot(weapon);
        assert!(game.velocity().distance(Vec3::NEG_X * recoil) < 1e-3);
    }
}

#[test]
fn holding_fire_shoots_at_the_set_rate() {
    let mut game = floating();
    game.aim(Vec3::NEG_Y);
    game.input(|input| {
        input.weapon = Weapon::Shotgun;
        input.fire = true;
    });
    game.run(2.0);
    // At 0, 0.9 and 1.8 seconds.
    let shots = game.velocity().length() / Tuning::default().shotgun_recoil;
    assert!((shots - 3.0).abs() < 0.01, "{shots} shots");
}

#[test]
fn switching_weapons_does_not_skip_the_wait() {
    let mut game = floating();
    game.aim(Vec3::NEG_Y);
    game.shoot(Weapon::Shotgun);
    let speed = game.velocity().length();
    let pellets = game.in_flight();
    game.shoot(Weapon::RocketLauncher);
    assert_eq!(game.in_flight(), pellets);
    assert_eq!(game.velocity().length(), speed);
}

#[test]
fn switching_weapons_takes_a_second() {
    /// Seconds from now until the weapon in hand shoots.
    fn wait(game: &mut Game) -> f64 {
        game.input(|input| input.fire = true);
        let mut ticks = 0;
        while ticks == 0 || !game.has_just_fired() {
            game.run(1.0 / TICK_RATE);
            ticks += 1;
            assert!(ticks < 500, "it never shoots");
        }
        game.input(|input| input.fire = false);
        f64::from(ticks - 1) / TICK_RATE
    }
    let switch = |game: &mut Game, weapon| game.input(|input| input.weapon = weapon);
    let mut game = floating();
    game.tune(|tuning| tuning.weapon_switch = 1.0);
    game.aim(Vec3::NEG_Y);
    assert_eq!(wait(&mut game), 0.0);
    // So that only the switching is left to wait for.
    game.run(2.0);
    switch(&mut game, Weapon::Shotgun);
    assert_eq!(wait(&mut game), 1.0);
    game.run(2.0);
    // Changing your mind halfway doesn't make it any shorter.
    switch(&mut game, Weapon::Revolver);
    game.run(0.5);
    switch(&mut game, Weapon::Shotgun);
    assert_eq!(wait(&mut game), 1.0);
    game.run(2.0);
    game.tune(|tuning| tuning.weapon_switch = 0.0);
    switch(&mut game, Weapon::Revolver);
    assert_eq!(wait(&mut game), 0.0);
}

#[test]
fn an_empty_weapon_reloads_once_it_is_in_hand() {
    let mut game = out_of_rockets();
    game.tune(|tuning| tuning.weapon_switch = 1.0);
    let switch = |game: &mut Game, weapon| game.input(|input| input.weapon = weapon);
    switch(&mut game, Weapon::Shotgun);
    game.run(2.0);
    switch(&mut game, Weapon::RocketLauncher);
    game.run(1.9);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 0);
    game.run(0.2);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 1);
}

#[test]
fn rocket_jumping_beats_jumping_and_costs_some_health() {
    let mut game = standing();
    game.aim(-game.position().normalize());
    game.shoot(Weapon::RocketLauncher);
    let mut top = 0.0_f32;
    for _ in 0..(2.0 * TICK_RATE) as usize {
        game.run(1.0 / TICK_RATE);
        top = top.max(game.height(0));
    }
    assert!(top > 5.0, "only {top} m");
    let health = game.health(game.player);
    assert!((60.0..90.0).contains(&health), "{health} health left");
}

/// Someone at this place, seen from someone who fires a rocket forwards. What they lose, and
/// how fast they fly.
fn behind_the_launcher(place: Vec3) -> (f32, f32) {
    let mut game = floating();
    let eye = game.position() + game.get::<Rotation>().0 * Vec3::Y * player::EYE_OFFSET;
    let other = game.add_target(eye + place);
    game.aim(Vec3::NEG_Z);
    game.shoot(Weapon::RocketLauncher);
    game.run(1.0 / TICK_RATE);
    assert_eq!(game.health(game.player), 100.0);
    assert_eq!(game.velocity(), Vec3::ZERO);
    (100.0 - game.health(other), game.speed_of(other))
}

#[test]
fn the_back_blast_hurts_whoever_is_behind() {
    let (close, pushed) = behind_the_launcher(Vec3::Z * 2.0);
    let (further, _) = behind_the_launcher(Vec3::Z * 3.5);
    println!("{close:.0} damage at 2 m, {further:.0} at 3.5 m, {pushed:.1} m/s");
    assert!(close > further && further > 3.0 && close < 40.0 && pushed > 3.0);
    for safe in [
        Vec3::Z * 6.0,
        Vec3::X * 2.5,
        Vec3::new(2.5, 0.0, 1.5),
        Vec3::Y * 3.0,
    ] {
        assert_eq!(behind_the_launcher(safe).0, 0.0, "{safe}");
    }
}

/// Presses the key for a moment, and waits until the burst is over.
fn burst(game: &mut Game) {
    game.input(|input| input.pak = true);
    game.run(0.1);
    game.input(|input| input.pak = false);
    game.run(0.2);
}

#[test]
fn a_burst_pushes_where_the_keys_point_by_exactly_the_set_speed() {
    let look = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(0.4);
    let keys = [
        (Vec2::ZERO, Vec3::NEG_Z),
        (Vec2::Y, Vec3::NEG_Z),
        (Vec2::NEG_Y, Vec3::Z),
        (Vec2::X, Vec3::X),
        (Vec2::new(-1.0, 1.0), Vec3::new(-1.0, 0.0, -1.0).normalize()),
    ];
    for (movement, expected) in keys {
        let mut game = floating();
        game.input(|input| (input.look, input.movement) = (look, movement));
        let before = game.velocity();
        burst(&mut game);
        let push = game.velocity() - before;
        let off = push.distance(look * expected * Tuning::default().pak_push);
        assert!(off < 0.01, "{movement}: {push}");
    }
}

#[test]
fn charges_run_out_and_come_back() {
    let mut game = floating();
    // It drifts for minutes, and dying would fill up the charges.
    game.tune(|tuning| tuning.arena_radius = 100_000.0);
    let push = Tuning::default().pak_push;
    let bursts = |game: &mut Game, presses: usize| {
        let before = game.velocity();
        for _ in 0..presses {
            burst(game);
        }
        (game.velocity().distance(before) / push).round()
    };
    assert_eq!(bursts(&mut game, 4), 1.0);
    let refill = f64::from(Tuning::default().pak_refill);
    game.run(refill * 0.7);
    assert_eq!(bursts(&mut game, 2), 0.0);
    game.run(refill * 0.4);
    assert_eq!(bursts(&mut game, 2), 1.0);

    // With room for two, they come back one after the other.
    game.tune(|tuning| tuning.pak_charges = 2.0);
    game.run(30.0);
    assert_eq!(bursts(&mut game, 4), 2.0);
    game.run(refill);
    assert_eq!(bursts(&mut game, 2), 1.0);
    // Never more than there's room for.
    game.run(30.0);
    assert_eq!(bursts(&mut game, 4), 2.0);

    game.run(30.0);
    let before = game.velocity();
    game.input(|input| input.pak = true);
    game.run(3.0);
    assert_eq!(game.health(game.player), FULL_HEALTH);
    let gained = game.velocity().distance(before);
    assert!((gained - push).abs() < 0.01, "holding it gave {gained} m/s");
    game.input(|input| input.pak = false);

    game.tune(|tuning| tuning.pak_charges = 0.0);
    game.run(30.0);
    assert_eq!(bursts(&mut game, 3), 0.0);
}

/// The host gives them in the middle of a refill.
#[test]
fn upgrades_add_a_charge_and_halve_the_wait() {
    let mut game = floating();
    game.tune(|tuning| tuning.arena_radius = 100_000.0);
    let tuning = Tuning::default();
    let charges = |game: &Game| {
        let tick = *game.app.world().resource::<CurrentTick>();
        game.get::<Pak>().charges(tick, &tuning)
    };
    burst(&mut game);
    game.run(f64::from(tuning.pak_refill) / 2.0 - 0.3);
    let tick = *game.app.world().resource::<CurrentTick>();
    let mut pak = game.get::<Pak>();
    assert!((charges(&game) - 0.5).abs() < 0.02);
    pak.speed_up(tick, &tuning);
    game.set(pak);
    assert!((charges(&game) - 0.5).abs() < 0.02, "nothing is lost");
    game.run(f64::from(tuning.pak_item_refill) / 2.0 + 0.1);
    assert_eq!(charges(&game), 1.0);
    let mut pak = game.get::<Pak>();
    pak.add_extra();
    game.set(pak);
    assert_eq!(charges(&game), 2.0);
    let before = game.velocity();
    (0..3).for_each(|_| burst(&mut game));
    let gained = game.velocity().distance(before) / tuning.pak_push;
    assert_eq!(gained.round(), 2.0);
}

#[test]
fn pressing_again_during_a_burst_gives_two_whole_ones() {
    let mut game = floating();
    game.tune(|tuning| tuning.pak_charges = 2.0);
    let before = game.velocity();
    for pressed in [true, false, true] {
        game.input(|input| input.pak = pressed);
        game.run(0.05);
    }
    game.run(1.0);
    let gained = game.velocity().distance(before);
    let expected = 2.0 * Tuning::default().pak_push;
    assert!((gained - expected).abs() < 0.01, "{gained} m/s");
}

#[test]
fn holding_the_key_through_a_respawn_saves_the_charge() {
    let mut game = floating();
    game.input(|input| input.pak = true);
    game.set(Position(Vec3::X * 400.0));
    game.run(f64::from(Tuning::default().respawn_delay) + 1.5);
    let tick = *game.app.world().resource::<CurrentTick>();
    let tuning = Tuning::default();
    let charges = game.get::<Pak>().charges(tick, &tuning);
    assert_eq!(
        (charges, game.get::<Pak>().burst),
        (tuning.pak_charges, None)
    );
}

#[test]
fn a_burst_on_the_ground_goes_along_it() {
    let mut game = standing();
    // Away from the middle of the asteroid is down here. Looking at the ground.
    let up = game.position().normalize();
    let ahead = Transform::default().looking_to(Vec3::X - up * 0.8, up);
    game.input(|input| (input.look, input.movement) = (ahead.rotation, Vec2::Y));
    game.input(|input| input.pak = true);
    game.run(0.2);
    let speed = game.velocity().length();
    let least = Tuning::default().pak_push;
    assert!(speed > least, "only {speed} m/s");
    assert!(game.height(0) < 0.3, "{} m up", game.height(0));
}

/// Each way of moving needs a reason. The jump pak is free, so it must not be the best.
#[test]
fn rocket_jumps_go_higher_than_the_jump_pak() {
    let highest = |start: fn(&mut Game)| {
        let mut game = standing();
        game.input(|input| input.look = Quat::from_rotation_arc(Vec3::NEG_Z, Vec3::NEG_Y));
        game.input(|input| input.jump = true);
        start(&mut game);
        game.input(|input| (input.jump, input.fire) = (false, false));
        (0..300)
            .map(|_| {
                game.run(1.0 / TICK_RATE);
                game.height(0)
            })
            .fold(0.0, f32::max)
    };
    let jump = highest(|game| game.run(0.1));
    let pak = highest(|game| {
        game.input(|input| input.pak = true);
        game.run(0.1);
    });
    // More than anyone starts with, but a server can allow it.
    let both = highest(|game| {
        game.tune(|tuning| tuning.pak_charges = 2.0);
        for pressed in [true, false, true] {
            game.input(|input| input.pak = pressed);
            game.run(0.05);
        }
        game.run(0.1);
    });
    let rocket = highest(|game| {
        game.input(|input| {
            input.look = Quat::from_rotation_arc(Vec3::NEG_Z, Vec3::Y);
            input.fire = true;
        });
        game.run(0.1);
    });
    println!(
        "jump {jump:.1} m, with a burst {pak:.1} m, with both bursts {both:.1} m, with a \
         rocket {rocket:.1} m"
    );
    assert!(pak > jump * 2.0 && rocket > pak * 2.0 && rocket > both);
}

/// Below the big asteroid with the boots off. It's straight up from there.
fn below(distance: f32, velocity: Vec3) -> Game {
    let mut game = Game::new(Vec3::NEG_Y * (30.0 + distance), velocity);
    game.input(|input| input.boots = false);
    game.aim(Vec3::Y);
    game
}

fn hook(game: &mut Game) -> bool {
    game.input(|input| input.grapple = true);
    game.run(0.05);
    game.get::<Grapple>().hook.is_some()
}

#[test]
fn swinging_around_turns_you_without_costing_speed() {
    for speed in [5.0, 25.0, 50.0] {
        let mut game = below(20.0, Vec3::X * speed);
        assert!(hook(&mut game));
        while game.velocity().x > 0.0 {
            game.run(1.0 / TICK_RATE);
            let hook = game.get::<Grapple>().hook.expect("let go too early");
            let away = game.position().distance(hook.at);
            // Around 19 m, as the rope starts at the middle of the body.
            assert!((away - hook.length.unwrap()).abs() < 0.1, "{away} m");
        }
        let now = game.velocity().length();
        println!("{now:.2} of {speed} m/s left after a quarter turn");
        assert!((now - speed).abs() < 0.01 * speed);
        // Letting go changes nothing.
        let before = game.velocity();
        game.input(|input| input.grapple = false);
        game.run(0.1);
        assert!(game.velocity().distance(before) < 0.01);
    }
}

/// Flying towards something and past it.
#[test]
fn the_rope_gets_its_length_at_the_closest_point() {
    let mut game = Game::new(Vec3::new(-18.0, -42.0, 0.0), Vec3::X * 25.0);
    game.input(|input| input.boots = false);
    game.aim(Vec3::NEG_Y * 30.0 - game.position());
    assert!(hook(&mut game));
    game.run(0.3);
    assert_eq!(game.get::<Grapple>().hook.unwrap().length, None);
    assert!(game.velocity().distance(Vec3::X * 25.0) < 0.01);
    game.run(0.6);
    let length = |game: &Game| game.get::<Grapple>().hook.unwrap().length.unwrap();
    let first = length(&game);
    assert!((11.0..13.0).contains(&first), "{first} m");
    assert!((game.velocity().length() - 25.0).abs() < 0.2);

    // Getting closer makes it loose, but not shorter.
    let towards = (game.get::<Grapple>().hook.unwrap().at - game.position()).normalize();
    game.set(LinearVelocity(towards * 10.0));
    game.run(0.3);
    game.set(LinearVelocity(-towards * 10.0));
    game.run(0.1);
    assert!(game.velocity().distance(-towards * 10.0) < 0.01);
    assert_eq!(length(&game), first);
}

/// Passing below the big asteroid, 8 m from it.
#[test]
fn hooking_on_to_the_far_edge_takes_you_further_around() {
    let turned = |speed: f32, edge: f32| {
        let mut game = below(8.0, Vec3::X * speed);
        // From straight up to the edge, as seen from there.
        let widest = (30.0_f32 / 38.0).asin();
        let angle = edge * widest;
        game.aim(Vec3::new(angle.sin(), angle.cos(), 0.0));
        let mut before = game.velocity();
        assert!(hook(&mut game));
        let mut angle = 0.0;
        while game.get::<Grapple>().hook.is_some() && game.height(0) > 0.1 {
            game.run(1.0 / TICK_RATE);
            angle += before.angle_between(game.velocity()).to_degrees();
            before = game.velocity();
        }
        let height = game.height(0);
        println!(
            "{speed} m/s, {edge} of the way to the edge: {angle:.0} degrees, {height:.1} m up"
        );
        angle
    };
    for speed in [25.0, 50.0] {
        let (middle, edge) = (turned(speed, 0.0), turned(speed, 0.95));
        assert!(middle > 85.0 && edge > middle + 20.0);
    }
}

#[test]
fn hooking_on_to_something_behind_you_stops_you() {
    let mut game = below(15.0, Vec3::NEG_Y * 30.0);
    assert!(hook(&mut game));
    game.run(3.0);
    assert!(game.velocity().length() < 0.5, "{}", game.velocity());
    assert!(game.height(0) < 20.0);
}

#[test]
fn the_grapple_has_its_limits() {
    let range = Tuning::default().grapple_range;
    // Too far, until you get close enough. The key can stay down for that.
    let mut game = below(range + 5.0, Vec3::Y * 10.0);
    assert!(!hook(&mut game));
    game.run(1.0);
    assert!(game.get::<Grapple>().hook.is_some());

    // After letting go, it takes a while.
    game.input(|input| input.grapple = false);
    game.run(0.1);
    assert!(!hook(&mut game));
    game.run(f64::from(Tuning::default().grapple_delay));
    assert!(game.get::<Grapple>().hook.is_some());

    // Nothing to hold on to.
    let mut game = below(15.0, Vec3::ZERO);
    game.aim(Vec3::X);
    assert!(!hook(&mut game));

    let mut game = below(15.0, Vec3::ZERO);
    game.tune(|tuning| tuning.grapple_range = 0.0);
    assert!(!hook(&mut game));
}

#[test]
fn the_rope_goes_through_players_but_not_through_asteroids() {
    let mut game = below(15.0, Vec3::ZERO);
    game.add_dummy(Vec3::NEG_Y * 38.0);
    assert!(hook(&mut game));
    let hooked = game.get::<Grapple>().hook.unwrap().at;
    assert!(hooked.distance(Vec3::NEG_Y * 30.0) < 0.5, "{hooked}");

    // Behind the next one.
    let next = &test_map().asteroids[1];
    let behind = next.position + (next.position - hooked).normalize() * (next.radius + 5.0);
    game.set(Position(behind));
    game.run(0.1);
    assert_eq!(game.get::<Grapple>().hook, None);
}

#[test]
fn hooking_on_while_standing_does_not_make_the_ground_slippery() {
    let mut game = standing();
    let up = game.position().normalize();
    game.aim(Vec3::X - up * 0.37);
    assert!(hook(&mut game));
    game.input(|input| input.movement = Vec2::NEG_Y);
    game.run(0.3);
    assert!(game.get::<Grounded>().0);
    game.input(|input| input.movement = Vec2::ZERO);
    game.run(1.0);
    assert!(game.velocity().length() < 0.1);
}

/// The grapple costs nothing, so it must not be a way to get fast.
#[test]
fn the_grapple_never_makes_you_faster() {
    for speed in [10.0, 40.0] {
        let mut game = below(12.0, Vec3::X * speed);
        let mut hooks = 0;
        let mut before = game.velocity().length();
        for tick in 0..(20.0 * TICK_RATE) as u32 {
            // A hook every 1.5 seconds, always at the closest asteroid.
            let towards = (test_map().asteroids.iter())
                .map(|it| (it.position - game.position(), it.radius))
                .min_by(|(a, r), (b, s)| (a.length() - r).total_cmp(&(b.length() - s)))
                .unwrap()
                .0;
            game.aim(towards + towards.any_orthogonal_vector().normalize() * 5.0);
            let was_free = game.get::<Grapple>().hook.is_none();
            game.input(|input| input.grapple = tick % 96 < 25);
            game.run(1.0 / TICK_RATE);
            hooks += u32::from(was_free && game.get::<Grapple>().hook.is_some());
            let now = game.velocity().length();
            assert!(now < before + 0.01, "from {before} to {now} m/s");
            before = now;
        }
        println!("{hooks} hooks, from {speed} to {before:.1} m/s");
        assert!(hooks > 0);
    }
}

#[test]
fn rockets_hit_what_they_are_aimed_at_even_when_very_fast() {
    for speed in [50.0, 1500.0] {
        let mut game = floating();
        game.tune(|tuning| tuning.rocket_speed = speed);
        let dummy = game.add_dummy(Vec3::new(40.0, -100.0, 0.0));
        game.app
            .world_mut()
            .get_mut::<PlayerInput>(dummy)
            .unwrap()
            .boots = false;
        game.aim_at(dummy);
        game.shoot(Weapon::RocketLauncher);
        game.run(1.0);
        assert_eq!(game.in_flight(), 0);
        let health = game.health(dummy);
        assert!(
            (health - 10.0).abs() < 1.0,
            "{health} health at {speed} m/s"
        );
        assert!(game.speed_of(dummy) > 15.0, "barely moved at {speed} m/s");
    }
}

#[test]
fn rockets_do_not_go_through_asteroids() {
    let mut game = floating();
    game.tune(|tuning| tuning.rocket_speed = 3000.0);
    // Safe behind the big asteroid, in the line of fire.
    let dummy = game.add_dummy(Vec3::Y * (30.0 + RADIUS));
    game.aim(Vec3::Y);
    game.shoot(Weapon::RocketLauncher);
    game.run(0.5);
    assert_eq!(game.in_flight(), 0);
    assert_eq!(game.health(dummy), FULL_HEALTH);
}

#[test]
fn rockets_fired_into_space_disappear() {
    let mut game = floating();
    game.aim(Vec3::NEG_Y);
    game.shoot(Weapon::RocketLauncher);
    game.run(1.0);
    assert_eq!(game.in_flight(), 1);
    game.run(8.0);
    assert_eq!(game.in_flight(), 0);
}

fn left_in(game: &Game, weapon: Weapon) -> u32 {
    let tuning = game.app.world().resource::<Tuning>();
    game.get::<Gun>().loaded(weapon, tuning).unwrap().0
}

#[test]
fn an_empty_gun_reloads_by_itself() {
    for weapon in [Weapon::RocketLauncher, Weapon::Shotgun, Weapon::Revolver] {
        let mut game = floating();
        // Enough to count the shots, but not to leave the arena.
        game.tune(|tuning| {
            tuning.shotgun_recoil = 0.5;
            tuning.revolver_recoil = 0.5;
        });
        game.aim(Vec3::Y);
        let full = left_in(&game, weapon);
        game.input(|input| {
            input.weapon = weapon;
            input.fire = true;
        });
        let mut ticks = 0;
        while game.get::<Gun>().reload.is_none() {
            game.run(1.0 / TICK_RATE);
            ticks += 1;
            assert!(ticks < 1000, "{weapon:?} never ran out");
        }
        assert_eq!(left_in(&game, weapon), 0);
        let speed = game.velocity().length();
        let tuning = Tuning::default();
        // For one rocket or shell, or the whole belt.
        let takes = f64::from(match weapon {
            Weapon::RocketLauncher => tuning.rocket_reload,
            Weapon::Shotgun => tuning.shotgun_reload,
            Weapon::Revolver => tuning.revolver_reload,
            Weapon::Hammer => unreachable!("it's never empty"),
        });
        game.run(takes - 0.1);
        assert_eq!(
            game.velocity().length(),
            speed,
            "{weapon:?} fired while reloading"
        );
        game.run(0.2);
        // It goes on by itself, as the trigger is still held.
        assert!(game.velocity().length() > speed || weapon == Weapon::RocketLauncher);
        let loaded = if weapon.loads_one_by_one() { 1 } else { full };
        assert_eq!(left_in(&game, weapon), loaded - 1);
        println!(
            "{weapon:?}: empty after {:.1} s",
            f64::from(ticks) / TICK_RATE
        );
    }
}

/// Floating with an empty rocket launcher, and the trigger let go of.
fn out_of_rockets() -> Game {
    let mut game = floating();
    game.aim(Vec3::NEG_Y);
    game.input(|input| input.fire = true);
    while game.get::<Gun>().reload.is_none() {
        game.run(1.0 / TICK_RATE);
    }
    game.input(|input| input.fire = false);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 0);
    game
}

#[test]
fn rockets_go_in_one_at_a_time() {
    let mut game = out_of_rockets();
    game.run(0.5);
    for loaded in 0..4 {
        assert_eq!(left_in(&game, Weapon::RocketLauncher), loaded);
        assert!(game.get::<Gun>().reload.is_some());
        game.run(1.0);
    }
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 4);
    assert_eq!(game.get::<Gun>().reload, None);
}

#[test]
fn shooting_interrupts_loading_rockets() {
    let mut game = out_of_rockets();
    // There's nothing to shoot yet, and trying doesn't make it take longer.
    game.run(0.5);
    game.shoot(Weapon::RocketLauncher);
    assert!(!game.has_just_fired());
    game.run(2.0);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 2);
    game.shoot(Weapon::RocketLauncher);
    assert!(game.has_just_fired());
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 1);
    // It doesn't go on until you ask.
    assert_eq!(game.get::<Gun>().reload, None);
    game.run(2.0);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 1);
    game.input(|input| input.reload = true);
    game.run(0.1);
    game.input(|input| input.reload = false);
    game.run(3.0);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 4);
}

#[test]
fn fewer_rockets_after_a_change_of_settings_still_load() {
    let mut game = out_of_rockets();
    game.tune(|tuning| tuning.rocket_magazine = 2.0);
    game.run(1.1);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 1);
    game.run(1.0);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 2);
}

#[test]
fn a_tap_reloads_unless_the_magazine_is_full() {
    let mut game = floating();
    let tap = |game: &mut Game| {
        game.input(|input| input.reload = true);
        game.run(1.0 / TICK_RATE);
        game.input(|input| input.reload = false);
        game.run(1.0 / TICK_RATE);
    };
    game.aim(Vec3::Y);
    game.input(|input| input.weapon = Weapon::Shotgun);
    tap(&mut game);
    assert_eq!(game.get::<Gun>().reload, None);
    game.shoot(Weapon::Shotgun);
    assert_eq!(left_in(&game, Weapon::Shotgun), 1);
    tap(&mut game);
    assert!(game.get::<Gun>().reload.is_some());
    game.run(2.0);
    assert_eq!(left_in(&game, Weapon::Shotgun), 2);
    assert_eq!(game.get::<Gun>().reload, None);
}

#[test]
fn switching_weapons_cancels_reloading() {
    let mut game = floating();
    game.aim(Vec3::Y);
    game.shoot(Weapon::Shotgun);
    game.input(|input| input.reload = true);
    game.run(0.5);
    game.input(|input| {
        input.reload = false;
        input.weapon = Weapon::Revolver;
    });
    game.run(2.0);
    assert_eq!(game.get::<Gun>().reload, None);
    // Nothing was gained by waiting with another weapon in hand.
    assert_eq!(left_in(&game, Weapon::Shotgun), 1);
    game.shoot(Weapon::Revolver);
    assert_eq!(left_in(&game, Weapon::Revolver), 5);

    // Rockets that are already in stay in.
    let mut game = out_of_rockets();
    game.run(2.5);
    game.input(|input| input.weapon = Weapon::Shotgun);
    game.run(2.0);
    assert_eq!(game.get::<Gun>().reload, None);
    assert_eq!(left_in(&game, Weapon::RocketLauncher), 2);
}

#[test]
fn a_magazine_of_zero_never_runs_out() {
    let mut game = floating();
    game.tune(|tuning| tuning.revolver_magazine = 0.0);
    game.aim(Vec3::Y);
    game.input(|input| {
        input.weapon = Weapon::Revolver;
        input.fire = true;
        input.reload = true;
    });
    game.run(6.0);
    assert_eq!(game.get::<Gun>().reload, None);
    // It has been shooting all the time.
    let shots = game.velocity().length() / Tuning::default().revolver_recoil;
    assert!((shots - 12.5).abs() < 1.5, "{shots} shots");
}

/// Damage the shotgun does to someone with this much space between the two bodies.
fn shotgun_damage_at(gap: f32, pellet_speed: f32) -> f32 {
    let mut game = floating();
    game.tune(|tuning| tuning.shotgun_speed = pellet_speed);
    let dummy = game.add_target(Vec3::new(gap + 2.0 * RADIUS, -100.0, 0.0));
    game.aim_at(dummy);
    game.shoot(Weapon::Shotgun);
    if pellet_speed > 0.0 {
        game.run(f64::from(gap / pellet_speed) + 0.1);
    }
    FULL_HEALTH - game.health(dummy)
}

#[test]
fn the_shotgun_is_for_close_range() {
    for speed in [0.0, Tuning::default().shotgun_speed] {
        let damage = [1.0, 12.0, 25.0, 60.0].map(|gap| shotgun_damage_at(gap, speed));
        assert_eq!(damage[0], 12.0 * Tuning::default().shotgun_damage);
        let falls = damage.is_sorted_by(|near, far| near > far);
        assert!(falls, "{damage:?} at {speed} m/s");
    }
}

#[test]
fn flying_pellets_hit_as_hard_as_instant_ones() {
    for gap in [1.0, 12.0] {
        let mut game = floating();
        let dummy = game.add_target(Vec3::new(gap + 2.0 * RADIUS, -100.0, 0.0));
        game.aim_at(dummy);
        game.shoot(Weapon::Shotgun);
        game.run(0.3);
        assert_eq!(
            FULL_HEALTH - game.health(dummy),
            shotgun_damage_at(gap, 0.0),
            "at {gap} m"
        );
        // Those that missed are still on their way, but not forever.
        game.run(1.0);
        assert_eq!(game.in_flight(), 0);
    }
}

#[test]
fn bullets_only_hit_someone_who_moves_if_you_aim_ahead_of_them() {
    const SPEED: f32 = 20.0;
    const AWAY: f32 = 30.0;
    for ahead in [false, true] {
        let mut game = floating();
        let dummy = game.add_dummy(Vec3::new(AWAY, -100.0, 0.0));
        let world = game.app.world_mut();
        world.get_mut::<PlayerInput>(dummy).unwrap().boots = false;
        world.get_mut::<LinearVelocity>(dummy).unwrap().0 = Vec3::Z * SPEED;
        let eye = game.position() + game.get::<Rotation>().0 * Vec3::Y * player::EYE_OFFSET;
        let at = game.app.world().get::<Position>(dummy).unwrap().0;
        let flight = AWAY / Tuning::default().revolver_speed;
        let lead = Vec3::Z * SPEED * flight * f32::from(u8::from(ahead));
        game.aim(at + lead - eye);
        game.shoot(Weapon::Revolver);
        game.run(1.0);
        assert_eq!(game.health(dummy) < FULL_HEALTH, ahead, "ahead: {ahead}");
    }
}

#[test]
fn bullets_fly_far_but_not_forever() {
    let mut game = floating();
    let dummy = game.add_dummy(Vec3::new(150.0, -100.0, 0.0));
    let world = game.app.world_mut();
    world.get_mut::<PlayerInput>(dummy).unwrap().boots = false;
    world.get_mut::<LinearVelocity>(dummy).unwrap().0 = Vec3::ZERO;
    game.aim_at(dummy);
    game.shoot(Weapon::Revolver);
    game.run(1.5);
    assert_eq!(game.health(dummy), 80.0);

    // Until they've flown 160 m.
    let flies = f64::from(160.0 / Tuning::default().revolver_speed);
    game.aim(Vec3::NEG_X);
    game.shoot(Weapon::Revolver);
    game.run(flies - 0.15);
    assert_eq!(game.in_flight(), 1);
    game.run(0.3);
    assert_eq!(game.in_flight(), 0);
}

/// With perfect aim, at someone who stays where they are.
fn damage_per_second(weapon: Weapon, gap: f32, reloading: bool) -> f32 {
    // With reloading, long enough for several magazines.
    let seconds = if reloading { 40.0 } else { 9.0 };
    let mut game = floating();
    game.tune(|tuning| {
        for push in [
            &mut tuning.rocket_knockback,
            &mut tuning.shotgun_knockback,
            &mut tuning.shotgun_recoil,
            &mut tuning.revolver_knockback,
            &mut tuning.revolver_recoil,
        ] {
            *push = 0.0;
        }
        if !reloading {
            tuning.rocket_magazine = 0.0;
            tuning.shotgun_magazine = 0.0;
            tuning.revolver_magazine = 0.0;
        }
    });
    let dummy = game.add_target(Vec3::new(gap + 2.0 * RADIUS, -100.0, 0.0));
    let world = game.app.world_mut();
    world.get_mut::<Health>(dummy).unwrap().0 = 100_000.0;
    game.aim_at(dummy);
    game.input(|input| {
        input.weapon = weapon;
        input.fire = true;
    });
    game.run(seconds);
    (100_000.0 - game.health(dummy)) / seconds as f32
}

#[test]
fn the_revolver_wins_at_a_distance_and_the_shotgun_up_close() {
    for gap in [2.0, 5.0, 10.0, 15.0, 30.0, 60.0] {
        let [_, shotgun, revolver, _] = Weapon::ALL.map(|it| damage_per_second(it, gap, false));
        let all = Weapon::ALL.map(|it| damage_per_second(it, gap, true));
        println!(
            "at {gap} m: shotgun {shotgun:.0} a second, revolver {revolver:.0}. With \
             reloading, rockets, shotgun, revolver and hammer: {all:.0?}"
        );
        if gap <= 5.0 {
            assert!(shotgun > revolver * 1.3);
        }
        if gap >= 30.0 {
            assert!(revolver > shotgun * 1.3);
        }
    }
}

#[test]
fn rockets_and_the_revolver_push_less_than_the_shotgun() {
    let [rockets, shotgun, revolver, _] = Weapon::ALL.map(|weapon| {
        let mut game = floating();
        game.aim(Vec3::NEG_Y);
        game.input(|input| {
            input.weapon = weapon;
            input.fire = true;
        });
        let mut speeds = Vec::new();
        // Not longer, or you would fly into the big asteroid.
        for _ in 0..3 {
            game.run(0.9);
            speeds.push(game.velocity().length());
        }
        println!("{weapon:?}: m/s after every 0.9 s of holding fire: {speeds:.0?}");
        speeds[2]
    });
    assert!(rockets.max(revolver) < shotgun);
}

#[test]
fn dying_respawns_you_at_home_with_full_health() {
    let mut game = standing();
    let dummy = game.add_dummy(Vec3::new(0.0, -30.0 - RADIUS, 0.0) + Vec3::X * 6.0);
    let home = game.app.world().get::<Position>(dummy).unwrap().0;
    game.tune(|tuning| tuning.rocket_damage = 150.0);
    game.aim_at(dummy);
    game.shoot(Weapon::RocketLauncher);
    game.run(0.5);
    let world = game.app.world();
    assert!(world.get::<Dead>(dummy).is_some(), "should be dead");
    game.run(f64::from(Tuning::default().respawn_delay));
    let world = game.app.world();
    assert!(world.get::<Dead>(dummy).is_none(), "should be back");
    assert_eq!(game.health(dummy), FULL_HEALTH);
    let back = game.app.world().get::<Position>(dummy).unwrap().0;
    assert!(back.distance(home) < 1.5, "{} m away", back.distance(home));

    // And it can be hit again, so its collider is back too.
    game.aim_at(dummy);
    game.shoot(Weapon::RocketLauncher);
    game.run(0.5);
    assert!(game.app.world().get::<Dead>(dummy).is_some());
}

#[test]
fn fights_play_out_the_same_every_time() {
    let fight = || {
        let mut game = standing();
        let dummy = game.add_dummy(Vec3::new(5.0, -31.0, 0.0));
        game.input(|input| {
            input.movement = Vec2::ONE;
            input.jump = true;
            input.fire = true;
        });
        for second in 0..6 {
            game.input(|input| {
                input.weapon = if second % 2 == 0 {
                    Weapon::Shotgun
                } else {
                    Weapon::RocketLauncher
                };
            });
            game.aim_at(dummy);
            game.run(1.0);
        }
        let target = game.app.world().get::<Position>(dummy).unwrap().0;
        (game.position(), game.health(game.player), target)
    };
    assert_eq!(fight(), fight());
}

/// Swings the hammer at someone who floats this far in front of us, while we fly at them.
/// Held down for that many seconds. Returns the damage, and how fast they fly away.
fn hammer_hit(gap: f32, speed: f32, seconds: f64) -> (f32, f32) {
    let mut game = floating();
    let dummy = game.add_target(Vec3::new(gap + 2.0 * RADIUS, -100.0, 0.0));
    game.app.world_mut().get_mut::<Health>(dummy).unwrap().0 = 1000.0;
    game.aim_at(dummy);
    game.app
        .world_mut()
        .get_mut::<LinearVelocity>(game.player)
        .unwrap()
        .0 = Vec3::X * speed;
    game.input(|input| {
        input.weapon = Weapon::Hammer;
        input.fire = true;
    });
    game.run(seconds);
    (1000.0 - game.health(dummy), game.speed_of(dummy))
}

#[test]
fn the_hammer_hits_as_hard_as_you_are_fast() {
    let close = |a: f32, b: f32| assert!((a - b).abs() < 1.0, "{a} instead of {b}");
    // Standing still, only the swing counts.
    let (damage, speed) = hammer_hit(0.5, 0.0, 0.2);
    close(damage, 25.0);
    close(speed, 12.0);
    // Flying past with it held out, only your own speed does.
    let (damage, speed) = hammer_hit(25.0, 35.0, 1.0);
    close(damage, 87.5);
    assert!(speed > 40.0, "{speed}");
    // Also if you only just touch them.
    let mut game = floating();
    let dummy = game.add_target(Vec3::new(20.0, -100.0, 1.7));
    game.aim(Vec3::X);
    game.input(|input| (input.weapon, input.fire) = (Weapon::Hammer, true));
    game.run(0.5);
    let world = game.app.world_mut();
    world.get_mut::<LinearVelocity>(game.player).unwrap().0 = Vec3::X * 20.0;
    game.run(1.2);
    close(FULL_HEALTH - game.health(dummy), 50.0);
    // Both at once is more than anyone has.
    let (damage, _) = hammer_hit(2.0, 35.0, 0.2);
    close(damage, 112.5);
    // Held out against someone while you barely move, it does nothing.
    let (damage, _) = hammer_hit(6.0, 5.0, 1.5);
    close(damage, 0.0);
    // Too far away.
    let (damage, _) = hammer_hit(4.0, 0.0, 0.5);
    close(damage, 0.0);
}

#[test]
fn a_hammer_hit_uses_up_the_press_and_the_wait() {
    let mut game = floating();
    let dummy = game.add_target(Vec3::new(0.5 + 2.0 * RADIUS, -100.0, 0.0));
    game.tune(|tuning| tuning.hammer_knockback = 0.0);
    game.aim_at(dummy);
    game.input(|input| {
        input.weapon = Weapon::Hammer;
        input.fire = true;
    });
    game.run(2.0);
    assert_eq!(game.health(dummy), 75.0, "one press, one hit");
    let tap = |game: &mut Game| {
        for fire in [false, true] {
            game.input(|input| input.fire = fire);
            game.run(2.0 / TICK_RATE);
        }
    };
    tap(&mut game);
    assert_eq!(game.health(dummy), 50.0);
    tap(&mut game);
    assert_eq!(game.health(dummy), 50.0, "too soon");

    // Taking another weapon in hand is no way around the wait.
    let mut game = floating();
    game.tune(|tuning| tuning.weapon_switch = 0.0);
    let dummy = game.add_target(Vec3::new(0.5 + 2.0 * RADIUS, -100.0, 0.0));
    game.aim(Vec3::Y);
    game.shoot(Weapon::RocketLauncher);
    game.aim_at(dummy);
    game.input(|input| {
        input.weapon = Weapon::Hammer;
        input.fire = true;
    });
    game.run(0.3);
    assert_eq!(game.health(dummy), FULL_HEALTH);
}
