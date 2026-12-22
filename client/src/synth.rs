//! Makes every sound in the game out of noise and simple waves, so there are no sound
//! files to ship or download. Change a number and listen.

use std::{f32::consts::TAU, sync::Arc};

/// Samples per second.
pub const RATE: u32 = 44_100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Rocket,
    Shotgun,
    Revolver,
    /// The hammer cuts through the air.
    Swing,
    /// It hits someone.
    Smash,
    /// A bullet or pellet hits something.
    Strike,
    /// Another weapon comes into your hand.
    Draw,
    /// It can shoot now.
    Ready,
    /// It can't shoot yet.
    Dry,
    /// The old magazine comes out.
    Reload,
    /// The new one is in.
    Reloaded,
    Explosion,
    /// A rocket in flight. Repeats.
    Thrust,
    /// You hit someone.
    Hit,
    /// You killed someone.
    Kill,
    /// Someone hit you.
    Hurt,
    /// There isn't much health left.
    Alarm,
    Death,
    /// Someone picks up a health pack.
    Heal,
    /// Someone picks up armor.
    Armor,
    /// An upgrade for the jump pak appears somewhere.
    Appear,
    /// Someone picks one up.
    Upgrade,
    BootsOn,
    BootsOff,
    /// You're about to be as close to an asteroid as you'll get: let go now.
    Closest,
    /// You let go. Higher for more speed.
    Kept,
    /// The boots pull you through the air. Repeats.
    Hum,
    /// The boots catch the ground.
    Clunk,
    /// The jump pak.
    Burst,
    /// It has another burst ready.
    Charge,
    /// The grapple catches something.
    Hook,
    Unhook,
    /// Feet touch the ground, without magnets.
    Land,
    CountdownBeep,
    MatchStart,
    MatchOver,
}

impl Sound {
    pub const ALL: [Self; 36] = [
        Self::Rocket,
        Self::Shotgun,
        Self::Revolver,
        Self::Swing,
        Self::Smash,
        Self::Strike,
        Self::Draw,
        Self::Ready,
        Self::Dry,
        Self::Reload,
        Self::Reloaded,
        Self::Explosion,
        Self::Thrust,
        Self::Hit,
        Self::Kill,
        Self::Hurt,
        Self::Alarm,
        Self::Death,
        Self::Heal,
        Self::Armor,
        Self::Appear,
        Self::Upgrade,
        Self::BootsOn,
        Self::BootsOff,
        Self::Closest,
        Self::Kept,
        Self::Hum,
        Self::Clunk,
        Self::Burst,
        Self::Charge,
        Self::Hook,
        Self::Unhook,
        Self::Land,
        Self::CountdownBeep,
        Self::MatchStart,
        Self::MatchOver,
    ];

    pub fn repeats(self) -> bool {
        matches!(self, Self::Thrust | Self::Hum)
    }

