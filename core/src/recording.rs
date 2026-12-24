//! Writes down what happens in matches, so that afterwards we can see where people really go,
//! fight and die, and what they never use. Only on servers whose `server.toml` asks for it.
//! `tools/matches.html` shows the files.
//!
//! Each file is one match with the warm-up before it, in `recordings/`. Every line is a
//! [`Line`] as JSON, in the order it happened. Nobody's name is in there, nor where they came
//! from or what they said: only "person 1" and "bot 2", numbered anew in every file.
//!
//! It only listens. A thread of its own writes, so a slow disk can't hold up a tick.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use avian3d::prelude::*;
use bevy::{platform::collections::HashMap, prelude::*};
use lightyear::prelude::{server::NetcodeServer, *};
use serde::Serialize;

use crate::{
    bots::Bot,
    combat::{Armor, Dead, Health, Hurt, Referee},
    controls::PlayerInput,
    grapple::Grapple,
    items::{Item, Taken},
    logging::Room,
    map::Map,
    maps::Atlas,
    net::{Chat, ChatChannel, PROTOCOL},
    pak::Pak,
    player::Player,
    rules::{Phase, Score},
    shapes::Shape,
    simulation::{CurrentTick, Simulation},
    tuning::Tuning,
    vote::{Ballot, Choice},
    weapons::{Shot, Weapon},
};

pub const FOLDER: &str = "recordings";

/// What the server tells everyone who joins.
pub const NOTICE: &str =
    "[server] Matches here are recorded, without names or chat, to make better maps.";

/// Seconds between two looks at where everyone is.
const EVERY: f32 = 0.25;
/// Seconds after which a new file begins, for matches that never end.
const LONGEST: f32 = 60.0 * 60.0;
/// How long files stay.
const KEEP_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// How much they may take up together, in bytes. Then the oldest go.
const MOST_BYTES: u64 = 200_000_000;
/// How much a crash can lose.
const FLUSH_EVERY: Duration = Duration::from_secs(1);

/// Changes when `tools/matches.html` can't read older files any more.
const FORMAT: u32 = 1;

pub struct Recorder {
    pub folder: PathBuf,
    /// Also matches without people. For trying it out.
    pub without_people: bool,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            folder: FOLDER.into(),
            without_people: false,
        }
    }
}

impl Plugin for Recorder {
    fn build(&self, app: &mut App) {
        app.insert_resource(Settings {
            folder: self.folder.clone(),
            without_people: self.without_people,
        })
        .init_resource::<Current>()
        .add_systems(
            FixedUpdate,
            record.after(Simulation).run_if(resource_exists::<Referee>),
        )
        .add_systems(Update, tell.run_if(resource_exists::<Referee>));
    }
}

#[derive(Resource)]
struct Settings {
    folder: PathBuf,
    without_people: bool,
}

#[derive(Resource, Default)]
struct Current(Option<Recording>);

struct Recording {
    to: Output,
    /// Which tick is second 0.
    began: u32,
    next_look: u32,
    last_look: u32,
    players: HashMap<Entity, Someone>,
    people: u32,
    bots: u32,
    phase: Option<Phase>,
    /// Its name.
    map: String,
    votes: Vec<Choice>,
}

struct Someone {
    id: u32,
    /// The last one we saw, for when they're gone.
    score: Score,
}

/// Everything that can be in a file. Times are in seconds since it began, places in m.
#[derive(Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
enum Line<'a> {
    /// The first line.
    Recording {
        format: u32,
        protocol: String,
        /// In seconds since 1970.
        at: u64,
        room: Option<&'a str>,
        map: Drawing<'a>,
        settings: BTreeMap<&'static str, f32>,
    },
    /// `who` is this player's number in every other line.
    Joined {
        t: f32,
        who: u32,
        name: String,
        bot: bool,
    },
    /// Everyone who's alive: number, place, what they're doing (1 boots on, 2 used the jump pak
    /// since the last look, 4 on the grapple), and health with armor.
    Look {
        t: f32,
        all: Vec<(u32, [f32; 3], u8, u8)>,
    },
    Shot {
        t: f32,
        who: u32,
        weapon: &'static str,
        from: [f32; 3],
    },
    /// `by` is nobody if space did it, and themselves for their own rocket.
    Hurt {
        t: f32,
        who: u32,
        by: Option<u32>,
        weapon: Option<&'static str>,
        damage: f32,
        killed: bool,
        /// Drifted out of the arena.
        lost: bool,
        at: [f32; 3],
        /// Where the other one was.
        from: Option<[f32; 3]>,
    },
    Took {
        t: f32,
        who: u32,
        /// Which of the map's `items`.
        item: usize,
    },
    Phase {
        t: f32,
        phase: &'static str,
    },
    /// As it ended, by the names of the maps.
    Votes {
        t: f32,
        votes: BTreeMap<String, u8>,
    },
    /// With how it stood for them, and for the leader.
    Left {
        t: f32,
        who: u32,
        lives: u32,
        kills: u32,
        leader_kills: u32,
        points: u32,
        leader_points: u32,
    },
    /// The results: number, lives, kills and points.
    Results {
        t: f32,
        scores: Vec<(u32, u32, u32, u32)>,
    },
}

