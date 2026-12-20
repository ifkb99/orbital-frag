//! Music that follows the fight, made while it plays.
//!
//! Like the sounds, it's built out of waves and noise, so there's nothing to download. Only a
//! few drum hits and a two-bar beat are made ahead. It plays all the time and gets denser as
//! things heat up, in five tiers. A tier only changes at the start of a bar:
//!
//! 0. A drone in empty space, and now and then a bell.
//! 1. Pads, and the beat as if behind a wall.
//! 2. The whole beat, cut up, and the bass.
//! 3. Guitars (in `Drift` the tune comes first).
//! 4. Everything at once.
//!
//! There are a few takes on it to compare, each a [`Style`]. Not in the game yet: for now
//! `cargo test -p orbifrag write_music -- --ignored` writes each to `target/sounds`.

use std::f32::consts::{PI, TAU};

use crate::synth::RATE;

const SR: f32 = RATE as f32;

/// One take on the music.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Dreamy and sad: soft chords, bells and a fast, cut-up break. After Sewerslvt.
    Drift,
    /// Harsh and digital: a hard, busy break, distorted kicks on every beat and a screaming
    /// arpeggio. After Machine Girl.
    Frenzy,
    /// Heavy: low, tight guitars, a half-time groove, double kicks and a heroic tune.
    /// After the DOOM soundtracks.
    Forge,
}

impl Style {
    pub const ALL: [Self; 3] = [Self::Drift, Self::Frenzy, Self::Forge];

    fn score(self) -> &'static Score {
        match self {
            Self::Drift => &DRIFT,
            Self::Frenzy => &FRENZY,
            Self::Forge => &FORGE,
        }
    }
}

/// Above each of these, one tier more.
const TIERS: [f32; 4] = [0.1, 0.3, 0.55, 0.8];
/// How far under a tier's line it has to go to drop it, so it doesn't flap.
const HYSTERESIS: f32 = 0.05;

