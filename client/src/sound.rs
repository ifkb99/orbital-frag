//! Decides which sound plays when, and how it reaches your ears. Like `effects.rs`, it only
//! listens to the simulation.

use std::sync::Arc;

use avian3d::prelude::*;
use bevy::{
    audio::AddAudioSource, ecs::system::SystemParam, platform::collections::HashMap, prelude::*,
};
use orbifrag_core::{
    arena::{AsteroidField, Solid},
    combat::{Dead, Health, Hurt},
    controls::{Controls, PlayerInput},
    grapple::Grapple,
    items::{self, Item, Items},
    map::Map,
    movement,
    pak::Pak,
    player::{Footing, LocalPlayer, Player, RADIUS},
    rules::Phase,
    simulation::CurrentTick,
    trial::Trial,
    tuning::Tuning,
    weapons::{Exploded, Gun, Reload, Shot, Struck, Weapon},
};

use crate::{
    effects::RocketModel,
    settings::LocalSettings,
    synth::{RATE, Sound},
    trial::Ghost,
    voice::{Bus, Desk, Levels, Voice},
};

pub fn plugin(app: &mut App) {
    app.add_audio_source::<Desk>()
        .add_plugins(listening)
        .add_systems(Startup, switch_on);
}

/// The way to the sound card, which tests don't have.
fn switch_on(mut commands: Commands, desk: Res<Desk>, mut desks: ResMut<Assets<Desk>>) {
    commands.spawn(AudioPlayer(desks.add(desk.clone())));
}

/// Everything else.
pub fn listening(app: &mut App) {
    app.init_resource::<Sounds>()
        .init_resource::<Desk>()
        .add_systems(Startup, start_hum)
        .add_systems(
            PostUpdate,
            (
                (
                    hear_shots,
                    hear_strikes,
                    hear_explosions,
                    hear_rockets,
                    hear_hits,
                    hear_low_health,
                    hear_items,
                    hear_boots,
                    (hear_the_pull, hear_slingshots).chain(),
                    (hear_checkpoints, hear_the_ghost),
                    hear_landings,
                ),
                (
                    hear_bursts,
                    hear_charges,
                    hear_grapples,
                    hear_reloads,
                    hear_switches,
                    hear_the_match,
                    hear_the_volume,
                ),
                finish,
                place,
            )
                .chain()
                .after(crate::view::follow_player)
                .before(TransformSystems::Propagate),
        );
    #[cfg(test)]
    app.init_resource::<Played>().add_systems(Last, take_notes);
}

/// Every sound so far, and where it came from if not from your own head.
#[cfg(test)]
#[derive(Resource, Default)]
pub struct Played(pub Vec<(Sound, Option<Vec3>)>);

#[cfg(test)]
fn take_notes(
    new: Query<(&Speaker, Option<&Transform>), Added<Speaker>>,
    mut played: ResMut<Played>,
) {
    let new = new.iter();
    (played.0).extend(new.map(|(it, place)| (it.sound, place.map(|it| it.translation))));
}

/// Ready to play, in the order of [`Sound::ALL`].
#[derive(Resource)]
struct Sounds(Vec<Arc<[f32]>>);

impl Default for Sounds {
    fn default() -> Self {
        Self(Sound::ALL.map(Sound::samples).into())
    }
}

impl Sounds {
    /// Sends it to the desk. It plays as long as the [`Speaker`] exists, or until it's over.
    fn start(
        &self,
        desk: &Desk,
        sound: Sound,
        bus: Bus,
        loudness: f32,
        reach: f32,
        speed: f32,
    ) -> Speaker {
        /// The sound card is a little behind, so wait longer than the sound itself.
        const DELAY: f32 = 0.5;

        let index = (Sound::ALL.iter()).position(|it| *it == sound);
        let samples = self.0[index.expect("all sounds are in there")].clone();
        let seconds = samples.len() as f32 / RATE as f32 / speed;
        let levels = Levels::new(speed);
        desk.play(Voice {
            samples,
            repeats: sound.repeats(),
            bus,
            levels: levels.clone(),
        });
        Speaker {
            #[cfg(test)]
            sound,
            loudness,
            reach,
            bus,
            levels,
            left: (!sound.repeats()).then_some(seconds + DELAY),
            audible: loudness,
        }
    }
}

/// Something that makes a sound. With a [`Transform`] it's heard from there, and without
/// one it's in your own head.
#[derive(Component)]
struct Speaker {
    #[cfg(test)]
    sound: Sound,
    loudness: f32,
    /// At this distance, in m, it's half as loud.
    reach: f32,
    bus: Bus,
    levels: Arc<Levels>,
    /// Seconds until it has been heard. None repeats until it's removed.
    left: Option<f32>,
    /// How much of it arrives.
    audible: f32,
}

const GUN_REACH: f32 = 30.0;
/// Only the direction matters, not how far away it is.
const ANYWHERE: f32 = 1e6;

#[derive(SystemParam)]
struct Speakers<'w, 's> {
    commands: Commands<'w, 's>,
    desk: Res<'w, Desk>,
    sounds: Res<'w, Sounds>,
    settings: Res<'w, LocalSettings>,
    playing: Query<'w, 's, (Entity, &'static Speaker)>,
    ears: Query<'w, 's, &'static Transform, With<Camera3d>>,
}

impl Speakers<'_, '_> {
    /// Nobody can tell more than this apart, and each one takes time to mix. If there are too
    /// many, the faintest one has to go.
    fn make_room(&mut self, audible: f32) -> bool {
        const MOST: usize = 32;

        if self.settings.volume <= 0.0 {
            return false;
        }
        if self.playing.iter().len() < MOST {
            return true;
        }
        let faintest = (self.playing.iter())
            .filter(|(_, it)| it.left.is_some() && it.bus == Bus::World)
            .min_by(|(_, a), (_, b)| a.audible.total_cmp(&b.audible));
        match faintest {
            Some((entity, speaker)) if speaker.audible < audible => {
                self.commands.entity(entity).try_despawn();
                true
            }
            _ => false,
        }
    }

