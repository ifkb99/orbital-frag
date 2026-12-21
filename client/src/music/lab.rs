//! A workbench for the guitar's sound: the same riff through different guitars, one change
//! at a time, to hear which one helps. Nothing here plays in the game.
//!
//! `cargo test -p orbifrag guitar_lab -- --ignored --nocapture` writes `target/sounds/lab`.

use super::*;

/// How loud the new strings are, to give the amp what today's strings give it.
const HANDS_LEVEL: f32 = 0.79;

/// One way to make a guitar sound: it gets the same strums the band's guitars get.
trait Rig {
    fn strum(&mut self, strum: Strum);
    fn next(&mut self) -> f32;
}

/// Today's guitar, as the band builds it.
fn today(score: &Score, seed: u32, delay: u32, detune: f32) -> Guitar {
    Guitar {
        muted_keep: score.muted_keep,
        gate: score.gate,
        follow: 0.0,
        open: 1.0,
        strings: std::array::from_fn(|_| Pluck::new()),
        tight: OnePole::default(),
        cab: [Svf::default(); 2],
        body: OnePole::default(),
        dc: OnePole::default(),
        pending: None,
        delay,
        detune,
        rng: Rng(seed),
    }
}

/// The strums of a riff, in samples from the start, for as many bars as asked.
fn strums(score: &Score, riff: usize, bars: usize) -> Vec<(u64, Strum)> {
    let read = Read::new(score).unwrap();
    let mut track = Track::new(
        &notation::part(score.riffs[riff], &read.meter).unwrap(),
        read.meter.length,
    );
    // Transposed like the band does it.
    let by = semitones(f32::from(score.low_transpose));
    let tick_length = f64::from(RATE) * 60.0 / f64::from(score.tempo) / f64::from(WHOLE / 4);
    let cycle = read.meter.length;
    let per_bar = cycle as usize / read.meter.bars.len();
    let mut out = Vec::new();
    for tick in 0..(bars * per_bar) as u64 {
        let at = (tick % u64::from(cycle)) as u32;
        if at == 0 {
            track.next = 0;
        }
        while let Some(act) = track.take(at) {
            let strum = match act {
                Act::Play { pitches, muted } => Strum::Chord(pitches[0] * by, muted),
                Act::Stop => Strum::Choke,
            };
            out.push(((tick as f64 * tick_length) as u64, strum));
        }
    }
    out
}

/// Two guitars, left and right, through the strums: louder than anything else, so the
/// files can be compared at the same loudness.
fn play(
    strums: &[(u64, Strum)],
    seconds: f32,
    rigs: &mut [Box<dyn Rig>; 2],
    mut room: Option<(Room, f32)>,
) -> Vec<f32> {
    let length = (seconds * SR) as u64;
    let mut next = 0;
    let mut out = Vec::with_capacity(length as usize * 2);
    for clock in 0..length {
        while let Some(&(at, strum)) = strums.get(next) {
            if at > clock {
                break;
            }
            for rig in rigs.iter_mut() {
                rig.strum(strum);
            }
            next += 1;
        }
        let sides = [rigs[0].next(), rigs[1].next()];
        let wet = room.as_mut().map_or([0.0; 2], |(room, send)| {
            room.next((sides[0] + sides[1]) * *send)
        });
        out.push(sides[0] + wet[0]);
        out.push(sides[1] + wet[1]);
    }
    // The same loudness for all of them, by their average power.
    let power = (out.iter().map(|it| it * it).sum::<f32>() / out.len() as f32).sqrt();
    let gain = 0.12 / power.max(1e-9);
    out.iter().map(|it| (it * gain).clamp(-1.0, 1.0)).collect()
}

fn write(name: &str, samples: &[f32], channels: u16) {
    let folder = std::path::Path::new("../target/sounds/lab");
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(
        folder.join(name),
        crate::synth::wave_file(samples, channels),
    )
    .unwrap();
}

