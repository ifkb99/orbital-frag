//! Music that follows the fight, made while it plays.
//!
//! Like the sounds, it's built out of waves and noise, so there's nothing to download. Only a
//! few drum hits and the loop of a beat are made ahead. It plays all the time and gets denser
//! as things heat up, in five tiers. A tier only changes at the start of a bar:
//!
//! 0. A drone in empty space, and now and then a bell.
//! 1. Pads, and the beat as if behind a wall.
//! 2. The whole beat, cut up, and the bass.
//! 3. Guitars (in `Drift` the tune comes first).
//! 4. Everything at once.
//!
//! The parts are written out bar by bar in [`notation`], which reads like LilyPond, and
//! each repeats with the meter of its [`Score`]. Each take is a [`Style`], and the
//! [`Conductor`] goes from one to another as the fight changes: the map's own while it's
//! calm, Forge in a fight, Frenzy at the worst of it. All of them are in A, at related
//! tempos. `cargo test -p orbifrag write_music -- --ignored` writes them to `target/sounds`.

use std::f32::consts::{PI, TAU};

use crate::{
    notation::{self, Drum, Meter, Pitch, SIXTEENTH, WHOLE},
    synth::RATE,
};

const SR: f32 = RATE as f32;

/// One take on the music.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Dreamy and sad: soft chords, bells and a fast, cut-up break. After Sewerslvt. A minor,
    /// 174 to the minute.
    Drift,
    /// Harsh and digital: a hard, busy break, distorted kicks on every beat and a screaming
    /// arpeggio. After Machine Girl. In E, as first written.
    #[cfg(test)]
    Frenzy,
    /// Heavy: low, tight guitars, a half-time groove, double kicks and a heroic tune.
    /// After the DOOM soundtracks. In C minor at 144, as first written.
    #[cfg(test)]
    Forge,
    /// Forge, with every fourth bar in 7/8: each phrase ends an eighth early and lurches
    /// into the next.
    #[cfg(test)]
    ForgeSevens,
    /// Frenzy in A at Drift's 174, so one can follow the other: the guitars and bass a fifth
    /// lower, in drop A, and the rest a fourth higher.
    FrenzyInA,
    /// Forge in A, a minor third lower, at 116: two of its beats are three of Drift's.
    #[cfg_attr(not(test), expect(dead_code, reason = "waits for the guitars"))]
    ForgeInA,
}

/// Whether guitars play at all. Not for now (21 December): breakcore without them, until
/// they've had more testing. The bass plays its own part instead of doubling them.
const GUITARS: bool = false;

impl Style {
    #[cfg(test)]
    pub const ALL: [Self; 6] = [
        Self::Drift,
        Self::Frenzy,
        Self::Forge,
        Self::ForgeSevens,
        Self::FrenzyInA,
        Self::ForgeInA,
    ];

    fn score(self) -> &'static Score {
        match self {
            Self::Drift => &DRIFT,
            #[cfg(test)]
            Self::Frenzy => &FRENZY,
            #[cfg(test)]
            Self::Forge => &FORGE,
            #[cfg(test)]
            Self::ForgeSevens => &FORGE_SEVENS,
            Self::FrenzyInA => &FRENZY_IN_A,
            Self::ForgeInA => &FORGE_IN_A,
        }
    }
}

/// Above each of these, one tier more.
const TIERS: [f32; 4] = [0.1, 0.3, 0.55, 0.8];
/// How far under a tier's line it has to go to drop it, so it doesn't flap.
const HYSTERESIS: f32 = 0.05;