    /// Something you do yourself, in your own head.
    fn play(&mut self, sound: Sound, loudness: f32, speed: f32) {
        if self.make_room(loudness) {
            let speaker = (self.sounds).start(&self.desk, sound, Bus::World, loudness, 1.0, speed);
            self.commands.spawn(speaker);
        }
    }

    /// Something that happens over there.
    fn play_at(&mut self, sound: Sound, at: Vec3, loudness: f32, reach: f32, speed: f32) {
        let away = (self.ears.iter().next()).map_or(0.0, |ears| ears.translation.distance(at));
        if self.make_room(loudness * reach / (reach + away)) {
            let speaker =
                (self.sounds).start(&self.desk, sound, Bus::World, loudness, reach, speed);
            (self.commands).spawn((speaker, Transform::from_translation(at)));
        }
    }

    /// News about you, that nothing may cover. Maybe you also hear which way it came from.
    fn tell(&mut self, sound: Sound, from: Option<Vec3>, loudness: f32, speed: f32) {
        if self.settings.volume <= 0.0 {
            return;
        }
        let speaker = (self.sounds).start(&self.desk, sound, Bus::News, loudness, ANYWHERE, speed);
        let mut speaker = self.commands.spawn(speaker);
        if let Some(from) = from {
            speaker.insert(Transform::from_translation(from));
        }
    }
}

/// Corrections from the server can undo something and do it again. In seconds: nothing
/// that uses this really happens twice as quickly.
const AGAIN: f32 = 0.25;

/// A little different each time, because exact copies sound like a machine.
fn vary(tick: u32) -> f32 {
    0.94 + (tick.wrapping_mul(2_654_435_761) >> 16) as f32 / 65536.0 * 0.12
}

/// How much someone who looks this way means you, from 0 to 1.
pub fn aimed_at(from: Vec3, look: Quat, target: Vec3) -> f32 {
    /// In degrees. Nobody aims exactly, and everyone aims ahead.
    const SURELY: f32 = 8.0;
    const HARDLY: f32 = 30.0;

    let Some(towards) = (target - from).try_normalize() else {
        return 1.0;
    };
    let off = (look * Vec3::NEG_Z).angle_between(towards).to_degrees();
    ((HARDLY - off) / (HARDLY - SURELY)).clamp(0.0, 1.0)
}

/// Others are louder than you are, and loudest if they mean you. What you do yourself is no
/// surprise.
fn hear_shots(
    mut shots: MessageReader<Shot>,
    local: Query<&Transform, With<LocalPlayer>>,
    players: Query<&PlayerInput>,
    mut speakers: Speakers,
) {
    let me = local.iter().next().map(|body| body.translation);
    for shot in shots.read() {
        let (sound, loudness) = match shot.weapon {
            Weapon::RocketLauncher => (Sound::Rocket, 0.42),
            Weapon::Shotgun => (Sound::Shotgun, 0.38),
            Weapon::Revolver => (Sound::Revolver, 0.34),
            Weapon::Hammer => (Sound::Swing, 0.3),
        };
        let speed = vary(shot.fired_at);
        if local.contains(shot.shooter) {
            speakers.play(sound, loudness, speed);
            continue;
        }
        let threat = match (me, players.get(shot.shooter)) {
            (Some(me), Ok(input)) => aimed_at(shot.from, input.look, me),
            _ => 0.0,
        };
        let loudness = loudness * (1.2 + 0.8 * threat);
        speakers.play_at(sound, shot.from, loudness, GUN_REACH, speed);
    }
}

/// Bullets and pellets that hit something close to you. If they aren't yours, get out of
/// there.
fn hear_strikes(
    mut strikes: MessageReader<Struck>,
    ears: Single<&Transform, With<Camera3d>>,
    tick: Res<CurrentTick>,
    mut speakers: Speakers,
) {
    /// In m. Further away, they only add noise.
    const CLOSE: f32 = 15.0;

    // All pellets of a shot land at once, and one sound is enough for them.
    let away = |struck: &Struck| ears.translation.distance(struck.at);
    let closest = (strikes.read()).min_by(|a, b| away(a).total_cmp(&away(b)));
    if let Some(struck) = closest.filter(|it| away(it) < CLOSE) {
        speakers.play_at(Sound::Strike, struck.at, 0.35, 4.0, vary(tick.0));
    }
}

fn hear_explosions(mut explosions: MessageReader<Exploded>, mut speakers: Speakers) {
    for explosion in explosions.read() {
        let speed = vary(explosion.fired_at);
        speakers.play_at(Sound::Explosion, explosion.at, 0.6, 40.0, speed);
    }
}

/// How much a rocket is about to hit you, from 0 to 1, and how much higher it sounds because
/// it's coming closer.
pub fn coming(rocket: &Transform, speed: f32, me: Vec3) -> (f32, f32) {
    /// In m. Passing by this close can still hurt.
    const CLOSE: f32 = 7.0;
    /// In seconds.
    const SOON: f32 = 1.5;
    /// Of sound, in m/s. Far slower than the real one, to make it obvious.
    const SOUND: f32 = 140.0;

    let towards = me - rocket.translation;
    let along = towards.dot(*rocket.forward());
    let passes = (towards - rocket.forward() * along).length();
    let danger = if along > 0.0 {
        let close = (2.0 - passes / CLOSE).clamp(0.0, 1.0);
        close * (1.0 - 0.6 * (along / speed.max(1.0) / SOON).min(1.0))
    } else {
        0.0
    };
    let closing = speed * along / towards.length().max(1.0);
    let pitch = SOUND / (SOUND - closing).max(1.0);
    (danger, pitch.clamp(0.7, 1.6))
}

/// Lets you hear one coming. The closer it's going to pass, the louder, and it drops in
/// pitch when it's past you.
fn hear_rockets(
    mut commands: Commands,
    mut rockets: Query<(Entity, &RocketModel, &Transform, Option<&mut Speaker>)>,
    local: Query<(Entity, &Transform), (With<LocalPlayer>, Without<RocketModel>)>,
    tuning: Res<Tuning>,
    desk: Res<Desk>,
    sounds: Res<Sounds>,
) {
    let me = local.iter().next();
    for (entity, rocket, place, speaker) in &mut rockets {
        let (loudness, reach, pitch) = match me {
            Some((me, _)) if me == rocket.shooter => (0.12, 8.0, 1.0),
            Some((_, me)) => {
                let (danger, pitch) = coming(place, tuning.rocket_speed, me.translation);
                (0.25 + 0.45 * danger, 8.0 + 14.0 * danger, pitch)
            }
            None => (0.25, 8.0, 1.0),
        };
        if let Some(mut speaker) = speaker {
            speaker.loudness = loudness;
            speaker.reach = reach;
            speaker.levels.set_speed(pitch);
        } else {
            let speaker = sounds.start(&desk, Sound::Thrust, Bus::World, loudness, reach, pitch);
            commands.entity(entity).insert(speaker);
        }
    }
}

fn hear_hits(
    mut hurt: MessageReader<Hurt>,
    local: Option<Single<(Entity, &Health), With<LocalPlayer>>>,
    places: Query<&Transform>,
    mut speakers: Speakers,
) {
    let me = local.as_ref().map(|local| local.0);
    for event in hurt.read() {
        let to_me = Some(event.victim) == me;
        if event.weapon == Some(Weapon::Hammer)
            && let Ok(body) = places.get(event.victim)
        {
            // The harder, the louder and deeper.
            let hard = (event.damage / 100.0).clamp(0.0, 1.0);
            let loudness = 0.25 + 0.3 * hard;
            speakers.play_at(
                Sound::Smash,
                body.translation,
                loudness,
                GUN_REACH,
                1.2 - 0.35 * hard,
            );
        }
        if event.killed {
            if to_me {
                speakers.tell(Sound::Death, None, 0.45, 1.0);
            } else if let Ok(body) = places.get(event.victim) {
                speakers.play_at(Sound::Death, body.translation, 0.5, GUN_REACH, 1.2);
            }
        } else if to_me {
            let loudness = (event.damage / 60.0).clamp(0.22, 0.5);
            // It gets deeper the less you have left, like the cries in Quake.
            let left = local.as_ref().map_or(1.0, |local| local.1.0 / 100.0);
            let speed = 0.75 + 0.4 * left.clamp(0.0, 1.0);
            let from = (event.attacker)
                .filter(|attacker| Some(*attacker) != me)
                .and_then(|attacker| places.get(attacker).ok())
                .map(|attacker| attacker.translation);
            speakers.tell(Sound::Hurt, from, loudness, speed);
        }
        if event.attacker == me && !to_me {
            if event.killed {
                speakers.tell(Sound::Kill, None, 0.3, 1.0);
            } else {
                // Lower for more, so you can hear how well you aimed.
                let speed = 1.25 - 0.55 * (event.damage / 90.0).min(1.0);
                speakers.tell(Sound::Hit, None, 0.26, speed);
            }
        }
    }
}

/// Once, when one more good hit would be the end. On and on, it would only cover what you
/// need to hear now.
fn hear_low_health(
    player: Option<Single<&Health, (With<LocalPlayer>, Without<Dead>)>>,
    tick: Res<CurrentTick>,
    mut before: Local<f32>,
    mut last: Local<u32>,
    mut speakers: Speakers,
) {
    const LOW: f32 = 35.0;

    let now = player.map_or(0.0, |health| health.0);
    let dropped = now > 0.0 && now < LOW && *before >= LOW;
    if dropped && tick.0.abs_diff(*last) > tick.count(AGAIN) {
        *last = tick.0;
        speakers.tell(Sound::Alarm, None, 0.24, 1.0);
    }
    *before = now;
}

/// Others' too: whoever hears one taken knows where someone is, and how soon it's back. The
/// rare ones can be heard everywhere, because everyone may go after them.
fn hear_items(
    items: Option<Single<&Items>>,
    map: Res<Map>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    mut before: Local<Option<(Items, CurrentTick)>>,
    mut speakers: Speakers,
) {
    /// In m, from your eyes.
    const YOURS: f32 = items::REACH + 2.0;

    let now = items.map(|items| Items::clone(&items));
    // Not what happened before you joined.
    if let (Some(now), Some((before, last))) = (&now, &*before) {
        for item in Item::ALL.into_iter().filter(|it| it.exists(&tuning)) {
            let sound = match item {
                Item::Health => Sound::Heal,
                Item::Armor => Sound::Armor,
                Item::Charge | Item::Refill => Sound::Upgrade,
            };
            for (which, (spot, place)) in now.spots(item).iter().zip(map.places(item)).enumerate() {
                let taken = before.spots(item).get(which).map_or(0, |it| it.taken);
                if spot.taken > taken {
                    let place = map.standing(place);
                    let ears = speakers.ears.iter().next();
                    let yours = ears.is_some_and(|it| it.translation.distance(place) < YOURS);
                    if yours {
                        speakers.play(sound, 0.3, 1.0);
                    } else {
                        let reach = if item.is_rare() { 60.0 } else { 20.0 };
                        speakers.play_at(sound, place, 0.35, reach, 1.0);
                    }
                }
            }
            if item.is_rare() && now.appeared(item, before, *last, *tick) {
                speakers.play(Sound::Appear, 0.2, 1.0);
            }
        }
    }
    *before = now.map(|now| (now, *tick));
}

/// Only your own: hearing everyone's would say more than you could see.
fn hear_boots(
    controls: Res<Controls>,
    alive: Query<(), (With<LocalPlayer>, Without<Dead>)>,
    mut were_on: Local<Option<bool>>,
    mut speakers: Speakers,
) {
    let on = (!alive.is_empty()).then_some(controls.boots);
    match (*were_on, on) {
        (Some(false), Some(true)) => speakers.play(Sound::BootsOn, 0.32, 1.0),
        (Some(true), Some(false)) => speakers.play(Sound::BootsOff, 0.32, 1.0),
        _ => {}
    }
    *were_on = on;
}

/// The boots while they pull you through the air.
#[derive(Component)]
struct Hum;

fn start_hum(mut commands: Commands, desk: Res<Desk>, sounds: Res<Sounds>) {
    let hum = sounds.start(&desk, Sound::Hum, Bus::World, 0.0, 1.0, 1.0);
    commands.spawn((Hum, hum));
}

/// How loud and how high the boots hum this far above an asteroid, coming closer at this
/// many m/s.
fn resonance(radius: f32, height: f32, closing: f32) -> (f32, f32) {
    /// In m/s. No hop comes down as fast as this, or running around would drone on and on.
    const FALLING: f32 = 25.0;

    let near = radius / (radius + height.max(0.0));
    let falling = (closing / FALLING).clamp(0.0, 1.0);
    (
        0.05 + 0.5 * near * near * falling * falling,
        0.7 + 0.7 * near,
    )
}

/// The closer the ground and the faster it comes, the louder. Silence means that you stand on it, or that nothing
/// pulls you.
fn hear_the_pull(
    player: Option<
        Single<
            (&Position, &LinearVelocity, &Footing, &Grapple),
            (With<LocalPlayer>, Without<Dead>),
        >,
    >,
    field: AsteroidField,
    controls: Res<Controls>,
    time: Res<Time>,
    mut hum: Single<&mut Speaker, With<Hum>>,
) {
    /// Seconds. Slow enough that hopping doesn't make it stutter.
    const RISES: f32 = 0.5;
    const FALLS: f32 = 0.05;

    let pulled = player
        .filter(|player| controls.boots && player.2.0.is_none() && player.3.hook.is_none())
        .and_then(|player| {
            let pull = field.attraction(player.0.0)?;
            let closing = -player.1.dot(pull.up);
            Some(resonance(pull.radius, pull.height - RADIUS, closing))
        });
    let wanted = pulled.map_or(0.0, |it| it.0);
    let takes = if wanted > hum.loudness { RISES } else { FALLS };
    let part = 1.0 - (-time.delta_secs() / takes).exp();
    hum.loudness += (wanted - hum.loudness) * part;
    if let Some((_, pitch)) = pulled {
        hum.levels.set_speed(pitch);
    }
}

/// Seconds until someone who falls past an asteroid is as close to it as they'll get. None if
/// they already were, or if they'll hit the ground first. All of it is seen from the middle of
/// the ball that the ground is part of there.
fn closest_in(radius: f32, height: f32, velocity: Vec3, up: Vec3, pull: f32) -> Option<f32> {
    let closing = -velocity.dot(up);
    let sideways = velocity.reject_from(up).length_squared();
    // What flying straight on past a ball does to the height, less what the boots take back.
    let slows = sideways / (radius + height) - pull;
    let deepest = closing * closing / (2.0 * slows);
    (closing > 0.0 && slows > 0.0 && deepest < height).then(|| closing / slows)
}

/// The note for letting go at this speed, compared to the lowest. Only ones that go with the
/// music, and higher ones for more speed.
fn kept_note(speed: f32) -> f32 {
    /// In m/s between two notes.
    const APART: f32 = 5.0;
    /// Semitones above A, without any that sound wrong.
    const NOTES: [f32; 8] = [0.0, 3.0, 5.0, 7.0, 10.0, 12.0, 15.0, 17.0];

    let which = ((speed - SLINGSHOT) / APART).max(0.0) as usize;
    (NOTES[which.min(NOTES.len() - 1)] / 12.0).exp2()
}

/// In m/s. Slower than this, it's just a hop.
const SLINGSHOT: f32 = 15.0;

/// When to turn the boots off while falling past an asteroid, and how fast you were when you
/// did. Only your own.
fn hear_slingshots(
    player: Option<
        Single<
            (&Position, &LinearVelocity, &Footing, &Grapple),
            (With<LocalPlayer>, Without<Dead>),
        >,
    >,
    field: AsteroidField,
    controls: Res<Controls>,
    tuning: Res<Tuning>,
    mut boots_were_on: Local<bool>,
    // The asteroid it already told you about, until you leave it.
    mut told: Local<Option<Entity>>,
    mut speakers: Speakers,
) {
    /// In seconds. About as long as it takes to hear it and press the button.
    const EARLY: f32 = 0.2;

    let let_go = std::mem::replace(&mut *boots_were_on, controls.boots) && !controls.boots;
    let flying = player.filter(|it| it.2.0.is_none() && it.3.hook.is_none());
    let Some((position, velocity, ..)) = flying.map(Single::into_inner) else {
        *told = None;
        return;
    };
    let speed = velocity.length();
    if speed < SLINGSHOT {
        return;
    }
    if let_go {
        speakers.play(Sound::Kept, 0.24, kept_note(speed));
    }
    let Some(here) = field.attraction(position.0).filter(|_| controls.boots) else {
        return;
    };
    if told.is_some_and(|it| it != here.asteroid) {
        *told = None;
    }
    let pull = movement::pull(&here, &tuning);
    let height = here.height - RADIUS;
    let soon = closest_in(here.radius + RADIUS, height, velocity.0, here.up, pull);
    if told.is_none() && soon.is_some_and(|it| it < EARLY) {
        *told = Some(here.asteroid);
        speakers.play(Sound::Closest, 0.3, 1.0);
    }
}

/// Each one you get sounds a little higher than the last.
fn hear_checkpoints(trial: Option<Res<Trial>>, mut before: Local<usize>, mut speakers: Speakers) {
    let now = trial.as_ref().map_or(0, |it| it.run.splits.len());
    if now > *before {
        if trial.is_some_and(|it| it.finished) {
            speakers.tell(Sound::MatchOver, None, 0.35, 1.0);
        } else {
            speakers.tell(Sound::Upgrade, None, 0.28, 0.85 + 0.09 * now as f32);
        }
    }
    *before = now;
}

/// What it does with its boots and its jump pak, from where it is. So you learn when to do it
/// yourself.
fn hear_the_ghost(
    ghosts: Query<(&Ghost, &Transform, &PlayerInput)>,
    mut before: Local<Option<(bool, bool)>>,
    mut speakers: Speakers,
) {
    const REACH: f32 = 25.0;

    let ghost = ghosts.iter().find(|(ghost, ..)| ghost.flies);
    if let (Some((_, place, input)), Some((boots, pak))) = (ghost, *before) {
        let at = place.translation;
        if input.boots != boots {
            let sound = if input.boots {
                Sound::BootsOn
            } else {
                Sound::BootsOff
            };
            speakers.play_at(sound, at, 0.5, REACH, 1.0);
        }
        if input.pak && !pak {
            speakers.play_at(Sound::Burst, at, 0.3, REACH, 1.0);
        }
    }
    *before = ghost.map(|(_, _, input)| (input.boots, input.pak));
}

/// What someone's feet did.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// How fast they fell, in m/s.
    Landed(f32),
    Jumped,
}