/// A second-order filter, from the Audio EQ Cookbook, at any sample rate.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn from(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b: b.map(|it| (it / a[0]) as f32),
            a: [(a[1] / a[0]) as f32, (a[2] / a[0]) as f32],
            z: [0.0; 2],
        }
    }

    fn parts(freq: f64, q: f64, rate: f64) -> (f64, f64) {
        let w = std::f64::consts::TAU * freq / rate;
        (w.cos(), w.sin() / (2.0 * q))
    }

    fn low(freq: f64, q: f64, rate: f64) -> Self {
        let (c, alpha) = Self::parts(freq, q, rate);
        Self::from(
            [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0],
            [1.0 + alpha, -2.0 * c, 1.0 - alpha],
        )
    }

    fn high(freq: f64, q: f64, rate: f64) -> Self {
        let (c, alpha) = Self::parts(freq, q, rate);
        Self::from(
            [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0],
            [1.0 + alpha, -2.0 * c, 1.0 - alpha],
        )
    }

    /// A bump, or a dip below 0 dB.
    fn peak(freq: f64, q: f64, db: f64, rate: f64) -> Self {
        let (c, alpha) = Self::parts(freq, q, rate);
        let a = 10f64.powf(db / 40.0);
        Self::from(
            [1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a],
            [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a],
        )
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Runs a curve `times` faster than the sound, so the overtones it makes above what can be
/// heard are filtered away instead of folding back down as tones that don't belong.
struct Oversampled {
    times: usize,
    up: [Biquad; 4],
    down: [Biquad; 4],
}

impl Oversampled {
    fn new(times: usize) -> Self {
        let rate = f64::from(SR) * times as f64;
        // Eighth-order Butterworth just under what's heard.
        let qs = [0.5098, 0.6013, 0.9000, 2.5629];
        let filters = qs.map(|q| Biquad::low(19_000.0, q, rate));
        Self {
            times,
            up: filters,
            down: filters,
        }
    }

    fn run(&mut self, x: f32, curve: impl Fn(f32) -> f32) -> f32 {
        if self.times == 1 {
            return curve(x);
        }
        let mut out = 0.0;
        for i in 0..self.times {
            let mut s = if i == 0 { x * self.times as f32 } else { 0.0 };
            for f in &mut self.up {
                s = f.run(s);
            }
            let mut s = curve(s);
            for f in &mut self.down {
                s = f.run(s);
            }
            if i == 0 {
                out = s;
            }
        }
        out
    }
}

impl Biquad {
    /// Everything below `freq` up or down by `db`.
    fn low_shelf(freq: f64, db: f64, rate: f64) -> Self {
        let a = 10f64.powf(db / 40.0);
        let w = std::f64::consts::TAU * freq / rate;
        let (c, alpha) = (w.cos(), w.sin() / 2.0 * std::f64::consts::SQRT_2);
        let root = 2.0 * a.sqrt() * alpha;
        Self::from(
            [
                a * ((a + 1.0) - (a - 1.0) * c + root),
                2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                a * ((a + 1.0) - (a - 1.0) * c - root),
            ],
            [
                (a + 1.0) + (a - 1.0) * c + root,
                -2.0 * ((a - 1.0) + (a + 1.0) * c),
                (a + 1.0) + (a - 1.0) * c - root,
            ],
        )
    }
}

/// A string after Jaffe and Smith's extended Karplus-Strong: tuned to a fraction of a
/// sample, losing its top faster than its bottom, and plucked at a point along it.
struct Eks {
    line: Vec<f32>,
    write: usize,
    /// Whole samples of delay; the loss filter adds one and the all-pass the rest.
    whole: usize,
    period: f32,
    allpass: f32,
    ap: [f32; 2],
    taps: [f32; 2],
    /// The loss filter: the middle tap and the two beside it.
    gains: [f32; 2],
    /// What the pick puts in, still to go into the loop.
    excite: Vec<f32>,
    excite_at: usize,
}

impl Eks {
    fn new() -> Self {
        Self {
            line: vec![0.0; 4096],
            write: 0,
            whole: 2,
            period: 2.0,
            allpass: 0.0,
            ap: [0.0; 2],
            taps: [0.0; 2],
            gains: [0.0; 2],
            excite: Vec::new(),
            excite_at: 0,
        }
    }

    /// Keeps `keep` of its lowest note each time round, as today's strings do; lower
    /// `bright` loses the top faster.
    fn damp(&mut self, keep: f32, bright: f32) {
        self.gains = [keep * (1.0 + bright) / 2.0, keep * (1.0 - bright) / 4.0];
    }

    fn pluck(&mut self, pitch: f32, keep: f32, bright: f32, pick: Pick, rng: &mut Rng) {
        self.period = SR / pitch;
        let rest = self.period - 1.0;
        let whole = (rest - 0.3).floor().max(1.0);
        let fraction = rest - whole;
        self.whole = whole as usize;
        self.allpass = (1.0 - fraction) / (1.0 + fraction);
        self.damp(keep, bright);
        // The pick stops what was ringing, mostly.
        for it in &mut self.line {
            *it *= 0.3;
        }
        let length = self.period as usize;
        let mut smooth = 0.0;
        let mut burst: Vec<f32> = (0..length)
            .map(|_| {
                smooth += (rng.noise() - smooth) * pick.edge;
                smooth
            })
            .collect();
        // Plucked a little way along the string, some overtones are missing.
        let at = ((pick.along * self.period) as usize).max(1);
        for i in (at..length).rev() {
            burst[i] -= burst[i - at];
        }
        let mean = burst.iter().sum::<f32>() / length as f32;
        self.excite = burst.iter().map(|it| (it - mean) * pick.force).collect();
        self.excite_at = 0;
    }

    fn next(&mut self) -> f32 {
        let len = self.line.len();
        let x = self.line[(self.write + len - self.whole) % len];
        let [middle, side] = self.gains;
        let y = side * x + middle * self.taps[0] + side * self.taps[1];
        self.taps = [x, self.taps[0]];
        let a = self.allpass * y + self.ap[0] - self.allpass * self.ap[1];
        self.ap = [y, a];
        let input = match self.excite.get(self.excite_at) {
            Some(&it) => {
                self.excite_at += 1;
                it
            }
            None => 0.0,
        };
        self.line[self.write] = a + input;
        self.write = (self.write + 1) % len;
        x
    }
}

/// How one pick goes in: how sharp, where along the string, how hard.
#[derive(Clone, Copy)]
struct Pick {
    edge: f32,
    along: f32,
    force: f32,
}

/// Which changes a [`Chain`] makes to today's guitar.
#[derive(Clone, Copy, Default)]
struct Setup {
    /// How many times faster the distortion runs: 1 is today's.
    oversample: usize,
    /// Several gain stages, filtered between, instead of one curve.
    amp: bool,
    /// A speaker cabinet's shape, instead of two low-passes.
    cab: bool,
    /// Strings that lose their top first, picks that differ, players a little apart.
    hands: bool,
}

/// What a high-gain amp does around its gain stages, in order.
struct Amp {
    pre: [Biquad; 2],
    dc: [OnePole; 2],
    treble: OnePole,
    stoppers: OnePole,
    between: Biquad,
    bus: [Biquad; 4],
}

impl Amp {
    fn new() -> Self {
        let rate = f64::from(SR);
        Self {
            // Bass out before it clips, so the low notes stay tight.
            pre: [
                Biquad::high(60.0, 0.7, rate),
                Biquad::low_shelf(170.0, -4.0, rate),
            ],
            dc: [OnePole::default(); 2],
            // A valve stage's top falls from about 1.6 kHz.
            treble: OnePole::default(),
            stoppers: OnePole::default(),
            between: Biquad::low_shelf(170.0, -4.0, rate),
            // As modern metal is mixed: less mud, less honk, no fizz.
            bus: [
                Biquad::high(85.0, 0.7, rate),
                Biquad::peak(260.0, 0.8, -3.0, rate),
                Biquad::peak(1300.0, 0.8, -3.0, rate),
                Biquad::low(7500.0, 0.7, rate),
            ],
        }
    }
}

/// A 4x12 with Vintage 30s, from what's published about them: 70 Hz to 5 kHz, a little
/// more definition just above the lowest notes, a notch where speakers buzz, and a steep
/// fall above 5 kHz.
struct Cab([Biquad; 6]);

impl Cab {
    fn new() -> Self {
        let rate = f64::from(SR);
        Self([
            Biquad::high(75.0, 0.7, rate),
            Biquad::peak(110.0, 1.0, 3.0, rate),
            Biquad::peak(2900.0, 4.0, -6.0, rate),
            // Sixth-order Butterworth: 36 dB an octave.
            Biquad::low(5000.0, 0.5176, rate),
            Biquad::low(5000.0, std::f64::consts::FRAC_1_SQRT_2, rate),
            Biquad::low(5000.0, 1.9319, rate),
        ])
    }

    fn run(&mut self, x: f32) -> f32 {
        self.0.iter_mut().fold(x, |x, f| f.run(x))
    }
}

/// Today's guitar, taken apart so that each stage can be swapped.
struct Chain {
    setup: Setup,
    guitar: Guitar,
    drive: f32,
    shaper: Oversampled,
    second: Oversampled,
    amp: Amp,
    speaker: Cab,
    strings: [Eks; 3],
    /// Samples to wait, the root's pitch and whether it's muted, for each string.
    waiting: [Option<(u32, f32, bool)>; 3],
    downstroke: bool,
    rng: Rng,
}

impl Chain {
    fn new(score: &Score, seed: u32, setup: Setup) -> Self {
        let side = (seed % 2) as usize;
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9) | 1);
        // Each player's guitar is tuned a few cents off the other's.
        let detune = if setup.hands {
            semitones((rng.unit() - 0.5) * 0.08)
        } else {
            [1.0, semitones(0.04)][side]
        };
        Self {
            setup,
            guitar: today(
                score,
                [0x1234_5678, 0x8765_4321][side],
                [0, (0.009 * SR) as u32][side],
                detune,
            ),
            drive: score.drive,
            shaper: Oversampled::new(setup.oversample.max(1)),
            second: Oversampled::new(setup.oversample.max(1)),
            amp: Amp::new(),
            speaker: Cab::new(),
            strings: std::array::from_fn(|_| Eks::new()),
            waiting: [None; 3],
            downstroke: true,
            rng,
        }
    }

    /// The new strings: each a little after the one above it, as the pick goes across.
    fn hands(&mut self) -> f32 {
        for (i, string) in self.strings.iter_mut().enumerate() {
            let Some((left, pitch, muted)) = &mut self.waiting[i] else {
                continue;
            };
            if *left > 0 {
                *left -= 1;
                continue;
            }
            let (pitch, muted) = (*pitch, *muted);
            self.waiting[i] = None;
            if pitch == 0.0 {
                // Choked: the hand comes down on the strings, as quickly as today's.
                string.damp(0.6, 0.0);
                continue;
            }
            let rng = &mut self.rng;
            let pitch = pitch * self.guitar.detune * semitones([0.0, 7.0, 12.0][i]);
            // An upstroke is a little lighter and brighter.
            let stroke = if self.downstroke { 1.0 } else { 0.85 };
            let pick = Pick {
                edge: if muted { 0.35 } else { 0.6 } * (0.9 + 0.2 * rng.unit()),
                along: 0.1 + 0.1 * rng.unit(),
                force: stroke * (0.85 + 0.15 * rng.unit()),
            };
            // As long as today's strings ring, but a palm-muted one loses its top first.
            let (keep, bright) = if muted {
                (self.guitar.muted_keep, 0.0)
            } else {
                (0.997, 0.6)
            };
            string.pluck(pitch, keep, bright, pick, rng);
        }
        self.strings.iter_mut().map(Eks::next).sum()
    }
}