/// The map as it was, with everything where it ends up, so that whoever draws it needs to know
/// nothing of how it's built.
#[derive(Serialize)]
struct Drawing<'a> {
    title: &'a str,
    middle: [f32; 3],
    asteroids: Vec<Asteroid<'a>>,
    pieces: Vec<Piece>,
    items: Vec<Spot>,
}

#[derive(Serialize)]
struct Asteroid<'a> {
    name: &'a str,
    at: [f32; 3],
    /// From its middle, along each axis.
    radii: [f32; 3],
    color: [f32; 3],
}

/// Each part has the middle, the whole size, and the turn of the piece as x, y, z, w.
#[derive(Serialize)]
struct Piece {
    kind: String,
    parts: Vec<([f32; 3], [f32; 3], [f32; 4], &'static str)>,
}

#[derive(Serialize)]
struct Spot {
    item: &'static str,
    at: [f32; 3],
}

impl<'a> Drawing<'a> {
    fn new(map: &'a Map, title: &'a str, cover: u8) -> Self {
        let pieces = map.built(cover).map(|it| Piece {
            kind: format!("{:?}", it.kind).to_lowercase(),
            parts: (it.parts.iter())
                .map(|part| {
                    let (size, shape) = match part.shape {
                        Shape::Block(size) => (size, "block"),
                        Shape::Pillar { radius, height } => {
                            (Vec3::new(radius * 2.0, height, radius * 2.0), "pillar")
                        }
                        Shape::Wedge(size) => (size, "wedge"),
                    };
                    let at = it.position + it.rotation * part.at;
                    (place(at), place(size), it.rotation.to_array(), shape)
                })
                .collect(),
        });
        Self {
            title,
            middle: place(map.middle),
            asteroids: (map.asteroids.iter())
                .map(|it| Asteroid {
                    name: &it.name,
                    at: place(it.position),
                    radii: place(it.stretch * it.radius),
                    color: it.color,
                })
                .collect(),
            pieces: pieces.collect(),
            items: (Item::ALL.into_iter())
                .flat_map(|item| {
                    (map.places(item).iter()).map(move |it| Spot {
                        item: item.name(),
                        at: place(map.standing(it)),
                    })
                })
                .collect(),
        }
    }
}

/// The number of this one in [`Drawing::items`].
fn number_of(map: &Map, taken: &Taken) -> usize {
    let before = (Item::ALL.into_iter()).take_while(|it| *it != taken.item);
    before.map(|it| map.places(it).len()).sum::<usize>() + taken.which
}

fn round(number: f32, steps: f32) -> f32 {
    (number * steps).round() / steps
}

/// To 10 cm, or the files would be twice as big.
fn place(at: Vec3) -> [f32; 3] {
    at.to_array().map(|it| round(it, 10.0))
}

fn weapon_name(weapon: Weapon) -> &'static str {
    match weapon {
        Weapon::RocketLauncher => "rocket launcher",
        Weapon::Shotgun => "shotgun",
        Weapon::Revolver => "revolver",
        Weapon::Hammer => "sledgehammer",
    }
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Endless => "endless",
        Phase::Waiting => "waiting",
        Phase::Countdown { .. } => "countdown",
        Phase::Playing { .. } => "playing",
        Phase::Results { .. } => "results",
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Happened<'w, 's> {
    shots: MessageReader<'w, 's, Shot>,
    hurt: MessageReader<'w, 's, Hurt>,
    taken: MessageReader<'w, 's, Taken>,
}

type Everyone<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Position,
        &'static Score,
        (&'static Health, &'static Armor),
        (&'static PlayerInput, &'static Pak, &'static Grapple),
        Has<Dead>,
        Has<Bot>,
    ),
    With<Player>,
>;

fn record(
    mut current: ResMut<Current>,
    settings: Res<Settings>,
    shared: Single<(&Phase, Option<&Ballot>)>,
    players: Everyone,
    mut happened: Happened,
    (map, atlas, tuning): (Res<Map>, Res<Atlas>, Res<Tuning>),
    room: Option<Res<Room>>,
    tick: Res<CurrentTick>,
) {
    let (phase, ballot) = *shared;
    let tick = *tick;
    let playing = &atlas.playing().label;
    let anyone = (players.iter()).any(|(.., bot)| !bot || settings.without_people);
    if !anyone {
        if let Some(now) = &mut current.0 {
            // Without people the match ends right now too, but nobody won it.
            now.someone_left(&players, tick);
        }
        current.0 = None;
    }
    if let Some(now) = &mut current.0 {
        now.happened(&mut happened, &players, &map, tick);
        now.someone_left(&players, tick);
        now.look_at_phase(*phase, ballot, &players, tick);
        let after_a_match = matches!(
            (now.phase, phase),
            (
                Some(Phase::Playing { .. } | Phase::Results { .. }),
                Phase::Waiting | Phase::Countdown { .. } | Phase::Endless
            )
        );
        now.phase = Some(*phase);
        // A file that the map was read from may have changed too.
        let another_map = now.map != playing.name || map.is_changed();
        let long = tick.0.saturating_sub(now.began) > tick.count(LONGEST);
        if after_a_match || another_map || long {
            current.0 = None;
        }
    } else {
        happened.shots.clear();
        happened.hurt.clear();
        happened.taken.clear();
    }

    if !anyone {
        return;
    }
    let now = current.0.get_or_insert_with(|| {
        let mut folder = settings.folder.clone();
        let room = room.as_deref().map(|Room(name)| name.as_str());
        if let Some(room) = room {
            folder.push(room.to_lowercase());
        }
        let mut values = tuning.clone();
        let mut new = Recording {
            to: Output::new(settings.folder.clone(), folder, playing.name.clone()),
            began: tick.0,
            next_look: tick.0,
            last_look: tick.0,
            players: HashMap::default(),
            people: 0,
            bots: 0,
            phase: None,
            map: playing.name.clone(),
            votes: default(),
        };
        new.to.write(&Line::Recording {
            format: FORMAT,
            protocol: format!("{PROTOCOL:x}"),
            at: (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |it| it.as_secs()),
            room,
            map: Drawing::new(&map, &playing.title, tuning.cover.round() as u8),
            settings: (values.settings().into_iter())
                .map(|it| (it.name, *it.value))
                .collect(),
        });
        new
    });
    now.someone_joined(&players, tick);
    if now.phase.is_none() {
        now.look_at_phase(*phase, ballot, &players, tick);
        now.phase = Some(*phase);
    }
    now.look(&players, tick);
}

impl Recording {
    fn seconds(&self, tick: CurrentTick) -> f32 {
        round(
            tick.0.saturating_sub(self.began) as f32 / tick.count(1.0) as f32,
            100.0,
        )
    }