/// Everything that makes one [`Style`] what it is. Parts are written at the pitch they
/// sound, and each fills the meter exactly.
#[derive(Clone, Copy)]
struct Score {
    /// Quarter notes per minute, whatever the time signature.
    tempo: f32,
    /// The time signature of every bar, which the parts are checked against and repeat with.
    meter: &'static str,
    /// Semitones up for the chords and the lead, to put a take in another key.
    transpose: i8,
    /// The same for the riffs and the bass, which can go the other way to stay low.
    low_transpose: i8,
    /// The note the drone holds, never transposed: every take shares it.
    drone: &'static str,
    /// What the pads play, four notes at a time. The bells pick from them too.
    chords: &'static str,
    /// The beat that gets cut up is a loop with a meter of its own. A shorter bar cuts it
    /// short and a longer one goes on into its next bar.
    beat_meter: &'static str,
    kick: &'static str,
    snare: &'static str,
    hats: &'static str,
    /// How late every second sixteenth of the beat comes, as a part of one.
    swing: f32,
    /// How much the beat is cut up, at each tier, from 0 to 1.
    chop: [f32; 5],
    /// Kicks on top of the beat from this tier on: a figure that repeats from the start of
    /// every bar.
    extra_kicks: Option<(u8, &'static str)>,
    /// Whether those are the distorted kind.
    gabber: bool,
    /// From tier 2.
    bass: &'static str,
    /// Once the guitars play, the bass plays what they do, an octave lower and just as long,
    /// locked to them like a metal bassist.
    bass_doubles_guitar: bool,
    guitar_from: u8,
    /// Every note is the root of a power chord. The first riff is for the guitars' first
    /// tier, the second for the next.
    riffs: [&'static str; 2],
    /// How hard the guitars are driven.
    drive: f32,
    /// How much of a muted chord is left each time its strings go round: higher rings
    /// longer.
    muted_keep: f32,
    /// How much of the guitars goes into the room.
    guitar_room: f32,
    /// Silences the guitars once the strings are this quiet, which distortion would hide.
    /// 0 never does.
    gate: f32,
    lead_from: u8,
    lead: &'static str,
    lead_sound: LeadSound,
    /// How loud the pads are at each tier.
    pads: [f32; 5],
    /// Of all of it, so that the takes are equally loud at their busiest.
    loudness: f32,
}

#[derive(Clone, Copy)]
enum LeadSound {
    Soft,
    Screech,
    Brass,
}

/// A minor: Fmaj7, Gadd9, Em7, Am(add9).
const DRIFT: Score = Score {
    transpose: 0,
    low_transpose: 0,
    tempo: 174.0,
    meter: "\\time 4/4 s1*8",
    drone: "a,",
    chords: "<f a c' e'>1 | q | <g b d' a'> | q | <e g b d'> | q | <a c' e' b'> | q |",
    beat_meter: "\\time 4/4 s1*2",
    kick: "bd8.-> bd4.. bd4. | bd8-> bd4 r16 bd8. bd4. |",
    snare: "r4 sn8.-> \\parenthesize sn8 \\parenthesize sn8. sn-> \\parenthesize sn16 | \
            r \\parenthesize sn8. sn4-> r16 \\parenthesize sn8. sn8-> sn-> |",
    hats: "hh8 hh hh hh hh hh hh hho | hh hh hh hh16 hh hh8 hh hho hh |",
    swing: 0.06,
    chop: [0.0, 0.0, 0.15, 0.3, 0.55],
    extra_kicks: None,
    gabber: false,
    bass: "f,,2. f,,4 | f,,2 c,4 f, | g,,2. g,,4 | g,,2 d,4 g, | \
           e,,2. e,,4 | e,,2 b,,4 e, | a,,2. a,,4 | a,,2 e,4 a, |",
    bass_doubles_guitar: false,
    guitar_from: 4,
    riffs: [
        "\\repeat unfold 12 { f,8 } c c f f | \\repeat unfold 12 { g,8 } d d g g | \
         \\repeat unfold 12 { e,8 } b, b, e e | \\repeat unfold 12 { a,8 } e e a a |",
        "\\repeat unfold 12 { f,8 } c c f f | \\repeat unfold 12 { g,8 } d d g g | \
         \\repeat unfold 12 { e,8 } b, b, e e | \\repeat unfold 12 { a,8 } e e a a |",
    ],
    drive: 10.0,
    muted_keep: 0.86,
    guitar_room: 0.0,
    gate: 0.0,
    lead_from: 3,
    lead: "a''4. c'''8 b'' a'' e''4~ | e''2 f''8 e'' c'' d'' | \
           e''2 d''8 e'' g''4 | a'' b'' g'' e''8 d'' | \
           e''2 g''8 b''4 a''8 | g''4 e'' d'' b'8 c'' | \
           a'2. c''8 e'' | b''4. a'' r4 |",
    lead_sound: LeadSound::Soft,
    pads: [0.0, 1.0, 1.0, 0.9, 0.8],
    loudness: 1.13,
};

/// E, a little Phrygian: Em, F, D, Cmaj7.
const FRENZY: Score = Score {
    transpose: 0,
    low_transpose: 0,
    tempo: 182.0,
    meter: "\\time 4/4 s1*8",
    drone: "e,",
    chords: "<e b e' g'>1 | q | <f c' f' a'> | q | <d a d' fis'> | q | <c g b e'> | q |",
    beat_meter: "\\time 4/4 s1*2",
    kick: "bd8-> bd2 bd8 bd4 | bd4.-> bd4 bd r16 bd |",
    snare: "r4 sn8.-> \\parenthesize sn8 \\parenthesize sn8. sn4-> | \
            r8 \\parenthesize sn sn8.-> \\parenthesize sn4 r16 sn8-> \\parenthesize sn16 sn-> |",
    hats: "hh16 hh hh8 hh16 hh hh8 hh16 hh hh8 hh16 hh hho8 | \
           hh hh16 hh hh8 hh hh16 hh hh8 hh hh16 hh |",
    swing: 0.0,
    chop: [0.0, 0.0, 0.25, 0.45, 0.75],
    extra_kicks: Some((4, "bd4->")),
    gabber: true,
    bass: "e,,4. e,, e,,4 | e,,4. e,,4 e,8 b,, e,, | f,,4. f,, f,,4 | f,,4. f,,4 f,8 c, f,, | \
           d,4. d, d,4 | d,4. d,4 d,8 a,, d, | c,4. c, c,4 | c,4. c,4 c,8 g,, c, |",
    bass_doubles_guitar: true,
    guitar_from: 3,
    riffs: [
        "\\repeat unfold 2 { e,16-+ r e,-+ r e,-+ r e,8 e,16-+ r e,-+ r f,8 e,16-+ r | } \
         \\repeat unfold 2 { f,16-+ r f,-+ r f,-+ r f,8 f,16-+ r f,-+ r fis,8 f,16-+ r | } \
         \\repeat unfold 2 { d,16-+ r d,-+ r d,-+ r d,8 d,16-+ r d,-+ r ees,8 d,16-+ r | } \
         \\repeat unfold 2 { c,16-+ r c,-+ r c,-+ r c,8 c,16-+ r c,-+ r des,8 c,16-+ r | }",
        "e,16-+ e,-+ e,-+ r e,-+ e,-+ e,-+ r e,-+ e,-+ e,8 f, e, | \
         e,16-+ e,-+ e,-+ r e,-+ e,-+ e,-+ r e,-+ e,-+ g,8 fis, f, | \
         f,16-+ f,-+ f,-+ r f,-+ f,-+ f,-+ r f,-+ f,-+ f,8 fis, f, | \
         f,16-+ f,-+ f,-+ r f,-+ f,-+ f,-+ r f,-+ f,-+ aes,8 g, fis, | \
         d,16-+ d,-+ d,-+ r d,-+ d,-+ d,-+ r d,-+ d,-+ d,8 ees, d, | \
         d,16-+ d,-+ d,-+ r d,-+ d,-+ d,-+ r d,-+ d,-+ f,8 e, ees, | \
         c,16-+ c,-+ c,-+ r c,-+ c,-+ c,-+ r c,-+ c,-+ c,8 des, c, | \
         c,16-+ c,-+ c,-+ r c,-+ c,-+ c,-+ r c,-+ c,-+ ees,8 d, des, |",
    ],
    drive: 30.0,
    muted_keep: 0.86,
    guitar_room: 0.0,
    gate: 0.0,
    lead_from: 4,
    lead: "\\repeat unfold 2 { e'16 b' e'' g'' g'' e'' b' e' e'' g'' e' b' b' e' g'' e'' | } \
           \\repeat unfold 2 { f' c'' f'' a'' a'' f'' c'' f' f'' a'' f' c'' c'' f' a'' f'' | } \
           \\repeat unfold 2 { d' a' d'' fis'' fis'' d'' a' d' d'' fis'' d' a' a' d' fis'' d'' | } \
           \\repeat unfold 2 { c' g' b' e'' e'' b' g' c' b' e'' c' g' g' c' e'' b' | }",
    lead_sound: LeadSound::Screech,
    pads: [0.0, 0.7, 0.6, 0.5, 0.4],
    loudness: 0.78,
};

/// C minor: Cm, Ab, Bb, G.
const FORGE: Score = Score {
    transpose: 0,
    low_transpose: 0,
    tempo: 144.0,
    meter: "\\time 4/4 s1*8",
    drone: "c,",
    chords: "<c g c' ees'>1 | q | <aes, ees aes c'> | q | <bes, f bes d'> | q | <g, d g b> | q |",
    beat_meter: "\\time 4/4 s1*2",
    kick: "bd8-> bd4-> bd-> bd8-> bd4-> | bd8-> bd4-> bd8-> bd4.-> bd8-> |",
    snare: "r2 sn-> | r sn4.-> \\parenthesize sn8 |",
    hats: "\\repeat unfold 16 { cymr8 } |",
    swing: 0.0,
    chop: [0.0, 0.0, 0.05, 0.1, 0.25],
    extra_kicks: Some((4, "bd16")),
    gabber: false,
    bass: "c,2 c, | c, c,4 g,,8 c, | aes,,2 aes,, | aes,, aes,,4 ees,8 aes,, | \
           bes,,2 bes,, | bes,, bes,,4 f,,8 bes,, | g,,2 g,, | g,, g,,4 d,8 g,, |",
    bass_doubles_guitar: true,
    guitar_from: 3,
    // Palm-muted chugs, played portato: each sounds for three quarters of its sixteenth.
    riffs: [
        "c,16-+-_ r c,-+-_ r8 c,16-+-_ r c,-+-_ r8 c,16-+-_ r c,4 | \
         c,16-+-_ r c,-+-_ r8 c,16-+-_ r c,-+-_ r8 c,16-+-_ r ees,8 des, | \
         aes,,16-+-_ r aes,,-+-_ r8 aes,,16-+-_ r aes,,-+-_ r8 aes,,16-+-_ r aes,,4 | \
         aes,,16-+-_ r aes,,-+-_ r8 aes,,16-+-_ r aes,,-+-_ r8 aes,,16-+-_ r b,,8 a,, | \
         bes,,16-+-_ r bes,,-+-_ r8 bes,,16-+-_ r bes,,-+-_ r8 bes,,16-+-_ r bes,,4 | \
         bes,,16-+-_ r bes,,-+-_ r8 bes,,16-+-_ r bes,,-+-_ r8 bes,,16-+-_ r des,8 b,, | \
         g,,16-+-_ r g,,-+-_ r8 g,,16-+-_ r g,,-+-_ r8 g,,16-+-_ r g,,4 | \
         g,,16-+-_ r g,,-+-_ r8 g,,16-+-_ r g,,-+-_ r8 g,,16-+-_ r bes,,8 aes,, |",
        "c,16-+-_ c,-+-_ c,-+-_ r c,-+-_ c,-+-_ r c,-+-_ c,-+-_ c,-+-_ r c,-+-_ fis,8 f, | \
         c,16-+-_ c,-+-_ c,-+-_ r c,-+-_ c,-+-_ r c,-+-_ c,-+-_ c,-+-_ r c,-+-_ c,8 des, | \
         aes,,16-+-_ aes,,-+-_ aes,,-+-_ r aes,,-+-_ aes,,-+-_ r aes,,-+-_ \
         aes,,-+-_ aes,,-+-_ r aes,,-+-_ d,8 des, | \
         aes,,16-+-_ aes,,-+-_ aes,,-+-_ r aes,,-+-_ aes,,-+-_ r aes,,-+-_ \
         aes,,-+-_ aes,,-+-_ r aes,,-+-_ aes,,8 a,, | \
         bes,,16-+-_ bes,,-+-_ bes,,-+-_ r bes,,-+-_ bes,,-+-_ r bes,,-+-_ \
         bes,,-+-_ bes,,-+-_ r bes,,-+-_ e,8 ees, | \
         bes,,16-+-_ bes,,-+-_ bes,,-+-_ r bes,,-+-_ bes,,-+-_ r bes,,-+-_ \
         bes,,-+-_ bes,,-+-_ r bes,,-+-_ bes,,8 b,, | \
         g,,16-+-_ g,,-+-_ g,,-+-_ r g,,-+-_ g,,-+-_ r g,,-+-_ g,,-+-_ g,,-+-_ r g,,-+-_ des,8 c, | \
         g,,16-+-_ g,,-+-_ g,,-+-_ r g,,-+-_ g,,-+-_ r g,,-+-_ g,,-+-_ g,,-+-_ r g,,-+-_ g,,8 aes,, |",
    ],
    drive: 40.0,
    muted_keep: 0.93,
    guitar_room: 0.6,
    gate: 0.06,
    lead_from: 4,
    lead: "g'2 c'' | ees''4 d''8 c'' bes'4 c'' | ees''2 c''4 aes' | bes' c'' ees'' f'' | \
           f''2 d''4 bes' | c'' d'' ees''8 f'' g''4 | g''2. b''4 | d'''2 c'''4 r |",
    lead_sound: LeadSound::Brass,
    pads: [0.0, 0.8, 0.6, 0.5, 0.5],
    loudness: 0.94,
};

const FRENZY_IN_A: Score = Score {
    tempo: 174.0,
    transpose: 5,
    low_transpose: -7,
    drone: "a,",
    loudness: 0.796,
    ..FRENZY
};

const FORGE_IN_A: Score = Score {
    tempo: 116.0,
    transpose: -3,
    low_transpose: -3,
    drone: "a,",
    loudness: 0.931,
    ..FORGE
};

/// Forge in 4/4 and 7/8. The 7/8 bars end each chord's second bar an eighth early: the
/// riffs drop a chug, the tune shortens its last note, and the beat's loop is cut short.
#[cfg(test)]
const FORGE_SEVENS: Score = Score {
    meter: "\\time 4/4 s1*3 \\time 7/8 s8*7 \\time 4/4 s1*3 \\time 7/8 s8*7",
    chords: "<c g c' ees'>1 | q | <aes, ees aes c'> | q2.. | <bes, f bes d'>1 | q | <g, d g b> | q2.. |",
    bass: "c,2 c, | c, c,4 g,,8 c, | aes,,2 aes,, | aes,, aes,,4 ees,8 | \
           bes,,2 bes,, | bes,, bes,,4 f,,8 bes,, | g,,2 g,, | g,, g,,4 d,8 |",
    riffs: [
        "c,16-+-_ r c,-+-_ r8 c,16-+-_ r c,-+-_ r8 c,16-+-_ r c,4 | \
         c,16-+-_ r c,-+-_ r8 c,16-+-_ r c,-+-_ r8 c,16-+-_ r ees,8 des, | \
         aes,,16-+-_ r aes,,-+-_ r8 aes,,16-+-_ r aes,,-+-_ r8 aes,,16-+-_ r aes,,4 | \
         aes,,16-+-_ r aes,,-+-_ r8 aes,,16-+-_ r aes,,-+-_ r8 b,,8 a,, | \
         bes,,16-+-_ r bes,,-+-_ r8 bes,,16-+-_ r bes,,-+-_ r8 bes,,16-+-_ r bes,,4 | \
         bes,,16-+-_ r bes,,-+-_ r8 bes,,16-+-_ r bes,,-+-_ r8 bes,,16-+-_ r des,8 b,, | \
         g,,16-+-_ r g,,-+-_ r8 g,,16-+-_ r g,,-+-_ r8 g,,16-+-_ r g,,4 | \
         g,,16-+-_ r g,,-+-_ r8 g,,16-+-_ r g,,-+-_ r8 bes,,8 aes,, |",
        "c,16-+-_ c,-+-_ c,-+-_ r c,-+-_ c,-+-_ r c,-+-_ c,-+-_ c,-+-_ r c,-+-_ fis,8 f, | \
         c,16-+-_ c,-+-_ c,-+-_ r c,-+-_ c,-+-_ r c,-+-_ c,-+-_ c,-+-_ r c,-+-_ c,8 des, | \
         aes,,16-+-_ aes,,-+-_ aes,,-+-_ r aes,,-+-_ aes,,-+-_ r aes,,-+-_ \
         aes,,-+-_ aes,,-+-_ r aes,,-+-_ d,8 des, | \
         aes,,16-+-_ aes,,-+-_ aes,,-+-_ r aes,,-+-_ aes,,-+-_ r \
         aes,,-+-_ aes,,-+-_ r aes,,8 a,, | \
         bes,,16-+-_ bes,,-+-_ bes,,-+-_ r bes,,-+-_ bes,,-+-_ r bes,,-+-_ \
         bes,,-+-_ bes,,-+-_ r bes,,-+-_ e,8 ees, | \
         bes,,16-+-_ bes,,-+-_ bes,,-+-_ r bes,,-+-_ bes,,-+-_ r bes,,-+-_ \
         bes,,-+-_ bes,,-+-_ r bes,,-+-_ bes,,8 b,, | \
         g,,16-+-_ g,,-+-_ g,,-+-_ r g,,-+-_ g,,-+-_ r g,,-+-_ g,,-+-_ g,,-+-_ r g,,-+-_ des,8 c, | \
         g,,16-+-_ g,,-+-_ g,,-+-_ r g,,-+-_ g,,-+-_ r g,,-+-_ g,,-+-_ r g,,8 aes,, |",
    ],
    lead: "g'2 c'' | ees''4 d''8 c'' bes'4 c'' | ees''2 c''4 aes' | bes' c'' ees''8 f''4 | \
           f''2 d''4 bes' | c'' d'' ees''8 f'' g''4 | g''2. b''4 | d'''2 c'''4. |",
    ..FORGE
};

fn semitones(count: f32) -> f32 {
    (count / 12.0).exp2()
}

/// The lowest the bass goes, in Hz: about its lowest string. Lower notes it doubles go up an
/// octave, because headphones would play little more than their overtones.
const BASS_LOWEST: f32 = 40.0;

/// The parts, for listening to one at a time.
#[cfg(test)]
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

#[cfg(test)]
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

/// A [`Score`], read.
struct Read {
    meter: Meter,
    drone: f32,
    chords: Track,
    beat_meter: Meter,
    beat: Vec<notation::Note>,
    extra_kicks: Option<(u8, Vec<notation::Note>, u32)>,
    bass: Track,
    riffs: [Track; 2],
    lead: Track,
}

impl Read {
    /// What's wrong says which part and which bar.
    fn new(score: &Score) -> Result<Self, String> {
        let meter = Meter::read(score.meter).map_err(|it| format!("meter: {it}"))?;
        let part = |name: &str, text: &str, by: i8| {
            let mut notes = notation::part(text, &meter).map_err(|it| format!("{name}: {it}"))?;
            for pitch in notes.iter_mut().flat_map(|it| &mut it.pitches) {
                if let Pitch::Note(midi) = pitch {
                    *midi = u8::try_from(i16::from(*midi) + i16::from(by))
                        .map_err(|_| format!("{name}: transposed out of range"))?;
                    // Lower than the bass goes, it goes up an octave.
                    if name == "bass" {
                        while notation::hertz(*midi) < BASS_LOWEST {
                            *midi += 12;
                        }
                    }
                }
            }
            Ok::<_, String>(Track::new(&notes, meter.length))
        };
        let beat_meter = Meter::read(score.beat_meter).map_err(|it| format!("beat meter: {it}"))?;
        let mut beat = Vec::new();
        for (name, text) in [
            ("kick", score.kick),
            ("snare", score.snare),
            ("hats", score.hats),
        ] {
            beat.extend(notation::part(text, &beat_meter).map_err(|it| format!("{name}: {it}"))?);
        }
        let extra_kicks = match score.extra_kicks {
            Some((tier, text)) => {
                let (notes, length) =
                    notation::figure(text).map_err(|it| format!("extra kicks: {it}"))?;
                if length == 0 {
                    return Err("extra kicks: they take no time".into());
                }
                Some((tier, notes, length))
            }
            None => None,
        };
        let drone = notation::figure(score.drone)
            .map_err(|it| format!("drone: {it}"))?
            .0;
        let drone = match drone.first().map(|it| it.pitches[0]) {
            Some(Pitch::Note(midi)) => notation::hertz(midi),
            _ => return Err("drone: one note".into()),
        };
        Ok(Self {
            drone,
            chords: part("chords", score.chords, score.transpose)?,
            bass: part("bass", score.bass, score.low_transpose)?,
            riffs: [
                part("first riff", score.riffs[0], score.low_transpose)?,
                part("second riff", score.riffs[1], score.low_transpose)?,
            ],
            lead: part("lead", score.lead, score.transpose)?,
            meter,
            beat_meter,
            beat,
            extra_kicks,
        })
    }
}

/// A written part, ready to play: what to do at which tick of the meter.
struct Track {
    events: Vec<(u32, Act)>,
    /// The next one.
    next: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    /// Up to four notes, in Hz. With fewer, they're repeated.
    Play {
        pitches: [f32; 4],
        muted: bool,
    },
    Stop,
}

impl Track {
    fn new(notes: &[notation::Note], cycle: u32) -> Self {
        let mut events = Vec::new();
        for note in notes {
            let heard: Vec<f32> = (note.pitches.iter())
                .filter_map(|it| match it {
                    Pitch::Note(midi) => Some(notation::hertz(*midi)),
                    Pitch::Drum(_) => None,
                })
                .collect();
            if heard.is_empty() {
                continue;
            }
            let pitches = std::array::from_fn(|i| heard[i % heard.len()]);
            let muted = note.muted;
            events.push((note.start, Act::Play { pitches, muted }));
            events.push(((note.start + note.sounding) % cycle, Act::Stop));
        }
        // At the same moment, what ends goes before what starts.
        events.sort_by_key(|(tick, act)| (*tick, matches!(act, Act::Play { .. })));
        Self { events, next: 0 }
    }

    /// What happens at this tick, one at a time. Ticks must come in order.
    fn take(&mut self, tick: u32) -> Option<Act> {
        let (at, act) = *self.events.get(self.next)?;
        if at != tick {
            return None;
        }
        self.next += 1;
        Some(act)
    }
}

/// How much is going on, from 0 to 1, and how far away the music should sound, as if through
/// a helmet, from 0 to 1. Both follow what's wanted gradually.
#[derive(Clone, Copy, Default)]
struct Mood {
    level: f32,
    muffle: f32,
}

impl Mood {
    fn follow(&mut self, wanted: f32, muffled: f32) {
        /// Seconds to get most of the way there: fights start suddenly, but calm takes a
        /// while to believe.
        const RISE: f32 = 0.5;
        const FALL: f32 = 6.0;
        const MUFFLING: f32 = 0.4;

        let wanted = wanted.clamp(0.0, 1.0);
        let rate = if wanted > self.level { RISE } else { FALL };
        self.level += (wanted - self.level) / (rate * SR);
        self.muffle += (muffled.clamp(0.0, 1.0) - self.muffle) / (MUFFLING * SR);
    }
}

/// What the music is about, each with its own take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// Nobody around, or only from afar: the map's own take, up to its third tier.
    Calm,
    /// Forge's guitars.
    Fight,
    /// Frenzy: low on health in a fight, kill after kill, or the last minute.
    Peak,
}

impl State {
    /// Above these it goes up a state. It goes down a little lower, so it doesn't flap.
    const FIGHT: f32 = TIERS[2];
    const PEAK: f32 = 0.9;