impl Chain {
    /// What the strings give the pickups, before the amp.
    fn strings(&mut self) -> f32 {
        if self.setup.hands {
            self.hands() * HANDS_LEVEL
        } else {
            let g = &mut self.guitar;
            if let Some((left, strum)) = &mut g.pending {
                if *left > 0 {
                    *left -= 1;
                } else {
                    match *strum {
                        Strum::Chord(pitch, muted) => {
                            let (brightness, keep) = if muted {
                                (0.25, g.muted_keep)
                            } else {
                                (0.6, 0.997)
                            };
                            for (string, interval) in g.strings.iter_mut().zip([0.0, 7.0, 12.0]) {
                                let pitch = pitch * g.detune * semitones(interval);
                                string.pluck(pitch, brightness, keep, &mut g.rng);
                            }
                        }
                        Strum::Choke => g.choke(),
                    }
                    g.pending = None;
                }
            }
            g.strings.iter_mut().map(Pluck::next).sum()
        }
    }
}

impl Rig for Chain {
    fn strum(&mut self, strum: Strum) {
        if !self.setup.hands {
            self.guitar.strum(Some(strum));
            return;
        }
        // Nobody plays exactly on the beat: up to 6 ms late, and the strings 1 ms apart.
        let late = (self.rng.unit() * 0.006 * SR) as u32;
        let spread = (0.001 * SR) as u32;
        let (pitch, muted) = match strum {
            Strum::Chord(pitch, muted) => (pitch, muted),
            Strum::Choke => (0.0, false),
        };
        for (i, wait) in self.waiting.iter_mut().enumerate() {
            let i = if self.downstroke { i } else { 2 - i };
            *wait = Some((late + spread * i as u32, pitch, muted));
        }
        if pitch != 0.0 {
            self.downstroke = !self.downstroke;
        }
    }