    fn someone_joined(&mut self, players: &Everyone, tick: CurrentTick) {
        let t = self.seconds(tick);
        let mut new: Vec<_> = (players.iter())
            .filter(|(player, ..)| !self.players.contains_key(player))
            .map(|(player, _, score, .., bot)| (player, *score, bot))
            .collect();
        new.sort_by_key(|(player, ..)| *player);
        for (player, score, bot) in new {
            let (count, kind) = match bot {
                true => (&mut self.bots, "bot"),
                false => (&mut self.people, "person"),
            };
            *count += 1;
            let name = format!("{kind} {count}");
            let who = self.people + self.bots;
            self.players.insert(player, Someone { id: who, score });
            self.to.write(&Line::Joined { t, who, name, bot });
        }
    }

    fn someone_left(&mut self, players: &Everyone, tick: CurrentTick) {
        let t = self.seconds(tick);
        for (player, _, score, ..) in players {
            if let Some(someone) = self.players.get_mut(&player) {
                someone.score = *score;
            }
        }
        let best = |of: fn(&Score) -> u32| {
            (self.players.values().map(|it| of(&it.score)).max()).unwrap_or_default()
        };
        let (leader_kills, leader_points) = (best(|it| it.kills), best(|it| it.points));
        let to = &mut self.to;
        self.players.retain(|player, Someone { id, score }| {
            let stays = players.contains(*player);
            if !stays {
                to.write(&Line::Left {
                    t,
                    who: *id,
                    lives: score.lives,
                    kills: score.kills,
                    leader_kills,
                    points: score.points,
                    leader_points,
                });
            }
            stays
        });
    }

