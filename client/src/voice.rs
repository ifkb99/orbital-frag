//! Mixes everything that can be heard into the one sound that goes to the sound card.
//!
//! Mixing it ourselves lets direction, distance and speed change while something plays. It
//! also means that news about you is never lost in a fight, and that many guns at once
//! don't crackle. The music is made here too, under everything else.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

use bevy::{
    audio::{ChannelCount, SampleRate, Source},
    prelude::*,
};

use crate::{music::Conductor, synth::RATE};

/// What a sound is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// What goes on around you. It makes way for news, and is never too loud altogether.
    World,
    /// News about you: hits, damage, the match. Nothing covers it.
    News,
}

pub struct Voice {
    pub samples: Arc<[f32]>,
    pub repeats: bool,
    pub bus: Bus,
    /// It stops when nobody else holds on to these anymore.
    pub levels: Arc<Levels>,
}

/// How a [`Voice`] sounds right now. The game writes it and the sound card's thread
/// reads it, so these are numbers that both can touch at the same time.
pub struct Levels {
    left: AtomicU32,
    right: AtomicU32,
    /// 1 is clear. Towards 0, high sounds disappear.
    clarity: AtomicU32,
    /// 1 is normal, 2 is twice as fast and high.
    speed: AtomicU32,
}

impl Levels {
    pub fn new(speed: f32) -> Arc<Self> {
        let number = |value: f32| AtomicU32::new(value.to_bits());
        Arc::new(Self {
            left: number(0.0),
            right: number(0.0),
            clarity: number(1.0),
            speed: number(speed),
        })
    }

    pub fn set(&self, [left, right]: [f32; 2], clarity: f32) {
        self.left.store(left.to_bits(), Relaxed);
        self.right.store(right.to_bits(), Relaxed);
        self.clarity.store(clarity.to_bits(), Relaxed);
    }

    pub fn set_speed(&self, speed: f32) {
        self.speed.store(speed.to_bits(), Relaxed);
    }

    fn sides(&self) -> [f32; 2] {
        [&self.left, &self.right].map(|it| f32::from_bits(it.load(Relaxed)))
    }
}

/// Where voices go to be heard.
#[derive(Asset, Resource, TypePath, Clone, Default)]
pub struct Desk(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// Not playing yet.
    new: Mutex<Vec<Voice>>,
    volume: AtomicU32,
    /// Until the sound card's thread takes it.
    music: Mutex<Option<Box<Conductor>>>,
    music_volume: AtomicU32,
    /// How much is going on, and how muffled the music is, each from 0 to 1.
    mood: AtomicU32,
    muffled: AtomicU32,
    /// Low on health in a fight.
    danger: AtomicBool,
}

impl Desk {
    pub fn play(&self, voice: Voice) {
        /// Without a sound card, nobody ever takes them away.
        const MOST: usize = 64;

        let mut new = self.0.new.lock().unwrap_or_else(PoisonError::into_inner);
        if new.len() < MOST {
            new.push(voice);
        }
    }

    /// Of everything, from 0 to 1.
    pub fn set_volume(&self, volume: f32) {
        self.0.volume.store(volume.to_bits(), Relaxed);
    }

    /// Made ahead, because making it takes a while and the sound card can't wait.
    pub fn start_music(&self, conductor: Conductor) {
        let mut music = self.0.music.lock().unwrap_or_else(PoisonError::into_inner);
        *music = Some(Box::new(conductor));
    }

    /// Of the music, from 0 to 1, before the volume of everything.
    pub fn set_music_volume(&self, volume: f32) {
        self.0.music_volume.store(volume.to_bits(), Relaxed);
    }

    /// See [`Conductor::next`].
    pub fn set_mood(&self, wanted: f32, muffled: f32, danger: bool) {
        self.0.mood.store(wanted.to_bits(), Relaxed);
        self.0.muffled.store(muffled.to_bits(), Relaxed);
        self.0.danger.store(danger, Relaxed);
    }
}