/// Everything that makes one [`Style`] what it is.
///
/// Patterns have a character for every sixteenth note and repeat. Notes are in semitones
/// above the chord's root: `0` to `9`, then `A` `B` `C` for 10 to 12, ring until the next
/// one; `a` to `j` (0 to 9) are short and muted; `-` holds and `.` stops.
struct Score {
    /// Beats per minute.
    tempo: f32,
    /// The bass's lowest note, in Hz. Guitars are an octave above it, pads two and the tune
    /// three.
    key: f32,
    /// How late every second sixteenth comes, as a part of one.
    swing: f32,
    /// Two bars each, in order: the root, then the pad's notes, in semitones above the key.
    chords: [(i32, [i32; 4]); 4],
    /// The two-bar beat that gets cut up: `X` loud, `x` normal, `g` a ghost note.
    kick: &'static str,
    snare: &'static str,
    /// `x` closed, `o` open, `r` a ride.
    hats: &'static str,
    /// How much the beat is cut up, at each tier, from 0 to 1.
    chop: [f32; 5],
    /// Kicks on top of the beat from this tier on.
    extra_kicks: (u8, &'static str),
    /// Whether those are the distorted kind.
    gabber: bool,
    bass: &'static str,
    /// From tier 3 on, the bass plays what the guitars play.
    bass_doubles_guitar: bool,
    guitar_from: u8,
    /// The first for its first tier, the second for the next.
    riffs: [&'static str; 2],
    /// How hard the guitars are driven.
    drive: f32,
    lead_from: u8,
    lead: Tune,
    lead_sound: LeadSound,
    /// How loud the pads are at each tier.
    pads: [f32; 5],
    /// Of all of it, so that the takes are equally loud at their busiest.
    loudness: f32,
}

enum Tune {
    /// Semitones above the key, `-` and `.`, apart by spaces. Eight bars.
    Melody(&'static str),
    /// Which of the chord's notes, from `0` to `3`, `-` and `.`.
    Arpeggio(&'static str),
}

#[derive(Clone, Copy)]
enum LeadSound {
    Soft,
    Screech,
    Brass,
}

/// A minor. Fmaj7, Gadd9, Em7, Am9.
static DRIFT: Score = Score {
    tempo: 174.0,
    key: 55.0,
    swing: 0.06,
    chords: [
        (-4, [-4, 0, 3, 7]),
        (-2, [-2, 2, 5, 12]),
        (-5, [-5, -2, 2, 5]),
        (0, [0, 3, 7, 14]),
    ],
    kick: "X..x......x.....X.x....x..x.....",
    snare: "....X..g.g..X..g.g..X....g..X.X.",
    hats: "x.x.x.x.x.x.x.o.x.x.x.xxx.x.o.x.",
    chop: [0.0, 0.0, 0.15, 0.3, 0.55],
    extra_kicks: (5, "................"),
    gabber: false,
    bass: "0-----------0---0-------7---C---",
    bass_doubles_guitar: false,
    guitar_from: 4,
    riffs: [
        "0-0-0-0-0-0-0-0-0-0-0-0-7-7-C-C-",
        "0-0-0-0-0-0-0-0-0-0-0-0-7-7-C-C-",
    ],
    drive: 10.0,
    lead_from: 3,
    lead: Tune::Melody(
        "12 - - - - - 15 - 14 - 12 - 7 - - - \
         - - - - - - - - 8 - 7 - 3 - 5 - \
         7 - - - - - - - 5 - 7 - 10 - - - \
         12 - - - 14 - - - 10 - - - 7 - 5 - \
         7 - - - - - - - 10 - 14 - - - 12 - \
         10 - - - 7 - - - 5 - - - 2 - 3 - \
         0 - - - - - - - - - - - 3 - 7 - \
         14 - - - - - 12 - - - - - . . . .",
    ),
    lead_sound: LeadSound::Soft,
    pads: [0.0, 1.0, 1.0, 0.9, 0.8],
    loudness: 1.05,
};

/// E, a little Phrygian. Em, F, D, Cmaj7.
static FRENZY: Score = Score {
    tempo: 182.0,
    key: 41.2,
    swing: 0.0,
    chords: [
        (0, [0, 7, 12, 15]),
        (1, [1, 8, 13, 17]),
        (-2, [-2, 5, 10, 14]),
        (-4, [-4, 3, 7, 12]),
    ],
    kick: "X.x.......x.x...X.....x...x....x",
    snare: "....X..g.g..X.....g.X..g....X.gX",
    hats: "xxx.xxx.xxx.xxo.x.xxx.x.xxx.x.xx",
    chop: [0.0, 0.0, 0.25, 0.45, 0.75],
    extra_kicks: (4, "X...X...X...X..."),
    gabber: true,
    bass: "0-----0-----0---0-----0---C-7-0-",
    bass_doubles_guitar: true,
    guitar_from: 3,
    riffs: ["a.a.a.0-a.a.1-a.", "aaa.aaa.aa0-1-0-aaa.aaa.aa3-2-1-"],
    drive: 30.0,
    lead_from: 4,
    lead: Tune::Arpeggio("0123321023011032"),
    lead_sound: LeadSound::Screech,
    pads: [0.0, 0.7, 0.6, 0.5, 0.4],
    loudness: 0.78,
};

/// C minor. Cm, Ab, Bb, G.
static FORGE: Score = Score {
    tempo: 144.0,
    key: 32.7,
    swing: 0.0,
    chords: [
        (0, [0, 7, 12, 15]),
        (-4, [-4, 3, 8, 12]),
        (-2, [-2, 5, 10, 14]),
        (-5, [-5, 2, 7, 11]),
    ],
    kick: "X.X...X...X.X...X.X...X.X.....X.",
    snare: "........X...............X.....g.",
    hats: "r.r.r.r.r.r.r.r.r.r.r.r.r.r.r.r.",
    chop: [0.0, 0.0, 0.05, 0.1, 0.25],
    extra_kicks: (4, "xxxxxxxxxxxxxxxx"),
    gabber: false,
    bass: "0-------0-------0-------0---7-0-",
    bass_doubles_guitar: true,
    guitar_from: 3,
    riffs: [
        "a.a..a.a..a.0---a.a..a.a..a.3-1-",
        "aaa.aa.aaa.a6-5-aaa.aa.aaa.a0-1-",
    ],
    drive: 40.0,
    lead_from: 4,
    lead: Tune::Melody(
        "7 - - - - - - - 12 - - - - - - - \
         15 - - - 14 - 12 - 10 - - - 12 - - - \
         15 - - - - - - - 12 - - - 8 - - - \
         10 - - - 12 - - - 15 - - - 17 - - - \
         17 - - - - - - - 14 - - - 10 - - - \
         12 - - - 14 - - - 15 - 17 - 19 - - - \
         19 - - - - - - - - - - - 23 - - - \
         26 - - - - - - - 24 - - - . . . .",
    ),
    lead_sound: LeadSound::Brass,
    pads: [0.0, 0.8, 0.6, 0.5, 0.5],
    loudness: 0.94,
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Note {
    /// Rings until stopped.
    Open(i32),
    /// Short.
    Muted(i32),
    Hold,
    Stop,
}

impl Note {
    fn from_char(c: u8) -> Self {
        match c {
            b'0'..=b'9' => Self::Open(i32::from(c - b'0')),
            b'A'..=b'C' => Self::Open(i32::from(c - b'A') + 10),
            b'a'..=b'j' => Self::Muted(i32::from(c - b'a')),
            b'-' => Self::Hold,
            _ => Self::Stop,
        }
    }

    fn from_word(word: &str) -> Self {
        match word {
            "-" => Self::Hold,
            "." => Self::Stop,
            number => Self::Open(number.parse().expect("a number of semitones")),
        }
    }
}

/// The character of a repeating pattern for this sixteenth.
fn at(pattern: &str, step: usize) -> u8 {
    let bytes = pattern.as_bytes();
    bytes[step % bytes.len()]
}

fn semitones(count: f32) -> f32 {
    (count / 12.0).exp2()
}

/// The parts, for listening to one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Drone,
    Pads,
    Beat,
    Bass,
    Guitars,
    Lead,
    Bells,
}

impl Part {
    pub const ALL: [Self; 7] = [
        Self::Drone,
        Self::Pads,
        Self::Beat,
        Self::Bass,
        Self::Guitars,
        Self::Lead,
        Self::Bells,
    ];
}

/// Plays one [`Style`], one sample at a time. Never allocates once it's made, so the
/// sound card's thread can call it.
pub struct Band {
    score: &'static Score,
    rng: Rng,
    /// Samples so far.
    clock: u64,
    /// In samples.
    step_length: f64,
    /// The next sixteenth to start.
    step: u64,
    /// How much is going on, from 0 to 1, following what's wanted.
    level: f32,
    tier: u8,
    muffle: f32,
    chord: usize,
    /// Whether the end of this bar is a drum roll.
    roll: bool,
    melody: Vec<Note>,
    beat: Beat,
    /// Where the loudest snare is in the beat, in samples.
    snare_at: f32,
    beat_cutoff: f32,
    hits: Hits,
    bass: Bass,
    guitars: [Guitar; 2],
    lead: Lead,
    pads: Pads,
    drone: Drone,
    bells: Bells,
    echo: Echo,
    room: Room,
    master: [Svf; 2],
    /// Takes away what's too low to hear as a note.
    rumble: [OnePole; 2],
    /// How loud each [`Part`] is, to listen to one alone.
    mix: [f32; 7],
}

impl Band {
    pub fn new(style: Style) -> Self {
        let score = style.score();
        let step_length = f64::from(RATE) * 60.0 / f64::from(score.tempo) / 4.0;
        let kit = Kit::new();
        let beat = Beat::new(beat_loop(score, &kit, step_length), step_length as f32);
        let snare = (score.snare.bytes()).position(|it| it == b'X');
        let melody = match score.lead {
            Tune::Melody(tune) => tune.split_whitespace().map(Note::from_word).collect(),
            Tune::Arpeggio(_) => Vec::new(),
        };
        let guitar = |seed, delay, detune| Guitar {
            strings: std::array::from_fn(|_| Pluck::new()),
            tight: OnePole::default(),
            cab: [Svf::default(); 2],
            body: OnePole::default(),
            dc: OnePole::default(),
            pending: None,
            delay,
            detune,
            rng: Rng(seed),
        };
        Self {
            score,
            rng: Rng(0x2545_F491),
            clock: 0,
            step_length,
            step: 0,
            level: 0.0,
            tier: 0,
            muffle: 0.0,
            chord: 0,
            roll: false,
            melody,
            beat,
            snare_at: snare.unwrap_or(4) as f32 * step_length as f32,
            beat_cutoff: 500.0,
            hits: Hits::new(kit),
            bass: Bass::default(),
            guitars: [
                guitar(0x1234_5678, 0, 1.0),
                guitar(0x8765_4321, (0.009 * SR) as u32, semitones(0.04)),
            ],
            lead: Lead::default(),
            pads: Pads::default(),
            drone: Drone::new(score.key * 2.0),
            bells: Bells::default(),
            echo: Echo::new((3.0 * step_length) as usize),
            room: Room::new(),
            master: [Svf::default(); 2],
            rumble: [OnePole::default(); 2],
            mix: [1.0; 7],
        }
    }

    /// Only this part from now on, or all of them.
    pub fn solo(&mut self, part: Option<Part>) {
        for (i, gain) in self.mix.iter_mut().enumerate() {
            *gain = if part.is_none_or(|it| it as usize == i) {
                1.0
            } else {
                0.0
            };
        }
    }

    pub fn tier(&self) -> u8 {
        self.tier
    }

    /// The next sample for each ear. `wanted` is how much is going on, from 0 to 1, and
    /// `muffled` how far away it should sound, as if through a helmet, from 0 to 1.
    pub fn next(&mut self, wanted: f32, muffled: f32) -> [f32; 2] {
        /// Seconds to get most of the way there: fights start suddenly, but calm takes a
        /// while to believe.
        const RISE: f32 = 0.5;
        const FALL: f32 = 6.0;
        const MUFFLING: f32 = 0.4;

        let wanted = wanted.clamp(0.0, 1.0);
        let rate = if wanted > self.level { RISE } else { FALL };
        self.level += (wanted - self.level) / (rate * SR);
        self.muffle += (muffled.clamp(0.0, 1.0) - self.muffle) / (MUFFLING * SR);
        while self.step as f64 * self.step_length <= self.clock as f64 {
            self.start_step();
            self.step += 1;
        }
        self.clock += 1;
        self.play()
    }

    fn start_step(&mut self) {
        let score = self.score;
        let step = self.step as usize;
        let (bar, sixteenth) = (step / 16, step % 16);
        if sixteenth == 0 {
            self.start_bar(bar);
        }
        let tier = self.tier;
        let chord = score.chords[self.chord];

        if tier >= 1 {
            let slice = self.chop(bar, sixteenth);
            self.beat.play(slice);
        } else {
            self.beat.play(Slice::SILENT);
        }
        if tier >= score.extra_kicks.0 {
            let kick = if score.gabber { Kit::GABBER } else { Kit::KICK };
            match at(score.extra_kicks.1, step) {
                b'X' => self.hits.play(kick, 0.5),
                b'x' => self.hits.play(kick, 0.3),
                _ => {}
            }
        }

        let riff = score.riffs[usize::from(tier.saturating_sub(score.guitar_from)).min(1)];
        if tier >= score.guitar_from {
            let pitch = score.key * 2.0 * semitones(chord.0 as f32);
            for guitar in &mut self.guitars {
                guitar.strum(match Note::from_char(at(riff, step)) {
                    Note::Open(fret) => Some(Strum::Chord(pitch * semitones(fret as f32), false)),
                    Note::Muted(fret) => Some(Strum::Chord(pitch * semitones(fret as f32), true)),
                    Note::Hold => None,
                    Note::Stop => Some(Strum::Choke),
                });
            }
        }
        if tier >= 2 {
            let pattern = if tier >= score.guitar_from && score.bass_doubles_guitar {
                riff
            } else {
                score.bass
            };
            let pitch = |fret: i32| {
                let pitch = score.key * semitones((chord.0 + fret) as f32);
                // Lower than this, headphones play little more than its overtones.
                if pitch < 40.0 { pitch * 2.0 } else { pitch }
            };
            let short = (0.6 * self.step_length) as u32;
            match Note::from_char(at(pattern, step)) {
                Note::Open(fret) => self.bass.play(pitch(fret), None),
                Note::Muted(fret) => self.bass.play(pitch(fret), Some(short)),
                Note::Hold => {}
                Note::Stop => self.bass.release(),
            }
        }
        if tier >= score.lead_from {
            let base = score.key * 8.0;
            let note = match score.lead {
                Tune::Melody(_) => self.melody[step % self.melody.len()],
                Tune::Arpeggio(pattern) => match at(pattern, step) {
                    index @ b'0'..=b'3' => Note::Open(chord.1[usize::from(index - b'0')]),
                    b'-' => Note::Hold,
                    _ => Note::Stop,
                },
            };
            match note {
                Note::Open(note) | Note::Muted(note) => {
                    self.lead.play(base * semitones(note as f32));
                }
                Note::Hold => {}
                Note::Stop => self.lead.release(),
            }
        }
        // Now and then a bell, from the chord, while it's quiet.
        let chance = [0.14, 0.07, 0.05, 0.0, 0.0][usize::from(tier)];
        if sixteenth % 2 == 0 && self.rng.unit() < chance {
            let note = chord.1[self.rng.below(4)] + if self.rng.unit() < 0.5 { 12 } else { 24 };
            let pan = self.rng.unit();
            self.bells
                .ring(score.key * 4.0 * semitones(note as f32), pan);
        }
    }

    fn start_bar(&mut self, bar: usize) {
        let score = self.score;
        let before = self.tier;
        let mut tier = before;
        while tier < 4 && self.level >= TIERS[usize::from(tier)] {
            tier += 1;
        }
        while tier > 0 && self.level < TIERS[usize::from(tier) - 1] - HYSTERESIS {
            tier -= 1;
        }
        self.tier = tier;
        if tier >= 3 && (tier > before || bar.is_multiple_of(8)) {
            self.hits.play(Kit::CRASH, 0.45);
        }
        self.chord = (bar / 2) % score.chords.len();
        let notes = score.chords[self.chord].1;
        self.pads.target = notes.map(|it| score.key * 4.0 * semitones(it as f32));
        if tier < score.guitar_from {
            for guitar in &mut self.guitars {
                guitar.strum(Some(Strum::Choke));
            }
        }
        if tier < score.lead_from {
            self.lead.release();
        }
        if tier < 2 {
            self.bass.release();
        }
        self.roll = bar % 4 == 3 && self.rng.unit() < score.chop[usize::from(tier)] * 1.5;
    }

    /// Which piece of the beat to play for this sixteenth. Usually the one that belongs
    /// there, but the more that goes on, the more often another, backwards, faster, or the
    /// same again and again.
    fn chop(&mut self, bar: usize, sixteenth: usize) -> Slice {
        let length = self.step_length as f32;
        let home = Slice::plain(((bar % 2) * 16 + sixteenth) as f32 * length);
        let amount = self.score.chop[usize::from(self.tier)];
        if amount <= 0.0 {
            return home;
        }
        if self.roll && sixteenth >= 12 {
            let faster = (sixteenth - 12) as f32;
            return Slice {
                start: self.snare_at,
                every: length / if sixteenth < 14 { 2.0 } else { 4.0 },
                speed: 1.0 + 0.08 * faster,
                gain: 0.75 + 0.08 * faster,
                ..home
            };
        }
        let random = |rng: &mut Rng| rng.below(32) as f32 * length;
        let chance = self.rng.unit() / amount;
        if chance < 0.25 {
            // The same again, maybe twice as fast.
            let every = if self.rng.unit() < 0.5 {
                length / 2.0
            } else {
                0.0
            };
            Slice {
                start: self.beat.now.start,
                every,
                ..home
            }
        } else if chance < 0.45 {
            Slice {
                start: random(&mut self.rng),
                ..home
            }
        } else if chance < 0.55 {
            Slice {
                start: random(&mut self.rng),
                reverse: true,
                ..home
            }
        } else if chance < 0.63 {
            let speed = if self.rng.unit() < 0.5 { 0.75 } else { 1.5 };
            Slice { speed, ..home }
        } else if chance < 0.67 {
            Slice::SILENT
        } else {
            home
        }
    }

    fn play(&mut self) -> [f32; 2] {
        let score = self.score;
        let tier = usize::from(self.tier);
        let [drone, pads, beat, bass, guitars, lead, bells] = self.mix;
        let mut sides = [0.0; 2];
        let mut add = |[left, right]: [f32; 2]| {
            sides[0] += left;
            sides[1] += right;
        };

        // It steps back once chords come, so it doesn't fight them.
        let back = [1.0, 0.8, 0.5, 0.35, 0.3][tier];
        let space = self
            .drone
            .next(&mut self.rng)
            .map(|it| it * 0.1 * back * drone);
        add(space);
        let chords = self.pads.next(score.pads[tier]).map(|it| it * 0.05 * pads);
        add(chords);

        let cutoff = if tier >= 2 { 16_000.0 } else { 500.0 };
        // Opens up over about half a bar, like a sweep.
        self.beat_cutoff *= (cutoff / self.beat_cutoff).powf(2.0 / SR);
        let drums = self.beat.next() * if tier >= 2 { 0.55 } else { 0.3 };
        let drums = self.beat.filter.low(drums, self.beat_cutoff, 1.1);
        let drums = (drums + self.hits.next() * 0.5) * beat;
        add([drums; 2]);

        let low = self.bass.next() * 0.15 * bass;
        add([low; 2]);
        let [left, right] = &mut self.guitars;
        add([left, right].map(|it| it.next(score.drive) * 0.16 * guitars));
        let tune = self.lead.next(score.lead_sound) * 0.12 * lead;
        add([tune; 2]);
        let ringing = self.bells.next().map(|it| it * 0.06 * bells);
        add(ringing);
        add(self.echo.next(tune * 0.5 + (ringing[0] + ringing[1]) * 0.4));

        let room = (space[0] + space[1]) * 0.3
            + (chords[0] + chords[1]) * 0.8
            + drums * 0.15
            + tune * 0.6
            + (ringing[0] + ringing[1]) * 1.2;
        add(self.room.next(room));

        // As if through a helmet.
        let muffle = self.muffle;
        let cutoff = 250.0 + 19_000.0 * (1.0 - muffle).powi(3);
        let gain = 0.7 * score.loudness * (1.0 - 0.35 * muffle);
        let mut out = [0.0; 2];
        for (side, out) in out.iter_mut().enumerate() {
            let clean = self.rumble[side].high(sides[side], 30.0);
            *out = limit(self.master[side].low(clean, cutoff, 0.7) * gain);
        }
        out
    }
}

/// Never louder than 0.9, and without a hard edge on the way there.
fn limit(sample: f32) -> f32 {
    const FROM: f32 = 0.6;
    const MOST: f32 = 0.9;
    let over = sample.abs() - FROM;
    if over <= 0.0 {
        return sample;
    }
    (FROM + (MOST - FROM) * (over / (MOST - FROM)).tanh()).copysign(sample)
}

// The building blocks.

/// Random numbers, the same every time.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// From 0 to 1.
    fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1 << 24) as f32
    }

    /// From -1 to 1.
    fn noise(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    fn below(&mut self, count: usize) -> usize {
        self.next() as usize % count
    }
}

/// A wave. Holds how far through it is, from 0 to 1.
#[derive(Clone, Copy, Default)]
struct Osc(f32);

impl Osc {
    fn step(&mut self, pitch: f32) -> (f32, f32) {
        let before = self.0;
        let step = pitch / SR;
        self.0 = (before + step).fract();
        (before, step)
    }

    fn sine(&mut self, pitch: f32) -> f32 {
        (self.step(pitch).0 * TAU).sin()
    }

    /// Without the harsh overtones that a plain saw folds back down.
    fn saw(&mut self, pitch: f32) -> f32 {
        let (t, step) = self.step(pitch);
        2.0 * t - 1.0 - blep(t, step)
    }

    fn square(&mut self, pitch: f32) -> f32 {
        let (t, step) = self.step(pitch);
        let half = (t + 0.5).fract();
        let raw = if t < 0.5 { 1.0 } else { -1.0 };
        raw + blep(t, step) - blep(half, step)
    }
}

/// Smooths the jump of a saw or square.
fn blep(t: f32, step: f32) -> f32 {
    if t < step {
        let t = t / step;
        t + t - t * t - 1.0
    } else if t > 1.0 - step {
        let t = (t - 1.0) / step;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Default)]
struct OnePole(f32);

impl OnePole {
    fn low(&mut self, sample: f32, cutoff: f32) -> f32 {
        self.0 += (sample - self.0) * (1.0 - (-TAU * cutoff / SR).exp());
        self.0
    }

    fn high(&mut self, sample: f32, cutoff: f32) -> f32 {
        sample - self.low(sample, cutoff)
    }
}

/// A filter that can ring at its cutoff: `q` above 0.7 does.
#[derive(Clone, Copy, Default)]
struct Svf {
    a: f32,
    b: f32,
}

impl Svf {
    /// Low, band and high.
    fn run(&mut self, sample: f32, cutoff: f32, q: f32) -> [f32; 3] {
        let g = (PI * cutoff.clamp(10.0, SR * 0.45) / SR).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = sample - self.b;
        let v1 = a1 * self.a + a2 * v3;
        let v2 = self.b + a2 * self.a + a3 * v3;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        [v2, v1, sample - k * v1 - v2]
    }

    fn low(&mut self, sample: f32, cutoff: f32, q: f32) -> f32 {
        self.run(sample, cutoff, q)[0]
    }

    fn band(&mut self, sample: f32, cutoff: f32, q: f32) -> f32 {
        self.run(sample, cutoff, q)[1]
    }

    fn high(&mut self, sample: f32, cutoff: f32, q: f32) -> f32 {
        self.run(sample, cutoff, q)[2]
    }
}

/// Drum hits, made once.
struct Kit([Vec<f32>; 7]);

impl Kit {
    const KICK: usize = 0;
    const GABBER: usize = 1;
    const SNARE: usize = 2;
    const HAT: usize = 3;
    const OPEN_HAT: usize = 4;
    const RIDE: usize = 5;
    const CRASH: usize = 6;

    fn new() -> Self {
        let mut noise = Rng(0x9E37_79B9);
        let fade = |t: f32, speed: f32| (-t * speed).exp();
        let mut tone = Osc::default();
        let kick = render(0.4, |t| {
            let body = tone.sine(52.0 + 130.0 * fade(t, 30.0)) * fade(t, 7.0);
            (body + noise.noise() * fade(t, 300.0) * 0.3) * 1.2
        });
        let mut tone = Osc::default();
        let gabber = render(0.45, |t| {
            let body = tone.sine(52.0 + 210.0 * fade(t, 25.0)) * fade(t, 4.5);
            (body * 7.0).tanh() * fade(t, 1.0)
        });
        let (mut low, mut high) = (Osc::default(), Osc::default());
        let mut filter = Svf::default();
        let snare = render(0.25, |t| {
            let tone = (low.sine(200.0) + high.sine(340.0) * 0.4) * fade(t, 30.0);
            let hiss = filter.band(noise.noise(), 4500.0, 0.5) * fade(t, 16.0) * 2.0;
            (tone * 0.6 + hiss).tanh()
        });
        let metal = |length: f32, speed: f32, noise: &mut Rng| {
            let mut oscs = [Osc::default(); 6];
            let mut filters = [Svf::default(); 2];
            render(length, |t| {
                let pitches = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];
                let ring: f32 = (oscs.iter_mut().zip(pitches))
                    .map(|(osc, pitch)| osc.square(pitch * 2.0))
                    .sum();
                let sound = ring * 0.15 + noise.noise() * 0.5;
                let sound = filters[0].high(sound, 7000.0, 0.7);
                filters[1].high(sound, 6000.0, 0.7) * fade(t, speed)
            })
        };
        let hat = metal(0.08, 60.0, &mut noise);
        let open_hat = metal(0.4, 9.0, &mut noise);
        let mut bell = Osc::default();
        let mut filter = Svf::default();
        let ride = render(0.6, |t| {
            let shimmer = filter.high(noise.noise(), 5000.0, 0.7) * 0.5;
            (shimmer + bell.sine(2950.0) * 0.05) * fade(t, 6.0)
        });
        let mut filter = Svf::default();
        let crash = render(2.0, |t| {
            filter.high(noise.noise(), 4000.0, 0.7) * fade(t, 2.2) * (1.0 - fade(t, 300.0))
        });
        Self([kick, gabber, snare, hat, open_hat, ride, crash].map(loudest_at_one))
    }
}

fn render(seconds: f32, mut sample: impl FnMut(f32) -> f32) -> Vec<f32> {
    let count = (seconds * SR) as usize;
    let mut samples: Vec<f32> = (0..count).map(|i| sample(i as f32 / SR)).collect();
    // A quick fade at the end, so it doesn't click.
    let tail = count.min(200);
    for (i, it) in samples[count - tail..].iter_mut().enumerate() {
        *it *= 1.0 - i as f32 / tail as f32;
    }
    samples
}

fn loudest_at_one(mut samples: Vec<f32>) -> Vec<f32> {
    let peak = samples.iter().fold(0.0_f32, |peak, it| peak.max(it.abs()));
    for it in &mut samples {
        *it /= peak.max(1e-6);
    }
    samples
}

/// The two bars of drums that get cut up, made once. What rings past the end comes back at
/// the start, so it repeats without a seam.
fn beat_loop(score: &Score, kit: &Kit, step_length: f64) -> Vec<f32> {
    let length = (32.0 * step_length) as usize;
    let mut out = vec![0.0; length];
    for step in 0..32 {
        let late = if step % 2 == 1 { score.swing } else { 0.0 };
        let start = ((step as f64 + f64::from(late)) * step_length) as usize;
        let mut add = |sound: usize, gain: f32| {
            for (i, it) in kit.0[sound].iter().enumerate() {
                out[(start + i) % length] += it * gain;
            }
        };
        match at(score.kick, step) {
            b'X' => add(Kit::KICK, 0.75),
            b'x' => add(Kit::KICK, 0.55),
            _ => {}
        }
        match at(score.snare, step) {
            b'X' => add(Kit::SNARE, 1.0),
            b'x' => add(Kit::SNARE, 0.75),
            b'g' => add(Kit::SNARE, 0.3),
            _ => {}
        }
        match at(score.hats, step) {
            b'x' => add(Kit::HAT, 0.5),
            b'o' => add(Kit::OPEN_HAT, 0.45),
            b'r' => add(Kit::RIDE, 0.4),
            _ => {}
        }
    }
    // Glued together a little, like a break off a record.
    let mut dull = OnePole::default();
    for it in &mut out {
        *it = dull.low((*it * 1.3).tanh(), 9000.0);
    }
    out
}

/// A piece of the beat.
#[derive(Clone, Copy)]
struct Slice {
    /// In samples into the beat.
    start: f32,
    /// Samples since it started.
    since: f32,
    speed: f32,
    reverse: bool,
    /// Starts over this often, in samples, for rolls and stutters. 0 never does.
    every: f32,
    gain: f32,
}

impl Slice {
    const SILENT: Self = Self {
        start: 0.0,
        since: 0.0,
        speed: 1.0,
        reverse: false,
        every: 0.0,
        gain: 0.0,
    };