    fn happened(
        &mut self,
        happened: &mut Happened,
        players: &Everyone,
        map: &Map,
        tick: CurrentTick,
    ) {
        let t = self.seconds(tick);
        let id = |player: Entity| self.players.get(&player).map(|it| it.id);
        let at = |player: Entity| players.get(player).ok().map(|it| place(it.1.0));
        let mut lines = Vec::new();
        for shot in happened.shots.read() {
            if let Some(who) = id(shot.shooter) {
                lines.push(Line::Shot {
                    t,
                    who,
                    weapon: weapon_name(shot.weapon),
                    from: place(shot.from),
                });
            }
        }
        for hurt in happened.hurt.read() {
            if let (Some(who), Some(at_them)) = (id(hurt.victim), at(hurt.victim)) {
                lines.push(Line::Hurt {
                    t,
                    who,
                    by: hurt.attacker.and_then(id),
                    weapon: hurt.weapon.map(weapon_name),
                    // Space does more than any number.
                    damage: round(hurt.damage.min(1000.0), 10.0),
                    killed: hurt.killed,
                    lost: hurt.lost,
                    at: at_them,
                    from: hurt.attacker.and_then(at),
                });
            }
        }
        for taken in happened.taken.read() {
            if let Some(who) = id(taken.by) {
                lines.push(Line::Took {
                    t,
                    who,
                    item: number_of(map, taken),
                });
            }
        }
        for line in &lines {
            self.to.write(line);
        }
    }

    fn look_at_phase(
        &mut self,
        phase: Phase,
        ballot: Option<&Ballot>,
        players: &Everyone,
        tick: CurrentTick,
    ) {
        let t = self.seconds(tick);
        let name = phase_name(phase);
        if self.phase.map(phase_name) != Some(name) {
            self.to.write(&Line::Phase { t, phase: name });
            if matches!(phase, Phase::Results { .. }) {
                let mut scores: Vec<_> = (players.iter())
                    .filter_map(|(player, _, score, ..)| {
                        let id = self.players.get(&player)?.id;
                        Some((id, score.lives, score.kills, score.points))
                    })
                    .collect();
                scores.sort_unstable();
                self.to.write(&Line::Results { t, scores });
            }
        }
        match ballot {
            Some(ballot) if ballot.open => {
                if self.votes != ballot.choices {
                    self.votes.clone_from(&ballot.choices);
                }
            }
            _ if self.votes.iter().any(|it| it.votes > 0) => {
                let votes = (std::mem::take(&mut self.votes).into_iter())
                    .map(|it| (it.title.into(), it.votes))
                    .collect();
                self.to.write(&Line::Votes { t, votes });
            }
            _ => {}
        }
    }