impl Decodable for Desk {
    type Decoder = Mixing;

    fn decoder(&self) -> Mixing {
        Mixing {
            shared: self.0.clone(),
            playing: Vec::new(),
            until_next_look: 0,
            news: 0.0,
            world: 0.0,
            volume: f32::from_bits(self.0.volume.load(Relaxed)),
            music: None,
            music_volume: f32::from_bits(self.0.music_volume.load(Relaxed)),
            right: None,
        }
    }
}

/// Gives one sample for the left ear, then one for the right, and so on, forever.
pub struct Mixing {
    shared: Arc<Shared>,
    playing: Vec<Playing>,
    /// In samples.
    until_next_look: u32,
    /// How loud each [`Bus`] has been just now.
    news: f32,
    world: f32,
    volume: f32,
    music: Option<Box<Conductor>>,
    music_volume: f32,
    right: Option<f32>,
}

/// The loudest that the world gets, which leaves room for the news.
const WORLD_CEILING: f32 = 0.7;
/// How much of the world is left while there's loud news.
const MAKE_WAY: f32 = 0.45;
/// How much of the music is left while the world is as loud as it gets. It's what you need
/// to hear least, but it shouldn't pump.
const MUSIC_MAKES_WAY: f32 = 0.7;

impl Mixing {
    pub fn both_ears(&mut self) -> [f32; 2] {
        let music = self.music();
        let [mixed] = self.mix([music]);
        mixed
    }

    /// The world and the news under each of several musics, each made way for as the one
    /// music would be: to compare them in one go.
    pub fn mix<const N: usize>(&mut self, musics: [[f32; 2]; N]) -> [[f32; 2]; N] {
        /// In samples: every 1.5 ms.
        const LOOK_EVERY: u32 = 64;
        /// How much quieter "just now" gets with each sample: to a third in 0.15 s.
        const FORGET: f32 = 1.0 - 1.0 / (0.15 * RATE as f32);
        /// News this loud makes the world as quiet as it gets.
        const LOUD_NEWS: f32 = 0.25;
        const FOLLOW: f32 = 0.004;

        if self.until_next_look == 0 {
            self.until_next_look = LOOK_EVERY;
            // Rather a moment late than making the sound card wait.
            if let Ok(mut new) = self.shared.new.try_lock() {
                // Browsers stay silent until the first click. What was over by then is gone.
                let current = new.drain(..).filter(|it| Arc::strong_count(&it.levels) > 1);
                self.playing.extend(current.map(Playing::new));
            }
            if self.music.is_none()
                && let Ok(mut music) = self.shared.music.try_lock()
            {
                self.music = music.take();
            }
        }
        self.until_next_look -= 1;

        let (mut world, mut news) = ([0.0; 2], [0.0; 2]);
        self.playing.retain_mut(|playing| {
            let Some(sides) = playing.next() else {
                return false;
            };
            let bus = match playing.voice.bus {
                Bus::World => &mut world,
                Bus::News => &mut news,
            };
            bus[0] += sides[0];
            bus[1] += sides[1];
            true
        });
        let loudest = |sides: [f32; 2]| sides[0].abs().max(sides[1].abs());
        self.news = loudest(news).max(self.news * FORGET);
        let way = 1.0 - (1.0 - MAKE_WAY) * (self.news / LOUD_NEWS).min(1.0);
        let world = world.map(|side| side * way);
        self.world = loudest(world).max(self.world * FORGET);
        let squeeze = WORLD_CEILING / self.world.max(WORLD_CEILING);

        let wanted = f32::from_bits(self.shared.volume.load(Relaxed));
        self.volume += (wanted - self.volume) * FOLLOW;
        // Out of the way of the news like the world, and a little out of the world's way.
        let under_world = 1.0 - (1.0 - MUSIC_MAKES_WAY) * (self.world / WORLD_CEILING).min(1.0);
        musics.map(|music| {
            let music = music.map(|side| side * way * under_world);
            [0, 1].map(|ear| round_off(world[ear] * squeeze + news[ear] + music[ear]) * self.volume)
        })
    }