/// Notices landings and jumps from the outside. Frames and ticks don't go together, and
/// whoever hops touches the ground for a single tick.
#[derive(Default)]
struct Feet {
    /// The last few velocities, and how many seconds ago they were.
    recent: Vec<(f32, Vec3)>,
    quiet_for: f32,
}

impl Feet {
    /// `up` is away from the ground, if it's close enough to have touched it.
    fn step(&mut self, up: Option<Vec3>, velocity: Vec3, dt: f32) -> Option<Step> {
        /// In seconds.
        const REMEMBER: f32 = 0.1;
        /// In m/s. Anything less is just walking over bumps.
        const NOTICEABLE: f32 = 3.0;
        /// In seconds, between two of them.
        const APART: f32 = 0.12;

        self.quiet_for += dt;
        for (ago, _) in &mut self.recent {
            *ago += dt;
        }
        self.recent.retain(|(ago, _)| *ago < REMEMBER);
        let step = up
            .filter(|_| self.quiet_for > APART && !self.recent.is_empty())
            .and_then(|up| {
                let now = velocity.dot(up);
                let before = self.recent.iter().map(|(_, velocity)| velocity.dot(up));
                let (lowest, highest) = before.fold((f32::MAX, f32::MIN), |(low, high), it| {
                    (low.min(it), high.max(it))
                });
                if lowest < -NOTICEABLE && now > lowest * 0.3 {
                    Some(Step::Landed(-lowest))
                } else if now > NOTICEABLE && highest < NOTICEABLE / 2.0 {
                    Some(Step::Jumped)
                } else {
                    None
                }
            });
        if step.is_some() {
            self.quiet_for = 0.0;
            self.recent.clear();
        }
        self.recent.push((0.0, velocity));
        step
    }
}

