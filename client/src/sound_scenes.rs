//! Plays short scenes with the real simulation and writes what you'd hear to files. For
//! listening and measuring outside the game, as no test ever plays anything out loud:
//! `cargo test -p orbifrag write_scenes -- --ignored`

use std::path::Path;

use avian3d::prelude::*;
use bevy::{
    audio::Decodable, platform::collections::HashMap, prelude::*, time::TimeUpdateStrategy,
};
use orbifrag_core::{
    combat::{FULL_HEALTH, Health, Referee},
    controls::{Controls, PlayerInput},
    map::Map,
    player::{self, EYE_OFFSET, LocalPlayer, Player},
    simulation::{self, CurrentTick, STEPS, TickRate},
    weapons::{InFlight, Weapon},
    windowless,
};

use crate::{
    effects::RocketModel,
    music::{Conductor, Style},
    play::Mode,
    settings::LocalSettings,
    sound::{self, Played},
    soundtrack,
    synth::{self, Sound},
    voice::{Desk, Mixing},
};

/// Who is who in a scene. The first one is you.
struct Scene {
    app: App,
    players: Vec<Entity>,
    ears: Ears,
    heard: Vec<[f32; 2]>,
    /// When each sound started, in seconds, and where, as seen from your head.
    played: Vec<(f32, Sound, Option<Vec3>)>,
    notes: Vec<(f32, &'static str)>,
}

/// What every scene runs at.
const TICK_RATE: f64 = STEPS as f64;

impl Scene {
    fn new(places: &[Vec3]) -> Self {
        Self::build(places, None)
    }

    /// With the game's music under it, which starts calm.
    fn with_music(places: &[Vec3], calm: Style) -> Self {
        Self::build(places, Some(calm))
    }