    /// Silence costs nothing: it waits where it was until it's heard again.
    fn music(&mut self) -> [f32; 2] {
        const FOLLOW: f32 = 0.004;
        let wanted = f32::from_bits(self.shared.music_volume.load(Relaxed));
        self.music_volume += (wanted - self.music_volume) * FOLLOW;
        let Some(conductor) = &mut self.music else {
            return [0.0; 2];
        };
        if self.music_volume < 1e-4 {
            return [0.0; 2];
        }
        let mood = f32::from_bits(self.shared.mood.load(Relaxed));
        let muffled = f32::from_bits(self.shared.muffled.load(Relaxed));
        conductor.in_danger(self.shared.danger.load(Relaxed));
        (conductor.next(mood, muffled)).map(|it| it * self.music_volume)
    }
}

/// Never louder than 1, and without a hard edge on the way there.
fn round_off(sample: f32) -> f32 {
    const FROM: f32 = 0.8;
    let over = sample.abs() - FROM;
    if over <= 0.0 {
        return sample;
    }
    (FROM + (1.0 - FROM) * (over / (1.0 - FROM)).tanh()).copysign(sample)
}

impl Iterator for Mixing {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        let [left, right] = self.both_ears();
        self.right = Some(right);
        Some(left)
    }
}

impl Source for Mixing {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).expect("2 isn't 0")
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).expect("it isn't 0")
    }

    fn total_duration(&self) -> Option<std::time::Duration> {
        None
    }
}

struct Playing {
    voice: Voice,
    /// In samples from the start.
    position: f64,
    muffled: f32,
    /// Follow the levels gradually, because jumps would crackle.
    sides: [f32; 2],
}

impl Playing {
    fn new(voice: Voice) -> Self {
        Self {
            sides: voice.levels.sides(),
            voice,
            position: 0.0,
            muffled: 0.0,
        }
    }