/// Magnets catching metal, and the harder the faster you came. Hopping is only a tap. You
/// also hear others, but only from close by: it's how you notice someone behind you.
fn hear_landings(
    players: Query<
        (
            Entity,
            &Position,
            &LinearVelocity,
            &Footing,
            &PlayerInput,
            Has<LocalPlayer>,
        ),
        (With<Player>, Without<Dead>),
    >,
    field: AsteroidField,
    time: Res<Time>,
    tick: Res<CurrentTick>,
    mut feet: Local<HashMap<Entity, Feet>>,
    mut speakers: Speakers,
) {
    const REACH: f32 = 8.0;

    feet.retain(|player, _| players.contains(*player));
    for (player, position, velocity, footing, input, is_local) in &players {
        let close = || {
            let nearest = field.attraction(position.0)?;
            (nearest.height - RADIUS < 0.5).then_some(nearest.up)
        };
        let up = footing.0.or_else(close);
        let feet = feet.entry(player).or_default();
        let Some(step) = feet.step(up, velocity.0, time.delta_secs()) else {
            continue;
        };
        let vary = vary(tick.0);
        let (sound, loudness, speed) = match step {
            Step::Landed(fell) if input.boots && !input.jump => {
                let hard = (fell / 25.0).min(1.0);
                (Sound::Clunk, 0.12 + 0.38 * hard, vary * (1.15 - 0.3 * hard))
            }
            Step::Landed(fell) => (Sound::Land, (fell / 25.0).clamp(0.2, 0.5), vary),
            Step::Jumped => (Sound::Land, 0.15, vary * 1.2),
        };
        if is_local {
            speakers.play(sound, loudness, speed);
        } else {
            speakers.play_at(sound, position.0, loudness * 1.3, REACH, speed);
        }
    }
}