    fn plain(start: f32) -> Self {
        Self {
            start,
            gain: 1.0,
            ..Self::SILENT
        }
    }

    fn is_plain(&self) -> bool {
        self.speed == 1.0 && !self.reverse && self.every == 0.0 && self.gain == 1.0
    }
}

/// Plays the beat, cut up.
struct Beat {
    samples: Vec<f32>,
    step_length: f32,
    now: Slice,
    /// What played before, fading out.
    old: Slice,
    fading: f32,
    filter: Svf,
}

impl Beat {
    /// In samples: short enough to keep a hit sharp, long enough not to click.
    const EDGE: f32 = 40.0;

    fn new(samples: Vec<f32>, step_length: f32) -> Self {
        Self {
            samples,
            step_length,
            now: Slice::SILENT,
            old: Slice::SILENT,
            fading: 0.0,
            filter: Svf::default(),
        }
    }

    fn play(&mut self, slice: Slice) {
        // Already playing right there: carry on, without a seam.
        if slice.is_plain() && self.now.is_plain() {
            let length = self.samples.len() as f32;
            let playing = (self.now.start + self.now.since).rem_euclid(length);
            let off = (playing - slice.start).abs();
            if off.min(length - off) < 2.0 {
                return;
            }
        }
        if self.now.gain == 0.0 && slice.gain == 0.0 {
            return;
        }
        self.old = self.now;
        self.fading = 1.0;
        self.now = slice;
    }

