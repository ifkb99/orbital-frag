//! Music written as text, like LilyPond writes it, so a riff reads the way it's played: a
//! note's name, then how long it lasts and how it's played.
//!
//! ```text
//! \time 4/4 c,16-+-_ r ees,8. f,16~ f,4 <c g c'>2 |
//! ```
//!
//! What's understood, a part of LilyPond with a few small differences:
//!
//! - Pitches are absolute: `c` is the C below middle C, `c'` middle C, `c,` the octave below.
//!   `is` raises a semitone and `es` lowers one: `fis`, `ees`, `aes`, `bes`.
//! - Lengths: `1` `2` `4` `8` `16` `32` `64`, then dots. Without one, a note is as long as the
//!   one before it. `*3` or `*3/2` stretches one, as in `s1*8`.
//! - `r` is a rest, `s` an invisible one (for the meter), `<c e g>` a chord and `q` the last
//!   chord again. `~` ties a note to the next one, which must have the same pitches.
//! - How it's played, which changes how long it really sounds: `-!` staccatissimo (a
//!   quarter of its length), `-.` staccato (half), `-_` portato (three quarters), `--` tenuto
//!   (all of it, as is anything unmarked). `->` is an accent.
//! - `-+` is a palm mute. In LilyPond it means "stopped", the nearest thing it has.
//! - Drums are `bd` (kick), `sn` (snare), `hh` (closed hi-hat), `hho` (open hi-hat), `cymr`
//!   (ride) and `cymc` (crash). `\parenthesize` before one makes it a ghost note.
//! - `|` checks that a bar ends there. `\repeat unfold 4 { … }` and `\tuplet 3/2 { … }` work
//!   as in LilyPond. `\time 7/8` changes the meter, only in the meter itself, which every
//!   part of a piece is checked against.

/// Ticks in a whole note: enough for 64ths and for triplets of 32nds.
pub const WHOLE: u32 = 384;
pub const SIXTEENTH: u32 = WHOLE / 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drum {
    Kick,
    Snare,
    Hat,
    OpenHat,
    Ride,
    Crash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pitch {
    /// The MIDI number: 60 is middle C.
    Note(u8),
    Drum(Drum),
}

/// In Hz.
pub fn hertz(midi: u8) -> f32 {
    440.0 * ((f32::from(midi) - 69.0) / 12.0).exp2()
}

/// A note, a chord or a drum hit.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// In ticks from the start.
    pub start: u32,
    /// As written, with what's tied to it.
    pub length: u32,
    /// How long it really sounds, once its articulation is taken into account.
    pub sounding: u32,
    pub pitches: Vec<Pitch>,
    pub accent: bool,
    pub muted: bool,
    pub ghost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub start: u32,
    pub length: u32,
    /// The time signature, as in 7/8.
    pub time: (u32, u32),
}

/// Bar by bar, the time signatures of a piece.
#[derive(Debug, Clone, PartialEq)]
pub struct Meter {
    pub bars: Vec<Bar>,
    /// Of all the bars together.
    pub length: u32,
}

impl Meter {
    /// From LilyPond's way of writing one: `\time 4/4 s1*7 \time 7/8 s8*7`.
    pub fn read(text: &str) -> Result<Self, String> {
        let written = read(text, None, true)?;
        let mut bars = Vec::new();
        let changes = &written.times;
        if changes.first().is_none_or(|it| it.0 != 0) {
            return Err("a meter starts with \\time".into());
        }
        for (i, &(from, time)) in changes.iter().enumerate() {
            let until = changes.get(i + 1).map_or(written.length, |it| it.0);
            let length = time.0 * WHOLE / time.1;
            if length == 0 || (until - from) % length != 0 {
                return Err(format!("{}/{} doesn't fill whole bars", time.0, time.1));
            }
            for start in (from..until).step_by(length as usize) {
                bars.push(Bar {
                    start,
                    length,
                    time,
                });
            }
        }
        if bars.is_empty() {
            return Err("a meter needs at least one bar".into());
        }
        Ok(Self {
            bars,
            length: written.length,
        })
    }

    /// Which bar this tick is in.
    pub fn bar_at(&self, tick: u32) -> usize {
        self.bars.partition_point(|it| it.start <= tick) - 1
    }
}