/// When each player last did something.
#[derive(Default)]
struct Heard(HashMap<Entity, u32>);

impl Heard {
    /// Replaying old ticks may move it a little, but doesn't make it a new one. And whoever
    /// just joined hasn't missed anything.
    fn is_new(&mut self, player: Entity, at: u32, now: CurrentTick) -> bool {
        /// In seconds. Nobody presses a key twice as quickly as that.
        const SAME: f32 = 0.06;
        /// In seconds. Later than that, it wouldn't belong to anything you see.
        const RECENT: f32 = 0.5;

        let last = self.0.insert(player, at);
        last.is_none_or(|last| last.abs_diff(at) >= now.count(SAME))
            && now.0.abs_diff(at) <= now.count(RECENT)
    }
}

fn hear_grapples(
    grapples: Query<(Entity, &Grapple, &Transform, Has<LocalPlayer>), Changed<Grapple>>,
    tick: Res<CurrentTick>,
    mut heard: Local<Heard>,
    mut holding: Local<bool>,
    mut speakers: Speakers,
) {
    for (player, grapple, body, is_local) in &grapples {
        if is_local {
            if *holding && grapple.hook.is_none() {
                speakers.play(Sound::Unhook, 0.2, 1.0);
            }
            *holding = grapple.hook.is_some();
        }
        let Some(hook) = grapple.hook else {
            continue;
        };
        if !heard.is_new(player, hook.since, *tick) {
            continue;
        }
        let speed = vary(hook.since);
        if is_local {
            speakers.play(Sound::Hook, 0.35, speed);
        } else {
            speakers.play_at(Sound::Hook, body.translation, 0.5, GUN_REACH, speed);
        }
    }
}