    /// From -1 to 1. The loudest moment of every sound is the same, so how loud they are
    /// compared to each other is decided where they are played.
    pub fn samples(self) -> Arc<[f32]> {
        let mut noise = Noise(0x9E37_79B9);
        let (mut tone, mut second, mut third) = (Tone(0.0), Tone(0.0), Tone(0.0));
        let (mut dull, mut duller) = (LowPass(0.0), LowPass(0.0));
        // `fade(t, 10.0)` is down to a third after a tenth of a second.
        let fade = |t: f32, speed: f32| (-t * speed).exp();

        let mut samples = match self {
            // Something heavy leaves a tube: deep and hollow, with gas rushing out behind it.
            Self::Rocket => render(0.7, |t| {
                let thump = tone.sine(48.0 + 80.0 * fade(t, 14.0)) * fade(t, 8.0);
                let tube = second.sine(150.0 + 190.0 * fade(t, 22.0)) * fade(t, 13.0);
                let swell = 1.0 - fade(t, 40.0);
                let gas = dull.pass(noise.next(), 500.0 + 1800.0 * fade(t, 6.0)) * fade(t, 5.0);
                crunch(thump * 1.5 + tube * 0.9 + gas * swell * 1.3, 40.0)
            }),
            // The widest crack of them all, and then the pump: back, forth.
            Self::Shotgun => render(0.6, |t| {
                let hiss = noise.next();
                let crack = hiss * fade(t, 45.0);
                let body = dull.pass(hiss, 350.0 + 4500.0 * fade(t, 14.0)) * fade(t, 11.0);
                let thump = tone.sine(58.0 + 120.0 * fade(t, 30.0)) * fade(t, 15.0);
                let pump = |since: f32| if since < 0.0 { 0.0 } else { fade(since, 45.0) };
                let slide = pump(t - 0.3) * 0.7 + pump(t - 0.42);
                let metal = duller.pass(hiss, 3800.0) + second.sine(1150.0) * 0.25;
                crunch(
                    crack * 1.8 + body * 3.2 + thump * 1.2 + metal * slide * 0.55,
                    20.0,
                )
            }),
            // One hard bang with weight behind it, and the click of the cylinder after it.
            Self::Revolver => render(0.36, |t| {
                const CLICK: f32 = 0.16;
                let hiss = noise.next();
                let crack = (hiss - dull.pass(hiss, 1000.0)) * fade(t, 70.0);
                let body = duller.pass(hiss, 400.0 + 2600.0 * fade(t, 20.0)) * fade(t, 16.0);
                let knock = tone.sine(80.0 + 240.0 * fade(t, 38.0)) * fade(t, 16.0);
                let click = if t < CLICK {
                    0.0
                } else {
                    fade(t - CLICK, 80.0)
                };
                let metal = second.square(760.0) * 0.3 + third.sine(2130.0) * 0.4;
                crunch(
                    crack * 1.5 + body * 1.6 + knock * 1.6 + metal * click * 0.3,
                    18.0,
                )
            }),
            // Air, rising and gone: something heavy goes past.
            Self::Swing => render(0.32, |t| {
                let bow = (t / 0.32 * std::f32::consts::PI).sin().powi(2);
                dull.pass(noise.next(), 250.0 + 1500.0 * bow) * bow
            }),
            // Iron on armour, with a deep blow under it.
            Self::Smash => render(0.5, |t| {
                let blow = tone.sine(52.0 + 110.0 * fade(t, 28.0)) * fade(t, 11.0);
                let ring = second.sine(610.0) + third.sine(1487.0) * 0.6;
                let crack = dull.pass(noise.next(), 3000.0) * fade(t, 55.0);
                crunch(blow * 1.8 + ring * 0.35 * fade(t, 16.0) + crack * 1.6, 15.0)
            }),
            // Stone splinters, and something whirs away.
            Self::Strike => render(0.16, |t| {
                let chip = dull.pass(noise.next(), 4500.0) * fade(t, 70.0) * 1.8;
                chip + tone.sine(1500.0 + 1900.0 * fade(t, 14.0)) * 0.3 * fade(t, 26.0)
            }),
            // Off the shoulder, and up.
            Self::Draw => render(0.24, |t| {
                let swish = dull.pass(noise.next(), 900.0 + 9000.0 * t) * fade(t, 14.0);
                let click = tone.sine(690.0) * fade(t, 70.0);
                swish * (1.0 - fade(t, 60.0)) * 2.0 + click * 0.5
            }),
            // One firm clack: go.
            Self::Ready => render(0.16, |t| {
                let ring = tone.sine(520.0) + second.sine(1310.0) * 0.5;
                let snap = dull.pass(noise.next(), 4200.0) * fade(t, 85.0) * 2.0;
                ring * fade(t, 34.0) + snap
            }),
            // Small and empty.
            Self::Dry => render(0.06, |t| {
                tone.sine(2350.0) * 0.5 * fade(t, 130.0) + noise.next() * fade(t, 230.0)
            }),
            // A click, and metal sliding away.
            Self::Reload => render(0.22, |t| {
                let click = tone.sine(1250.0) * 0.5 * fade(t, 70.0) + noise.next() * fade(t, 160.0);
                let slide = dull.pass(noise.next(), 1500.0 + 5000.0 * t) * fade(t, 16.0);
                click + slide * 0.9
            }),
            // Two clacks, the second one heavier.
            Self::Reloaded => render(0.26, |t| {
                const SECOND: f32 = 0.09;
                let hiss = dull.pass(noise.next(), 3200.0);
                let ring = tone.sine(820.0) * 0.4 + second.sine(310.0) * 0.6;
                let first = (ring * 0.5 + hiss * 1.5) * fade(t, 65.0);
                let since = t - SECOND;
                if since < 0.0 {
                    return first;
                }
                first + (ring + hiss * 2.2) * fade(since, 38.0)
            }),
            // Falls apart into rumble.
            Self::Explosion => render(1.5, |t| {
                let hiss = noise.next();
                let blast = dull.pass(hiss, 90.0 + 3000.0 * fade(t, 7.0)) * fade(t, 4.0);
                let rumble = duller.pass(hiss, 110.0) * fade(t, 2.5);
                let boom = tone.sine(27.0 + 60.0 * fade(t, 8.0)) * fade(t, 4.5);
                crunch(blast * 3.5 + rumble * 5.0 + boom * 1.6, 20.0)
            }),
            Self::Thrust => repeating(1.0, |_| {
                let buzz = (tone.saw(90.0) + second.saw(137.0)) * 0.25;
                dull.pass(buzz + noise.next() * 0.8, 1800.0)
            }),
            // Short and high, to cut through everything else.
            Self::Hit => render(0.08, |t| {
                tone.square(1150.0) * 0.6 * fade(t, 35.0) + second.sine(2300.0) * fade(t, 50.0)
            }),
            // The same, going up.
            Self::Kill => render(0.4, |t| {
                let pitch = if t < 0.07 { 780.0 } else { 1170.0 };
                let since = if t < 0.07 { t } else { t - 0.07 };
                (tone.square(pitch) * 0.5 + second.sine(pitch * 2.0)) * fade(since, 11.0)
            }),
            // Right on the suit: a thud that's felt, and a slap that small speakers can play too.
            Self::Hurt => render(0.28, |t| {
                let thud = tone.sine(85.0 + 190.0 * fade(t, 22.0)) * fade(t, 13.0);
                let slap = dull.pass(noise.next(), 2600.0) * fade(t, 32.0);
                let plate = second.saw(310.0 + 120.0 * fade(t, 30.0)) * fade(t, 22.0);
                crunch(thud * 1.7 + slap * 2.4 + plate * 0.6, 16.0)
            }),
            // Two notes down, twice.
            Self::Alarm => render(0.52, |t| {
                let since = t % 0.13;
                let pitch = if t % 0.26 < 0.13 { 930.0 } else { 620.0 };
                (tone.square(pitch) * 0.4 + second.sine(pitch))
                    * fade(since, 9.0)
                    * (1.0 - fade(since, 600.0))
            }),
            // The suit powers down.
            Self::Death => render(0.9, |t| {
                let pitch = 35.0 + 320.0 * fade(t, 4.5);
                let whine = tone.saw(pitch) * 0.6 + second.saw(pitch * 1.49) * 0.4;
                let hiss = noise.next() * fade(t, 12.0);
                crunch(dull.pass(whine + hiss, 1600.0) * 1.6 * fade(t, 3.2), 12.0)
            }),
            // Magnets powering up, faster and faster.
            Self::BootsOn => render(0.34, |t| {
                let rise = (t / 0.26).min(1.0);
                let whine = tone.saw(70.0 + 330.0 * rise * rise) * 0.5;
                let sparkle = second.sine(280.0 + 1320.0 * rise * rise) * 0.35;
                let hum = dull.pass(whine, 500.0 + 3500.0 * rise) + sparkle * rise;
                let since = t - 0.26;
                let lock = if since < 0.0 {
                    0.0
                } else {
                    third.sine(660.0) * fade(since, 40.0)
                };
                hum * (0.35 + 0.65 * rise) * fade(since.max(0.0), 45.0) + lock * 0.8
            }),
            // And down again, until nothing is left.
            Self::BootsOff => render(0.42, |t| {
                let click = duller.pass(noise.next(), 4000.0) * fade(t, 90.0) * 1.2;
                let whine = tone.saw(45.0 + 355.0 * fade(t, 9.0)) * 0.5;
                let sparkle = second.sine(120.0 + 1480.0 * fade(t, 11.0)) * 0.35;
                let hum = dull.pass(whine, 300.0 + 3500.0 * fade(t, 9.0)) + sparkle;
                click + hum * fade(t, 6.5)
            }),
            // One clear, round tone, like a drop.
            Self::Closest => render(0.16, |t| {
                let swell = 1.0 - fade(t, 200.0);
                (tone.sine(659.3) + second.sine(1318.5) * 0.3) * swell * fade(t, 22.0)
            }),
            // An A that rings on, so that others can follow from it.
            Self::Kept => render(0.7, |t| {
                let swell = 1.0 - fade(t, 120.0);
                let bell = tone.sine(440.0) + second.sine(880.0) * 0.4 * fade(t, 6.0);
                (bell + third.sine(1320.0) * 0.2 * fade(t, 14.0)) * swell * fade(t, 6.5)
            }),
            // Two notes that rub against each other, with a throb from the magnets. All of them
            // fit into two seconds a whole number of times, so the second time around starts
            // and ends the same.
            Self::Hum => render(4.0, |t| {
                let deep = tone.saw(82.0) + second.saw(83.5);
                let ring = third.sine(328.0) * 0.5;
                let throb = 0.75 + 0.25 * (t * TAU * 6.0).sin();
                crunch((dull.pass(deep, 900.0) + ring) * throb * 0.6, 24.0)
            })
            .split_off(2 * RATE as usize),
            // Heavy metal on rock. It rings for a moment, because now you're part of it.
            Self::Clunk => render(0.45, |t| {
                let thud = tone.sine(62.0 + 110.0 * fade(t, 40.0)) * fade(t, 14.0);
                let plate = second.sine(233.0) + third.sine(617.0) * 0.55;
                let snap = dull.pass(noise.next(), 3000.0) * fade(t, 65.0);
                crunch(thud * 1.1 + plate * 1.1 * fade(t, 11.0) + snap * 3.2, 28.0)
            }),
            // Gas under pressure, all of it at once.
            Self::Burst => render(0.4, |t| {
                let swell = 1.0 - fade(t, 90.0);
                let jet = dull.pass(noise.next(), 900.0 + 5000.0 * fade(t, 10.0));
                let body = tone.saw(70.0 + 60.0 * fade(t, 12.0)) * 0.3;
                crunch(
                    (jet * 1.6 + body) * swell * fade((t - 0.14).max(0.0), 16.0),
                    32.0,
                )
            }),
            // Two warm notes up, with a little air. Nothing else in the game rises like this.
            Self::Heal => render(0.45, |t| {
                let (pitch, since) = match t {
                    ..0.1 => (523.0, t),
                    _ => (784.0, t - 0.1),
                };
                let swell = 1.0 - fade(since, 90.0);
                let note = tone.sine(pitch) + second.sine(pitch * 2.0) * 0.25;
                note * swell * fade(since, 9.0)
                    + dull.pass(noise.next(), 3000.0) * 0.35 * fade(t, 12.0)
            }),
            // A plate that locks into place: two dull clanks, the second one lower.
            Self::Armor => render(0.4, |t| {
                let (pitch, since) = match t {
                    ..0.11 => (410.0, t),
                    _ => (290.0, t - 0.11),
                };
                let swell = 1.0 - fade(since, 400.0);
                let plate = tone.sine(pitch)
                    + second.sine(pitch * 2.76) * 0.5
                    + third.sine(pitch * 5.4) * 0.2;
                let clank = dull.pass(noise.next(), 2500.0) * fade(since, 70.0);
                (plate * fade(since, 14.0) + clank) * swell
            }),
            // Far away and slow to arrive: three notes that pile up, and hang there.
            Self::Appear => render(1.6, |t| {
                let from = |start: f32| match t - start {
                    since if since < 0.0 => 0.0,
                    since => (1.0 - fade(since, 12.0)) * fade(since, 2.4),
                };
                tone.sine(392.0) * from(0.0)
                    + second.sine(587.3) * from(0.18) * 0.8
                    + third.sine(880.0) * from(0.36) * 0.6
            }),
            // The jump pak takes a deep breath: a sweep upwards that ends in a click.
            Self::Upgrade => render(0.6, |t| {
                let rise = (t / 0.42).min(1.0);
                let whirr = tone.saw(110.0 + 330.0 * rise * rise) * 0.35;
                let air = dull.pass(noise.next(), 400.0 + 4000.0 * rise);
                let swell = rise * fade((t - 0.42).max(0.0), 60.0);
                let click = match t - 0.42 {
                    since if since < 0.0 => 0.0,
                    since => second.sine(1320.0) * fade(since, 26.0),
                };
                (whirr + air * 0.8) * swell + click * 0.9
            }),
            // A valve closes.
            Self::Charge => render(0.14, |t| {
                let swell = 1.0 - fade(t, 70.0);
                let note = tone.sine(880.0) + second.sine(1320.0) * 0.5;
                note * swell * fade(t, 24.0) + dull.pass(noise.next(), 5000.0) * 0.5 * fade(t, 60.0)
            }),
            // A line shooting out, and metal biting into rock.
            Self::Hook => render(0.32, |t| {
                const BITE: f32 = 0.07;
                let since = t - BITE;
                if since < 0.0 {
                    let line = dull.pass(noise.next(), 2500.0 + 50_000.0 * t);
                    return line * 0.8 + second.saw(300.0 + 9000.0 * t) * 0.15;
                }
                let ring = tone.sine(940.0) * 0.5 + third.sine(1510.0) * 0.35;
                let crack = dull.pass(noise.next(), 3500.0) * fade(since, 70.0) * 2.0;
                ring * fade(since, 16.0) + crack
            }),
            // Only a snap.
            Self::Unhook => render(0.12, |t| {
                let snap = dull.pass(noise.next(), 3000.0) * fade(t, 80.0) * 1.5;
                snap + tone.sine(380.0 + 500.0 * fade(t, 40.0)) * 0.6 * fade(t, 35.0)
            }),
            Self::Land => render(0.16, |t| {
                let thud = tone.sine(48.0 + 70.0 * fade(t, 35.0)) * fade(t, 22.0);
                thud * 1.5 + dull.pass(noise.next(), 700.0) * 2.0 * fade(t, 40.0)
            }),
            Self::CountdownBeep => render(0.14, |t| {
                (tone.square(440.0) * 0.4 + second.sine(440.0)) * fade(t, 14.0)
            }),
            Self::MatchStart => render(0.7, |t| {
                (tone.square(880.0) * 0.4 + second.sine(880.0) + third.sine(1320.0) * 0.5)
                    * fade(t, 5.0)
            }),
            // Three notes down, the last one long.
            Self::MatchOver => render(1.2, |t| {
                let (pitch, since) = match t {
                    ..0.16 => (660.0, t),
                    ..0.32 => (550.0, t - 0.16),
                    _ => (330.0, t - 0.32),
                };
                (tone.square(pitch) * 0.4 + second.sine(pitch) + third.sine(pitch * 1.5) * 0.4)
                    * fade(since, 4.0)
            }),
        };
        if !self.repeats() {
            end_softly(&mut samples);
        }
        let peak = samples.iter().fold(0.0_f32, |peak, it| peak.max(it.abs()));
        for sample in &mut samples {
            *sample /= peak.max(f32::EPSILON);
        }
        samples.into()
    }
}