/// Reads a part, checking its bars against the meter, which it must fill exactly.
pub fn part(text: &str, meter: &Meter) -> Result<Vec<Note>, String> {
    let written = read(text, Some(meter), false)?;
    if written.length != meter.length {
        let bar = meter.bar_at(written.length.min(meter.length - 1)) + 1;
        return Err(format!(
            "it's {} ticks long but the meter is {}, see bar {bar}",
            written.length, meter.length
        ));
    }
    Ok(written.notes)
}

/// Reads a short figure that isn't checked against any meter, and how long it is.
pub fn figure(text: &str) -> Result<(Vec<Note>, u32), String> {
    let written = read(text, None, false)?;
    Ok((written.notes, written.length))
}

struct Written {
    notes: Vec<Note>,
    length: u32,
    times: Vec<(u32, (u32, u32))>,
}

fn read(text: &str, meter: Option<&Meter>, is_meter: bool) -> Result<Written, String> {
    let tokens = tokens(text);
    let mut reader = Reader {
        meter,
        is_meter,
        at: 0,
        length: WHOLE / 4,
        scale: (1, 1),
        chord: None,
        tied: None,
        ghost: false,
        bars_done: 0,
        notes: Vec::new(),
        times: Vec::new(),
    };
    let mut rest = tokens.as_slice();
    reader.group(&mut rest, false)?;
    if let Some(open) = reader.tied {
        let note = &reader.notes[open];
        return Err(format!("the tie at tick {} goes nowhere", note.start));
    }
    Ok(Written {
        length: reader.at,
        notes: reader.notes,
        times: reader.times,
    })
}