    fn read(&self, slice: &Slice) -> f32 {
        if slice.gain == 0.0 {
            return 0.0;
        }
        let length = self.samples.len() as f32;
        let local = if slice.every > 0.0 {
            slice.since % slice.every
        } else {
            slice.since
        };
        let offset = local * slice.speed;
        let place = if slice.reverse {
            slice.start + 2.0 * self.step_length - offset
        } else {
            slice.start + offset
        };
        let place = place.rem_euclid(length);
        let i = (place as usize).min(self.samples.len() - 1);
        let after = self.samples[(i + 1) % self.samples.len()];
        let sample = self.samples[i] + (after - self.samples[i]) * place.fract();
        let mut gate = (local / Self::EDGE).min(1.0);
        if slice.every > 0.0 {
            gate = gate.min((slice.every - local) / Self::EDGE).max(0.0);
        }
        sample * gate * slice.gain
    }

    fn next(&mut self) -> f32 {
        let mut out = self.read(&self.now);
        if self.fading > 0.0 {
            out += self.read(&self.old) * self.fading;
            self.fading -= 1.0 / Self::EDGE;
            self.old.since += 1.0;
        }
        self.now.since += 1.0;
        // Long plain stretches would lose precision.
        let length = self.samples.len() as f32;
        if self.now.is_plain() && self.now.since >= length {
            self.now.since -= length;
        }
        out
    }
}

/// Plays drum hits on top of the beat.
struct Hits {
    kit: Kit,
    /// Which, how far in and how loud.
    playing: Vec<(usize, usize, f32)>,
}

impl Hits {
    const MOST: usize = 8;