/// Others can hear it too, and use the moment.
fn hear_reloads(
    guns: Query<(Entity, &Gun, &Transform, Has<LocalPlayer>), Changed<Gun>>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    mut heard: Local<Heard>,
    mut last: Local<HashMap<Entity, Reload>>,
    mut speakers: Speakers,
) {
    for (player, gun, body, is_local) in &guns {
        let before = match gun.reload {
            Some(reload) => last.insert(player, reload),
            None => last.remove(&player),
        };
        if is_local {
            let is_full = |weapon| {
                let loaded = gun.loaded(weapon, &tuning);
                loaded.is_none_or(|(left, fit)| left == fit)
            };
            // Not if it was cancelled, and not if a new life came with full magazines.
            let in_time = |done: &Reload| tick.0.abs_diff(done.done_at) <= tick.count(0.125);
            if let Some(done) = before.filter(in_time)
                && gun.reload.is_none()
                && is_full(done.weapon)
            {
                speakers.play(Sound::Reloaded, 0.35, vary(done.done_at));
            }
        }
        let Some(reload) = gun.reload else {
            continue;
        };
        if !heard.is_new(player, reload.began_at, *tick) {
            continue;
        }
        // With one shot after another, each one that goes in sounds higher than the last.
        // For others, only the first is worth noticing.
        let goes_on = before.is_some_and(|before| before.done_at == reload.began_at);
        let left = gun.loaded(reload.weapon, &tuning).map_or(0, |it| it.0);
        let higher = if goes_on { 0.07 * left as f32 } else { 0.0 };
        let speed = vary(reload.began_at) + higher;
        if is_local {
            speakers.play(Sound::Reload, 0.35, speed);
        } else {
            let volume = if goes_on { 0.2 } else { 0.5 };
            speakers.play_at(
                Sound::Reload,
                body.translation,
                volume,
                GUN_REACH / 2.0,
                speed,
            );
        }
    }
}

fn hear_bursts(
    paks: Query<(Entity, &Pak, &Transform, Has<LocalPlayer>), Changed<Pak>>,
    tick: Res<CurrentTick>,
    mut heard: Local<Heard>,
    mut speakers: Speakers,
) {
    for (player, pak, body, is_local) in &paks {
        let Some(burst) = pak.burst else {
            continue;
        };
        if !heard.is_new(player, burst.began_at, *tick) {
            continue;
        }
        let speed = vary(burst.began_at);
        if is_local {
            speakers.play(Sound::Burst, 0.35, speed);
        } else {
            speakers.play_at(Sound::Burst, body.translation, 0.5, GUN_REACH, speed);
        }
    }
}

/// When the jump pak has another burst for you, so that you don't have to look.
fn hear_charges(
    pak: Option<Single<&Pak, (With<LocalPlayer>, Without<Dead>)>>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    mut before: Local<Option<u32>>,
    mut last: Local<u32>,
    mut speakers: Speakers,
) {
    let now = pak.map(|pak| pak.charges(*tick, &tuning).floor() as u32);
    if let (Some(before), Some(now)) = (*before, now)
        && now > before
        && tick.0.abs_diff(*last) > tick.count(AGAIN)
    {
        *last = tick.0;
        speakers.play(Sound::Charge, 0.12, 0.9 + 0.2 * now as f32);
    }
    *before = now;
}

/// Taking another weapon in hand, the moment it's ready, and the click of one that can't
/// shoot yet.
fn hear_switches(
    gun: Option<Single<&Gun, (With<LocalPlayer>, Without<Dead>)>>,
    controls: Res<Controls>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    mut before: Local<Option<(Weapon, bool)>>,
    mut fired: Local<bool>,
    mut last: Local<u32>,
    mut speakers: Speakers,
) {
    let weapon = controls.weapon;
    let now = (gun.as_ref()).map(|gun| (weapon, gun.raised(weapon, tick.0) >= 1.0));
    match (*before, now) {
        (Some((old, _)), Some((new, false))) if old != new => {
            speakers.play(Sound::Draw, 0.22, vary(tick.0));
        }
        (Some((_, false)), Some((_, true))) if tick.0.abs_diff(*last) > tick.count(AGAIN) => {
            *last = tick.0;
            speakers.play(Sound::Ready, 0.45, 1.0);
        }
        _ => {}
    }
    if let (Some(gun), Some((_, raised))) = (gun, now)
        && controls.fire
        && !*fired
    {
        let empty = gun
            .loaded(weapon, &tuning)
            .is_some_and(|(left, _)| left == 0);
        let loading = gun.reload.is_some() && !weapon.loads_one_by_one();
        if !raised || loading || empty {
            speakers.play(Sound::Dry, 0.45, vary(tick.0));
        }
    }
    *fired = controls.fire;
    *before = now;
}