/// Splits into words, but keeps a chord in angle brackets together, and braces and bar
/// lines apart.
fn tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut in_chord = false;
    for c in text.chars() {
        match c {
            '<' if word.is_empty() => {
                in_chord = true;
                word.push(c);
            }
            '>' if in_chord => {
                in_chord = false;
                word.push(c);
            }
            c if c.is_whitespace() && in_chord => word.push(' '),
            c if c.is_whitespace() || matches!(c, '{' | '}' | '|') => {
                if !word.is_empty() {
                    tokens.push(std::mem::take(&mut word));
                }
                if !c.is_whitespace() {
                    tokens.push(c.to_string());
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        tokens.push(word);
    }
    tokens
}

struct Reader<'a> {
    meter: Option<&'a Meter>,
    is_meter: bool,
    /// In ticks.
    at: u32,
    /// Of the next note without one, before any tuplet.
    length: u32,
    /// Tuplets: times this, divided by that.
    scale: (u32, u32),
    chord: Option<Vec<Pitch>>,
    /// The note that the next one continues.
    tied: Option<usize>,
    ghost: bool,
    /// Bars that a bar line has closed.
    bars_done: usize,
    notes: Vec<Note>,
    times: Vec<(u32, (u32, u32))>,
}

impl Reader<'_> {
    fn group(&mut self, tokens: &mut &[String], braced: bool) -> Result<(), String> {
        while let Some((token, rest)) = tokens.split_first() {
            *tokens = rest;
            match token.as_str() {
                "}" if braced => return Ok(()),
                "}" => return Err("a } without its {".into()),
                "{" => self.group(tokens, true)?,
                "|" => self.bar_check()?,
                "\\time" => {
                    let time = fraction(&next(tokens, "\\time")?)?;
                    if !self.is_meter {
                        return Err("time signatures belong in the meter".into());
                    }
                    self.times.push((self.at, time));
                }
                "\\repeat" => {
                    let kind = next(tokens, "\\repeat")?;
                    if kind != "unfold" {
                        return Err(format!("only \\repeat unfold, not {kind}"));
                    }
                    let count: usize = (next(tokens, "\\repeat unfold")?.parse())
                        .map_err(|_| "\\repeat unfold needs a count")?;
                    let body = braced_tokens(tokens)?;
                    for _ in 0..count {
                        let mut inner = body;
                        self.group(&mut inner, false)?;
                    }
                }
                "\\tuplet" => {
                    let (times, into) = fraction(&next(tokens, "\\tuplet")?)?;
                    let body = braced_tokens(tokens)?;
                    let before = self.scale;
                    self.scale = (before.0 * into, before.1 * times);
                    let mut inner = body;
                    self.group(&mut inner, false)?;
                    self.scale = before;
                }
                "\\parenthesize" => self.ghost = true,
                word => self.note(word)?,
            }
        }
        if braced {
            return Err("a { without its }".into());
        }
        Ok(())
    }

    fn bar_check(&mut self) -> Result<(), String> {
        let Some(meter) = self.meter else {
            return Ok(());
        };
        let at = self.at;
        if let Some(ended) = meter
            .bars
            .iter()
            .position(|bar| bar.start + bar.length == at)
        {
            self.bars_done = ended + 1;
            return Ok(());
        }
        let Some(bar) = meter.bars.get(self.bars_done) else {
            return Err(format!("{at} ticks in, past the last bar"));
        };
        let off = i64::from(at) - i64::from(bar.start + bar.length);
        let how = if off > 0 { "long" } else { "short" };
        let sixteenths = off.unsigned_abs() as f32 / SIXTEENTH as f32;
        Err(format!(
            "bar {} is {sixteenths} sixteenths too {how} for {}/{}",
            self.bars_done + 1,
            bar.time.0,
            bar.time.1
        ))
    }

    fn note(&mut self, word: &str) -> Result<(), String> {
        let fail = |why: &str| format!("{word}: {why}");
        // What's sounded.
        let (pitches, rest) = if let Some(inside) = word.strip_prefix('<') {
            let end = inside
                .find('>')
                .ok_or_else(|| fail("a chord without its >"))?;
            let mut pitches = Vec::new();
            for name in inside[..end].split_whitespace() {
                let (pitch, left) = pitch(name).ok_or_else(|| fail("not a pitch"))?;
                if !left.is_empty() {
                    return Err(fail("a note in a chord has no length of its own"));
                }
                pitches.push(pitch);
            }
            self.chord = Some(pitches.clone());
            (Some(pitches), &inside[end + 1..])
        } else if let Some(rest) = word.strip_prefix('q') {
            let chord = self
                .chord
                .clone()
                .ok_or_else(|| fail("q without a chord before it"))?;
            (Some(chord), rest)
        } else if let Some((pitch, rest)) = pitch(word) {
            (Some(vec![pitch]), rest)
        } else if let Some(rest) = word.strip_prefix('r').or_else(|| word.strip_prefix('s')) {
            (None, rest)
        } else {
            return Err(fail("not a note"));
        };
        if self.is_meter && pitches.is_some() {
            return Err(fail("a meter has only skips"));
        }

        // How long.
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (number, mut rest) = rest.split_at(digits);
        if !number.is_empty() {
            let value = rest_number(number);
            if !matches!(value, 1 | 2 | 4 | 8 | 16 | 32 | 64) {
                return Err(fail("lengths are 1, 2, 4, 8, 16, 32 or 64"));
            }
            let mut length = WHOLE / value;
            let mut added = length;
            while let Some(after) = rest.strip_prefix('.') {
                added /= 2;
                length += added;
                rest = after;
            }
            self.length = length;
        }
        let mut length = self.length;
        if let Some(after) = rest.strip_prefix('*') {
            let end = after
                .find(|c: char| !c.is_ascii_digit() && c != '/')
                .unwrap_or(after.len());
            let (times, into) = match after[..end].split_once('/') {
                Some((times, into)) => (rest_number(times), rest_number(into)),
                None => (rest_number(&after[..end]), 1),
            };
            if times == 0 || into == 0 {
                return Err(fail("a stretch needs whole numbers"));
            }
            length = length * times / into;
            rest = &after[end..];
        }
        let (times, into) = self.scale;
        if !(length * times).is_multiple_of(into) {
            return Err(fail("too short for this tuplet"));
        }
        let length = length * times / into;

        // How it's played.
        let (mut factor, mut accent, mut muted, mut tie) = ((1, 1), false, false, false);
        while !rest.is_empty() {
            let mark = rest.get(..2).unwrap_or(rest);
            match mark {
                "-!" => factor = (1, 4),
                "-." => factor = (1, 2),
                "-_" => factor = (3, 4),
                "--" => factor = (1, 1),
                "->" => accent = true,
                "-+" => muted = true,
                _ if rest.starts_with('~') => {
                    tie = true;
                    rest = &rest[1..];
                    continue;
                }
                _ => return Err(fail("unknown mark")),
            }
            rest = &rest[2..];
        }

        let start = self.at;
        self.at += length;
        let ghost = std::mem::take(&mut self.ghost);
        let Some(pitches) = pitches else {
            if self.tied.take().is_some() {
                return Err(fail("a tie into a rest"));
            }
            return Ok(());
        };
        if let Some(open) = self.tied.take() {
            let note = &mut self.notes[open];
            if note.pitches != pitches {
                return Err(fail("a tie joins the same pitches"));
            }
            note.length += length;
            // It sounds for all of what came before, and its part of the rest.
            note.sounding = note.length - length + length * factor.0 / factor.1;
            if tie {
                self.tied = Some(open);
            }
            return Ok(());
        }
        self.notes.push(Note {
            start,
            length,
            sounding: length * factor.0 / factor.1,
            pitches,
            accent,
            muted,
            ghost,
        });
        if tie {
            self.tied = Some(self.notes.len() - 1);
        }
        Ok(())
    }
}