    fn wanted(level: f32, now: Self, rules: Rules) -> Self {
        let line = |state: Self, at: f32| if now >= state { at - HYSTERESIS } else { at };
        let peak = if now == Self::Peak {
            rules.leave_peak
        } else {
            Self::PEAK
        };
        if level >= peak {
            Self::Peak
        } else if level >= line(Self::Fight, Self::FIGHT) {
            Self::Fight
        } else {
            Self::Calm
        }
    }
}

/// When the music leaves [`State::Peak`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// Below this, it goes back down.
    pub leave_peak: f32,
    /// In seconds: it never leaves sooner.
    pub stay_in_peak: f32,
    /// In seconds, from one take to the next.
    pub fade_in: f32,
    pub fade_out: f32,
    /// Whether the take that leaves goes on playing while it fades, or only rings out.
    pub plays_through: bool,
}

impl Rules {
    /// Leaves as soon as the fight is a little less than the most there is. As it was until
    /// 21 December, for comparing.
    pub const TODAY: Self = Self {
        leave_peak: State::PEAK - HYSTERESIS,
        stay_in_peak: 0.0,
        fade_in: 0.005,
        fade_out: 1.5,
        plays_through: false,
    };
    /// Stays a while, and until the fight is clearly winding down.
    pub const STICKY: Self = Self {
        leave_peak: 0.7,
        stay_in_peak: 20.0,
        ..Self::TODAY
    };
    /// The same, but the take that leaves plays on while it fades, and the next fades in. What
    /// the game uses.
    pub const CROSSFADE: Self = Self {
        fade_in: 1.0,
        fade_out: 2.0,
        plays_through: true,
        ..Self::STICKY
    };
}

