//! A match that the doorman started (`doorman.rs`). It has a program of its own, so that one
//! that crashes takes no other with it.
//!
//! The doorman holds the other ends of its input and output. The input starts with the key,
//! which isn't on the command line because other programs can read that, and its end means
//! that the room has to stop. That also happens when the doorman is gone, for whatever reason,
//! so no room is ever left behind. The output has a [`Report`] in every line. The log goes to
//! the terminal's other stream.

use std::{
    io::{self, BufRead, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use bevy::prelude::*;
use orbifrag_core::{
    bots::Bot,
    browsers::Fingerprint,
    host::{is_connected, say_goodbye},
    maps::{self, Atlas, Label},
    player::Player,
    tokens::Key,
};

/// How long to wait for everyone to leave after saying goodbye.
const PATIENCE: Duration = Duration::from_secs(2);

/// What a room tells the doorman whenever it changes. The first one means that it's open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub people: usize,
    pub bots: usize,
    pub map: Label,
    /// Of its certificate, for browsers.
    pub fingerprint: String,
}

impl Report {
    pub fn to_line(&self) -> String {
        let Self {
            people,
            bots,
            map,
            fingerprint,
        } = self;
        format!("{people} {bots} {fingerprint} {} {}", map.name, map.title)
    }

    /// The opposite of [`Self::to_line`]. None if it isn't one.
    pub fn from_line(line: &str) -> Option<Self> {
        // The title comes last, as it can have spaces.
        let [people, bots, fingerprint, name, title] =
            line.splitn(5, ' ').collect::<Vec<_>>().try_into().ok()?;
        if fingerprint.is_empty() || maps::name(name).as_deref() != Some(name) {
            return None;
        }
        Some(Self {
            people: people.parse().ok()?,
            bots: bots.parse().ok()?,
            map: Label::new(name, Some(title)),
            fingerprint: fingerprint.into(),
        })
    }
}

/// The line that a room's input starts with.
pub fn write_key(key: &Key) -> String {
    let digits: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
    digits + "\n"
}

/// Waits for that line.
pub fn read_key() -> Result<Key, String> {
    let mut line = String::new();
    let read = io::stdin().lock().take(100).read_line(&mut line);
    read.map_err(|error| error.to_string())
        .and_then(|_| understand_key(line.trim()).ok_or_else(|| "that's no key".into()))
        .map_err(|error| format!("Only the doorman can open a room: {error}"))
}

fn understand_key(digits: &str) -> Option<Key> {
    let mut key = Key::default();
    if digits.len() != key.len() * 2 || !digits.is_ascii() {
        return None;
    }
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(key)
}

/// Tells the doorman who's there, and stops when the doorman wants that.
pub fn plugin(app: &mut App) {
    let over = Arc::new(AtomicBool::new(false));
    app.insert_resource(Over(over.clone()))
        .add_systems(Update, (report, stop));
    thread::spawn(move || {
        // Nothing else comes, so this only returns at the end.
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        over.store(true, Ordering::Relaxed);
    });
}

/// Whether the doorman has let go of us.
#[derive(Resource)]
struct Over(Arc<AtomicBool>);

fn report(
    people: Query<(), (With<Player>, Without<Bot>)>,
    bots: Query<(), With<Bot>>,
    atlas: Res<Atlas>,
    fingerprint: Res<Fingerprint>,
    mut last: Local<Report>,
) {
    // Not open yet.
    if fingerprint.0.is_empty() {
        return;
    }
    let report = Report {
        people: people.iter().len(),
        bots: bots.iter().len(),
        map: atlas.playing().label.clone(),
        fingerprint: fingerprint.0.clone(),
    };
    if report != *last {
        let mut output = io::stdout().lock();
        // Without a doorman there's nobody to tell, and `stop` notices.
        let _ = writeln!(output, "{}", report.to_line()).and_then(|()| output.flush());
        *last = report;
    }
}

fn stop(world: &mut World, mut since: Local<Option<Instant>>) {
    if !world.resource::<Over>().0.load(Ordering::Relaxed) {
        return;
    }
    let since = *since.get_or_insert_with(|| {
        info!("Closing");
        say_goodbye(world, "The server is restarting. Try again\nin a minute.");
        Instant::now()
    });
    let waits = world.run_system_cached(is_connected).unwrap_or(false);
    if !waits || since.elapsed() > PATIENCE {
        world.write_message(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_room_and_the_doorman_understand_each_other() {
        let report = Report {
            people: 3,
            bots: 2,
            map: Label::new("deep_pit", Some("The 2nd Pit")),
            fingerprint: "0a1b".into(),
        };
        assert_eq!(Report::from_line(&report.to_line()), Some(report));
        for nonsense in ["", "1 2 3", "1 2 ab a/b Pit", "a b c d e", "1 2  pit Pit"] {
            assert_eq!(Report::from_line(nonsense), None, "{nonsense}");
        }
        let key: Key = std::array::from_fn(|i| i as u8 * 7);
        assert_eq!(understand_key(write_key(&key).trim()), Some(key));
        assert_eq!(understand_key("12"), None);
        assert_eq!(understand_key(&"é".repeat(32)), None);
    }
}