fn rest_number(text: &str) -> u32 {
    text.parse().unwrap_or(0)
}

fn next(tokens: &mut &[String], after: &str) -> Result<String, String> {
    let (token, rest) = tokens
        .split_first()
        .ok_or_else(|| format!("{after} needs more after it"))?;
    *tokens = rest;
    Ok(token.clone())
}

/// What's between the next `{` and its `}`.
fn braced_tokens<'a>(tokens: &mut &'a [String]) -> Result<&'a [String], String> {
    let all: &'a [String] = tokens;
    if all.first().map(String::as_str) != Some("{") {
        return Err("expected {".into());
    }
    let mut depth = 0;
    for (i, token) in all.iter().enumerate() {
        match token.as_str() {
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    *tokens = &all[i + 1..];
                    return Ok(&all[1..i]);
                }
            }
            _ => {}
        }
    }
    Err("a { without its }".into())
}

fn fraction(text: &str) -> Result<(u32, u32), String> {
    let (top, bottom) = text
        .split_once('/')
        .ok_or_else(|| format!("{text}: not like 7/8"))?;
    match (top.parse(), bottom.parse()) {
        (Ok(top), Ok(bottom)) if top > 0 && bottom > 0 => Ok((top, bottom)),
        _ => Err(format!("{text}: not like 7/8")),
    }
}