/// Low on health in a fight, on top of whatever take plays: a heartbeat on its beat, two
/// high notes a semitone apart like ringing ears, and the rest quieter and as if through a
/// helmet. It comes and goes at any
/// moment, as it seldom lasts longer than a few seconds.
struct Danger {
    wanted: bool,
    /// How far in, from 0 to 1.
    level: f32,
    /// In samples, since the last heartbeat.
    since: u32,
    /// Which beat of the take had the last one.
    beat: u64,
    phases: [f32; 2],
}

impl Danger {
    /// How muffled everything else gets.
    const MUFFLE: f32 = 0.6;
    /// How much quieter.
    const DUCK: f32 = 0.5;

    fn new() -> Self {
        Self {
            wanted: false,
            level: 0.0,
            since: u32::MAX,
            beat: u64::MAX,
            phases: [0.0; 2],
        }
    }

    /// `clock` is in samples since the take started, and `beat` how long one of its beats
    /// is: the heart beats on every beat, or every other one at a fast tempo.
    fn next(&mut self, clock: u64, beat: f32) -> f32 {
        /// In seconds.
        const COMES: f32 = 0.15;
        const GOES: f32 = 1.0;
        /// Between the two thumps of a heartbeat, in seconds.
        const DUB: f32 = 0.17;

        let (to, rate) = if self.wanted {
            (1.0, COMES)
        } else {
            (0.0, GOES)
        };
        self.level += (to - self.level) / (rate * SR);
        if self.level < 1e-4 {
            self.since = u32::MAX;
            return 0.0;
        }
        let every = if beat < 0.4 * SR { 2.0 * beat } else { beat };
        let now = (clock as f64 / f64::from(every)) as u64;
        if now != self.beat {
            self.beat = now;
            self.since = 0;
        }
        let t = self.since as f32 / SR;
        self.since = self.since.saturating_add(1);
        // A thump that falls from 70 Hz to 45.
        let thump = |t: f32| {
            if t < 0.0 {
                return 0.0;
            }
            let phase = 45.0 * t + 25.0 * 0.03 * (1.0 - (-t / 0.03).exp());
            (TAU * phase).sin() * (-t / 0.09).exp()
        };
        // Driven hard, so that small speakers hear its overtones.
        let heart = (3.0 * (thump(t) + 0.7 * thump(t - DUB))).tanh();
        let mut ringing = 0.0;
        for (phase, pitch) in self.phases.iter_mut().zip([1760.0, 1864.66]) {
            *phase = (*phase + pitch / SR).fract();
            ringing += (TAU * *phase).sin();
        }
        self.level * (0.7 * heart + 0.035 * ringing)
    }
}

/// Plays the takes of the [`State`]s, and goes from one to the next on a bar line: up at the
/// next one, with a cymbal swelling into it, and down only where a phrase ends. Everything
/// is made ahead, so it never allocates once it's made.
pub struct Conductor {
    bands: Vec<Band>,
    /// Which band plays each state.
    takes: [usize; 3],
    state: State,
    rules: Rules,
    /// In samples, since it changed state.
    stayed: u32,
    playing: usize,
    /// Fades out while it rings, with how loud it still is.
    leaving: Option<(usize, f32)>,
    /// How loud the band that just came in is, to start it without a click.
    entering: f32,
    /// Where it goes at the next bar line.
    next: Option<State>,
    mood: Mood,
    /// A cymbal backwards, and how far into it.
    swell: Vec<f32>,
    swelling: Option<usize>,
    danger: Danger,
}

impl Conductor {
    /// `calm` is the map's own take. A fight is Drift's busier tiers, and the peak Frenzy:
    /// breakcore all the way, while Forge's guitars wait for more testing.
    pub fn new(calm: Style) -> Self {
        let styles = [calm, Style::Drift, Style::FrenzyInA];
        let mut bands: Vec<Band> = Vec::new();
        let mut made: Vec<Style> = Vec::new();
        let takes = styles.map(|style| {
            if let Some(i) = made.iter().position(|it| *it == style) {
                return i;
            }
            made.push(style);
            bands.push(Band::new(style));
            bands.len() - 1
        });
        let swell = Kit::new().0[Kit::CRASH].iter().rev().copied().collect();
        Self {
            bands,
            takes,
            state: State::Calm,
            rules: Rules::CROSSFADE,
            stayed: 0,
            playing: takes[0],
            leaving: None,
            entering: 1.0,
            next: None,
            mood: Mood::default(),
            swell,
            swelling: None,
            danger: Danger::new(),
        }
    }

