//! Decides which sound plays when, and how it reaches your ears. Like `effects.rs`, it only
//! listens to the simulation.

use std::sync::Arc;

use avian3d::prelude::*;
use bevy::{
    audio::AddAudioSource, ecs::system::SystemParam, platform::collections::HashMap, prelude::*,
};
use orbifrag_core::{
    arena::AsteroidField,
    combat::{Dead, Hurt},
    controls::Controls,
    grapple::Grapple,
    pak::Pak,
    player::{LocalPlayer, RADIUS},
    rules::Phase,
    simulation::CurrentTick,
    tuning::Tuning,
    weapons::{Exploded, Gun, Reload, Shot, Weapon},
};

use crate::{
    effects::RocketModel,
    settings::LocalSettings,
    synth::{RATE, Sound},
    voice::{Levels, Voice},
};

pub fn plugin(app: &mut App) {
    app.add_audio_source::<Voice>()
        .init_resource::<Sounds>()
        .add_systems(Startup, start_rush)
        .add_systems(
            PostUpdate,
            (
                (
                    hear_shots,
                    hear_explosions,
                    hear_rockets,
                    hear_hits,
                    hear_boots,
                    hear_bursts,
                    hear_grapples,
                    hear_reloads,
                    hear_landings,
                    hear_the_match,
                    hear_the_volume,
                    hear_speed,
                ),
                finish,
                place,
            )
                .chain()
                .after(crate::view::follow_player)
                .before(TransformSystems::Propagate),
        );
}

/// Ready to play, in the order of [`Sound::ALL`].
#[derive(Resource)]
struct Sounds(Vec<Arc<[f32]>>);

impl Default for Sounds {
    fn default() -> Self {
        Self(Sound::ALL.map(Sound::samples).into())
    }
}

/// Something that makes a sound. With a [`Transform`] it's heard from there, and without
/// one it's in your own head.
#[derive(Component)]
struct Speaker {
    loudness: f32,
    /// At this distance, in m, it's half as loud.
    reach: f32,
    levels: Arc<Levels>,
    /// Seconds until it has been heard. None repeats until it's removed.
    left: Option<f32>,
}

const GUN_REACH: f32 = 25.0;

#[derive(SystemParam)]
struct Speakers<'w, 's> {
    commands: Commands<'w, 's>,
    voices: ResMut<'w, Assets<Voice>>,
    sounds: Res<'w, Sounds>,
    settings: Res<'w, LocalSettings>,
    playing: Query<'w, 's, (), With<Speaker>>,
}

impl Speakers<'_, '_> {
    fn build(
        &mut self,
        sound: Sound,
        loudness: f32,
        reach: f32,
        speed: f32,
    ) -> impl Bundle + use<> {
        /// The sound card is a little behind, so wait longer than the sound itself.
        const DELAY: f32 = 0.5;

        let index = (Sound::ALL.iter()).position(|it| *it == sound);
        let samples = self.sounds.0[index.expect("all sounds are in there")].clone();
        let seconds = samples.len() as f32 / RATE as f32 / speed;
        let levels = Levels::new(speed);
        let voice = Voice {
            samples,
            repeats: sound.repeats(),
            levels: levels.clone(),
        };
        let speaker = Speaker {
            loudness,
            reach,
            levels,
            left: (!sound.repeats()).then_some(seconds + DELAY),
        };
        (speaker, AudioPlayer(self.voices.add(voice)))
    }

    /// Nobody can tell more than this apart anyway, and each one takes time to mix.
    fn has_room(&self) -> bool {
        const MOST: usize = 48;
        self.settings.volume > 0.0 && self.playing.iter().len() < MOST
    }

    /// In your own head.
    fn play(&mut self, sound: Sound, loudness: f32, speed: f32) {
        if self.has_room() {
            let speaker = self.build(sound, loudness, 1.0, speed);
            self.commands.spawn(speaker);
        }
    }