    fn new(kit: Kit) -> Self {
        Self {
            kit,
            playing: Vec::with_capacity(Self::MOST),
        }
    }

    fn play(&mut self, sound: usize, gain: f32) {
        if self.playing.len() == Self::MOST {
            self.playing.remove(0);
        }
        self.playing.push((sound, 0, gain));
    }

    fn next(&mut self) -> f32 {
        let mut out = 0.0;
        let kit = &self.kit;
        self.playing.retain_mut(|(sound, at, gain)| {
            let Some(sample) = kit.0[*sound].get(*at) else {
                return false;
            };
            out += sample * *gain;
            *at += 1;
            true
        });
        out
    }
}

#[derive(Default)]
struct Bass {
    oscs: [Osc; 3],
    filter: Svf,
    pitch: f32,
    gate: bool,
    /// Samples until a short note lets go.
    left: Option<u32>,
    loudness: f32,
    /// Opens the filter at the start of a note.
    pluck: f32,
}

impl Bass {
    fn play(&mut self, pitch: f32, length: Option<u32>) {
        self.pitch = pitch;
        self.gate = true;
        self.left = length;
        self.pluck = 1.0;
    }

    fn release(&mut self) {
        self.gate = false;
    }

    fn next(&mut self) -> f32 {
        if let Some(left) = &mut self.left {
            if *left == 0 {
                self.gate = false;
                self.left = None;
            } else {
                *left -= 1;
            }
        }
        let (target, speed) = if self.gate { (1.0, 0.02) } else { (0.0, 0.003) };
        self.loudness += (target - self.loudness) * speed;
        if self.loudness < 1e-4 && !self.gate {
            return 0.0;
        }
        self.pluck *= 0.9997;
        let pitch = self.pitch;
        let [a, b, sub] = &mut self.oscs;
        let raw = a.saw(pitch * 1.004) + b.saw(pitch * 0.996) + sub.sine(pitch) * 0.7;
        let raw = (raw * 2.5).tanh();
        self.filter.low(raw, 250.0 + 2200.0 * self.pluck, 1.2) * self.loudness
    }
}

/// A string that's plucked: a short burst of noise that goes round and round, losing a
/// little of its edge each time.
struct Pluck {
    line: Vec<f32>,
    length: usize,
    at: usize,
    /// How much is left after each time round.
    keep: f32,
}

impl Pluck {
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

#[derive(Clone, Copy)]
enum Strum {
    /// The root's pitch, and whether it's muted.
    Chord(f32, bool),
    Choke,
}

/// One guitar: a power chord through a distortion and a speaker cabinet. Two of them, a
/// little apart, make it wide.
struct Guitar {
    strings: [Pluck; 3],
    tight: OnePole,
    cab: [Svf; 2],
    body: OnePole,
    dc: OnePole,
    pending: Option<(u32, Strum)>,
    /// In samples: nobody plays exactly together.
    delay: u32,
    detune: f32,
    rng: Rng,
}

impl Guitar {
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
                        let (brightness, keep) = if muted { (0.25, 0.86) } else { (0.6, 0.997) };
                        for (string, interval) in self.strings.iter_mut().zip([0.0, 7.0, 12.0]) {
                            let pitch = pitch * self.detune * semitones(interval);
                            string.pluck(pitch, brightness, keep, &mut self.rng);
                        }
                    }
                    Strum::Choke => {
                        for string in &mut self.strings {
                            string.keep = string.keep.min(0.6);
                        }
                    }
                }
                self.pending = None;
            }
        }
        let raw: f32 = self.strings.iter_mut().map(Pluck::next).sum();
        // Less low end into the distortion keeps it tight.
        let raw = self.tight.high(raw, 100.0);
        let driven = (raw * drive + 0.15).tanh() - 0.15_f32.tanh();
        // Most of it in the body, below where the sounds for hits are.
        let cab = self.cab[0].low(driven, 2600.0, 0.9);
        let cab = self.cab[1].low(cab, 1800.0, 0.6);
        let body = self.body.low(driven, 300.0);
        self.dc.high(cab + body * 1.5, 70.0)
    }
}