    /// Low on health in a fight.
    pub fn in_danger(&mut self, danger: bool) {
        self.danger.wanted = danger;
    }

    #[cfg(test)]
    pub fn state(&self) -> State {
        self.state
    }

    #[cfg(test)]
    pub fn with_rules(mut self, rules: Rules) -> Self {
        self.rules = rules;
        self
    }

    /// The next sample for each ear, like [`Band::next`].
    pub fn next(&mut self, wanted: f32, muffled: f32) -> [f32; 2] {
        self.mood.follow(wanted, muffled);
        let band = &self.bands[self.playing];
        // Decided a beat ahead, so that the cymbal can swell into it.
        let beat = band.tick_length() * (WHOLE / 4) as f32;
        let left = band.left_in_bar();
        if self.next.is_none() && left <= beat {
            let wanted = State::wanted(self.mood.level, self.state, self.rules);
            let stayed = self.stayed as f32 / SR;
            let may_leave = self.state != State::Peak || stayed >= self.rules.stay_in_peak;
            if wanted > self.state || (wanted < self.state && band.ends_phrase() && may_leave) {
                self.next = Some(wanted);
                if wanted > self.state {
                    self.swelling = Some(self.swell.len().saturating_sub(left as usize));
                }
            }
        }
        if let Some(state) = self.next
            && self.bands[self.playing].at_bar_line()
        {
            self.next = None;
            self.state = state;
            self.stayed = 0;
            let take = self.takes[state as usize];
            if take != self.playing {
                if !self.rules.plays_through {
                    self.bands[self.playing].hush();
                }
                self.leaving = Some((self.playing, 1.0));
                self.playing = take;
                self.bands[take].enter(self.mood);
                self.entering = 0.0;
            }
        }

        self.stayed = self.stayed.saturating_add(1);
        let mut mood = self.mood;
        mood.muffle = mood.muffle.max(Danger::MUFFLE * self.danger.level);
        let band = &mut self.bands[self.playing];
        let heart = self
            .danger
            .next(band.clock, band.tick_length() * (WHOLE / 4) as f32);
        band.mood = mood;
        // Equal loudness all the way through, when both play.
        let curve = |it: f32| {
            if self.rules.plays_through {
                (it * PI / 2.0).sin()
            } else {
                it
            }
        };
        self.entering = (self.entering + 1.0 / (self.rules.fade_in * SR)).min(1.0);
        let entering = curve(self.entering);
        let duck = 1.0 - Danger::DUCK * self.danger.level;
        let mut out = band.step().map(|it| it * entering * duck + heart);
        if let Some((i, loudness)) = &mut self.leaving {
            let band = &mut self.bands[*i];
            band.mood = mood;
            let [left, right] = band.step();
            let gain = curve(*loudness) * duck;
            out[0] += left * gain;
            out[1] += right * gain;
            *loudness -= 1.0 / (self.rules.fade_out * SR);
            if *loudness <= 0.0 {
                band.hush();
                self.leaving = None;
            }
        }
        if let Some(at) = &mut self.swelling {
            match self.swell.get(*at) {
                Some(sample) => {
                    // A little to each side, like the crash that follows it.
                    let sample = sample * 0.12 * (1.0 - 0.35 * mood.muffle);
                    out[0] += sample;
                    out[1] += sample;
                    *at += 1;
                }
                None => self.swelling = None,
            }
        }
        out
    }
}

/// Plays one [`Style`], one sample at a time. Never allocates once it's made, so the
/// sound card's thread can call it.
pub struct Band {
    score: &'static Score,
    rng: Rng,
    /// Samples so far.
    clock: u64,
    /// The next tick to start, counted from the beginning.
    tick: u64,
    meter: Meter,
    /// The bar that's playing, in the meter.
    bar: usize,
    mood: Mood,
    tier: u8,
    /// Going quiet for another take: nothing new starts.
    hushed: bool,
    /// What the pads play, in Hz.
    chord: [f32; 4],
    /// Whether the end of this bar is a drum roll.
    roll: bool,
    chords: Track,
    bass_part: Track,
    riffs: [Track; 2],
    lead_part: Track,
    /// From which tier, when in the bar in ticks and how loud, and how long the figure is.
    extra_kicks: Option<(u8, Vec<(u32, f32)>, u32)>,
    beat: Beat,
    beat_meter: Meter,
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
    /// When each bar started, in samples.
    #[cfg(test)]
    bars_started: Vec<u64>,
}

impl Band {
    pub fn new(style: Style) -> Self {
        Self::playing(style.score())
    }

    fn playing(score: &'static Score) -> Self {
        let read = Read::new(score).unwrap_or_else(|it| panic!("the score doesn't read: {it}"));
        let tick_length = f64::from(RATE) * 60.0 / f64::from(score.tempo) / f64::from(WHOLE / 4);
        let kit = Kit::new();
        let sixteenth = f64::from(SIXTEENTH) * tick_length;
        let beat = Beat::new(
            beat_loop(
                &read.beat,
                read.beat_meter.length,
                score.swing,
                &kit,
                tick_length,
            ),
            sixteenth as f32,
        );
        let snare = (read.beat.iter())
            .filter(|it| it.accent && it.pitches.contains(&Pitch::Drum(Drum::Snare)))
            .map(|it| it.start)
            .min();
        let extra_kicks = read.extra_kicks.map(|(tier, notes, length)| {
            let hits = notes
                .iter()
                .map(|it| (it.start, if it.accent { 0.5 } else { 0.3 }));
            (tier, hits.collect(), length)
        });
        Self {
            score,
            rng: Rng(0x2545_F491),
            clock: 0,
            tick: 0,
            meter: read.meter,
            bar: 0,
            mood: Mood::default(),
            tier: 0,
            hushed: false,
            chord: [0.0; 4],
            roll: false,
            chords: read.chords,
            bass_part: read.bass,
            riffs: read.riffs,
            lead_part: read.lead,
            extra_kicks,
            beat,
            beat_meter: read.beat_meter,
            snare_at: (f64::from(snare.unwrap_or(SIXTEENTH * 4)) * tick_length) as f32,
            beat_cutoff: 500.0,
            hits: Hits::new(kit),
            bass: Bass::default(),
            guitars: [
                Guitar::new(score, 0x1234_5678),
                Guitar::new(score, 0x8765_4321),
            ],
            lead: Lead::default(),
            pads: Pads::default(),
            drone: Drone::new(read.drone),
            bells: Bells::default(),
            echo: Echo::new((3.0 * sixteenth) as usize),
            room: Room::new(),
            master: [Svf::default(); 2],
            rumble: [OnePole::default(); 2],
            mix: [1.0; 7],
            #[cfg(test)]
            bars_started: Vec::new(),
        }
    }

    /// Only this part from now on, or all of them.
    #[cfg(test)]
    pub fn solo(&mut self, part: Option<Part>) {
        for (i, gain) in self.mix.iter_mut().enumerate() {
            *gain = if part.is_none_or(|it| it as usize == i) {
                1.0
            } else {
                0.0
            };
        }
    }

    #[cfg(test)]
    pub fn tier(&self) -> u8 {
        self.tier
    }

    /// The next sample for each ear. `wanted` is how much is going on, from 0 to 1, and
    /// `muffled` how far away it should sound, as if through a helmet, from 0 to 1.
    #[cfg(test)]
    pub fn next(&mut self, wanted: f32, muffled: f32) -> [f32; 2] {
        self.mood.follow(wanted, muffled);
        self.step()
    }

    /// The next sample, in the mood it was given.
    fn step(&mut self) -> [f32; 2] {
        while self.is_due() {
            self.start_tick();
            self.tick += 1;
        }
        self.clock += 1;
        self.play()
    }

    /// Whether the next tick starts with the next sample. Both sides are whole numbers for a
    /// whole tempo, so no tick ever lands a sample early or late from rounding.
    fn is_due(&self) -> bool {
        let tempo = f64::from(self.score.tempo) * f64::from(WHOLE / 4);
        self.tick as f64 * 60.0 * f64::from(RATE) <= self.clock as f64 * tempo
    }

    /// Whether the next sample starts a bar.
    fn at_bar_line(&self) -> bool {
        let tick = (self.tick % u64::from(self.meter.length)) as u32;
        self.is_due() && self.meter.bars.iter().any(|it| it.start == tick)
    }