    fn next(&mut self) -> f32 {
        let raw = self.strings();
        let g = &mut self.guitar;
        let bias = 0.15_f32;
        let drive = self.drive;
        let driven = if self.setup.amp {
            // Two stages, the first lopsided like a valve, filtered between.
            let amp = &mut self.amp;
            let x = amp.pre.iter_mut().fold(raw, |x, f| f.run(x));
            let first = drive * 0.4;
            let x = self
                .shaper
                .run(x, |x| (x * first + 0.3).tanh() - 0.3_f32.tanh());
            let x = amp.dc[0].high(x, 20.0);
            let x = amp.treble.low(amp.between.run(x), 1600.0);
            let x = self.second.run(x * 4.0, |x| (x * 3.0).tanh());
            let x = amp.stoppers.low(amp.dc[1].high(x, 20.0), 6000.0);
            amp.bus.iter_mut().fold(x, |x, f| f.run(x))
        } else {
            let raw = g.tight.high(raw, 100.0);
            self.shaper
                .run(raw, |x| (x * drive + bias).tanh() - bias.tanh())
        };
        let out = if self.setup.cab {
            self.speaker.run(driven)
        } else {
            let cab = g.cab[0].low(driven, 2600.0, 0.9);
            let cab = g.cab[1].low(cab, 1800.0, 0.6);
            let body = g.body.low(driven, 300.0);
            g.dc.high(cab + body * 1.5, 70.0)
        };
        if g.gate <= 0.0 {
            return out;
        }
        const LET_GO: f32 = 1.0 - 1.0 / (0.03 * SR);
        g.follow = raw.abs().max(g.follow * LET_GO);
        let wanted = (g.follow / g.gate).min(1.0);
        g.open += (wanted - g.open) * 0.01;
        out * g.open * g.open
    }
}