/// A pitch at the start of `word`, and what's after it.
fn pitch(word: &str) -> Option<(Pitch, &str)> {
    // Longest first, so that `hho` isn't read as `hh`.
    const DRUMS: [(&str, Drum); 6] = [
        ("cymr", Drum::Ride),
        ("cymc", Drum::Crash),
        ("hho", Drum::OpenHat),
        ("hh", Drum::Hat),
        ("bd", Drum::Kick),
        ("sn", Drum::Snare),
    ];
    for (name, drum) in DRUMS {
        if let Some(rest) = word.strip_prefix(name) {
            return Some((Pitch::Drum(drum), rest));
        }
    }
    let mut chars = word.char_indices();
    let (_, letter) = chars.next()?;
    let mut semitone: i32 = match letter {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let mut rest = &word[1..];
    loop {
        if let Some(after) = rest.strip_prefix("is") {
            semitone += 1;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("es") {
            semitone -= 1;
            rest = after;
        } else {
            break;
        }
    }
    // `c` is C3, MIDI 48.
    let mut octave = 0;
    while let Some(c) = rest.chars().next() {
        match c {
            '\'' => octave += 1,
            ',' => octave -= 1,
            _ => break,
        }
        rest = &rest[1..];
    }
    let midi = 48 + semitone + 12 * octave;
    let midi = u8::try_from(midi).ok().filter(|it| *it <= 127)?;
    Some((Pitch::Note(midi), rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four_four(bars: u32) -> Meter {
        Meter::read(&format!("\\time 4/4 s1*{bars}")).unwrap()
    }

    fn notes(text: &str) -> Vec<Note> {
        figure(text).unwrap().0
    }

    #[test]
    fn pitches_are_where_lilypond_puts_them() {
        let midi = |text: &str| match notes(text)[0].pitches[0] {
            Pitch::Note(midi) => midi,
            Pitch::Drum(_) => panic!(),
        };
        assert_eq!(midi("c'"), 60);
        assert_eq!(midi("a'"), 69);
        assert_eq!(midi("c"), 48);
        assert_eq!(midi("c,,"), 24);
        assert_eq!(midi("fis'"), 66);
        assert_eq!(midi("ees"), 51);
        assert_eq!(midi("aes,,"), 32);
        assert_eq!(midi("bes"), 58);
        assert!((hertz(69) - 440.0).abs() < 1e-3);
        assert!((hertz(33) - 55.0).abs() < 1e-3);
    }

    #[test]
    fn lengths_dots_and_stretches() {
        let lengths = |text: &str| -> Vec<u32> { notes(text).iter().map(|it| it.length).collect() };
        assert_eq!(lengths("c4 d e8 f8. g16 a4.."), [96, 96, 48, 72, 24, 168]);
        assert_eq!(lengths("c1*2 d4*3/2"), [768, 144]);
        // Rests take time but aren't notes.
        let (written, length) = figure("c4 r8 d8 s2").unwrap();
        assert_eq!(written[1].start, 144);
        assert_eq!(length, WHOLE);
    }

    #[test]
    fn articulations_change_how_long_it_sounds() {
        let heard = notes("c16-_ c16-. c16-! c16-- c16 c16->-+");
        let sounding: Vec<u32> = heard.iter().map(|it| it.sounding).collect();
        assert_eq!(sounding, [18, 12, 6, 24, 24, 24]);
        assert!(heard[5].accent && heard[5].muted && !heard[4].muted);
    }

    #[test]
    fn ties_chords_repeats_and_tuplets() {
        let tied = notes("c4~ c8-. d8");
        assert_eq!((tied[0].length, tied[0].sounding), (144, 120));
        let chords = notes("<c e g>4 q8");
        assert_eq!(chords[1].pitches.len(), 3);
        assert_eq!(chords[1].start, 96);
        assert_eq!(notes("\\repeat unfold 3 { c16 d }").len(), 6);
        let triplet = notes("\\tuplet 3/2 { c8 d e } f4");
        let starts: Vec<u32> = triplet.iter().map(|it| it.start).collect();
        assert_eq!(starts, [0, 32, 64, 96]);
        assert!(figure("c4~ d4").is_err());
    }

    #[test]
    fn drums_and_ghosts() {
        let hits = notes("bd8-> \\parenthesize sn hho16 hh cymr cymc");
        assert_eq!(hits[0].pitches, [Pitch::Drum(Drum::Kick)]);
        assert!(hits[0].accent && hits[1].ghost && !hits[2].ghost);
        let drums: Vec<_> = hits.iter().map(|it| it.pitches[0]).collect();
        assert_eq!(
            drums[2..],
            [Drum::OpenHat, Drum::Hat, Drum::Ride, Drum::Crash].map(Pitch::Drum)
        );
    }

    #[test]
    fn the_meter_can_change_and_parts_must_fit_it() {
        let meter = Meter::read("\\time 4/4 s1*2 \\time 7/8 s8*7 \\time 4/4 s1").unwrap();
        let bars: Vec<_> = meter.bars.iter().map(|it| (it.start, it.length)).collect();
        assert_eq!(bars, [(0, 384), (384, 384), (768, 336), (1104, 384)]);
        assert_eq!(meter.bar_at(800), 2);
        assert!(part("c1 | c1 | c2.. | c1 |", &meter).is_ok());
        let wrong = part("c1 | c1 | c1 | c2.. |", &meter).unwrap_err();
        assert!(wrong.contains("bar 3"), "{wrong}");
        assert!(part("c1 | c1 | c2.. |", &meter).is_err());
        assert!(part("\\time 3/4 c2.", &four_four(1)).is_err());
        assert!(Meter::read("\\time 4/4 s2").is_err());
    }

    #[test]
    fn mistakes_are_explained() {
        for wrong in [
            "c3",
            "x4",
            "c4~ r4",
            "{ c4",
            "c4 }",
            "q4",
            "c4-?",
            "\\repeat volta 2 { c }",
        ] {
            assert!(figure(wrong).is_err(), "{wrong}");
        }
    }
}