    /// In samples, until the next bar starts.
    fn left_in_bar(&self) -> f32 {
        let tick = (self.tick % u64::from(self.meter.length)) as u32;
        let bar = (self.meter.bars.iter().rev())
            .find(|it| it.start <= tick)
            .expect("the first bar starts at 0");
        let ticks = bar.start + bar.length - tick;
        f32::from(u16::try_from(ticks).unwrap_or(u16::MAX)) * self.tick_length()
    }

    fn tick_length(&self) -> f32 {
        SR * 60.0 / self.score.tempo / (WHOLE / 4) as f32
    }

    /// Whether the bar that's playing ends a phrase of four.
    fn ends_phrase(&self) -> bool {
        self.bar % 4 == 3
    }

    /// Lets everything ring out, and starts nothing new.
    fn hush(&mut self) {
        self.hushed = true;
        for guitar in &mut self.guitars {
            guitar.strum(Strum::Choke);
        }
        self.lead.release();
        self.bass.release();
        self.beat.play(Slice::SILENT);
    }

    /// From the top, already as busy as the mood.
    fn enter(&mut self, mood: Mood) {
        self.mood = mood;
        self.tier = TIERS.iter().filter(|it| mood.level >= **it).count() as u8;
        self.hushed = false;
        self.clock = 0;
        self.tick = 0;
        self.bar = 0;
        self.roll = false;
        self.beat_cutoff = if self.tier >= 2 { 16_000.0 } else { 500.0 };
        self.beat.play(Slice::SILENT);
        // What was ringing when it last left would come back otherwise.
        self.hits.playing.clear();
        self.echo.clear();
        self.room.clear();
    }

    fn start_tick(&mut self) {
        if self.hushed {
            return;
        }
        let tick = (self.tick % u64::from(self.meter.length)) as u32;
        if tick == 0 {
            self.bar = 0;
            for track in [&mut self.chords, &mut self.bass_part, &mut self.lead_part]
                .into_iter()
                .chain(&mut self.riffs)
            {
                track.next = 0;
            }
        } else if (self.meter.bars.get(self.bar + 1)).is_some_and(|it| it.start == tick) {
            self.bar += 1;
        }
        let into = tick - self.meter.bars[self.bar].start;
        let sixteenth = into
            .is_multiple_of(SIXTEENTH)
            .then_some((into / SIXTEENTH) as usize);
        if let Some(sixteenth) = sixteenth {
            if sixteenth == 0 {
                self.start_bar();
            }
            let slice = if self.tier >= 1 {
                self.chop(sixteenth)
            } else {
                Slice::SILENT
            };
            self.beat.play(slice);
        }
        self.extra_kicks(into);
        self.play_parts(tick);
        if let Some(sixteenth) = sixteenth {
            self.ring_bells(sixteenth);
        }
    }

    fn start_bar(&mut self) {
        let score = self.score;
        #[cfg(test)]
        self.bars_started.push(self.clock);
        let before = self.tier;
        let mut tier = before;
        while tier < 4 && self.mood.level >= TIERS[usize::from(tier)] {
            tier += 1;
        }
        while tier > 0 && self.mood.level < TIERS[usize::from(tier) - 1] - HYSTERESIS {
            tier -= 1;
        }
        self.tier = tier;
        if tier >= 3 && (tier > before || self.bar == 0) {
            self.hits.play(Kit::CRASH, 0.45);
        }
        if !GUITARS || tier < score.guitar_from {
            for guitar in &mut self.guitars {
                guitar.strum(Strum::Choke);
            }
        }
        if tier < score.lead_from {
            self.lead.release();
        }
        if tier < 2 {
            self.bass.release();
        }
        self.roll = self.bar % 4 == 3 && self.rng.unit() < score.chop[usize::from(tier)] * 1.5;
    }

    fn extra_kicks(&mut self, into: u32) {
        let Some((from, kicks, length)) = &self.extra_kicks else {
            return;
        };
        if self.tier < *from {
            return;
        }
        let kick = if self.score.gabber {
            Kit::GABBER
        } else {
            Kit::KICK
        };
        for (at, gain) in kicks {
            if *at == into % length {
                self.hits.play(kick, *gain);
            }
        }
    }

    /// Whatever the written parts do now.
    fn play_parts(&mut self, tick: u32) {
        let score = self.score;
        let tier = self.tier;
        while let Some(act) = self.chords.take(tick) {
            if let Act::Play { pitches, .. } = act {
                self.chord = pitches;
                self.pads.target = pitches;
            }
        }
        let guitars_play = GUITARS && tier >= score.guitar_from;
        let active = usize::from(tier.saturating_sub(score.guitar_from)).min(1);
        let doubled = guitars_play && score.bass_doubles_guitar;
        for (i, riff) in self.riffs.iter_mut().enumerate() {
            while let Some(act) = riff.take(tick) {
                if !guitars_play || i != active {
                    continue;
                }
                for guitar in &mut self.guitars {
                    guitar.strum(match act {
                        Act::Play { pitches, muted } => Strum::Chord(pitches[0], muted),
                        Act::Stop => Strum::Choke,
                    });
                }
                if doubled {
                    match act {
                        Act::Play { pitches, .. } => {
                            let pitch = pitches[0] / 2.0;
                            let pitch = if pitch < BASS_LOWEST {
                                pitch * 2.0
                            } else {
                                pitch
                            };
                            self.bass.play(pitch);
                        }
                        Act::Stop => self.bass.release(),
                    }
                }
            }
        }
        while let Some(act) = self.bass_part.take(tick) {
            if tier < 2 || doubled {
                continue;
            }
            match act {
                Act::Play { pitches, .. } => self.bass.play(pitches[0]),
                Act::Stop => self.bass.release(),
            }
        }
        while let Some(act) = self.lead_part.take(tick) {
            if tier < score.lead_from {
                continue;
            }
            match act {
                Act::Play { pitches, .. } => self.lead.play(pitches[0]),
                Act::Stop => self.lead.release(),
            }
        }
    }

    /// Now and then a bell, from the chord, while it's quiet.
    fn ring_bells(&mut self, sixteenth: usize) {
        let chance = [0.14, 0.07, 0.05, 0.0, 0.0][usize::from(self.tier)];
        if sixteenth.is_multiple_of(2) && self.rng.unit() < chance {
            let note = self.chord[self.rng.below(4)];
            let octaves = if self.rng.unit() < 0.5 { 2.0 } else { 4.0 };
            let pan = self.rng.unit();
            self.bells.ring(note * octaves, pan);
        }
    }