/// Two takes on one side, as a record has it: the second further back and quieter.
struct Doubled([Chain; 2]);

impl Rig for Doubled {
    fn strum(&mut self, strum: Strum) {
        for it in &mut self.0 {
            it.strum(strum);
        }
    }

    fn next(&mut self) -> f32 {
        let [front, back] = &mut self.0;
        front.next() + back.next() * 0.6
    }
}

#[test]
#[ignore = "writes files to listen to"]
fn guitar_lab() {
    let score = &FORGE_IN_A;
    let seconds = 8.0 * 4.0 * 60.0 / score.tempo + 1.0;
    let riff = strums(score, 1, 8);
    let none = Setup::default();
    let smooth = Setup {
        oversample: 4,
        ..none
    };
    let amp = Setup {
        amp: true,
        ..smooth
    };
    let cab = Setup {
        cab: true,
        ..smooth
    };
    let both = Setup { cab: true, ..amp };
    let hands = Setup {
        hands: true,
        ..both
    };
    let rigs = [
        ("a-today", none, false),
        ("b-oversampled", smooth, false),
        ("c-amp", amp, false),
        ("d-cab", cab, false),
        ("e-amp-and-cab", both, false),
        ("f-hands", hands, false),
        ("g-doubled", hands, true),
        ("h-doubled-2x", Setup { oversample: 2, ..hands }, true),
        ("i-doubled-1x", Setup { oversample: 1, ..hands }, true),
        ("j-doubled-no-amp", Setup { amp: false, ..hands }, true),
    ];
    let mut list = String::new();
    for (name, setup, doubled) in rigs {
        let make = |side: u32| -> Box<dyn Rig> {
            if doubled {
                Box::new(Doubled([
                    Chain::new(score, side, setup),
                    Chain::new(score, side + 2, setup),
                ]))
            } else {
                Box::new(Chain::new(score, side, setup))
            }
        };
        let started = std::time::Instant::now();
        let mut pair = [make(0), make(1)];
        let out = play(
            &riff,
            seconds,
            &mut pair,
            Some((Room::new(), score.guitar_room)),
        );
        let took = started.elapsed().as_secs_f32() / seconds;
        list += &format!("{name}: {:.2}% of a core in a test build\n", took * 100.0);
        write(&format!("{name}.wav"), &out, 2);
        // One open chord held, for its spectrum.
        let mut one = [make(0), make(1)];
        let held = [(0, Strum::Chord(notation::hertz(33), false))];
        write(
            &format!("{name}-held.wav"),
            &play(&held, 2.0, &mut one, None),
            2,
        );
    }
    print!("{list}");
}

