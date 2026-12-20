//! One sound being played. Its direction, distance and speed can change while it plays,
//! which the engine's own sounds can't do all of.

use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering::Relaxed},
};

use bevy::{
    audio::{ChannelCount, SampleRate, Source},
    prelude::*,
};

use crate::synth::RATE;

#[derive(Asset, TypePath, Clone)]
pub struct Voice {
    pub samples: Arc<[f32]>,
    pub repeats: bool,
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

impl Decodable for Voice {
    type Decoder = Playing;

    fn decoder(&self) -> Playing {
        Playing {
            sides: self.levels.sides(),
            voice: self.clone(),
            position: 0.0,
            muffled: 0.0,
            right: None,
        }
    }
}

/// Gives one sample for the left ear, then one for the right, and so on.
pub struct Playing {
    voice: Voice,
    /// In samples from the start.
    position: f64,
    muffled: f32,
    /// Follow the levels gradually, because jumps would crackle.
    sides: [f32; 2],
    right: Option<f32>,
}

impl Iterator for Playing {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        /// How much closer to the wanted loudness each sample gets: most of it in 10 ms.
        const FOLLOW: f32 = 0.004;

        if let Some(right) = self.right.take() {
            return Some(right);
        }
        let Voice {
            samples,
            repeats,
            levels,
        } = &self.voice;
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
        for (side, wanted) in self.sides.iter_mut().zip(levels.sides()) {
            *side += (wanted - *side) * FOLLOW;
        }
        self.right = Some(self.muffled * self.sides[1]);
        Some(self.muffled * self.sides[0])
    }
}

impl Source for Playing {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(samples: &[f32], repeats: bool, speed: f32) -> Voice {
        Voice {
            samples: samples.into(),
            repeats,
            levels: Levels::new(speed),
        }
    }

    #[test]
    fn each_ear_hears_its_own_loudness() {
        let voice = voice(&[1.0, 0.5, -1.0], false, 1.0);
        voice.levels.set([0.5, 0.1], 1.0);
        let heard: Vec<f32> = voice.decoder().collect();
        assert_eq!(heard, [0.5, 0.1, 0.25, 0.05, -0.5, -0.1]);
    }

    #[test]
    fn faster_sounds_are_shorter_and_repeating_ones_never_end() {
        let count = |repeats, speed| {
            let playing = voice(&[0.0; 1000], repeats, speed).decoder();
            playing.take(100_000).count()
        };
        assert_eq!(count(false, 1.0), 2000);
        assert_eq!(count(false, 2.0), 1000);
        assert_eq!(count(true, 1.7), 100_000);
    }

    #[test]
    fn a_change_of_loudness_is_followed_gradually() {
        let voice = voice(&[1.0; 10], true, 1.0);
        voice.levels.set([1.0, 1.0], 1.0);
        let mut playing = voice.decoder();
        assert_eq!(playing.next(), Some(1.0));
        voice.levels.set([0.0, 0.0], 1.0);
        let heard: Vec<f32> = playing.take(RATE as usize / 10).collect();
        assert!(heard.windows(3).all(|it| (it[2] - it[0]).abs() < 0.01));
        assert!(heard[heard.len() - 1] < 0.001);
    }
}