    fn look(&mut self, players: &Everyone, tick: CurrentTick) {
        if tick.0 < self.next_look {
            return;
        }
        self.next_look = tick.after(EVERY).max(tick.0 + 1);
        let before = std::mem::replace(&mut self.last_look, tick.0);
        // A burst is over sooner than the next look comes, and stays the newest one after.
        let used = |pak: &Pak| pak.burst.is_some_and(|it| it.began_at > before);
        let mut all: Vec<_> = (players.iter())
            .filter(|(.., dead, _)| !dead)
            .filter_map(
                |(player, at, _, (health, armor), (input, pak, grapple), ..)| {
                    let doing = u8::from(input.boots)
                        + 2 * u8::from(used(pak))
                        + 4 * u8::from(grapple.hook.is_some());
                    let id = self.players.get(&player)?.id;
                    Some((id, place(at.0), doing, (health.0 + armor.0).round() as u8))
                },
            )
            .collect();
        all.sort_unstable_by_key(|it| it.0);
        self.to.write(&Line::Look {
            t: self.seconds(tick),
            all,
        });
    }
}

/// The file, on a thread of its own. Finished when this is dropped.
struct Output {
    lines: Option<Sender<String>>,
    thread: Option<JoinHandle<()>>,
}

impl Output {
    fn new(all: PathBuf, folder: PathBuf, map: String) -> Self {
        let (lines, received) = mpsc::channel::<String>();
        let work = move || -> io::Result<()> {
            fs::create_dir_all(&folder)?;
            remove_old(&all, KEEP_FOR, MOST_BYTES)?;
            let (path, file) = create(&folder, &map)?;
            info!("Recording this match in {}", path.display());
            let mut file = BufWriter::new(file);
            loop {
                match received.recv_timeout(FLUSH_EVERY) {
                    Ok(line) => writeln!(file, "{line}")?,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return file.flush(),
                }
                for line in received.try_iter() {
                    writeln!(file, "{line}")?;
                }
                file.flush()?;
            }
        };
        let thread = thread::Builder::new()
            .name("recording".into())
            .spawn(move || {
                if let Err(error) = work() {
                    error!("Can't record this match: {error}");
                }
            });
        if let Err(error) = &thread {
            error!("Can't record this match: {error}");
        }
        Self {
            lines: Some(lines),
            thread: thread.ok(),
        }
    }