    /// One sample for each ear, until it's over.
    fn next(&mut self) -> Option<[f32; 2]> {
        /// How much closer to the wanted loudness each sample gets: most of it in 10 ms.
        const FOLLOW: f32 = 0.004;
        const SILENT: f32 = 0.0005;

        let Voice {
            samples,
            repeats,
            levels,
            ..
        } = &self.voice;
        let abandoned = Arc::strong_count(levels) == 1;
        if abandoned && self.sides.iter().all(|it| it.abs() < SILENT) {
            return None;
        }
        let mut before = self.position as usize;
        if before >= samples.len() {
            if !repeats || samples.is_empty() {
                return None;
            }
            self.position %= samples.len() as f64;
            before = self.position as usize;
        }
        let after = match samples.get(before + 1) {
            Some(after) => *after,
            None if *repeats => samples[0],
            None => 0.0,
        };
        let sample = samples[before].lerp(after, self.position.fract() as f32);
        self.position += f64::from(f32::from_bits(levels.speed.load(Relaxed)).max(0.01));

        let clarity = f32::from_bits(levels.clarity.load(Relaxed));
        self.muffled += (sample - self.muffled) * clarity;
        let wanted = if abandoned { [0.0; 2] } else { levels.sides() };
        for (side, wanted) in self.sides.iter_mut().zip(wanted) {
            *side += (wanted - *side) * FOLLOW;
        }
        Some(self.sides.map(|side| self.muffled * side))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(samples: &[f32], repeats: bool, speed: f32) -> Voice {
        Voice {
            samples: samples.into(),
            repeats,
            bus: Bus::World,
            levels: Levels::new(speed),
        }
    }

    fn all_of(playing: &mut Playing) -> Vec<[f32; 2]> {
        std::iter::from_fn(|| playing.next())
            .take(100_000)
            .collect()
    }

    #[test]
    fn each_ear_hears_its_own_loudness() {
        let voice = voice(&[1.0, 0.5, -1.0], false, 1.0);
        let levels = voice.levels.clone();
        levels.set([0.5, 0.1], 1.0);
        let heard = all_of(&mut Playing::new(voice));
        assert_eq!(heard, [[0.5, 0.1], [0.25, 0.05], [-0.5, -0.1]]);
    }

    #[test]
    fn faster_sounds_are_shorter_and_repeating_ones_never_end() {
        let count = |repeats, speed| {
            let voice = voice(&[0.0; 1000], repeats, speed);
            let _levels = voice.levels.clone();
            all_of(&mut Playing::new(voice)).len()
        };
        assert_eq!(count(false, 1.0), 1000);
        assert_eq!(count(false, 2.0), 500);
        assert_eq!(count(true, 1.7), 100_000);
    }

    #[test]
    fn a_change_of_loudness_is_followed_gradually() {
        let voice = voice(&[1.0; 10], true, 1.0);
        let levels = voice.levels.clone();
        levels.set([1.0, 1.0], 1.0);
        let mut playing = Playing::new(voice);
        assert_eq!(playing.next(), Some([1.0, 1.0]));
        levels.set([0.0, 0.0], 1.0);
        let heard: Vec<f32> = (0..RATE / 10).map(|_| playing.next().unwrap()[0]).collect();
        assert!(heard.windows(2).all(|it| (it[1] - it[0]).abs() < 0.01));
        assert!(heard[heard.len() - 1] < 0.001);
    }

    #[test]
    fn a_repeating_sound_fades_out_when_its_source_is_gone() {
        let voice = voice(&[1.0; 10], true, 1.0);
        let levels = voice.levels.clone();
        levels.set([1.0, 1.0], 1.0);
        let mut playing = Playing::new(voice);
        playing.next();
        drop(levels);
        let rest = all_of(&mut playing);
        assert!((100..RATE as usize / 10).contains(&rest.len()));
        assert!(rest.windows(2).all(|it| (it[1][0] - it[0][0]).abs() < 0.01));
    }

    /// Plays these for a while, each this loud, and returns how loud it got at the end.
    fn mixed(voices: &[(Bus, f32)]) -> f32 {
        let desk = Desk::default();
        desk.set_volume(1.0);
        let mut mixing = desk.decoder();
        let levels: Vec<_> = (voices.iter())
            .map(|(bus, loudness)| {
                let voice = Voice {
                    bus: *bus,
                    ..voice(&[1.0, -1.0], true, 1.0)
                };
                let levels = voice.levels.clone();
                levels.set([*loudness; 2], 1.0);
                desk.play(voice);
                levels
            })
            .collect();
        let heard: Vec<f32> = (0..10_000).map(|_| mixing.both_ears()[0]).collect();
        drop(levels);
        assert!(heard.iter().all(|it| it.abs() <= 1.0));
        heard[9_000..]
            .iter()
            .fold(0.0, |loudest, it| loudest.max(it.abs()))
    }

    #[test]
    fn many_guns_never_get_too_loud() {
        // Nothing happens to a single one.
        assert!((mixed(&[(Bus::World, 0.5)]) - 0.5).abs() < 0.01);
        let crowd = mixed(&[(Bus::World, 0.5); 20]);
        assert!((crowd - WORLD_CEILING).abs() < 0.02, "{crowd}");
    }

    #[test]
    fn the_world_makes_way_for_news() {
        let news = (Bus::News, 0.3);
        let together = mixed(&[(Bus::World, 0.5), news]);
        assert!(
            (together - (0.5 * MAKE_WAY + 0.3)).abs() < 0.02,
            "{together}"
        );
        // However much goes on, the news stays as loud as it is.
        let crowd = [(Bus::World, 0.5); 20].into_iter().chain([news]);
        let crowd = mixed(&crowd.collect::<Vec<_>>());
        assert!(crowd > WORLD_CEILING + 0.2, "{crowd}");
    }
}