#[derive(Default)]
struct Lead {
    oscs: [Osc; 3],
    vibrato: Osc,
    filter: Svf,
    pitch: f32,
    target: f32,
    gate: bool,
    loudness: f32,
    /// Samples since the note started.
    held: f32,
    brightness: f32,
    crushed: f32,
    crush_count: u32,
}

impl Lead {
    fn play(&mut self, pitch: f32) {
        if !self.gate && self.loudness < 0.01 {
            self.pitch = pitch;
        }
        self.target = pitch;
        self.gate = true;
        self.held = 0.0;
        self.brightness = 1.0;
    }

    fn release(&mut self) {
        self.gate = false;
    }

    fn next(&mut self, sound: LeadSound) -> f32 {
        let (target, speed) = if self.gate {
            (1.0, 0.004)
        } else {
            (0.0, 0.0006)
        };
        self.loudness += (target - self.loudness) * speed;
        if self.loudness < 1e-4 && !self.gate {
            return 0.0;
        }
        self.pitch += (self.target - self.pitch) * 0.003;
        self.held += 1.0;
        self.brightness *= 0.99994;
        // Vibrato that grows on a long note.
        let depth = (self.held / (0.35 * SR)).min(1.0) * 0.01;
        let pitch = self.pitch * (1.0 + depth * self.vibrato.sine(5.5));
        let [a, b, c] = &mut self.oscs;
        let out = match sound {
            LeadSound::Soft => {
                let raw = a.square(pitch) * 0.5 + b.sine(pitch * 2.0) * 0.3;
                self.filter.low(raw, 1500.0 + 1500.0 * self.brightness, 0.8)
            }
            LeadSound::Screech => {
                let raw = a.saw(pitch * 1.006) + b.saw(pitch * 0.994) + c.square(pitch * 2.0) * 0.3;
                let raw = (raw * 3.0).tanh();
                // Fewer steps and fewer samples: digital and dirty.
                if self.crush_count == 0 {
                    self.crushed = (raw * 6.0).round() / 6.0;
                    self.crush_count = 3;
                }
                self.crush_count -= 1;
                self.filter.low(self.crushed, 7000.0, 0.7)
            }
            LeadSound::Brass => {
                let raw = a.saw(pitch * 1.003) + b.saw(pitch * 0.997) + c.saw(pitch * 0.5) * 0.4;
                let raw = self.filter.low(raw, 500.0 + 3500.0 * self.brightness, 1.4);
                (raw * 1.5).tanh()
            }
        };
        out * self.loudness
    }
}