/// The last seconds before the start, the start and the end.
fn hear_the_match(
    phase: Option<Single<&Phase>>,
    now: Res<CurrentTick>,
    mut before: Local<Option<Phase>>,
    mut last_beep: Local<u32>,
    mut speakers: Speakers,
) {
    const BEEPS: u32 = 3;

    let phase = phase.map(|phase| **phase);
    match (*before, phase) {
        (_, Some(Phase::Countdown { ends_at })) => {
            let left = now.seconds_until(ends_at);
            let left = left.ceil() as u32;
            if left > BEEPS {
                *last_beep = left;
            } else if left > 0 && left < *last_beep {
                *last_beep = left;
                speakers.tell(Sound::CountdownBeep, None, 0.3, 1.0);
            }
        }
        (Some(Phase::Countdown { .. }), Some(Phase::Playing { .. })) => {
            speakers.tell(Sound::MatchStart, None, 0.35, 1.0);
        }
        (Some(Phase::Playing { .. }), Some(Phase::Results { .. })) => {
            speakers.tell(Sound::MatchOver, None, 0.35, 1.0);
        }
        _ => {}
    }
    *before = phase;
}

/// So you know what you're choosing.
fn hear_the_volume(
    time: Res<Time>,
    mut heard: Local<Option<f32>>,
    mut quiet_for: Local<f32>,
    mut speakers: Speakers,
) {
    /// Seconds, while dragging the slider.
    const APART: f32 = 0.15;

    *quiet_for += time.delta_secs();
    let volume = speakers.settings.volume;
    // Half on the slider should sound like half, and hearing doesn't work in a straight line.
    speakers.desk.set_volume(volume * volume);
    // The music is heard anyway, so it needs no shot to show how loud it is.
    let music = speakers.settings.music;
    speakers.desk.set_music_volume(music * music);
    if heard.is_none() {
        *heard = Some(volume);
    } else if *heard != Some(volume) && *quiet_for > APART {
        *heard = Some(volume);
        *quiet_for = 0.0;
        speakers.play(Sound::Shotgun, 0.5, 1.0);
    }
}

/// Tidies up after everything that has been heard.
fn finish(mut commands: Commands, mut speakers: Query<(Entity, &mut Speaker)>, time: Res<Time>) {
    for (entity, mut speaker) in &mut speakers {
        if let Some(left) = &mut speaker.left {
            *left -= time.delta_secs();
            if *left < 0.0 {
                commands.entity(entity).despawn();
            }
        }
    }
}

/// Tells every sound how it should reach you from where it is and where you look.
fn place(
    mut speakers: Query<(&mut Speaker, Option<&Transform>)>,
    ears: Single<&Transform, With<Camera3d>>,
    solid: Query<(), With<Solid>>,
    space: SpatialQuery,
) {
    /// How much of something behind an asteroid or a wall arrives, and how clear.
    const THROUGH: f32 = 0.6;
    const DULL: f32 = 0.35;
    /// In m. Explosions sit right on the ground, which shouldn't count as in the way.
    const MARGIN: f32 = 1.0;

    let anything = SpatialQueryFilter::default();
    let blocked = |to: Vec3| {
        let Ok((direction, distance)) = Dir3::new_and_length(to - ears.translation) else {
            return false;
        };
        let distance = (distance - MARGIN).max(0.0);
        let solid = |entity| solid.contains(entity);
        (space.cast_ray_predicate(
            ears.translation,
            direction,
            distance,
            true,
            &anything,
            &solid,
        ))
        .is_some()
    };
    for (mut speaker, place) in &mut speakers {
        let (mut sides, mut clarity) = match place {
            None => ([1.0, 1.0], 1.0),
            Some(place) => {
                let towards = ears.rotation.inverse() * (place.translation - ears.translation);
                reaching(towards, speaker.reach)
            }
        };
        // News always gets through.
        if speaker.bus == Bus::World && place.is_some_and(|it| blocked(it.translation)) {
            sides = sides.map(|side| side * THROUGH);
            clarity *= DULL;
        }
        let sides = sides.map(|side| side * speaker.loudness);
        speaker.audible = sides[0].max(sides[1]);
        speaker.levels.set(sides, clarity);
    }
}