    fn play_at(&mut self, sound: Sound, at: Vec3, loudness: f32, reach: f32, speed: f32) {
        if self.has_room() {
            let speaker = self.build(sound, loudness, reach, speed);
            self.commands
                .spawn((speaker, Transform::from_translation(at)));
        }
    }
}

/// A little different each time, because exact copies sound like a machine.
fn vary(tick: u32) -> f32 {
    0.94 + (tick.wrapping_mul(2_654_435_761) >> 16) as f32 / 65536.0 * 0.12
}

fn hear_shots(
    mut shots: MessageReader<Shot>,
    local: Query<(), With<LocalPlayer>>,
    mut speakers: Speakers,
) {
    for shot in shots.read() {
        let (sound, loudness) = match shot.weapon {
            Weapon::RocketLauncher => (Sound::Rocket, 0.45),
            Weapon::Shotgun => (Sound::Shotgun, 0.5),
            Weapon::MachineGun => (Sound::MachineGun, 0.28),
        };
        let speed = vary(shot.fired_at);
        if local.contains(shot.shooter) {
            speakers.play(sound, loudness, speed);
        } else {
            speakers.play_at(sound, shot.from, loudness, GUN_REACH, speed);
        }
    }
}

fn hear_explosions(mut explosions: MessageReader<Exploded>, mut speakers: Speakers) {
    for explosion in explosions.read() {
        let speed = vary(explosion.fired_at);
        speakers.play_at(Sound::Explosion, explosion.at, 0.75, 40.0, speed);
    }
}

/// Lets you hear one coming.
fn hear_rockets(new: Query<Entity, Added<RocketModel>>, mut speakers: Speakers) {
    for rocket in &new {
        if speakers.has_room() {
            let speaker = speakers.build(Sound::Thrust, 0.5, 8.0, 1.0);
            speakers.commands.entity(rocket).insert(speaker);
        }
    }
}

fn hear_hits(
    mut hurt: MessageReader<Hurt>,
    local: Option<Single<Entity, With<LocalPlayer>>>,
    places: Query<&Transform>,
    mut speakers: Speakers,
) {
    let me = local.map(|local| *local);
    for event in hurt.read() {
        let to_me = Some(event.victim) == me;
        if event.killed {
            if to_me {
                speakers.play(Sound::Death, 0.5, 1.0);
            } else if let Ok(body) = places.get(event.victim) {
                speakers.play_at(Sound::Death, body.translation, 0.5, GUN_REACH, 1.2);
            }
        } else if to_me {
            let loudness = (event.damage / 60.0).clamp(0.15, 0.6);
            speakers.play(Sound::Hurt, loudness, 1.0);
        }
        if event.attacker == me && !to_me {
            if event.killed {
                speakers.play(Sound::Kill, 0.3, 1.0);
            } else {
                // Lower for more, so you can hear how well you aimed.
                let speed = 1.25 - 0.55 * (event.damage / 90.0).min(1.0);
                speakers.play(Sound::Hit, 0.3, speed);
            }
        }
    }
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
        (Some(false), Some(true)) => speakers.play(Sound::BootsOn, 0.35, 1.0),
        (Some(true), Some(false)) => speakers.play(Sound::BootsOff, 0.35, 1.0),
        _ => {}
    }
    *were_on = on;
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