/// Asks `wave` for a sample at every moment, in seconds from the start.
fn render(seconds: f32, mut wave: impl FnMut(f32) -> f32) -> Vec<f32> {
    let count = (seconds * RATE as f32) as usize;
    (0..count).map(|i| wave(i as f32 / RATE as f32)).collect()
}

/// Like [`render`], but the end flows over into the start.
fn repeating(seconds: f32, wave: impl FnMut(f32) -> f32) -> Vec<f32> {
    const OVERLAP: f32 = 0.2;
    let mut samples = render(seconds + OVERLAP, wave);
    let overlap = (OVERLAP * RATE as f32) as usize;
    let length = samples.len() - overlap;
    for i in 0..overlap {
        // Like this, noise stays as loud all the way through.
        let (rising, falling) = (i as f32 / overlap as f32 * TAU / 4.0).sin_cos();
        samples[i] = samples[i] * rising + samples[length + i] * falling;
    }
    samples.truncate(length);
    samples
}

/// Stopping in the middle of a wave would click.
fn end_softly(samples: &mut [f32]) {
    let fade = samples.len().min(RATE as usize / 100);
    for (i, sample) in samples.iter_mut().rev().take(fade).enumerate() {
        *sample *= i as f32 / fade as f32;
    }
}

/// Overdriven, and with only so many steps between silent and loud, like an old sound card.
fn crunch(sample: f32, steps: f32) -> f32 {
    (sample.tanh() * steps).round() / steps
}