    /// Which piece of the beat to play for this sixteenth of the bar. Usually the one that
    /// belongs there, but the more that goes on, the more often another, backwards, faster,
    /// or the same again and again.
    fn chop(&mut self, sixteenth: usize) -> Slice {
        let length = self.beat.step_length;
        let steps = (self.beat_meter.length / SIXTEENTH) as usize;
        let loop_bar = &self.beat_meter.bars[self.bar % self.beat_meter.bars.len()];
        let step = ((loop_bar.start / SIXTEENTH) as usize + sixteenth) % steps;
        let home = Slice::plain(step as f32 * length);
        let amount = self.score.chop[usize::from(self.tier)];
        if amount <= 0.0 {
            return home;
        }
        // A roll over the last four sixteenths of the bar, faster and faster.
        let in_bar = (self.meter.bars[self.bar].length / SIXTEENTH) as usize;
        if self.roll && sixteenth + 4 >= in_bar {
            let faster = (sixteenth + 4 - in_bar) as f32;
            return Slice {
                start: self.snare_at,
                every: length / if faster < 2.0 { 2.0 } else { 4.0 },
                speed: 1.0 + 0.08 * faster,
                gain: 0.75 + 0.08 * faster,
                ..home
            };
        }
        let random = |rng: &mut Rng| rng.below(steps) as f32 * length;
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
        let pads_level = if self.hushed { 0.0 } else { score.pads[tier] };
        let chords = self.pads.next(pads_level).map(|it| it * 0.05 * pads);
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
        let strings = [left, right].map(|it| it.next(score.drive) * 0.21 * guitars);
        add(strings);
        let tune = self.lead.next(score.lead_sound) * 0.12 * lead;
        add([tune; 2]);
        let ringing = self.bells.next().map(|it| it * 0.06 * bells);
        add(ringing);
        add(self.echo.next(tune * 0.5 + (ringing[0] + ringing[1]) * 0.4));

        let room = (space[0] + space[1]) * 0.3
            + (chords[0] + chords[1]) * 0.8
            + drums * 0.15
            + (strings[0] + strings[1]) * score.guitar_room
            + tune * 0.6
            + (ringing[0] + ringing[1]) * 1.2;
        add(self.room.next(room));

        // As if through a helmet.
        let muffle = self.mood.muffle;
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

/// The drums that get cut up, made once. What rings past the end comes back at the start,
/// so it repeats without a seam.
fn beat_loop(
    notes: &[notation::Note],
    ticks: u32,
    swing: f32,
    kit: &Kit,
    tick_length: f64,
) -> Vec<f32> {
    let length = (f64::from(ticks) * tick_length) as usize;
    let mut out = vec![0.0; length];
    for note in notes {
        let offbeat = note.start % (2 * SIXTEENTH) == SIXTEENTH;
        let late = if offbeat {
            f64::from(swing * SIXTEENTH as f32)
        } else {
            0.0
        };
        let start = ((f64::from(note.start) + late) * tick_length) as usize;
        for pitch in &note.pitches {
            let Pitch::Drum(drum) = pitch else {
                continue;
            };
            let (sound, gain) = match drum {
                Drum::Kick => (Kit::KICK, if note.accent { 0.75 } else { 0.55 }),
                Drum::Snare if note.ghost => (Kit::SNARE, 0.3),
                Drum::Snare => (Kit::SNARE, if note.accent { 1.0 } else { 0.75 }),
                Drum::Hat => (Kit::HAT, 0.5),
                Drum::OpenHat => (Kit::OPEN_HAT, 0.45),
                Drum::Ride => (Kit::RIDE, 0.4),
                Drum::Crash => (Kit::CRASH, 0.45),
            };
            for (i, it) in kit.0[sound].iter().enumerate() {
                out[(start + i) % length] += it * gain;
            }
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
    loudness: f32,
    /// Opens the filter at the start of a note.
    pluck: f32,
}

impl Bass {
    fn play(&mut self, pitch: f32) {
        self.pitch = pitch;
        self.gate = true;
        self.pluck = 1.0;
    }

    fn release(&mut self) {
        self.gate = false;
    }

    fn next(&mut self) -> f32 {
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

#[derive(Clone, Copy)]
enum Strum {
    /// The root's pitch, and whether it's muted.
    Chord(f32, bool),
    Choke,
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
    /// How many of the filters are used.
    stages: usize,
    up: [Biquad; 4],
    down: [Biquad; 4],
}

impl Oversampled {
    /// With `sharp`, eighth-order filters just under what's heard; without, fourth-order
    /// ones lower down, enough where the speaker cabinet cuts what's above 5 kHz anyway.
    fn new(times: usize, sharp: bool) -> Self {
        let rate = f64::from(SR) * times as f64;
        let (cutoff, qs, stages) = if sharp {
            (19_000.0, [0.5098, 0.6013, 0.9000, 2.5629], 4)
        } else {
            (16_000.0, [0.5412, 1.3066, 0.0, 0.0], 2)
        };
        let filters = qs.map(|q| {
            if q > 0.0 {
                Biquad::low(cutoff, q, rate)
            } else {
                Biquad::default()
            }
        });
        Self {
            times,
            stages,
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
            for f in &mut self.up[..self.stages] {
                s = f.run(s);
            }
            let mut s = curve(s);
            for f in &mut self.down[..self.stages] {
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
            excite: Vec::with_capacity(4096),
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
        // Into room made once: nothing is allocated while the music plays.
        let length = (self.period as usize).min(self.excite.capacity());
        let mut smooth = 0.0;
        self.excite.clear();
        for _ in 0..length {
            smooth += (rng.noise() - smooth) * pick.edge;
            self.excite.push(smooth);
        }
        // Plucked a little way along the string, some overtones are missing.
        let at = ((pick.along * self.period) as usize).max(1);
        for i in (at..length).rev() {
            self.excite[i] -= self.excite[i - at];
        }
        let mean = self.excite.iter().sum::<f32>() / length.max(1) as f32;
        for it in &mut self.excite {
            *it = (*it - mean) * pick.force;
        }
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

/// How many times faster than the sound the guitars' distortion runs, so that the overtones
/// it makes above hearing are filtered away instead of folding back down as wrong notes.
const OVERSAMPLE: usize = 2;

/// How much of the guitars is heard as if through a helmet: the darker sound they had
/// before the cabinet, under it.
const MUFFLED: f32 = 0.0;

/// The guitars' old speaker, two soft low-passes and a body, kept for its muffled sound.
#[derive(Default)]
struct Helmet {
    cab: [Svf; 2],
    body: OnePole,
    dc: OnePole,
}

impl Helmet {
    fn run(&mut self, x: f32) -> f32 {
        let cab = self.cab[0].low(x, 2600.0, 0.9);
        let cab = self.cab[1].low(cab, 1800.0, 0.6);
        let body = self.body.low(x, 300.0);
        self.dc.high(cab + body * 1.5, 70.0)
    }
}

/// How loud the strings are into the amp: as loud as the strings before them were.
const PICKUP: f32 = 0.79;

/// A high-gain amp: two stages, the first lopsided like a valve, with the bass taken out
/// before each clips and the treble between them, then mixed the way metal guitars are.
struct Amp {
    pre: [Biquad; 2],
    first: Oversampled,
    dc: [OnePole; 2],
    between: Biquad,
    treble: OnePole,
    second: Oversampled,
    stoppers: OnePole,
    bus: [Biquad; 4],
}

impl Amp {
    fn new(times: usize, sharp: bool) -> Self {
        let rate = f64::from(SR);
        Self {
            // Bass out before it clips, so the low notes stay tight.
            pre: [
                Biquad::high(60.0, 0.7, rate),
                Biquad::low_shelf(170.0, -4.0, rate),
            ],
            first: Oversampled::new(times, sharp),
            dc: [OnePole::default(); 2],
            between: Biquad::low_shelf(170.0, -4.0, rate),
            // A valve stage's top falls from about 1.6 kHz.
            treble: OnePole::default(),
            second: Oversampled::new(times, sharp),
            stoppers: OnePole::default(),
            // As modern metal is mixed: less mud, less honk, no fizz.
            bus: [
                Biquad::high(85.0, 0.7, rate),
                Biquad::peak(260.0, 0.8, -3.0, rate),
                Biquad::peak(1300.0, 0.8, -3.0, rate),
                Biquad::low(7500.0, 0.7, rate),
            ],
        }
    }

    /// The gain is shared between the stages, so a gentler take distorts less in both.
    fn run(&mut self, x: f32, drive: f32) -> f32 {
        let x = self.pre.iter_mut().fold(x, |x, f| f.run(x));
        let first = drive * 0.4;
        let x = self
            .first
            .run(x, |x| (x * first + 0.3).tanh() - 0.3_f32.tanh());
        let x = self.dc[0].high(x, 20.0);
        let x = self.treble.low(self.between.run(x), 1600.0);
        let second = drive * 0.3;
        let x = self.second.run(x, |x| (x * second).tanh());
        let x = self.stoppers.low(self.dc[1].high(x, 20.0), 6000.0);
        self.bus.iter_mut().fold(x, |x, f| f.run(x))
    }
}

/// One guitarist's take on the part: three strings, picked a little differently each time,
/// through an amp and a speaker cabinet.
struct Take {
    strings: [Eks; 3],
    /// For each string: samples to wait, the root's pitch (0 to choke) and whether it's
    /// muted.
    waiting: [Option<(u32, f32, bool)>; 3],
    downstroke: bool,
    /// Each player's guitar is tuned a few cents off the others'.
    detune: f32,
    amp: Amp,
    cab: Cab,
    helmet: Helmet,
    /// How much of the sound goes through the helmet instead of the cabinet, from 0 to 1.
    muffled: f32,
    /// How loud the strings have been just now.
    follow: f32,
    /// How far the gate is open, from 0 to 1.
    open: f32,
    rng: Rng,
}

impl Take {
    fn new(seed: u32) -> Self {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9) | 1);
        Self {
            strings: std::array::from_fn(|_| Eks::new()),
            waiting: [None; 3],
            downstroke: true,
            detune: semitones((rng.unit() - 0.5) * 0.08),
            amp: Amp::new(OVERSAMPLE, false),
            cab: Cab::new(),
            helmet: Helmet::default(),
            muffled: MUFFLED,
            follow: 0.0,
            open: 1.0,
            rng,
        }
    }

    fn strum(&mut self, strum: Strum) {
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

    /// What the strings give the pickups.
    fn strings(&mut self, muted_keep: f32) -> f32 {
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
                // Choked: the hand comes down on the strings.
                string.damp(0.6, 0.0);
                continue;
            }
            let rng = &mut self.rng;
            let pitch = pitch * self.detune * semitones([0.0, 7.0, 12.0][i]);
            // An upstroke is a little lighter.
            let stroke = if self.downstroke { 1.0 } else { 0.85 };
            let pick = Pick {
                edge: if muted { 0.35 } else { 0.6 } * (0.9 + 0.2 * rng.unit()),
                along: 0.1 + 0.1 * rng.unit(),
                force: stroke * (0.85 + 0.15 * rng.unit()),
            };
            // A palm-muted string loses its top first.
            let (keep, bright) = if muted {
                (muted_keep, 0.0)
            } else {
                (0.997, 0.6)
            };
            string.pluck(pitch, keep, bright, pick, rng);
        }
        self.strings.iter_mut().map(Eks::next).sum::<f32>() * PICKUP
    }

    fn next(&mut self, drive: f32, muted_keep: f32, gate: f32) -> f32 {
        let raw = self.strings(muted_keep);
        let driven = self.amp.run(raw, drive);
        let out =
            self.cab.run(driven) * (1.0 - self.muffled) + self.helmet.run(driven) * self.muffled;
        if gate <= 0.0 {
            return out;
        }
        // Longer than one time round the lowest string, so it doesn't flutter.
        const LET_GO: f32 = 1.0 - 1.0 / (0.03 * SR);
        self.follow = raw.abs().max(self.follow * LET_GO);
        let wanted = (self.follow / gate).min(1.0);
        self.open += (wanted - self.open) * 0.01;
        out * self.open * self.open
    }
}

/// One side of the band's guitars: two takes of the same part, the second further back
/// and quieter, as records double-track them.
struct Guitar {
    takes: [Take; 2],
    muted_keep: f32,
    gate: f32,
    /// Samples it's been silent for: after a while it stops working until it's played.
    quiet: u32,
}

impl Guitar {
    fn new(score: &Score, seed: u32) -> Self {
        Self {
            takes: [Take::new(seed), Take::new(seed.wrapping_add(0x51ED))],
            muted_keep: score.muted_keep,
            gate: score.gate,
            quiet: 0,
        }
    }

    fn strum(&mut self, strum: Strum) {
        if matches!(strum, Strum::Chord(..)) {
            self.quiet = 0;
        }
        for take in &mut self.takes {
            take.strum(strum);
        }
    }

    fn next(&mut self, drive: f32) -> f32 {
        const ASLEEP: u32 = RATE / 2;
        if self.quiet >= ASLEEP {
            return 0.0;
        }
        let [front, back] = &mut self.takes;
        let out = front.next(drive, self.muted_keep, self.gate)
            + back.next(drive, self.muted_keep, self.gate) * 0.6;
        self.quiet = if out.abs() < 1e-5 { self.quiet + 1 } else { 0 };
        out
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
    fn clear(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.dull = OnePole::default();
    }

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
    fn clear(&mut self) {
        let combs = self.combs.iter_mut().flatten().map(|it| &mut it.line);
        let passes = self.passes.iter_mut().flatten().map(|it| &mut it.line);
        for line in combs.chain(passes) {
            line.fill(0.0);
        }
        for comb in self.combs.iter_mut().flatten() {
            comb.dull = 0.0;
        }
    }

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
mod lab;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_score_reads() {
        for style in Style::ALL {
            let score = style.score();
            let read = Read::new(score).unwrap_or_else(|it| panic!("{style:?}, {it}"));
            // Pads play four notes at a time.
            for (_, act) in &read.chords.events {
                if let Act::Play { pitches, .. } = act {
                    assert!(pitches.iter().all(|it| *it > 0.0), "{style:?}");
                }
            }
            for (_, act) in &read.bass.events {
                if let Act::Play { pitches, .. } = act {
                    assert!(pitches[0] >= BASS_LOWEST, "{style:?}: {} Hz", pitches[0]);
                }
            }
        }
    }

    #[test]
    fn bars_start_where_the_meter_says_even_when_it_changes() {
        let rests = "r1 | r8*7 |";
        let score: &'static Score = Box::leak(Box::new(Score {
            meter: "\\time 4/4 s1 \\time 7/8 s8*7",
            chords: rests,
            bass: rests,
            riffs: [rests; 2],
            lead: rests,
            ..FORGE
        }));
        let mut band = Band::playing(score);
        let seconds = 8;
        for _ in 0..RATE * seconds {
            band.next(0.0, 0.0);
        }
        // 4/4, 7/8, 4/4, 7/8...
        let quarter = 60.0 / f64::from(score.tempo) * f64::from(RATE);
        let mut expected = Vec::new();
        let mut at = 0.0;
        for bar in 0.. {
            if at >= f64::from(RATE * seconds) {
                break;
            }
            expected.push(at.ceil() as u64);
            at += quarter * if bar % 2 == 0 { 4.0 } else { 3.5 };
        }
        assert_eq!(band.bars_started.len(), expected.len());
        for (heard, wanted) in band.bars_started.iter().zip(&expected) {
            assert!(heard.abs_diff(*wanted) <= 1, "{heard} {wanted}");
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

    #[test]
    fn a_fight_builds_up_and_the_worst_of_it_brings_in_frenzy() {
        let mut conductor = Conductor::new(Style::Drift);
        let mut heard = Vec::new();
        let mut hear = |conductor: &mut Conductor, wanted: f32, seconds: f32| {
            for _ in 0..(seconds * SR) as usize {
                heard.push(conductor.next(wanted, 0.0));
            }
            conductor.state()
        };
        assert_eq!(hear(&mut conductor, 0.4, 6.0), State::Calm);
        assert_eq!(hear(&mut conductor, 0.7, 6.0), State::Fight);
        assert_eq!(hear(&mut conductor, 1.0, 6.0), State::Peak);
        // It falls slowly, and only where a phrase ends.
        assert_eq!(hear(&mut conductor, 0.0, 2.0), State::Peak);
        assert_eq!(hear(&mut conductor, 0.0, 40.0), State::Calm);
        // While two takes cross, the music can just touch 1. The mix rounds it off.
        assert!(
            heard
                .iter()
                .flatten()
                .all(|it| it.is_finite() && it.abs() < 1.05)
        );
    }

    /// Two takes that are the same band don't play twice.
    #[test]
    fn a_map_that_fights_anyway_has_one_band_less() {
        assert_eq!(Conductor::new(Style::ForgeInA).bands.len(), 3);
        assert_eq!(Conductor::new(Style::Drift).bands.len(), 2);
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
        const GAME: [(f32, f32, f32, &str); 10] = [
            (10.0, 0.2, 0.0, "in the menu"),
            (8.0, 0.4, 0.0, "someone in sight"),
            (14.0, 0.65, 0.0, "a fight"),
            (10.0, 0.82, 0.0, "a hard fight"),
            (12.0, 0.95, 0.0, "low on health"),
            (5.0, 0.6, 1.0, "you're dead"),
            (8.0, 0.7, 0.0, "back in the fight"),
            (10.0, 0.95, 0.0, "the last minute"),
            (14.0, 0.15, 0.0, "results"),
            (8.0, 0.0, 0.0, "nobody around"),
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
        // The game's: the takes one after another as the fight changes.
        let started = std::time::Instant::now();
        let mut conductor = Conductor::new(Style::Drift);
        let mut samples = Vec::new();
        list += "\nmusic-game.wav\n";
        let mut state = None;
        for (seconds, wanted, muffled, what) in GAME {
            list += &format!("{:5.1} s  {what}\n", samples.len() as f32 / SR);
            for _ in 0..(seconds * SR) as usize {
                samples.push(conductor.next(wanted, muffled));
                if state != Some(conductor.state()) {
                    state = Some(conductor.state());
                    let at = samples.len() as f32 / SR;
                    list += &format!("{at:5.1} s    {:?}\n", conductor.state());
                }
            }
        }
        println!(
            "Game: {:.0} s in {:.1} s",
            samples.len() as f32 / SR,
            started.elapsed().as_secs_f32()
        );
        let flat: Vec<f32> = samples.iter().flatten().copied().collect();
        std::fs::write(
            folder.join("music-game.wav"),
            crate::synth::wave_file(&flat, 2),
        )
        .unwrap();
        std::fs::write(folder.join("music.txt"), &list).unwrap();
        println!("{list}");
    }
}
