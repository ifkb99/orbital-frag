//! A workbench for the guitar's sound: the same riff through the guitar as it was and as it
//! is, for each take, to hear what changed. Nothing here plays in the game. The study's
//! steps, one change at a time, are in this file's history.
//!
//! `cargo test -p orbifrag guitar_lab -- --ignored --nocapture` writes `target/sounds/lab`.

use super::*;

/// One way to make a guitar sound: it gets the same strums the band's guitars get.
trait Rig {
    fn strum(&mut self, strum: Strum);
    fn next(&mut self) -> f32;
}

/// A guitar with the drive of its score.
struct Driven<G> {
    guitar: G,
    drive: f32,
}

impl Rig for Driven<Guitar> {
    fn strum(&mut self, strum: Strum) {
        self.guitar.strum(strum);
    }

    fn next(&mut self) -> f32 {
        self.guitar.next(self.drive)
    }
}

impl Rig for Driven<Before> {
    fn strum(&mut self, strum: Strum) {
        self.guitar.strum(Some(strum));
    }

    fn next(&mut self) -> f32 {
        self.guitar.next(self.drive)
    }
}

fn before(score: &Score, seed: u32, delay: u32, detune: f32) -> Before {
    Before {
        muted_keep: score.muted_keep,
        gate: score.gate,
        follow: 0.0,
        open: 1.0,
        strings: std::array::from_fn(|_| OldPluck::new()),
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

/// Two guitars, left and right, through the strums and the score's room, as loud as the
/// band would have them. Also how loud that is, by average power.
fn play(
    score: &Score,
    strums: &[(u64, Strum)],
    seconds: f32,
    rigs: &mut [Box<dyn Rig>; 2],
) -> (Vec<f32>, f32) {
    let length = (seconds * SR) as u64;
    let mut next = 0;
    let mut room = Room::new();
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
        let sides = [rigs[0].next() * 0.16, rigs[1].next() * 0.16];
        let wet = room.next((sides[0] + sides[1]) * score.guitar_room);
        out.push(sides[0] + wet[0]);
        out.push(sides[1] + wet[1]);
    }
    let power = (out.iter().map(|it| it * it).sum::<f32>() / out.len() as f32).sqrt();
    (out, power)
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

#[test]
#[ignore = "writes files to listen to"]
fn guitar_lab() {
    for style in [Style::Drift, Style::FrenzyInA, Style::ForgeInA] {
        let score = style.score();
        let seconds = 8.0 * 4.0 * 60.0 / score.tempo + 1.0;
        let riff = strums(score, 1, 8);
        let mut was: [Box<dyn Rig>; 2] = [
            Box::new(Driven {
                guitar: before(score, 0x1234_5678, 0, 1.0),
                drive: score.drive,
            }),
            Box::new(Driven {
                guitar: before(score, 0x8765_4321, (0.009 * SR) as u32, semitones(0.04)),
                drive: score.drive,
            }),
        ];
        let mut is: [Box<dyn Rig>; 2] = [
            Box::new(Driven {
                guitar: Guitar::new(score, 0x1234_5678),
                drive: score.drive,
            }),
            Box::new(Driven {
                guitar: Guitar::new(score, 0x8765_4321),
                drive: score.drive,
            }),
        ];
        let (was, was_power) = play(score, &riff, seconds, &mut was);
        let started = std::time::Instant::now();
        let (is, is_power) = play(score, &riff, seconds, &mut is);
        let took = started.elapsed().as_secs_f32() / seconds;
        let db = 20.0 * (is_power / was_power).log10();
        println!(
            "{style:?}: now {db:+.1} dB against before, {:.2}% of a core",
            took * 100.0
        );
        // At the same loudness, to hear the sound and not the level.
        let same = was_power / is_power;
        let name = format!("{style:?}").to_lowercase();
        write(&format!("{name}-before.wav"), &was, 2);
        let is: Vec<f32> = is.iter().map(|it| it * same).collect();
        write(&format!("{name}-after.wav"), &is, 2);
    }
}

/// The strings play the notes they're given, to a cent.
#[test]
fn strings_in_tune() {
    let mut rng = Rng(7);
    for pitch in [41.2, 55.0, 82.41, 110.0, 220.0, 440.0] {
        let mut string = Eks::new();
        let pick = Pick {
            edge: 0.6,
            along: 0.13,
            force: 1.0,
        };
        string.pluck(pitch, 0.997, 0.6, pick, &mut rng);
        let out: Vec<f32> = (0..RATE).map(|_| string.next()).collect();
        let heard = heard_pitch(&out);
        let cents = 1200.0 * (heard / pitch).log2();
        assert!(cents.abs() < 1.0, "{pitch} Hz sounds at {heard} Hz");
    }
}

/// The strongest pitch near the lowest overtone, by correlating the sound with itself.
fn heard_pitch(out: &[f32]) -> f32 {
    let skip = out.len() / 4;
    let part = &out[skip..];
    let mut best = (0.0_f64, 0usize);
    for lag in (SR / 500.0) as usize..(SR / 30.0) as usize {
        let sum: f64 = part[..part.len() - lag]
            .iter()
            .zip(&part[lag..])
            .map(|(a, b)| f64::from(a * b))
            .sum();
        if sum > best.0 {
            best = (sum, lag);
        }
    }
    // Between samples, from the neighbours.
    let at = |lag: usize| -> f64 {
        part[..part.len() - lag]
            .iter()
            .zip(&part[lag..])
            .map(|(a, b)| f64::from(a * b))
            .sum()
    };
    let (l, c, r) = (at(best.1 - 1), best.0, at(best.1 + 1));
    let shift = 0.5 * (l - r) / (l - 2.0 * c + r);
    SR / (best.1 as f64 + shift) as f32
}

/// A string that's plucked: a short burst of noise that goes round and round, losing a
/// little of its edge each time.
struct OldPluck {
    line: Vec<f32>,
    length: usize,
    at: usize,
    /// How much is left after each time round.
    keep: f32,
}

impl OldPluck {
    fn new() -> Self {
        Self {
            line: vec![0.0; 2048],
            length: 2,
            at: 0,
            keep: 0.0,
        }
    }

    fn pluck(&mut self, pitch: f32, brightness: f32, keep: f32, rng: &mut Rng) {
        self.length = ((SR / pitch) as usize).clamp(2, self.line.len());
        let mut smooth = 0.0;
        for it in &mut self.line[..self.length] {
            smooth += (rng.noise() - smooth) * brightness;
            *it = smooth;
        }
        let offset = self.line[..self.length].iter().sum::<f32>() / self.length as f32;
        for it in &mut self.line[..self.length] {
            *it -= offset;
        }
        self.at = 0;
        self.keep = keep;
    }

    fn next(&mut self) -> f32 {
        let i = self.at;
        let j = (i + 1) % self.length;
        let out = self.line[i];
        self.line[i] = self.keep * 0.5 * (self.line[i] + self.line[j]);
        self.at = j;
        out
    }
}

/// The guitar as it was before the music study: a power chord through one distortion and two
/// low-passes. Two of them, a little apart, made it wide.
struct Before {
    strings: [OldPluck; 3],
    tight: OnePole,
    cab: [Svf; 2],
    body: OnePole,
    dc: OnePole,
    pending: Option<(u32, Strum)>,
    /// In samples: nobody plays exactly together.
    delay: u32,
    detune: f32,
    muted_keep: f32,
    gate: f32,
    /// How loud the strings have been just now.
    follow: f32,
    /// How far the gate is open, from 0 to 1.
    open: f32,
    rng: Rng,
}

impl Before {
    fn choke(&mut self) {
        for string in &mut self.strings {
            string.keep = string.keep.min(0.6);
        }
    }

    fn strum(&mut self, strum: Option<Strum>) {
        if let Some(strum) = strum {
            self.pending = Some((self.delay, strum));
        }
    }

    fn next(&mut self, drive: f32) -> f32 {
        if let Some((left, strum)) = &mut self.pending {
            if *left > 0 {
                *left -= 1;
            } else {
                match *strum {
                    Strum::Chord(pitch, muted) => {
                        let (brightness, keep) = if muted {
                            (0.25, self.muted_keep)
                        } else {
                            (0.6, 0.997)
                        };
                        for (string, interval) in self.strings.iter_mut().zip([0.0, 7.0, 12.0]) {
                            let pitch = pitch * self.detune * semitones(interval);
                            string.pluck(pitch, brightness, keep, &mut self.rng);
                        }
                    }
                    Strum::Choke => self.choke(),
                }
                self.pending = None;
            }
        }
        let raw: f32 = self.strings.iter_mut().map(OldPluck::next).sum();
        // Less low end into the distortion keeps it tight.
        let raw = self.tight.high(raw, 100.0);
        let driven = (raw * drive + 0.15).tanh() - 0.15_f32.tanh();
        // Most of it in the body, below where the sounds for hits are.
        let cab = self.cab[0].low(driven, 2600.0, 0.9);
        let cab = self.cab[1].low(cab, 1800.0, 0.6);
        let body = self.body.low(driven, 300.0);
        let out = self.dc.high(cab + body * 1.5, 70.0);
        if self.gate <= 0.0 {
            return out;
        }
        // Longer than one time round the lowest string, so it doesn't flutter.
        const LET_GO: f32 = 1.0 - 1.0 / (0.03 * SR);
        self.follow = raw.abs().max(self.follow * LET_GO);
        let wanted = (self.follow / self.gate).min(1.0);
        self.open += (wanted - self.open) * 0.01;
        out * self.open * self.open
    }
}

/// How loud each take is at its busiest, after the guitars and the bass, to match them.
#[test]
#[ignore = "measures"]
fn busiest() {
    for style in [Style::Drift, Style::FrenzyInA, Style::ForgeInA] {
        let mut band = Band::new(style);
        let out: Vec<[f32; 2]> = (0..RATE * 12).map(|_| band.next(1.0, 0.0)).collect();
        let tail = &out[RATE as usize * 4..];
        let power = tail.iter().map(|[l, r]| l * l + r * r).sum::<f32>() / tail.len() as f32 / 2.0;
        let peak = tail.iter().flatten().fold(0.0_f32, |a, b| a.max(b.abs()));
        println!("{style:?}: {:.2} dB, peak {peak:.2}", 10.0 * power.log10());
    }
}

/// What the music costs as the game plays it: a fight that gets worse, so the takes change
/// and two play at once for a moment. Run with `--release` to see the real cost.
#[test]
#[ignore = "measures"]
fn what_the_music_costs() {
    let started = std::time::Instant::now();
    let mut conductor = Conductor::new(Style::Drift);
    let ready = started.elapsed();
    let started = std::time::Instant::now();
    let mut seconds = 0.0;
    // Calm first, then the fight.
    let mut calm = 0.0;
    for _ in 0..(20.0 * SR) as usize {
        std::hint::black_box(conductor.next(0.2, 0.0));
    }
    calm += started.elapsed().as_secs_f32() / 20.0;
    let started = std::time::Instant::now();
    for (wanted, length) in [(0.2, 4.0), (0.7, 8.0), (1.0, 8.0)] {
        for _ in 0..(length * SR) as usize {
            std::hint::black_box(conductor.next(wanted, 0.0));
        }
        seconds += length;
    }
    let took = started.elapsed().as_secs_f32();
    println!(
        "ready in {ready:?}; calm {:.2}% of a core; a fight {:.2}%",
        calm * 100.0,
        took / seconds * 100.0
    );
}

/// One take through the amp run at different speeds, against one run sixteen times faster
/// with sharp filters, where next to nothing folds back: `folds.py` compares their spectra.
#[test]
#[ignore = "writes files to measure"]
fn how_much_folds_back() {
    let score = &FORGE_IN_A;
    let riff = strums(score, 1, 4);
    for (name, times, sharp) in [
        ("1x", 1, false),
        ("2x-light", 2, false),
        ("2x-sharp", 2, true),
        ("4x-light", 4, false),
        ("4x-sharp", 4, true),
        ("16x-sharp", 16, true),
    ] {
        let mut take = Take::new(1);
        take.amp = Amp::new(times, sharp);
        let mut next = 0;
        let mut out = Vec::new();
        for clock in 0..(riff.last().unwrap().0 + RATE as u64) {
            while let Some(&(at, strum)) = riff.get(next) {
                if at > clock {
                    break;
                }
                take.strum(strum);
                next += 1;
            }
            out.push(take.next(score.drive, score.muted_keep, 0.0) * 0.1);
        }
        write(&format!("folds-{name}.wav"), &out, 1);
    }
}

/// Forge's guitars with more and more of the helmet's darker sound under the cabinet, as
/// loud as each other.
#[test]
#[ignore = "writes files to listen to"]
fn helmet_lab() {
    let score = &FORGE_IN_A;
    let seconds = 8.0 * 4.0 * 60.0 / score.tempo + 1.0;
    let riff = strums(score, 1, 8);
    let mut level = None;
    for muffled in [0.0, 0.2, 0.35, 0.5] {
        let mut sides = [0x1234_5678, 0x8765_4321].map(|seed| {
            let mut guitar = Guitar::new(score, seed);
            for take in &mut guitar.takes {
                take.muffled = muffled;
            }
            Box::new(Driven {
                guitar,
                drive: score.drive,
            }) as Box<dyn Rig>
        });
        let (out, power) = play(score, &riff, seconds, &mut sides);
        let gain = level.get_or_insert(power).to_owned() / power;
        let out: Vec<f32> = out.iter().map(|it| it * gain).collect();
        write(
            &format!("helmet-{:02}.wav", (muffled * 100.0) as u32),
            &out,
            2,
        );
    }
}

/// Plays a match back into the music: what the game wrote down with `ORBIFRAG_MUSIC_LOG`
/// set, from that file or `target/sounds/match.log`. Writes `replay.wav`, and `replay.txt`
/// with when each take came in.
#[test]
#[ignore = "needs a match written down"]
fn replay_a_match() {
    let path = std::env::var_os("ORBIFRAG_MUSIC_LOG").map_or_else(
        || "../target/sounds/match.log".into(),
        std::path::PathBuf::from,
    );
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|it| panic!("can't read {}: {it}", path.display()));
    // When, what's wanted, how muffled, and the stage of the match.
    let heard: Vec<(f32, f32, f32, String)> = text
        .lines()
        .filter_map(|line| {
            let mut it = line.split_whitespace();
            let when = it.next()?.parse().ok()?;
            let wanted = it.next()?.parse().ok()?;
            let muffled = it.next()?.parse().ok()?;
            Some((when, wanted, muffled, it.next()?.to_owned()))
        })
        .collect();
    let Some(&(start, ..)) = heard.first() else {
        panic!("nothing in {}", path.display());
    };
    let end = heard.last().unwrap().0;
    let mut conductor = Conductor::new(Style::Drift);
    let mut out = Vec::new();
    let mut list = format!("{}\n", path.display());
    let (mut next, mut state, mut stage) = (0, None, String::new());
    for i in 0..((end - start) * SR) as usize {
        let now = start + i as f32 / SR;
        while heard.get(next + 1).is_some_and(|it| it.0 <= now) {
            next += 1;
        }
        let (_, wanted, muffled, what) = &heard[next];
        if *what != stage {
            stage.clone_from(what);
            list += &format!("{:6.1} s  {what}\n", i as f32 / SR);
        }
        out.extend(conductor.next(*wanted, *muffled));
        if state != Some(conductor.state()) {
            state = Some(conductor.state());
            list += &format!("{:6.1} s    {:?}\n", i as f32 / SR, conductor.state());
        }
    }
    let folder = std::path::Path::new("../target/sounds");
    std::fs::write(folder.join("replay.wav"), crate::synth::wave_file(&out, 2)).unwrap();
    std::fs::write(folder.join("replay.txt"), &list).unwrap();
    print!("{list}");
}