#[derive(Default)]
struct Pads {
    voices: [[Osc; 2]; 4],
    pitch: [f32; 4],
    target: [f32; 4],
    filters: [Svf; 2],
    sweep: Osc,
    loudness: f32,
}

impl Pads {
    fn next(&mut self, wanted: f32) -> [f32; 2] {
        /// Seconds to fade in or out.
        const FADE: f32 = 1.5;

        self.loudness += (wanted - self.loudness) / (FADE * SR);
        for (pitch, target) in self.pitch.iter_mut().zip(self.target) {
            *pitch = if *pitch == 0.0 {
                target
            } else {
                *pitch + (target - *pitch) * 0.0005
            };
        }
        if self.loudness < 1e-4 && wanted == 0.0 {
            return [0.0; 2];
        }
        let cutoff = 700.0 + 500.0 * self.sweep.sine(0.07);
        let mut sides = [0.0; 2];
        for (voice, pitch) in self.voices.iter_mut().zip(self.pitch) {
            sides[0] += voice[0].saw(pitch * 0.9985);
            sides[1] += voice[1].saw(pitch * 1.0015);
        }
        let [l, r] = sides;
        [
            self.filters[0].low(l, cutoff, 0.8),
            self.filters[1].low(r, cutoff, 0.8),
        ]
        .map(|it| it * self.loudness)
    }
}

/// Empty space: low saws behind a slowly moving filter, and wind.
struct Drone {
    pitch: f32,
    oscs: [Osc; 6],
    filters: [Svf; 2],
    wind: Svf,
    lfos: [Osc; 3],
}

impl Drone {
    fn new(pitch: f32) -> Self {
        Self {
            pitch,
            oscs: [Osc::default(); 6],
            filters: [Svf::default(); 2],
            wind: Svf::default(),
            lfos: [Osc(0.0), Osc(0.3), Osc(0.6)],
        }
    }

    fn next(&mut self, rng: &mut Rng) -> [f32; 2] {
        let sweep = 0.5 + 0.5 * self.lfos[0].sine(0.031);
        let cutoff = 180.0 + 700.0 * sweep * sweep;
        let p = self.pitch;
        let [a, b, c, d, e, f] = &mut self.oscs;
        let left = a.saw(p * 0.997) + b.saw(p * 0.5 * 1.002) * 0.6 + c.saw(p * 2.0 * 1.001) * 0.4;
        let right = d.saw(p * 1.003) + e.saw(p * 0.5 * 0.998) * 0.6 + f.saw(p * 2.0 * 0.999) * 0.4;
        let left = self.filters[0].low(left, cutoff, 2.5);
        let right = self.filters[1].low(right, cutoff, 2.5);
        let wind_at = 500.0 + 2500.0 * (0.5 + 0.5 * self.lfos[1].sine(0.017));
        let wind = self.wind.band(rng.noise(), wind_at, 3.0) * 0.5;
        let breathe = 0.75 + 0.25 * self.lfos[2].sine(0.05);
        [(left + wind) * breathe, (right + wind) * breathe]
    }
}

#[derive(Clone, Copy, Default)]
struct Bell {
    carrier: f32,
    modulator: f32,
    pitch: f32,
    loudness: f32,
    /// 0 is left, 1 right.
    pan: f32,
}

#[derive(Default)]
struct Bells {
    voices: [Bell; 4],
    next_voice: usize,
}

impl Bells {
    fn ring(&mut self, pitch: f32, pan: f32) {
        self.voices[self.next_voice] = Bell {
            pitch,
            loudness: 1.0,
            pan,
            ..Bell::default()
        };
        self.next_voice = (self.next_voice + 1) % self.voices.len();
    }

    fn next(&mut self) -> [f32; 2] {
        let mut sides = [0.0; 2];
        for bell in &mut self.voices {
            if bell.loudness < 1e-4 {
                continue;
            }
            bell.carrier = (bell.carrier + bell.pitch / SR).fract();
            bell.modulator = (bell.modulator + bell.pitch * 3.5 / SR).fract();
            let shine = 2.0 * bell.loudness * (TAU * bell.modulator).sin();
            let sample = (TAU * bell.carrier + shine).sin() * bell.loudness;
            bell.loudness *= 0.99996;
            sides[0] += sample * (1.0 - bell.pan);
            sides[1] += sample * bell.pan;
        }
        sides
    }
}

/// An echo that bounces from one side to the other, a dotted eighth apart.
struct Echo {
    lines: [Vec<f32>; 2],
    at: usize,
    dull: OnePole,
}

impl Echo {
    fn new(length: usize) -> Self {
        Self {
            lines: [vec![0.0; length], vec![0.0; length]],
            at: 0,
            dull: OnePole::default(),
        }
    }

    /// What goes in, and what comes out.
    fn next(&mut self, input: f32) -> [f32; 2] {
        const FEEDBACK: f32 = 0.4;
        let i = self.at;
        let out = [self.lines[0][i], self.lines[1][i]];
        let back = self.dull.low(out[1], 3500.0);
        self.lines[0][i] = input + back * FEEDBACK;
        self.lines[1][i] = out[0];
        self.at = (i + 1) % self.lines[0].len();
        out.map(|it| it * 0.5)
    }
}

/// A big, dark room, after Freeverb.
struct Room {
    combs: [[Comb; 4]; 2],
    passes: [[AllPass; 2]; 2],
}

struct Comb {
    line: Vec<f32>,
    at: usize,
    dull: f32,
}

impl Comb {
    fn run(&mut self, input: f32) -> f32 {
        const FEEDBACK: f32 = 0.86;
        const DAMP: f32 = 0.35;
        let out = self.line[self.at];
        self.dull = out * (1.0 - DAMP) + self.dull * DAMP;
        self.line[self.at] = input + self.dull * FEEDBACK;
        self.at = (self.at + 1) % self.line.len();
        out
    }
}

struct AllPass {
    line: Vec<f32>,
    at: usize,
}

impl AllPass {
    fn run(&mut self, input: f32) -> f32 {
        let held = self.line[self.at];
        self.line[self.at] = input + held * 0.5;
        self.at = (self.at + 1) % self.line.len();
        held - input
    }
}