/// Feet on the ground: landings, jumps, and both at once while hopping. All of them are a
/// sudden push away from the ground.
fn hear_landings(
    player: Option<Single<(&Position, &LinearVelocity), (With<LocalPlayer>, Without<Dead>)>>,
    field: AsteroidField,
    controls: Res<Controls>,
    time: Res<Time>,
    mut rising_before: Local<Option<f32>>,
    mut quiet_for: Local<f32>,
    mut speakers: Speakers,
) {
    /// m/s. Anything less is just walking over bumps.
    const NOTICEABLE: f32 = 3.0;
    /// Seconds between two of them.
    const APART: f32 = 0.12;

    *quiet_for += time.delta_secs();
    let rising = player.filter(|_| controls.boots).and_then(|player| {
        let (position, velocity) = *player;
        let nearest = field.attraction(position.0)?;
        Some((velocity.dot(nearest.up), nearest.height - RADIUS < 0.5))
    });
    if let (Some((now, true)), Some(before)) = (rising, *rising_before) {
        let push = now - before;
        if push > NOTICEABLE && *quiet_for > APART {
            *quiet_for = 0.0;
            speakers.play(Sound::Land, (push / 30.0).clamp(0.12, 0.6), 1.0);
        }
    }
    *rising_before = rising.map(|(now, _)| now);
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
                speakers.play(Sound::CountdownBeep, 0.3, 1.0);
            }
        }
        (Some(Phase::Countdown { .. }), Some(Phase::Playing { .. })) => {
            speakers.play(Sound::MatchStart, 0.35, 1.0);
        }
        (Some(Phase::Playing { .. }), Some(Phase::Results { .. })) => {
            speakers.play(Sound::MatchOver, 0.35, 1.0);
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
    if heard.is_none() {
        *heard = Some(volume);
    } else if *heard != Some(volume) && *quiet_for > APART {
        *heard = Some(volume);
        *quiet_for = 0.0;
        speakers.play(Sound::Shotgun, 0.5, 1.0);
    }
}

#[derive(Component)]
struct Rush;

fn start_rush(mut speakers: Speakers) {
    let speaker = speakers.build(Sound::Rush, 0.0, 1.0, 1.0);
    speakers.commands.spawn((Rush, speaker));
}

/// Nobody needs telling that they run. It starts above that, so hearing it means you're
/// gaining something.
fn hear_speed(
    player: Option<Single<&LinearVelocity, (With<LocalPlayer>, Without<Dead>)>>,
    mut rush: Single<&mut Speaker, With<Rush>>,
) {
    const FROM: f32 = 10.0;
    const FULL: f32 = 60.0;

    let speed = player.map_or(0.0, |velocity| velocity.length());
    let strength = ((speed - FROM) / (FULL - FROM)).clamp(0.0, 1.0);
    rush.loudness = 0.4 * strength.powf(0.7);
    rush.levels.set_speed(0.7 + 0.9 * strength);
}

/// The engine can do this by itself, but not on a computer without a sound card.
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
    speakers: Query<(&Speaker, Option<&Transform>)>,
    ears: Single<&Transform, With<Camera3d>>,
    settings: Res<LocalSettings>,
) {
    // Half on the slider should sound like half, and hearing doesn't work in a straight line.
    let volume = settings.volume * settings.volume;
    for (speaker, place) in &speakers {
        let (sides, clarity) = match place {
            None => ([1.0, 1.0], 1.0),
            Some(place) => {
                let towards = ears.rotation.inverse() * (place.translation - ears.translation);
                reaching(towards, speaker.reach)
            }
        };
        let loudness = speaker.loudness * volume;
        speaker.levels.set(sides.map(|it| it * loudness), clarity);
    }
}

/// How loud something is for each ear, and how clear, when it's `towards` there as seen from
/// your head.
fn reaching(towards: Vec3, reach: f32) -> ([f32; 2], f32) {
    /// How much quieter it is for the far ear, at most.
    const SIDES: f32 = 0.75;
    /// Closer than this, in m, it's on both sides of you.
    const HEAD: f32 = 2.0;

    let distance = towards.length();
    let loudness = reach / (reach + distance);
    let side = towards.x / distance.max(HEAD);
    let ears = [1.0 - SIDES * side.max(0.0), 1.0 + SIDES * side.min(0.0)];
    // Far away, only the rumble arrives.
    let clarity = (1.2 * reach / (reach + distance)).clamp(0.08, 1.0);
    (ears.map(|ear| ear * loudness), clarity)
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
        // Right inside your head is fine too.
        assert_eq!(reaching(Vec3::ZERO, 20.0), ([1.0, 1.0], 1.0));
    }
}