    fn build(places: &[Vec3], music: Option<Style>) -> Self {
        let mut app = App::new();
        app.add_plugins((
            windowless::plugin,
            AssetPlugin::default(),
            simulation::plugin,
            sound::listening,
        ))
        .insert_resource(LocalSettings {
            volume: 1.0,
            ..default()
        })
        .init_resource::<Controls>()
        .init_resource::<Referee>()
        .add_systems(FixedFirst, |mut tick: ResMut<CurrentTick>| tick.0 += 1)
        .add_systems(Update, (follow, fly_rockets))
        .insert_resource(TimeUpdateStrategy::ManualDuration(
            TickRate::default().tick_length(),
        ));
        if let Some(calm) = music {
            app.add_plugins(soundtrack::listening)
                .insert_resource(Mode::Solo);
            app.world()
                .resource::<Desk>()
                .start_music(Conductor::new(calm));
        }
        app.finish();
        app.cleanup();
        app.world_mut()
            .spawn((Camera3d::default(), Transform::default()));
        app.update();
        let players: Vec<_> = (places.iter().enumerate())
            .map(|(i, place)| {
                let mut player = app.world_mut().spawn(player::body(*place));
                if i == 0 {
                    player.insert(LocalPlayer);
                }
                player.id()
            })
            .collect();
        for _ in 0..2 {
            app.update();
        }
        Self {
            app,
            players,
            ears: Ears::default(),
            heard: Vec::new(),
            played: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn get<C: Component + Clone>(&self, who: usize) -> C {
        let found = self.app.world().get::<C>(self.players[who]);
        found.unwrap().clone()
    }

    fn set(&mut self, who: usize, component: impl Component) {
        let player = self.players[who];
        self.app.world_mut().entity_mut(player).insert(component);
    }

    fn input(&mut self, who: usize, change: impl FnOnce(&mut PlayerInput)) {
        let mut input: PlayerInput = self.get(who);
        change(&mut input);
        if who == 0 {
            self.app.world_mut().resource_mut::<Controls>().0 = input.clone();
        }
        self.set(who, input);
    }

    fn aim(&mut self, who: usize, at: Vec3) {
        let from = self.get::<Position>(who).0;
        let up = self.get::<Rotation>(who).0 * Vec3::Y;
        let look = Transform::default().looking_to(at - from - up * EYE_OFFSET, up);
        self.input(who, |input| input.look = look.rotation);
    }

    fn aim_at(&mut self, who: usize, target: usize) {
        self.aim(who, self.get::<Position>(target).0);
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * TICK_RATE).round() as usize {
            self.app.update();
            let now = self.seconds();
            let ears = self.get::<Position>(0).0;
            let look = self.get::<PlayerInput>(0).look.inverse();
            let new = std::mem::take(&mut self.app.world_mut().resource_mut::<Played>().0);
            let new = (new.into_iter())
                .map(|(sound, place)| (now, sound, place.map(|it| look * (it - ears))));
            self.played.extend(new);
            let wanted = self.heard.len() as f64 + f64::from(synth::RATE) / TICK_RATE;
            let count = wanted.round() as usize - self.heard.len();
            let heard = self.ears.listen(self.app.world_mut(), count);
            self.heard.extend(heard);
        }
    }

    fn seconds(&self) -> f32 {
        self.heard.len() as f32 / synth::RATE as f32
    }

    /// Notes when something starts, for a list to read while listening.
    fn note(&mut self, what: &'static str) {
        self.notes.push((self.seconds(), what));
    }

    /// The notes, along with what really happened.
    fn list(&self) -> String {
        /// In seconds. What goes on and on is only listed once.
        const GOES_ON: f32 = 1.5;

        let mut lines = self.notes.clone();
        let mut last = HashMap::new();
        for (time, sound, place) in &self.played {
            let what = match (sound, place) {
                (Sound::Hurt, _) => "  you're hit",
                (Sound::Alarm, _) => "  the alarm: little health left",
                (Sound::Death, None) => "  you die",
                (Sound::Kill, _) => "  you kill them",
                (Sound::Hit, _) => "  you hit them",
                (Sound::Ready, _) => "  your weapon is ready",
                (Sound::Clunk, _) => "  clunk",
                _ => continue,
            };
            let before = last.insert(what, *time);
            if before.is_none_or(|before| time - before > GOES_ON) {
                lines.push((*time, what));
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        let line = |(time, what): (f32, &str)| format!("{time:5.1} s  {what}\n");
        lines.into_iter().map(line).collect()
    }

    fn count(&self, sound: Sound) -> usize {
        self.played.iter().filter(|it| it.1 == sound).count()
    }

    fn save(&self, name: &str) {
        let folder = Path::new("../target/sounds");
        std::fs::create_dir_all(folder).unwrap();
        let samples: Vec<f32> = self.heard.iter().flatten().copied().collect();
        let peak = samples.iter().fold(0.0_f32, |peak, it| peak.max(it.abs()));
        println!("{name}: {:.1} s, peak {peak:.2}", self.seconds());
        std::fs::write(
            folder.join(format!("{name}.wav")),
            synth::wave_file(&samples, 2),
        )
        .unwrap();
    }
}

/// What networking and the camera do in the real game.
fn follow(
    mut players: Query<(&Position, &Rotation, &mut Transform), With<Player>>,
    me: Single<Entity, With<LocalPlayer>>,
    controls: Res<Controls>,
    mut camera: Single<&mut Transform, (With<Camera3d>, Without<Player>)>,
) {
    for (position, rotation, mut transform) in &mut players {
        transform.translation = position.0;
        transform.rotation = rotation.0;
    }
    if let Ok((position, rotation, _)) = players.get(*me) {
        camera.translation = position.0 + rotation.0 * Vec3::Y * EYE_OFFSET;
        camera.rotation = controls.look;
    }
}

/// Models without anything to see.
fn fly_rockets(
    mut commands: Commands,
    shooters: Query<(Entity, &InFlight)>,
    mut models: Local<HashMap<(Entity, u32), Entity>>,
    tick: Res<CurrentTick>,
) {
    let mut gone = std::mem::take(&mut *models);
    for (shooter, in_flight) in &shooters {
        for volley in &in_flight.0 {
            if volley.weapon != Weapon::RocketLauncher {
                continue;
            }
            let age = tick.0.saturating_sub(volley.fired_at) as f32 / TICK_RATE as f32;
            let course = volley.aim * Vec3::NEG_Z;
            let place = Transform::from_translation(volley.position_after(course, age))
                .looking_to(course, volley.aim * Vec3::Y);
            let key = (shooter, volley.fired_at);
            let model = match gone.remove(&key) {
                Some(model) => {
                    commands.entity(model).insert(place);
                    model
                }
                None => commands.spawn((rocket_model(shooter), place)).id(),
            };
            models.insert(key, model);
        }
    }
    for model in gone.into_values() {
        commands.entity(model).despawn();
    }
}

/// Standing on the big asteroid, this far around it from the first start, in degrees.
fn around(degrees: f32, height: f32) -> Vec3 {
    let map = Map::default();
    let start = map.start(0);
    let center = Vec3::ZERO;
    let up = (start - center).normalize();
    let axis = up.any_orthonormal_vector();
    let turned = Quat::from_axis_angle(axis, degrees.to_radians()) * up;
    center + turned * ((start - center).length() + height)
}

fn floating(scene: &mut Scene, who: usize) {
    scene.input(who, |input| input.boots = false);
    scene.set(who, LinearVelocity::ZERO);
}

/// Someone above you attacks with everything, and you shoot back.
fn duel() -> Scene {
    play_duel(Scene::new(&duelists()))
}

fn duelists() -> [Vec3; 2] {
    [around(0.0, 0.0), around(35.0, 14.0)]
}

fn play_duel(mut scene: Scene) -> Scene {
    floating(&mut scene, 1);
    scene.run(0.5);
    for (weapon, name, hold) in [
        (Weapon::RocketLauncher, "an enemy's rocket", 0.1),
        (Weapon::Shotgun, "their shotgun", 0.1),
        (Weapon::MachineGun, "their machine gun", 0.8),
    ] {
        // They take a moment to switch, which you don't hear.
        scene.set(0, Health(FULL_HEALTH));
        scene.input(1, |input| input.weapon = weapon);
        scene.run(1.1);
        floating(&mut scene, 1);
        scene.aim_at(1, 0);
        scene.note(name);
        scene.input(1, |input| input.fire = true);
        scene.run(hold);
        scene.input(1, |input| input.fire = false);
        scene.run(1.0);
    }
    scene.set(0, Health(FULL_HEALTH));
    for who in 0..2 {
        floating(&mut scene, who);
    }
    scene.input(0, |input| input.boots = true);
    for (weapon, name) in [
        (Weapon::RocketLauncher, "your rockets"),
        (Weapon::Shotgun, "switching, then your shotgun"),
        (Weapon::MachineGun, "switching, then your machine gun"),
    ] {
        scene.note(name);
        scene.aim_at(0, 1);
        scene.input(0, |input| {
            input.weapon = weapon;
            input.fire = true;
        });
        scene.run(2.2);
        scene.input(0, |input| input.fire = false);
        scene.run(0.8);
    }
    scene
}

/// Falling a long way with the boots on, landing, hopping, and going off into space.
fn landing() -> Scene {
    let mut scene = Scene::new(&[around(0.0, 60.0)]);
    floating(&mut scene, 0);
    scene.run(1.0);
    scene.note("boots on, 60 m up");
    scene.input(0, |input| input.boots = true);
    while scene.get::<player::Footing>(0).0.is_none() && scene.seconds() < 12.0 {
        scene.run(1.0 / TICK_RATE);
    }
    scene.note("landing");
    scene.run(1.5);
    scene.note("running and hopping");
    scene.input(0, |input| {
        input.movement = Vec2::Y;
        input.jump = true;
    });
    scene.run(3.0);
    scene.input(0, |input| input.jump = false);
    scene.run(1.0);
    scene.note("jump pak, boots off, gliding");
    let up = scene.get::<Rotation>(0).0 * Vec3::Y;
    let place = scene.get::<Position>(0).0;
    scene.aim(0, place + up * 10.0);
    scene.input(0, |input| input.pak = true);
    scene.run(0.1);
    scene.input(0, |input| {
        input.pak = false;
        input.boots = false;
    });
    scene.run(2.0);
    scene.note("boots on again");
    scene.input(0, |input| input.boots = true);
    scene.run(3.0);
    scene
}

/// Falling past an asteroid with the boots on, and letting go when it says so.
fn slingshot() -> Scene {
    let mut scene = Scene::new(&[around(0.0, 40.0)]);
    let up = around(0.0, 0.0).normalize();
    let aside = up.any_orthonormal_vector().cross(up);
    scene.input(0, |input| input.boots = true);
    scene.set(
        0,
        LinearVelocity((aside * 0.85 - up * 0.53).normalize() * 35.0),
    );
    scene.note("falling past, boots on");
    while scene.count(Sound::Closest) == 0 && scene.seconds() < 6.0 {
        scene.run(1.0 / TICK_RATE);
    }
    scene.run(0.2);
    scene.note("letting go");
    scene.input(0, |input| input.boots = false);
    scene.run(1.5);
    scene
}

#[test]
fn a_slingshot_tells_you_when_and_how_well() {
    let scene = slingshot();
    assert_eq!(scene.count(Sound::Closest), 1);
    assert_eq!(scene.count(Sound::Kept), 1);
    // Running, hopping, falling and a slow burst are none.
    let scene = landing();
    assert_eq!(scene.count(Sound::Closest), 0);
    assert_eq!(scene.count(Sound::Kept), 0);
}

/// Four machine guns at once, and then someone's rocket comes for you through all of it.
fn crowd() -> Scene {
    let places =
        [0.0, 16.0, 40.0, 75.0].map(|turn| around(turn, if turn > 0.0 { 12.0 } else { 0.0 }));
    let mut scene = Scene::new(&places);
    for who in 1..4 {
        floating(&mut scene, who);
        // Past each other, so that nobody dies.
        scene.aim(who, around(160.0 + 20.0 * who as f32, 60.0));
    }
    scene.run(0.3);
    scene.note("four machine guns at once");
    scene.aim(0, around(-30.0, 60.0));
    for who in 0..4 {
        scene.input(who, |input| {
            input.weapon = Weapon::MachineGun;
            input.fire = who != 2;
        });
    }
    scene.run(1.5);
    scene.note("a rocket at you, while the others go on");
    floating(&mut scene, 2);
    scene.input(2, |input| input.weapon = Weapon::RocketLauncher);
    scene.run(1.0);
    scene.aim_at(2, 0);
    scene.input(2, |input| input.fire = true);
    scene.run(0.1);
    scene.input(2, |input| input.fire = false);
    scene.run(2.0);
    for who in 0..4 {
        scene.input(who, |input| input.fire = false);
    }
    scene.run(1.0);
    scene
}

/// The loudest moment in these seconds of it.
fn loudest(scene: &Scene, seconds: std::ops::Range<f32>) -> f32 {
    let [from, to] = [seconds.start, seconds.end].map(|it| (it * synth::RATE as f32) as usize);
    let heard = scene.heard[from..to.min(scene.heard.len())]
        .iter()
        .flatten();
    heard.fold(0.0, |loudest, it| loudest.max(it.abs()))
}

#[test]
fn falling_hums_landing_clunks_and_standing_is_silent() {
    let mut scene = Scene::new(&[around(0.0, 40.0)]);
    floating(&mut scene, 0);
    scene.run(1.0);
    assert!(loudest(&scene, 0.5..1.0) < 0.001);
    scene.input(0, |input| input.boots = true);
    while scene.get::<player::Footing>(0).0.is_none() {
        assert!(scene.seconds() < 10.0);
        scene.run(1.0 / TICK_RATE);
    }
    let landed = scene.seconds();
    scene.run(2.0);
    let early = loudest(&scene, landed - 1.3..landed - 1.1);
    let late = loudest(&scene, landed - 0.3..landed - 0.1);
    let landing = loudest(&scene, landed - 0.1..landed + 0.2);
    assert!(
        0.0 < early && early < late && late < landing,
        "{early} {late} {landing}"
    );
    assert!(loudest(&scene, landed + 1.0..landed + 2.0) < 0.001);
}

#[test]
fn even_a_crowd_stays_below_the_loudest_possible() {
    let scene = crowd();
    let loudest = loudest(&scene, 0.0..scene.seconds());
    assert!((0.5..1.0).contains(&loudest), "{loudest}");
}

/// The list to read along must be true, so check what it's made of.
#[test]
fn a_duel_has_everything_worth_hearing() {
    let scene = duel();
    for sound in [
        Sound::Rocket,
        Sound::Shotgun,
        Sound::MachineGun,
        Sound::Explosion,
        Sound::Strike,
        Sound::Hurt,
        Sound::Hit,
        Sound::Draw,
        Sound::Ready,
    ] {
        assert!(scene.count(sound) > 0, "{sound:?}");
    }
    // The rocket leaves less than that, and nothing else does.
    assert_eq!(scene.count(Sound::Alarm), 1);
    assert_eq!(scene.count(Sound::Death), scene.count(Sound::Kill));
    let hurt = scene.played.iter().filter(|it| it.1 == Sound::Hurt);
    for (time, _, place) in hurt {
        let away = place.map(|it| it.length());
        assert!(away.is_some_and(|it| it > 10.0), "{away:?} at {time}");
    }
}

#[test]
#[ignore = "writes files"]
fn write_scenes_to_files() {
    let mut list = String::new();
    for (name, scene) in [
        ("duel", duel as fn() -> Scene),
        ("landing", landing),
        ("crowd", crowd),
    ] {
        let scene = scene();
        scene.save(name);
        list += &format!("\n{name}.wav\n{}", scene.list());
    }
    std::fs::write("../target/sounds/scenes.txt", &list).unwrap();
    println!("{list}");
}

/// The duel as the game plays it, music and all, after a while of looking at each other:
/// `cargo test -p orbifrag write_duel_with_music -- --ignored`
#[test]
#[ignore = "writes files"]
fn write_duel_with_music() {
    let mut scene = Scene::with_music(&duelists(), Style::Drift);
    scene.note("someone's near, out of sight");
    scene.run(6.0);
    scene.aim_at(0, 1);
    scene.note("they're in sight");
    scene.run(6.0);
    let mut scene = play_duel(scene);
    scene.note("quiet again");
    scene.run(12.0);
    scene.save("duel-with-music");
    std::fs::write("../target/sounds/duel-with-music.txt", scene.list()).unwrap();
    println!("{}", scene.list());
}

fn rocket_model(shooter: Entity) -> RocketModel {
    RocketModel { shooter }
}

/// Listens to the same desk as the sound card does in the game.
#[derive(Default)]
struct Ears(Option<Mixing>);

impl Ears {
    fn listen(&mut self, world: &World, count: usize) -> Vec<[f32; 2]> {
        let mixing = (self.0).get_or_insert_with(|| world.resource::<Desk>().decoder());
        (0..count).map(|_| mixing.both_ears()).collect()
    }
}