/// How loud something is for each ear, and how clear, when it's `towards` there as seen from
/// your head.
fn reaching(towards: Vec3, reach: f32) -> ([f32; 2], f32) {
    /// How much quieter it is for the far ear, at most.
    const SIDES: f32 = 0.75;
    /// Closer than this, in m, it's on both sides of you.
    const HEAD: f32 = 2.0;
    /// How much duller it is behind you, at most. Otherwise it would sound the same as in
    /// front.
    const BEHIND: f32 = 0.5;

    let distance = towards.length();
    let loudness = reach / (reach + distance);
    let side = towards.x / distance.max(HEAD);
    let ears = [1.0 - SIDES * side.max(0.0), 1.0 + SIDES * side.min(0.0)];
    // Far away, only the rumble arrives.
    let far = (1.2 * reach / (reach + distance)).min(1.0);
    let behind = 1.0 - BEHIND * (towards.z / distance.max(HEAD)).max(0.0);
    (ears.map(|ear| ear * loudness), (far * behind).max(0.08))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_come_from_where_they_are() {
        let ([left, right], near) = reaching(Vec3::new(10.0, 0.0, 0.0), 20.0);
        assert!(right > left * 2.0);
        let ([far_left, far_right], far) = reaching(Vec3::new(-100.0, 0.0, 0.0), 20.0);
        assert!(far_left > far_right * 2.0);
        assert!(far_left < right && far < near);
        // Straight ahead, behind and above, both ears hear the same.
        for ahead in [Vec3::NEG_Z, Vec3::Z, Vec3::Y] {
            let ([left, right], _) = reaching(ahead * 10.0, 20.0);
            assert_eq!(left, right);
        }
        // But what's behind you is duller.
        assert!(reaching(Vec3::Z * 5.0, 20.0).1 < reaching(Vec3::NEG_Z * 5.0, 20.0).1);
        // Right inside your head is fine too.
        assert_eq!(reaching(Vec3::ZERO, 20.0), ([1.0, 1.0], 1.0));
    }

    #[test]
    fn whoever_aims_at_you_is_a_threat() {
        let look = |at: Vec3| Transform::default().looking_to(at, Vec3::Y).rotation;
        let me = Vec3::NEG_Z * 30.0;
        assert_eq!(aimed_at(Vec3::ZERO, look(Vec3::NEG_Z), me), 1.0);
        assert_eq!(aimed_at(Vec3::ZERO, look(Vec3::Z), me), 0.0);
        let ahead = aimed_at(Vec3::ZERO, look(Vec3::new(0.3, 0.0, -1.0)), me);
        assert!((0.3..1.0).contains(&ahead), "{ahead}");
        assert_eq!(aimed_at(me, look(Vec3::Z), me), 1.0);
    }

    #[test]
    fn a_rocket_at_you_stands_out() {
        let rocket = |x: f32, z: f32| Transform::from_xyz(x, 0.0, z);
        let (far, higher) = coming(&rocket(0.0, 60.0), 50.0, Vec3::ZERO);
        let (near, _) = coming(&rocket(0.0, 10.0), 50.0, Vec3::ZERO);
        assert!(near > far && far > 0.3 && higher > 1.3);
        // One that misses by a lot, and one that's past you.
        assert_eq!(coming(&rocket(20.0, 30.0), 50.0, Vec3::ZERO).0, 0.0);
        let (danger, lower) = coming(&rocket(0.0, -10.0), 50.0, Vec3::ZERO);
        assert!(danger == 0.0 && lower < 0.8);
        // However fast the settings make them.
        let (_, pitch) = coming(&rocket(0.0, 10.0), 400.0, Vec3::ZERO);
        assert_eq!(pitch, 1.6);
    }

    /// What's heard of feet that move like this, each for so many seconds: up and down, in
    /// m/s, and whether the ground is close.
    fn steps(moves: &[(f32, f32, bool)], fps: f32) -> Vec<Step> {
        let mut feet = Feet::default();
        let frames = moves.iter().flat_map(|(seconds, rising, close)| {
            let frames = (seconds * fps).round().max(1.0) as usize;
            std::iter::repeat_n((*rising, *close), frames)
        });
        (frames)
            .filter_map(|(rising, close)| {
                // Running along must not matter.
                let velocity = Vec3::new(9.0, rising, 0.0);
                feet.step(close.then_some(Vec3::Y), velocity, 1.0 / fps)
            })
            .collect()
    }

    #[test]
    fn every_landing_is_heard_once() {
        use Step::{Jumped, Landed};
        for fps in [30.0, 64.0, 144.0] {
            let fall = [(1.0, -20.0, false), (0.05, -20.0, true), (1.0, 0.0, true)];
            assert_eq!(steps(&fall, fps), [Landed(20.0)], "at {fps}");
            let jump = [(1.0, 0.0, true), (0.3, 8.0, true), (0.3, 4.0, false)];
            assert_eq!(steps(&jump, fps), [Jumped], "at {fps}");
            // Touching the ground for only a moment.
            let hop = [(0.3, -8.0, false), (0.02, -8.0, true), (0.3, 8.0, true)];
            assert_eq!(steps(&hop, fps), [Landed(8.0)], "at {fps}");
            let run = [(0.5, 0.0, true), (0.1, -1.0, true), (0.5, 0.5, true)];
            assert_eq!(steps(&run, fps), [], "at {fps}");
            // Flying past without touching it.
            let pass = [(0.5, -20.0, false), (0.5, 20.0, false)];
            assert_eq!(steps(&pass, fps), [], "at {fps}");
        }
    }

    /// The boots pull harder further down, so this follows a real fall, not only the formula.
    #[test]
    fn the_closest_point_is_known_in_time() {
        let (radius, step) = (30.0_f32, 1.0 / 256.0);
        let pull = |height: f32| 25.0 * radius / (radius + height);
        for (speed, aside) in [(30.0, 70.0), (40.0, 58.0), (50.0, 52.0)] {
            let mut place = Vec3::new(-100.0, aside, 0.0);
            let mut velocity = Vec3::X * speed;
            let (mut told, mut time) = (None, 0.0);
            loop {
                let (up, away) = place.normalize_and_length();
                let height = away - radius;
                assert!(height > 0.0, "{speed} m/s, {aside} m aside: hit the ground");
                if velocity.dot(up) >= 0.0 {
                    break;
                }
                let soon = closest_in(radius, height, velocity, up, pull(height));
                if told.is_none() && soon.is_some_and(|it| it < 0.2) {
                    told = Some(time);
                }
                velocity -= up * pull(height) * step;
                place += velocity * step;
                time += step;
            }
            let early = time - told.expect("never told");
            assert!(
                (0.1..0.3).contains(&early),
                "{early} s early at {speed} m/s"
            );
        }
        // Falling straight down, and already on the way up again.
        assert_eq!(
            closest_in(30.0, 10.0, Vec3::NEG_Y * 30.0, Vec3::Y, 20.0),
            None
        );
        let leaving = Vec3::new(40.0, 5.0, 0.0);
        assert_eq!(closest_in(30.0, 10.0, leaving, Vec3::Y, 20.0), None);
    }

    #[test]
    fn letting_go_faster_sounds_higher() {
        let notes = [15.0, 21.0, 26.0, 31.0, 36.0, 41.0].map(kept_note);
        assert_eq!(notes[0], 1.0);
        assert!(notes.is_sorted_by(|a, b| a < b), "{notes:?}");
        assert!(kept_note(500.0) < 3.0);
    }

    #[test]
    fn the_boots_hum_louder_and_higher_towards_the_ground() {
        let heights = [60.0, 30.0, 10.0, 2.0, 0.0].map(|height| resonance(30.0, height, 20.0));
        assert!(
            heights
                .windows(2)
                .all(|it| it[0].0 < it[1].0 && it[0].1 < it[1].1)
        );
        assert!(heights[0].0 < heights[4].0 / 3.0);
        // Hops only whisper.
        assert!(resonance(30.0, 0.0, 8.0).0 < heights[4].0 / 2.0);
    }
}