impl Room {
    fn new() -> Self {
        let comb = |length: usize| Comb {
            line: vec![0.0; length],
            at: 0,
            dull: 0.0,
        };
        let pass = |length: usize| AllPass {
            line: vec![0.0; length],
            at: 0,
        };
        let side = |spread: usize| {
            (
                [1116, 1188, 1277, 1356].map(|it| comb(it + spread)),
                [556, 441].map(|it| pass(it + spread)),
            )
        };
        let (left_combs, left_passes) = side(0);
        let (right_combs, right_passes) = side(23);
        Self {
            combs: [left_combs, right_combs],
            passes: [left_passes, right_passes],
        }
    }

    fn next(&mut self, input: f32) -> [f32; 2] {
        let input = input * 0.05;
        let mut out = [0.0; 2];
        for (side, it) in out.iter_mut().enumerate() {
            let wet: f32 = self.combs[side]
                .iter_mut()
                .map(|comb| comb.run(input))
                .sum();
            *it = (self.passes[side].iter_mut()).fold(wet, |sample, pass| pass.run(sample));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_fits_the_bars() {
        for style in Style::ALL {
            let score = style.score();
            for beat in [score.kick, score.snare, score.hats] {
                assert_eq!(beat.len(), 32, "{style:?}");
            }
            let bars = [
                score.bass,
                score.riffs[0],
                score.riffs[1],
                score.extra_kicks.1,
            ];
            for pattern in bars {
                assert!(pattern.len() % 16 == 0, "{style:?}: {pattern}");
            }
            match score.lead {
                Tune::Melody(tune) => {
                    assert_eq!(tune.split_whitespace().count(), 8 * 16, "{style:?}");
                    tune.split_whitespace()
                        .for_each(|it| _ = Note::from_word(it));
                }
                Tune::Arpeggio(pattern) => assert!(pattern.len() % 16 == 0),
            }
        }
    }

    fn loudness(samples: &[[f32; 2]]) -> f32 {
        let power = samples.iter().map(|[l, r]| l * l + r * r).sum::<f32>();
        (power / samples.len() as f32 / 2.0).sqrt()
    }

    #[test]
    fn it_gets_bigger_as_the_fight_does_and_never_too_loud() {
        for style in Style::ALL {
            let mut band = Band::new(style);
            let calm: Vec<_> = (0..RATE * 6).map(|_| band.next(0.0, 0.0)).collect();
            assert_eq!(band.tier(), 0);
            let fight: Vec<_> = (0..RATE * 8).map(|_| band.next(1.0, 0.0)).collect();
            assert_eq!(band.tier(), 4, "{style:?}");
            let all = calm.iter().chain(&fight).flatten();
            assert!(all.clone().all(|it| it.is_finite() && it.abs() <= 0.9));
            let (calm, fight) = (
                loudness(&calm[RATE as usize..]),
                loudness(&fight[RATE as usize * 4..]),
            );
            assert!(calm > 0.005, "{style:?}: {calm}");
            assert!(fight > calm * 2.0, "{style:?}: {calm} {fight}");
        }
    }

    #[test]
    fn calm_comes_back_slowly() {
        let mut band = Band::new(Style::Drift);
        for _ in 0..RATE * 6 {
            band.next(1.0, 0.0);
        }
        assert_eq!(band.tier(), 4);
        for _ in 0..RATE * 2 {
            band.next(0.0, 0.0);
        }
        assert!(band.tier() >= 3);
        for _ in 0..RATE * 30 {
            band.next(0.0, 0.0);
        }
        assert_eq!(band.tier(), 0);
    }

    /// For listening: `cargo test -p orbifrag write_music -- --ignored`. A made-up match,
    /// from waiting to a fight, a death and calm again.
    #[test]
    #[ignore = "writes files"]
    fn write_music_to_files() {
        const MATCH: [(f32, f32, f32, &str); 8] = [
            (12.0, 0.0, 0.0, "waiting"),
            (12.0, 0.2, 0.0, "looking around"),
            (12.0, 0.45, 0.0, "someone's near"),
            (14.0, 0.7, 0.0, "a fight"),
            (18.0, 1.0, 0.0, "a hard fight"),
            (5.0, 0.6, 1.0, "you're dead"),
            (10.0, 0.3, 0.0, "back in"),
            (10.0, 0.0, 0.0, "nobody around"),
        ];
        let folder = std::path::Path::new("../target/sounds");
        std::fs::create_dir_all(folder).unwrap();
        let mut list = String::new();
        for style in Style::ALL {
            let started = std::time::Instant::now();
            let mut band = Band::new(style);
            let mut samples = Vec::new();
            list += &format!("\nmusic-{style:?}.wav\n").to_lowercase();
            let mut tier = None;
            for (seconds, wanted, muffled, what) in MATCH {
                list += &format!("{:5.1} s  {what}\n", samples.len() as f32 / SR);
                for _ in 0..(seconds * SR) as usize {
                    samples.push(band.next(wanted, muffled));
                    if tier != Some(band.tier()) {
                        tier = Some(band.tier());
                        list += &format!(
                            "{:5.1} s    tier {}\n",
                            samples.len() as f32 / SR,
                            band.tier()
                        );
                    }
                }
            }
            let took = started.elapsed().as_secs_f32();
            let seconds = samples.len() as f32 / SR;
            let peak = samples
                .iter()
                .flatten()
                .fold(0.0_f32, |peak, it| peak.max(it.abs()));
            println!("{style:?}: {seconds:.0} s in {took:.1} s, peak {peak:.2}");
            let flat: Vec<f32> = samples.iter().flatten().copied().collect();
            let name = format!("music-{style:?}.wav").to_lowercase();
            std::fs::write(folder.join(name), crate::synth::wave_file(&flat, 2)).unwrap();

            // Each part alone, at the busiest, to hear how they fit.
            let parts = folder.join("parts");
            std::fs::create_dir_all(&parts).unwrap();
            for part in Part::ALL {
                let mut band = Band::new(style);
                band.solo(Some(part));
                let wanted = if part == Part::Bells { 0.0 } else { 1.0 };
                for _ in 0..RATE * 4 {
                    band.next(wanted, 0.0);
                }
                let alone: Vec<_> = (0..RATE * 12).map(|_| band.next(wanted, 0.0)).collect();
                println!("  {part:?}: {:.3}", loudness(&alone));
                let flat: Vec<f32> = alone.iter().flatten().copied().collect();
                let name = format!("{style:?}-{part:?}.wav").to_lowercase();
                std::fs::write(parts.join(name), crate::synth::wave_file(&flat, 2)).unwrap();
            }
        }
        std::fs::write(folder.join("music.txt"), &list).unwrap();
        println!("{list}");
    }
}