/// The same noise every time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// A wave whose pitch can change along the way. Holds how far through it is, from 0 to 1.
struct Tone(f32);

impl Tone {
    fn step(&mut self, pitch: f32) -> f32 {
        self.0 = (self.0 + pitch / RATE as f32).fract();
        self.0
    }

    fn sine(&mut self, pitch: f32) -> f32 {
        (self.step(pitch) * TAU).sin()
    }

    fn saw(&mut self, pitch: f32) -> f32 {
        self.step(pitch) * 2.0 - 1.0
    }

    fn square(&mut self, pitch: f32) -> f32 {
        if self.step(pitch) < 0.5 { 1.0 } else { -1.0 }
    }
}

/// Takes away everything much higher than `pitch`.
struct LowPass(f32);

impl LowPass {
    fn pass(&mut self, sample: f32, pitch: f32) -> f32 {
        self.0 += (sample - self.0) * (1.0 - (-TAU * pitch / RATE as f32).exp());
        self.0
    }
}

/// With `channels` samples for every moment.
#[cfg(test)]
pub fn wave_file(samples: &[f32], channels: u16) -> Vec<u8> {
    let data: Vec<u8> = (samples.iter())
        .flat_map(|it| ((it * 32767.0) as i16).to_le_bytes())
        .collect();
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    file.extend(channels.to_le_bytes());
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2 * u32::from(channels)).to_le_bytes());
    file.extend((2 * channels).to_le_bytes());
    file.extend(b"\x10\0data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_can_be_heard_and_never_clicks() {
        for sound in Sound::ALL {
            let samples = sound.samples();
            assert!(samples.iter().all(|it| it.abs() <= 1.0), "{sound:?}");
            let seconds = samples.len() as f32 / RATE as f32;
            assert!((0.05..5.0).contains(&seconds), "{sound:?}: {seconds} s");
            let power = samples.iter().map(|it| it * it).sum::<f32>() / samples.len() as f32;
            assert!(power > 0.0005, "{sound:?}: {power}");
            let offset = samples.iter().sum::<f32>() / samples.len() as f32;
            assert!(offset.abs() < 0.05, "{sound:?}: {offset}");
            let end = samples[samples.len() - 1];
            if sound.repeats() {
                // No further than it ever goes from one sample to the next anyway.
                let steps = samples.windows(2).map(|two| (two[1] - two[0]).abs());
                let widest = steps.fold(0.0, f32::max);
                assert!((samples[0] - end).abs() <= widest, "{sound:?}");
            } else {
                assert!(end.abs() < 0.01, "{sound:?}: {end}");
            }
        }
    }

    /// For listening to them outside the game: `cargo test -p orbifrag write_them -- --ignored`
    #[test]
    #[ignore = "writes files"]
    fn write_them_to_files() {
        let folder = std::path::Path::new("../target/sounds");
        std::fs::create_dir_all(folder).unwrap();
        for sound in Sound::ALL {
            let file = wave_file(&sound.samples(), 1);
            std::fs::write(folder.join(format!("{sound:?}.wav")), file).unwrap();
        }
    }
}