/// How much of a held chord is tones the strings didn't play: today's distortion against
/// the same one run sixteen times faster, where nothing folds back.
#[test]
#[ignore = "measures"]
fn how_much_folds_back() {
    let score = &FORGE_IN_A;
    let render = |times| {
        let setup = Setup {
            oversample: times,
            ..Setup::default()
        };
        let mut rig = Chain::new(score, 0, setup);
        rig.strum(Strum::Chord(notation::hertz(33), false));
        let out: Vec<f32> = (0..RATE).map(|_| rig.next()).collect();
        write(&format!("held-{times}x.wav"), &out, 1);
    };
    for times in [1, 2, 4, 8, 16] {
        render(times);
    }
}

#[test]
#[ignore = "measures"]
fn strings_in_tune() {
    let mut rng = Rng(7);
    let mut out = Vec::new();
    for pitch in [41.2, 55.0, 82.41, 110.0, 220.0, 440.0] {
        let mut string = Eks::new();
        let pick = Pick {
            edge: 0.6,
            along: 0.13,
            force: 1.0,
        };
        string.pluck(pitch, 0.997, 0.6, pick, &mut rng);
        out.extend((0..RATE * 2).map(|_| string.next()));
    }
    write("strings.wav", &out, 1);
}

/// Today's strings and the new ones, before the amp, on the same riff: the amp and the gate
/// must get the same level from both, or what changes is how hard they're driven.
#[test]
#[ignore = "measures"]
fn strings_as_loud_as_today() {
    let score = &FORGE_IN_A;
    let riff = strums(score, 1, 8);
    for hands in [false, true] {
        let setup = Setup {
            hands,
            ..Setup::default()
        };
        let mut rig = Chain::new(score, 0, setup);
        let mut next = 0;
        let (mut power, mut peak, mut count) = (0.0_f64, 0.0_f32, 0);
        for clock in 0..(riff.last().unwrap().0 + RATE as u64) {
            while let Some(&(at, strum)) = riff.get(next) {
                if at > clock {
                    break;
                }
                rig.strum(strum);
                next += 1;
            }
            let raw = rig.strings();
            power += f64::from(raw * raw);
            peak = peak.max(raw.abs());
            count += 1;
        }
        let rms = (power / f64::from(count)).sqrt();
        println!("hands {hands}: rms {rms:.4}, peak {peak:.3}");
    }
}