    fn write(&mut self, line: &Line) {
        // If nobody reads them, that has been logged.
        if let (Some(lines), Ok(text)) = (&self.lines, serde_json::to_string(line)) {
            let _ = lines.send(text);
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.lines = None;
        // The next match doesn't wait for a slow disk. Only the end of the program does.
        if let Some(thread) = self.thread.take()
            && !thread.is_finished()
        {
            let mut unfinished = UNFINISHED.lock().unwrap();
            unfinished.retain(|it| !it.is_finished());
            unfinished.push(thread);
        }
    }
}

/// Files that aren't all written yet.
static UNFINISHED: std::sync::Mutex<Vec<JoinHandle<()>>> = std::sync::Mutex::new(Vec::new());

/// Waits until every file is written. For the end of the program, after the match is gone.
pub fn finish() {
    let threads = std::mem::take(&mut *UNFINISHED.lock().unwrap());
    for thread in threads {
        let _ = thread.join();
    }
}

/// Named after when it began and the map.
fn create(folder: &Path, map: &str) -> io::Result<(PathBuf, fs::File)> {
    let now = time::OffsetDateTime::now_utc();
    let (date, time) = (now.date(), now.time());
    let mut number = 1;
    loop {
        let again = match number {
            1 => String::new(),
            number => format!("_{number}"),
        };
        let path = folder.join(format!(
            "{date}T{:02}-{:02}-{:02}_{map}{again}.jsonl",
            time.hour(),
            time.minute(),
            time.second()
        ));
        match fs::File::create_new(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && number < 100 => {
                number += 1;
            }
            Err(error) => return Err(error),
            Ok(file) => return Ok((path, file)),
        }
    }
}

/// The ones that are too old, and then the oldest until the rest is small enough. Of every
/// room, as a closed one can't do it itself. Only files that look like ours.
fn remove_old(folder: &Path, keep_for: Duration, most_bytes: u64) -> io::Result<()> {
    let mut files = Vec::new();
    let mut folders = vec![(folder.to_path_buf(), true)];
    while let Some((folder, has_rooms)) = folders.pop() {
        for entry in fs::read_dir(folder)?.flatten() {
            let Ok(about) = entry.metadata() else {
                continue;
            };
            let path = entry.path();
            if about.is_dir() && has_rooms {
                folders.push((path, false));
            } else if about.is_file() && path.extension().is_some_and(|it| it == "jsonl") {
                files.push((about.modified()?, about.len(), path));
            }
        }
    }
    // The newest first.
    files.sort_by(|a, b| b.cmp(a));
    let mut bytes = 0;
    for (modified, size, path) in files {
        bytes += size;
        let old = modified.elapsed().is_ok_and(|age| age > keep_for);
        if old || bytes > most_bytes {
            // Another room may have done it just now.
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

/// Everyone who joins hears about it, however they came, and whether or not they chose a name.
fn tell(
    new: Query<&ControlledBy, (Added<Player>, Without<Bot>)>,
    machines: Query<&RemoteId>,
    server: Single<&Endpoint, With<NetcodeServer>>,
    mut sender: ServerMultiMessageSender,
) {
    for remote in new.iter().filter_map(|it| machines.get(it.owner).ok()) {
        let notice = Chat {
            from: None,
            text: NOTICE.into(),
        };
        let them = NetworkTarget::Single(remote.0);
        if let Err(error) = sender.send::<_, ChatChannel>(&notice, *server, &them) {
            error!("Can't tell someone that matches are recorded: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;
    use serde_json::Value;

    use super::*;
    use crate::{
        host::{self, Host, MOST_PLAYERS},
        rules::Practice,
        simulation::TickRate,
        tally::Tallies,
        vote::Voted,
        windowless,
    };

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("orbifrag-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn server(folder: &Path, without_people: bool, minutes: f32) -> App {
        let mut app = App::new();
        app.add_plugins((
            windowless::plugin,
            host::plugin,
            crate::game,
            Recorder {
                folder: folder.into(),
                without_people,
            },
        ))
        .insert_resource(Tuning {
            bots: 0.0,
            match_minutes: minutes,
            ..default()
        })
        .insert_resource(Map::default())
        .insert_resource(TimeUpdateStrategy::ManualDuration(
            TickRate::default().tick_length(),
        ));
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        host::open(
            world,
            Host {
                port: None,
                guests: MOST_PLAYERS,
                trouble: default(),
                key: default(),
            },
        );
        let mut shared = world.query_filtered::<Entity, With<Phase>>();
        let shared = shared.single(world).unwrap();
        (world.entity_mut(shared).remove::<Practice>()).insert(Phase::Waiting);
        for _ in 0..4 {
            world.run_system_cached(host::add_bot).unwrap();
        }
        app
    }

    /// Every file, the oldest first, with its lines.
    fn files(folder: &Path) -> Vec<Vec<Value>> {
        let mut paths: Vec<_> = (fs::read_dir(folder).into_iter().flatten().flatten())
            .map(|it| it.path())
            .collect();
        paths.sort();
        let read = |path: &PathBuf| {
            (fs::read_to_string(path).unwrap().lines())
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        };
        paths.iter().map(read).collect()
    }

    fn of<'a>(lines: &'a [Value], kind: &str) -> Vec<&'a Value> {
        lines.iter().filter(|it| it["is"] == kind).collect()
    }

    /// The match itself is the witness: its scores and its tally were counted by other code.
    #[test]
    fn a_recording_says_what_the_match_says() {
        let folder = folder("recording");
        let mut app = server(&folder, true, 1.0);
        let mut names = Vec::new();
        let mut scores = Vec::new();
        for _ in 0..64 * 100 {
            app.update();
            let world = app.world_mut();
            let phase = *world.query::<&Phase>().single(world).unwrap();
            if matches!(phase, Phase::Results { .. }) && scores.is_empty() {
                let mut players = world.query_filtered::<(&Name, &Score), With<Player>>();
                for (name, score) in players.iter(world) {
                    names.push(name.to_string());
                    scores.push([score.lives, score.kills, score.points]);
                }
                let mut players = world.query_filtered::<Entity, With<Player>>();
                let voter = players.iter(world).next().unwrap();
                world.entity_mut(voter).insert(Voted(3));
            }
            if !scores.is_empty() && matches!(phase, Phase::Countdown { .. }) {
                break;
            }
        }
        let tallies = std::mem::take(&mut app.world_mut().resource_mut::<Tallies>().0);
        drop(app);
        finish();

        let files = files(&folder);
        assert_eq!(files.len(), 2, "one for the match, and one since");
        let lines = &files[0];
        assert_eq!(lines[0]["is"], "recording");
        assert_eq!(lines[0]["map"]["title"], "Arch");
        assert_eq!(files[1][0]["map"]["title"], "Shoal", "as voted");
        let votes = of(lines, "votes");
        assert_eq!(votes.len(), 1);
        assert_eq!(votes[0]["votes"]["Shoal"], 1);
        assert_eq!(votes[0]["votes"]["Arch"], 0);
        let joined = of(lines, "joined");
        assert_eq!(joined.len(), 4);
        assert!(joined.iter().all(|it| it["bot"] == true));
        assert_eq!(joined[3]["name"], "bot 4");
        assert_eq!(of(&files[1], "joined").len(), 4);

        let results = of(lines, "results")[0]["scores"].as_array().unwrap();
        let mut recorded: Vec<_> = (results.iter())
            .map(|it| [1, 2, 3].map(|column| it[column].as_u64().unwrap() as u32))
            .collect();
        recorded.sort();
        scores.sort();
        assert_eq!(recorded, scores);

        // Only from when it began, as the warm-up doesn't count for the tally.
        let phases = of(lines, "phase");
        let began = phases.iter().find(|it| it["phase"] == "playing").unwrap();
        let ended = phases.iter().find(|it| it["phase"] == "results").unwrap();
        let seconds = |it: &Value| it["t"].as_f64().unwrap();
        assert!((seconds(ended) - seconds(began) - 60.0).abs() < 0.1);
        let during = |kind: &str| -> Vec<&Value> {
            (of(lines, kind).into_iter())
                .filter(|it| seconds(it) >= seconds(began) && seconds(it) <= seconds(ended))
                .collect()
        };
        let sum = |of: &dyn Fn(&crate::tally::Tally) -> u32| -> usize {
            tallies.values().map(of).sum::<u32>() as usize
        };
        let shots = during("shot").len();
        let counted =
            sum(&|it| it.rockets.shots + it.shotgun.shots + it.revolver.shots + it.hammer.shots);
        assert!(shots > 20, "{shots}");
        // Those in the very moment it began or ended may count for either side.
        let edge = |it: &&&Value| {
            let at = seconds(it);
            (at - seconds(began)).abs() < 0.02 || (at - seconds(ended)).abs() < 0.02
        };
        let edges = during("shot").iter().filter(edge).count();
        assert!(
            shots.abs_diff(counted) <= edges,
            "{shots} and {counted}, {edges} at the edges"
        );
        let deaths = (during("hurt").iter())
            .filter(|it| it["killed"] == true)
            .count();
        let counted = sum(&|it| it.killed + it.blew_themselves_up + it.lost_in_space);
        assert_eq!(deaths, counted);
        let looks = during("look");
        assert!((235..=245).contains(&looks.len()), "{}", looks.len());
        // What everyone was doing, in looks.
        let doing: Vec<u64> = (looks.iter())
            .flat_map(|it| it["all"].as_array().unwrap())
            .map(|it| it[2].as_u64().unwrap())
            .collect();
        let flagged = |bit: u64| doing.iter().filter(|it| *it & bit > 0).count() as f32;
        let total =
            |of: &dyn Fn(&crate::tally::Tally) -> f32| tallies.values().map(of).sum::<f32>();
        let bursts = total(&|it| it.bursts as f32);
        assert!(bursts > 5.0, "{bursts}");
        // Who died right after isn't in the next look.
        assert!(
            (flagged(2) - bursts).abs() <= bursts * 0.1 + 2.0,
            "{} and {bursts}",
            flagged(2)
        );
        let boots = flagged(1) * EVERY;
        let counted = total(&|it| it.alive - it.boots_off);
        assert!(
            (boots - counted).abs() < counted * 0.1,
            "{boots} and {counted}"
        );
        let rope = flagged(4) * EVERY;
        let counted = total(&|it| it.on_the_rope);
        assert!(
            (rope - counted).abs() < counted * 0.2 + 1.5,
            "{rope} and {counted}"
        );
        eprintln!(
            "bursts {} of {bursts}, boots {boots}, rope {rope} of {counted}",
            flagged(2)
        );

        // Nobody can be found in it by name.
        let text = files.iter().flatten().map(Value::to_string);
        let text: String = text.collect();
        assert_eq!(names.len(), 4);
        for name in names {
            assert!(!text.contains(&name), "{name}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    /// Something to look at in `tools/matches.html`, one match on every map:
    /// `cargo test --release -p orbifrag-core record_bots -- --ignored`
    ///
    /// Half of the bots are written down as people, to try out the filters.
    #[test]
    #[ignore = "makes files to look at"]
    fn record_bots_to_look_at() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/recordings");
        let _ = fs::remove_dir_all(&folder);
        let mut app = server(&folder, true, 4.0);
        let maps = crate::maps::built_in();
        for number in 0..maps.len() {
            for _ in 0..64 * 60 * 6 {
                app.update();
                let world = app.world_mut();
                let phase = *world.query::<&Phase>().single(world).unwrap();
                let on = &world.resource::<Atlas>().playing().label;
                if *on == maps[(number + 1) % maps.len()].label && matches!(phase, Phase::Waiting) {
                    break;
                }
            }
        }
        drop(app);
        finish();
        for file in fs::read_dir(&folder).unwrap().flatten() {
            let mut text = fs::read_to_string(file.path()).unwrap();
            for bot in ["bot 1", "bot 3"] {
                let was = format!("\"name\":\"{bot}\",\"bot\":true");
                let person = bot.replace("bot", "person");
                text = text.replace(&was, &format!("\"name\":\"{person}\",\"bot\":false"));
            }
            fs::write(file.path(), text).unwrap();
        }
    }

    #[test]
    fn bots_on_their_own_are_not_recorded() {
        let folder = folder("no-recording");
        let mut app = server(&folder, false, 1.0);
        for _ in 0..64 * 8 {
            app.update();
        }
        drop(app);
        finish();
        assert!(!folder.exists());
    }

    #[test]
    fn a_match_that_everyone_leaves_has_no_results() {
        let folder = folder("left-recording");
        let mut app = server(&folder, false, 1.0);
        let world = app.world_mut();
        let mut bots = world.query_filtered::<Entity, With<Bot>>();
        let person = bots.iter(world).next().unwrap();
        world.entity_mut(person).remove::<Bot>();
        for _ in 0..64 * 8 {
            app.update();
        }
        app.world_mut().despawn(person);
        for _ in 0..64 * 2 {
            app.update();
        }
        let phase = app
            .world_mut()
            .query::<&Phase>()
            .single(app.world())
            .copied();
        drop(app);
        finish();
        let files = files(&folder);
        assert_eq!(
            files.len(),
            1,
            "bots on their own don't begin another ({phase:?})"
        );
        let joined = of(&files[0], "joined");
        let who = joined.iter().find(|it| it["name"] == "person 1").unwrap();
        let left = of(&files[0], "left");
        assert_eq!(left[0]["who"], who["who"]);
        assert!(of(&files[0], "results").is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn old_files_go_and_others_stay() {
        let folder = folder("old-recordings");
        fs::create_dir_all(folder.join("vesta")).unwrap();
        let day = Duration::from_secs(24 * 60 * 60);
        let write = |name: &str, days: u32| {
            fs::write(folder.join(name), [b'x'; 100]).unwrap();
            let file = fs::File::options().write(true).open(folder.join(name));
            (file.unwrap())
                .set_modified(SystemTime::now() - day * days)
                .unwrap();
        };
        write("a.jsonl", 40);
        write("vesta/b.jsonl", 31);
        write("notes.txt", 40);
        write("c.jsonl", 3);
        write("vesta/d.jsonl", 2);
        write("e.jsonl", 1);
        let left = || {
            let mut left: Vec<_> = ["", "vesta"]
                .iter()
                .flat_map(|it| fs::read_dir(folder.join(it)).unwrap().flatten())
                .filter(|it| it.path().is_file())
                .map(|it| it.file_name().into_string().unwrap())
                .collect();
            left.sort();
            left.join(" ")
        };
        remove_old(&folder, KEEP_FOR, 1000).unwrap();
        assert_eq!(left(), "c.jsonl d.jsonl e.jsonl notes.txt");
        remove_old(&folder, KEEP_FOR, 250).unwrap();
        assert_eq!(left(), "d.jsonl e.jsonl notes.txt");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn everything_taken_is_an_item_on_the_drawing() {
        let map = Map::default();
        let drawing = Drawing::new(&map, "Arch", 2);
        for item in Item::ALL {
            for (which, spot) in map.places(item).iter().enumerate() {
                let by = Entity::PLACEHOLDER;
                let drawn = &drawing.items[number_of(&map, &Taken { by, item, which })];
                assert_eq!(
                    (drawn.item, drawn.at),
                    (item.name(), place(map.standing(spot)))
                );
            }
        }
    }
}
