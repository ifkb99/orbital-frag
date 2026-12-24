//! Bots against bots: whole matches in fast-forward, on the server's own rules, and a report
//! of what came of them. Which weapons win, where people die, how long they go without
//! seeing anyone, where bots get stuck and which parts of the map nobody uses. Once for each
//! `cover`, to compare the three versions of the map. It can't say what's fun.
//!
//! `cargo test --release -p orbifrag-core bots_play_each_other -- --ignored --nocapture`
//!
//! Those bots are all of the middle level and without habits, unlike on a server, so that only
//! the map changes. Then more matches, of bots whose levels and habits differ, to compare
//! those.
//!
//! Writes `target/reports/bots.md`. `ORBIFRAG_MATCHES` sets how many matches for each version
//! (4), `ORBIFRAG_COVERS` which versions ("1,2,3"), `ORBIFRAG_MIXED` how many of mixed bots
//! (15), and `ORBIFRAG_MATCH_MINUTES` how long.

use std::{collections::VecDeque, fmt::Write as _};

use avian3d::prelude::*;
use bevy::{platform::collections::HashMap, prelude::*, time::TimeUpdateStrategy};

use super::{
    Bot,
    fighter::{Habit, Skill},
    planner::{Never, Planner},
    senses::Senses,
};
use crate::{
    combat::{Dead, Hurt},
    config,
    host::{self, Host, MOST_PLAYERS},
    items::{Item, Items},
    map::{MOST_COVER, Map},
    player::Player,
    rules::{Phase, Practice, Score},
    simulation::{CurrentTick, TickRate},
    tally::{Tallies, Used},
    tuning::Tuning,
    weapons::Weapon,
    windowless,
};

/// As many as the server fills a match up to.
const PLAYERS: usize = 4;
/// Staying within this many m for this many seconds is being stuck, whatever the reason.
const STUCK_WITHIN: f32 = 3.0;
const STUCK_FOR: f32 = 8.0;
/// Further than this many m above the nearest asteroid is in between them.
const IN_BETWEEN: f32 = 12.0;
/// How close to a structure counts as being at it, in m.
const AT_A_PIECE: f32 = 6.0;
/// Seconds without anyone hurting anyone that count as a lull.
const LULL: f32 = 10.0;

/// Somebody hurt, as it happened.
#[derive(Debug, Clone)]
pub struct Wound {
    pub tick: u32,
    pub victim: Entity,
    pub attacker: Option<Entity>,
    pub weapon: Option<Weapon>,
    pub killed: bool,
    pub lost: bool,
    pub victim_at: Vec3,
    pub attacker_at: Option<Vec3>,
}

impl Wound {
    pub fn by_another(&self) -> bool {
        self.attacker.is_some_and(|it| it != self.victim)
    }
}

#[derive(Resource, Default)]
struct Wounds(Vec<Wound>);

fn note_wounds(
    mut hurt: MessageReader<Hurt>,
    places: Query<&Position>,
    tick: Res<CurrentTick>,
    mut wounds: ResMut<Wounds>,
) {
    for hurt in hurt.read() {
        let Ok(victim_at) = places.get(hurt.victim) else {
            continue;
        };
        wounds.0.push(Wound {
            tick: tick.0,
            victim: hurt.victim,
            attacker: hurt.attacker,
            weapon: hurt.weapon,
            killed: hurt.killed,
            lost: hurt.lost,
            victim_at: victim_at.0,
            attacker_at: hurt
                .attacker
                .and_then(|it| places.get(it).ok())
                .map(|it| it.0),
        });
    }
}

/// Names for the parts of the map, to say where something happened.
struct Places {
    map: Map,
    /// Every structure that's there, with a name.
    pieces: Vec<(String, Vec3, bool)>,
}

impl Places {
    fn new(map: &Map, cover: u8) -> Self {
        let pieces = (map.built(cover))
            .map(|built| {
                let kind = format!("{:?}", built.kind).to_lowercase();
                let name = if built.floating {
                    let [x, y, z] = built.position.round().to_array();
                    format!("floating {kind} at [{x}, {y}, {z}]")
                } else {
                    let place = map.describe(built.position);
                    format!(
                        "{kind} on {} [{:.0}, {:.0}]",
                        short(&place.on),
                        place.at[0],
                        place.at[1]
                    )
                };
                (name, built.position, built.floating)
            })
            .collect();
        Self {
            map: map.clone(),
            pieces,
        }
    }

    /// The nearest structure, if there's one close by.
    fn piece(&self, position: Vec3) -> Option<usize> {
        (self.pieces.iter().enumerate())
            .map(|(i, (_, at, _))| (i, at.distance(position)))
            .filter(|(_, distance)| *distance < AT_A_PIECE)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The asteroid, or "in between".
    fn region(&self, position: Vec3) -> String {
        let place = self.map.describe(position);
        if place.height > IN_BETWEEN {
            "in between".into()
        } else {
            short(&place.on).into()
        }
    }

    /// As exactly as it's worth saying.
    fn name(&self, position: Vec3) -> String {
        if let Some(piece) = self.piece(position) {
            return self.pieces[piece].0.clone();
        }
        let place = self.map.describe(position);
        let on = short(&place.on);
        let [lat, long] = place.at.map(|it| (it / 30.0).round() * 30.0);
        if place.height > IN_BETWEEN {
            format!("in between, nearest {on}")
        } else if place.height > 3.0 {
            format!("above {on} [{lat:.0}, {long:.0}]")
        } else {
            format!("{on} [{lat:.0}, {long:.0}], open ground")
        }
    }
}

/// "Big asteroid" is "Big".
fn short(name: &str) -> &str {
    name.strip_suffix(" asteroid").unwrap_or(name)
}

/// How it went for one player.
#[derive(Default)]
struct Someone {
    alive: f32,
    seeing: f32,
    /// Seconds without seeing anyone, alive: the stretch so far, and the ones that ended.
    unseen: f32,
    stretches: Vec<f32>,
    /// Seconds into this life, and whether it has seen anyone in it yet.
    life: Option<f32>,
    saw_in_this_life: bool,
    /// For each life, the seconds until seeing someone.
    first_sight: Vec<f32>,
    still: Stillness,
    stuck: Option<usize>,
    /// Health packs taken.
    packs: u32,
}

impl Someone {
    fn end_stretch(&mut self) {
        if self.unseen > 0.0 {
            self.stretches.push(self.unseen);
            self.unseen = 0.0;
        }
    }
}

/// Where someone was lately, to tell when they stop getting anywhere.
#[derive(Default)]
struct Stillness(VecDeque<(f32, Vec3)>);

impl Stillness {
    /// Whether they've been within [`STUCK_WITHIN`] m of here for [`STUCK_FOR`] s, now
    /// that they're here.
    fn after(&mut self, seconds: f32, here: Vec3) -> bool {
        self.0.push_back((seconds, here));
        while (self.0.front()).is_some_and(|(at, _)| seconds - at > STUCK_FOR) {
            self.0.pop_front();
        }
        let long_enough = (self.0.front()).is_some_and(|(at, _)| seconds - at >= STUCK_FOR - 0.001);
        long_enough && (self.0.iter()).all(|(_, at)| at.distance(here) < STUCK_WITHIN)
    }
}

#[test]
fn standing_still_for_long_is_being_stuck() {
    let dt = 1.0 / 64.0;
    let mut stands = Stillness::default();
    let mut walks = Stillness::default();
    let mut paces = Stillness::default();
    let (mut stood, mut walked, mut paced) = (None, false, false);
    for tick in 0..64 * 12 {
        let seconds = tick as f32 * dt;
        if stands.after(seconds, Vec3::new(0.2, 0.0, 0.0)) && stood.is_none() {
            stood = Some(seconds);
        }
        walked |= walks.after(seconds, Vec3::X * seconds);
        // Back and forth over 2 m.
        paced |= paces.after(seconds, Vec3::X * (seconds * 2.0).sin());
    }
    let stood = stood.expect("standing still for 12 s");
    assert!((stood - STUCK_FOR).abs() < 0.05, "only after {stood} s");
    assert!(!walked, "walking at 1 m/s");
    assert!(paced, "pacing back and forth in one place");
}

/// How bots got stuck, and where.
#[derive(Debug, Clone)]
pub struct Stuck {
    pub place: String,
    pub seconds: f32,
}

/// A bot of a mixed match, and what it did besides killing and dying.
#[derive(Debug, Clone)]
pub struct Cast {
    who: Entity,
    level: &'static str,
    habit: Habit,
    alive: f32,
    seeing: f32,
    packs: u32,
    tally: crate::tally::Tally,
}

/// Everything about one match.
#[derive(Default)]
pub struct Record {
    /// Seconds of playing.
    pub length: f32,
    /// Or else they ran out of time.
    pub last_one_standing: bool,
    pub never_ended: bool,
    pub wounds: Vec<Wound>,
    pub began_at: u32,
    pub rate: f64,
    pub alive: f32,
    pub seeing: f32,
    pub stretches: Vec<f32>,
    pub first_sight: Vec<f32>,
    pub stuck: Vec<Stuck>,
    /// Seconds alive, by region and by structure.
    pub regions: HashMap<String, f32>,
    pub pieces: Vec<f32>,
    /// Of every kind of item, at each of its places.
    pub items_taken: [Vec<u32>; 4],
    pub tallies: Vec<crate::tally::Tally>,
    pub scores: Vec<(String, Score)>,
    /// When levels and habits are mixed.
    pub cast: Vec<Cast>,
    /// In the order they joined.
    pub players: Vec<Entity>,
}

impl Record {
    pub fn seconds(&self, tick: u32) -> f32 {
        (f64::from(tick.saturating_sub(self.began_at)) / self.rate) as f32
    }
}

/// The level and habit of each bot in mixed matches, so that every level meets every habit
/// equally often over 15 matches.
fn cast(seed: u64, bot: usize) -> (Skill, Habit) {
    let slot = seed as usize * PLAYERS + bot;
    let level = Skill::LEVELS[slot % Skill::LEVELS.len()].1;
    (level, Habit::ALL[slot % Habit::ALL.len()])
}

/// One match on the first map. With all bots of the middle level and without habits, unless
/// `mixed`.
fn play(seed: u64, cover: u8, tuning: &Tuning, mixed: bool) -> Record {
    let mut tuning = tuning.clone();
    tuning.cover = cover.into();
    let minds: Vec<Mind> = (0..PLAYERS)
        .map(|i| {
            let (skill, habit) = match mixed {
                true => cast(seed, i),
                false => (Skill::MIDDLE, Habit::None),
            };
            Mind {
                skill,
                habit,
                never: Never::default(),
                drifting: 0.0,
            }
        })
        .collect();
    play_on(&Map::default(), seed, &tuning, &minds, mixed)
}

/// What one of the bots is like.
#[derive(Debug, Clone, Copy)]
pub struct Mind {
    pub skill: Skill,
    pub habit: Habit,
    pub never: Never,
    /// In place of [`Tricks::drifting`](super::planner::Tricks::drifting).
    pub drifting: f32,
}

/// One match between these. `mixed` also notes who did what.
pub fn play_on(map: &Map, seed: u64, tuning: &Tuning, minds: &[Mind], mixed: bool) -> Record {
    let (map, tuning) = (map.clone(), tuning.clone());
    let cover = tuning.cover.round() as u8;
    let rate = TickRate::closest_to(tuning.tick_rate);
    let dt = rate.tick_length().as_secs_f32();
    let mut app = App::new();
    app.add_plugins((windowless::plugin, host::plugin, crate::game))
        .insert_resource(tuning.clone())
        .insert_resource(map.clone())
        .insert_resource(TimeUpdateStrategy::ManualDuration(rate.tick_length()))
        .init_resource::<Wounds>()
        .add_systems(FixedLast, note_wounds);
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
    // A real match, not practice.
    let shared = world
        .query_filtered::<Entity, With<Phase>>()
        .single(world)
        .unwrap();
    world
        .entity_mut(shared)
        .remove::<Practice>()
        .insert(Phase::Waiting);
    app.update();
    let world = app.world_mut();
    for _ in minds {
        world.run_system_cached(host::add_bot).unwrap();
    }
    world.flush();
    let mut bots: Vec<Entity> = world
        .query_filtered::<Entity, With<Bot>>()
        .iter(world)
        .collect();
    bots.sort();
    for (i, (bot, mind)) in bots.iter().zip(minds).enumerate() {
        let seed = seed * 101 + i as u64;
        let mut bot = world.entity_mut(*bot);
        bot.insert(super::mind_of(seed, mind.skill, mind.habit));
        let mut planner = bot.get_mut::<Planner>().unwrap();
        (planner.never, planner.drifting) = (mind.never, mind.drifting);
    }

    let places = Places::new(&map, cover);
    let mut record = Record {
        rate: rate.per_second(),
        pieces: vec![0.0; places.pieces.len()],
        items_taken: Item::ALL.map(|it| vec![0; map.places(it).len()]),
        players: bots,
        ..default()
    };
    let mut people: HashMap<Entity, Someone> = HashMap::default();
    let mut items = Items::default();
    let mut playing = false;
    let longest =
        (f64::from(tuning.countdown + tuning.match_minutes * 60.0) + 30.0) * rate.per_second();
    let mut ticks = 0.0;
    loop {
        app.update();
        ticks += 1.0;
        let world = app.world_mut();
        let phase = *world.query::<&Phase>().single(world).unwrap();
        let now = world.resource::<CurrentTick>().0;
        match phase {
            Phase::Playing { began_at, .. } if !playing => {
                playing = true;
                record.began_at = began_at;
                world.resource_mut::<Wounds>().0.clear();
            }
            Phase::Results { .. } if playing => break,
            Phase::Waiting if playing => break,
            _ => {}
        }
        if ticks > longest {
            record.never_ended = true;
            break;
        }
        if !playing {
            continue;
        }
        let seconds = record.seconds(now);
        let now_items = world.query::<&Items>().single(world).unwrap().clone();
        let taken: Vec<(Item, usize)> = (Item::ALL.into_iter())
            .flat_map(|item| {
                let both = items.spots(item).iter().zip(now_items.spots(item));
                let taken = both
                    .enumerate()
                    .filter(|(_, (was, is))| is.taken > was.taken);
                taken.map(move |(i, _)| (item, i)).collect::<Vec<_>>()
            })
            .collect();
        items = now_items;
        // By whoever is closest to it.
        let mut alive =
            world.query_filtered::<(Entity, &Position), (With<Player>, Without<Dead>)>();
        for (item, i) in taken {
            record.items_taken[item as usize][i] += 1;
            if item != Item::Health {
                continue;
            }
            let pack = map.standing(&map.health[i]);
            let taker = (alive.iter(world))
                .min_by(|a, b| a.1.distance(pack).total_cmp(&b.1.distance(pack)))
                .map(|it| it.0);
            if let Some(taker) = taker {
                people.entry(taker).or_default().packs += 1;
            }
        }

        let mut players =
            world.query_filtered::<(Entity, &Position, Has<Dead>, Option<&Senses>), With<Player>>();
        for (player, position, dead, senses) in players.iter(world) {
            let it = people.entry(player).or_default();
            assert!(
                position.0.is_finite(),
                "player {player} is at {}",
                position.0
            );
            if dead {
                it.end_stretch();
                it.life = None;
                it.saw_in_this_life = false;
                it.still = default();
                it.stuck = None;
                continue;
            }
            let life = it.life.map_or(0.0, |it| it + dt);
            it.life = Some(life);
            let sees = senses.is_some_and(|senses| senses.others.iter().any(|it| it.in_view > 0.0));
            it.alive += dt;
            record.alive += dt;
            *record.regions.entry(places.region(position.0)).or_default() += dt;
            if let Some(piece) = places.piece(position.0) {
                record.pieces[piece] += dt;
            }
            if sees {
                it.seeing += dt;
                record.seeing += dt;
                it.end_stretch();
                if !it.saw_in_this_life {
                    it.saw_in_this_life = true;
                    it.first_sight.push(life);
                }
            } else {
                it.unseen += dt;
            }
            match (it.still.after(seconds, position.0), it.stuck) {
                (true, Some(stuck)) => record.stuck[stuck].seconds += dt,
                (true, None) => {
                    it.stuck = Some(record.stuck.len());
                    record.stuck.push(Stuck {
                        place: places.name(position.0),
                        seconds: STUCK_FOR,
                    });
                }
                (false, _) => it.stuck = None,
            }
        }
        record.length = seconds;
    }

    let world = app.world_mut();
    record.wounds = world.resource::<Wounds>().0.clone();
    for it in people.values_mut() {
        it.end_stretch();
        record.stretches.append(&mut it.stretches);
        record.first_sight.append(&mut it.first_sight);
    }
    record.tallies = world.resource::<Tallies>().0.values().cloned().collect();
    if mixed {
        let mut bots = world.query::<(Entity, &Skill, &Habit)>();
        for (who, skill, habit) in bots.iter(world) {
            let someone = people.get(&who);
            record.cast.push(Cast {
                who,
                level: skill.name(),
                habit: *habit,
                alive: someone.map_or(0.0, |it| it.alive),
                seeing: someone.map_or(0.0, |it| it.seeing),
                packs: someone.map_or(0, |it| it.packs),
                tally: (world.resource::<Tallies>().0.get(&who).cloned()).unwrap_or_default(),
            });
        }
    }
    record.scores = world
        .query_filtered::<(&Name, &Score), With<Player>>()
        .iter(world)
        .map(|(name, score)| (name.to_string(), *score))
        .collect();
    let standing = record.scores.iter().filter(|(_, it)| it.lives > 0).count();
    record.last_one_standing = standing < 2;
    record
}

/// The value that this part of them is below, such as 0.5 for the median.
pub fn part(values: &[f32], part: f32) -> f32 {
    if values.is_empty() {
        return f32::NAN;
    }
    let mut values = values.to_vec();
    values.sort_by(f32::total_cmp);
    values[((values.len() - 1) as f32 * part).round() as usize]
}

/// All the matches with one `cover`.
struct Version {
    cover: u8,
    records: Vec<Record>,
    crashed: Vec<(u64, String)>,
    places: Places,
}

impl Version {
    fn each<T>(&self, of: impl Fn(&Record) -> T) -> Vec<T> {
        self.records.iter().map(of).collect()
    }

    fn all<T: Clone>(&self, of: impl Fn(&Record) -> &[T]) -> Vec<T> {
        self.records.iter().flat_map(|it| of(it).to_vec()).collect()
    }

    fn sum(&self, of: impl Fn(&Record) -> f32) -> f32 {
        self.records.iter().map(of).sum()
    }

    fn minutes(&self) -> f32 {
        self.sum(|it| it.length) / 60.0
    }

    fn wounds(&self) -> impl Iterator<Item = (&Record, &Wound)> {
        (self.records.iter()).flat_map(|record| record.wounds.iter().map(move |it| (record, it)))
    }

    fn used(&self, weapon: Weapon) -> Used {
        let mut sum = Used::default();
        for tally in self.records.iter().flat_map(|it| &it.tallies) {
            let used = match weapon {
                Weapon::RocketLauncher => tally.rockets,
                Weapon::Shotgun => tally.shotgun,
                Weapon::Revolver => tally.revolver,
                Weapon::Hammer => tally.hammer,
            };
            sum.shots += used.shots;
            sum.damage += used.damage;
            sum.kills += used.kills;
        }
        sum
    }

    /// Seconds of the match until someone first hurt someone else.
    fn first_hits(&self) -> Vec<f32> {
        self.each(|record| {
            (record.wounds.iter())
                .find(|it| it.by_another())
                .map_or(record.length, |it| record.seconds(it.tick))
        })
    }

    /// Stretches of at least [`LULL`] seconds in which nobody hurt anybody.
    fn lulls(&self) -> Vec<f32> {
        let mut lulls = vec![];
        for record in &self.records {
            let mut last = 0.0;
            let times = (record.wounds.iter())
                .filter(|it| it.by_another())
                .map(|it| record.seconds(it.tick))
                .chain([record.length]);
            for time in times {
                if time - last >= LULL {
                    lulls.push(time - last);
                }
                last = time;
            }
        }
        lulls
    }
}

pub fn number(name: &str, default: f32) -> f32 {
    std::env::var(name)
        .ok()
        .and_then(|it| it.parse().ok())
        .unwrap_or(default)
}

#[test]
#[ignore = "plays whole matches, for a report"]
fn bots_play_each_other() {
    let matches = number("ORBIFRAG_MATCHES", 4.0) as u64;
    let covers: Vec<u8> = std::env::var("ORBIFRAG_COVERS")
        .unwrap_or("1,2,3".into())
        .split(',')
        .filter_map(|it| it.trim().parse().ok())
        .filter(|it| *it <= MOST_COVER)
        .collect();
    let mut tuning = Tuning::default();
    let problems = config::read(&mut tuning, include_str!("../../../server.toml"));
    assert!(problems.is_empty(), "{problems:?}");
    tuning.match_minutes = number("ORBIFRAG_MATCH_MINUTES", tuning.match_minutes);
    let mixed = number("ORBIFRAG_MIXED", 15.0) as u64;
    let usual_cover = tuning.cover.round() as u8;

    let started = std::time::Instant::now();
    let (versions, mixed) = std::thread::scope(|scope| {
        let start = |seed, cover, mixed| {
            let tuning = &tuning;
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(scope, move || play(seed, cover, tuning, mixed))
                .unwrap()
        };
        let mixed: Vec<_> = (0..mixed)
            .map(|seed| (usual_cover, seed, start(seed, usual_cover, true)))
            .collect();
        let games: Vec<_> = (covers.iter())
            .flat_map(|cover| (0..matches).map(move |seed| (*cover, seed)))
            .map(|(cover, seed)| (cover, seed, start(seed, cover, false)))
            .collect();
        let mut versions: Vec<Version> = (covers.iter())
            .map(|cover| Version {
                cover: *cover,
                records: vec![],
                crashed: vec![],
                places: Places::new(&Map::default(), *cover),
            })
            .collect();
        let mut mixed_version = Version {
            cover: usual_cover,
            records: vec![],
            crashed: vec![],
            places: Places::new(&Map::default(), usual_cover),
        };
        let all = (games.into_iter())
            .map(|it| (false, it))
            .chain(mixed.into_iter().map(|it| (true, it)));
        for (mixed, (cover, seed, game)) in all {
            let version = match mixed {
                true => &mut mixed_version,
                false => versions.iter_mut().find(|it| it.cover == cover).unwrap(),
            };
            match game.join() {
                Ok(record) => version.records.push(record),
                Err(panic) => {
                    let why = (panic.downcast_ref::<String>().cloned())
                        .or(panic.downcast_ref::<&str>().map(|it| (*it).to_owned()))
                        .unwrap_or_default();
                    version.crashed.push((seed, why));
                }
            }
        }
        (versions, mixed_version)
    });
    let played: f32 = versions.iter().chain([&mixed]).map(|it| it.minutes()).sum();
    let mut report = write(&versions, &tuning, started.elapsed().as_secs_f32(), played);
    if !mixed.records.is_empty() || !mixed.crashed.is_empty() {
        report += &write_cast(&mixed, &tuning);
    }
    let folder = std::path::Path::new("../target/reports");
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("bots.md"), &report).unwrap();
    print!("{report}");
}

/// A row for each thing, a column for each version.
fn row(report: &mut String, what: &str, versions: &[Version], of: impl Fn(&Version) -> String) {
    let cells: Vec<String> = versions.iter().map(of).collect();
    writeln!(report, "| {what} | {} |", cells.join(" | ")).unwrap();
}

fn header(report: &mut String, first: &str, versions: &[Version]) {
    let covers: Vec<String> = versions
        .iter()
        .map(|it| format!("cover {}", it.cover))
        .collect();
    writeln!(report, "| {first} | {} |", covers.join(" | ")).unwrap();
    writeln!(report, "|---|{}", "---|".repeat(versions.len())).unwrap();
}

pub fn percent(part: f32, whole: f32) -> String {
    if whole <= 0.0 {
        "–".into()
    } else {
        // An empty sum is -0.
        format!("{:.0}%", part / whole * 100.0 + 0.0)
    }
}

/// Or a dash, if there was nothing to measure.
fn seconds(value: f32, digits: usize) -> String {
    if value.is_nan() {
        "–".into()
    } else {
        format!("{value:.digits$} s")
    }
}

/// The most of each, as a list.
fn most(counts: impl Iterator<Item = (String, f32)>, how_many: usize, unit: &str) -> String {
    let mut sums: HashMap<String, f32> = HashMap::default();
    for (what, count) in counts {
        *sums.entry(what).or_default() += count;
    }
    let mut sums: Vec<_> = sums.into_iter().collect();
    sums.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut list = String::new();
    for (what, count) in sums.into_iter().take(how_many) {
        writeln!(list, "- {count:.0}{unit} {what}").unwrap();
    }
    list
}

fn write(versions: &[Version], tuning: &Tuning, took: f32, played: f32) -> String {
    let mut r = String::new();
    let matches = versions
        .first()
        .map_or(0, |it| it.records.len() + it.crashed.len());
    writeln!(r, "# Bots against bots\n").unwrap();
    writeln!(
        r,
        "{PLAYERS} bots of the middle level and without habits, {matches} matches for each version of \
         the map, {} minutes and {} lives each, with `server.toml` as it is. {played:.0} minutes of \
         play in {took:.0} s, with the matches at the end.\n",
        tuning.match_minutes, tuning.lives
    )
    .unwrap();
    let crashes: Vec<String> = (versions.iter())
        .flat_map(|version| {
            (version.crashed.iter())
                .map(move |(seed, why)| format!("- cover {}, match {seed}: {why}", version.cover))
        })
        .collect();
    if crashes.is_empty() {
        writeln!(r, "No crashes.\n").unwrap();
    } else {
        writeln!(r, "**Crashes:**\n\n{}\n", crashes.join("\n")).unwrap();
    }

    writeln!(r, "## Matches\n").unwrap();
    header(&mut r, "", versions);
    row(&mut r, "Ended with one left", versions, |v| {
        let ended = v.records.iter().filter(|it| it.last_one_standing).count();
        format!("{ended} of {}", v.records.len())
    });
    row(&mut r, "Never ended", versions, |v| {
        v.records
            .iter()
            .filter(|it| it.never_ended)
            .count()
            .to_string()
    });
    row(&mut r, "Length, median", versions, |v| {
        seconds(part(&v.each(|it| it.length), 0.5), 0)
    });
    row(&mut r, "Kills a minute", versions, |v| {
        let kills = v.wounds().filter(|(_, it)| it.killed).count();
        format!("{:.1}", kills as f32 / v.minutes())
    });
    row(&mut r, "Lives left by the winner, median", versions, |v| {
        let best = v.each(|it| {
            (it.scores.iter())
                .map(|(_, s)| s.lives as f32)
                .fold(0.0, f32::max)
        });
        format!("{:.0}", part(&best, 0.5))
    });

    writeln!(r, "\n## Finding each other\n").unwrap();
    header(&mut r, "", versions);
    row(&mut r, "First hit of the match, median", versions, |v| {
        seconds(part(&v.first_hits(), 0.5), 1)
    });
    row(&mut r, "Time alive with someone in view", versions, |v| {
        percent(v.sum(|it| it.seeing), v.sum(|it| it.alive))
    });
    row(
        &mut r,
        "After appearing, until seeing someone: median",
        versions,
        |v| seconds(part(&v.all(|it| &it.first_sight), 0.5), 1),
    );
    row(&mut r, "Seeing nobody: median stretch", versions, |v| {
        seconds(part(&v.all(|it| &it.stretches), 0.5), 1)
    });
    row(
        &mut r,
        "Seeing nobody: 1 in 10 longer than",
        versions,
        |v| seconds(part(&v.all(|it| &it.stretches), 0.9), 1),
    );
    row(&mut r, "Seeing nobody: longest", versions, |v| {
        seconds(part(&v.all(|it| &it.stretches), 1.0), 0)
    });
    row(
        &mut r,
        &format!("Lulls of {LULL:.0} s without a hit, a match"),
        versions,
        |v| format!("{:.1}", v.lulls().len() as f32 / v.records.len() as f32),
    );
    row(&mut r, "Longest lull", versions, |v| {
        seconds(part(&v.lulls(), 1.0), 0)
    });

    writeln!(r, "\n## Weapons\n").unwrap();
    writeln!(
        r,
        "Hits are damage over the most that the shots could have done. Distance is between \
         killer and victim, at the kill.\n"
    )
    .unwrap();
    header(&mut r, "", versions);
    let most_damage = [
        tuning.rocket_damage,
        tuning.shotgun_damage * 12.0,
        tuning.revolver_damage,
        tuning.hammer_damage * tuning.hammer_swing,
    ];
    for weapon in Weapon::ALL {
        let name = match weapon {
            Weapon::RocketLauncher => "Rockets",
            Weapon::Shotgun => "Shotgun",
            Weapon::Revolver => "Revolver",
            Weapon::Hammer => "Sledgehammer",
        };
        row(&mut r, &format!("{name}: kills"), versions, |v| {
            let all: u32 = Weapon::ALL.iter().map(|it| v.used(*it).kills).sum();
            let used = v.used(weapon);
            format!(
                "{} ({})",
                used.kills,
                percent(used.kills as f32, all as f32)
            )
        });
        row(&mut r, &format!("{name}: damage"), versions, |v| {
            let all: f32 = Weapon::ALL.iter().map(|it| v.used(*it).damage).sum();
            percent(v.used(weapon).damage, all)
        });
        row(
            &mut r,
            &format!("{name}: shots a minute, each bot"),
            versions,
            |v| {
                let alive = v.sum(|it| it.alive) / 60.0;
                format!("{:.1}", v.used(weapon).shots as f32 / alive)
            },
        );
        row(&mut r, &format!("{name}: hits"), versions, |v| {
            let used = v.used(weapon);
            percent(
                used.damage,
                used.shots as f32 * most_damage[weapon as usize],
            )
        });
        row(
            &mut r,
            &format!("{name}: kill distance, median"),
            versions,
            |v| {
                let distances: Vec<f32> = (v.wounds())
                    .filter(|(_, it)| {
                        it.killed && it.by_another() && it.weapon == Some(weapon) && !it.lost
                    })
                    .filter_map(|(_, it)| Some(it.attacker_at?.distance(it.victim_at)))
                    .collect();
                format!("{:.0} m", part(&distances, 0.5))
            },
        );
    }

    writeln!(r, "\n## Deaths\n").unwrap();
    header(&mut r, "", versions);
    let deaths = |v: &Version, how: fn(&Wound) -> bool| {
        let all = v.wounds().filter(|(_, it)| it.killed).count();
        let these = v.wounds().filter(|(_, it)| it.killed && how(it)).count();
        format!("{these} ({})", percent(these as f32, all as f32))
    };
    row(&mut r, "By others", versions, |v| {
        deaths(v, |it| it.by_another() && !it.lost)
    });
    row(&mut r, "Knocked out of the arena", versions, |v| {
        deaths(v, |it| it.lost && it.by_another())
    });
    row(&mut r, "Drifted out alone", versions, |v| {
        deaths(v, |it| it.lost && !it.by_another())
    });
    row(&mut r, "Own rocket", versions, |v| {
        deaths(v, |it| !it.lost && it.attacker == Some(it.victim))
    });
    row(
        &mut r,
        "Rocket jumps that didn't kill, a minute",
        versions,
        |v| {
            let jumps: u32 = v
                .records
                .iter()
                .flat_map(|it| &it.tallies)
                .map(|it| it.rocket_jumps)
                .sum();
            format!("{:.1}", jumps as f32 / v.minutes())
        },
    );
    for version in versions {
        writeln!(r, "\nWhere people died with cover {}:\n", version.cover).unwrap();
        let places = (version.wounds())
            .filter(|(_, it)| it.killed && !it.lost)
            .map(|(_, it)| (version.places.name(it.victim_at), 1.0));
        r += &most(places, 8, "");
        let regions = (version.wounds())
            .filter(|(_, it)| it.killed && !it.lost)
            .map(|(_, it)| (version.places.region(it.victim_at), 1.0));
        let regions = most(regions, 10, "");
        writeln!(
            r,
            "\nBy asteroid: {}",
            regions
                .trim()
                .replace("\n- ", ", ")
                .trim_start_matches("- ")
        )
        .unwrap();
    }

    writeln!(r, "\n## Where they spend their time\n").unwrap();
    let mut regions: Vec<String> = (versions.iter())
        .flat_map(|v| v.records.iter().flat_map(|it| it.regions.keys().cloned()))
        .collect();
    regions.sort();
    regions.dedup();
    header(&mut r, "Alive, near", versions);
    for region in &regions {
        row(&mut r, region, versions, |v| {
            percent(
                v.sum(|it| it.regions.get(region).copied().unwrap_or(0.0)),
                v.sum(|it| it.alive),
            )
        });
    }
    writeln!(r).unwrap();
    header(&mut r, "Items taken, a match", versions);
    let map = Map::default();
    let places = (Item::ALL.into_iter())
        .flat_map(|item| (map.places(item).iter().enumerate()).map(move |(i, it)| (item, i, it)));
    for (item, i, place) in places {
        let [latitude, longitude] = place.at;
        let on = short(&place.on);
        let name = format!("{item:?}, {on} [{latitude:.0}, {longitude:.0}]");
        row(&mut r, &name, versions, |v| {
            let taken: u32 = v
                .records
                .iter()
                .map(|it| it.items_taken[item as usize][i])
                .sum();
            format!("{:.1}", taken as f32 / v.records.len() as f32)
        });
    }
    for version in versions {
        let alive = version.sum(|it| it.alive);
        let time = |i: usize| version.sum(|it| it.pieces[i]);
        let mut pieces: Vec<(usize, f32)> = (0..version.places.pieces.len())
            .map(|i| (i, time(i)))
            .collect();
        pieces.sort_by(|a, b| b.1.total_cmp(&a.1));
        writeln!(
            r,
            "\nWith cover {}, {} structures. Of the time alive, within {AT_A_PIECE:.0} m of one: {}. Floating ones: {}.\n",
            version.cover,
            pieces.len(),
            percent(pieces.iter().map(|it| it.1).sum(), alive),
            percent(
                (pieces.iter()).filter(|(i, _)| version.places.pieces[*i].2).map(|it| it.1).sum(),
                alive
            ),
        )
        .unwrap();
        writeln!(r, "Most used:\n").unwrap();
        for (i, seconds) in pieces.iter().take(5) {
            writeln!(
                r,
                "- {} ({})",
                version.places.pieces[*i].0,
                percent(*seconds, alive)
            )
            .unwrap();
        }
        let unused: Vec<&str> = (pieces.iter())
            .filter(|(_, seconds)| *seconds < alive * 0.001)
            .map(|(i, _)| version.places.pieces[*i].0.as_str())
            .collect();
        if unused.is_empty() {
            writeln!(r, "\nEvery one gets used.").unwrap();
        } else {
            writeln!(r, "\nHardly ever (under 0.1%): {}.", unused.join("; ")).unwrap();
        }
    }

    writeln!(r, "\n## Getting stuck\n").unwrap();
    writeln!(
        r,
        "Staying within {STUCK_WITHIN:.0} m for {STUCK_FOR:.0} s or more, alive, whether fighting or not.\n"
    )
    .unwrap();
    header(&mut r, "", versions);
    row(&mut r, "Times, a match", versions, |v| {
        let times: usize = v.records.iter().map(|it| it.stuck.len()).sum();
        format!("{:.1}", times as f32 / v.records.len() as f32)
    });
    row(&mut r, "Of the time alive", versions, |v| {
        percent(
            v.sum(|it| it.stuck.iter().map(|it| it.seconds).sum()),
            v.sum(|it| it.alive),
        )
    });
    row(&mut r, "Longest", versions, |v| {
        let all: Vec<f32> = v.all(|it| &it.stuck).iter().map(|it| it.seconds).collect();
        seconds(part(&all, 1.0), 0)
    });
    for version in versions {
        let stuck = (version.records.iter())
            .flat_map(|it| &it.stuck)
            .map(|it| (it.place.clone(), it.seconds));
        let list = most(stuck, 6, " s");
        if !list.is_empty() {
            writeln!(
                r,
                "\nWhere, with cover {}, in seconds altogether:\n\n{list}",
                version.cover
            )
            .unwrap();
        }
    }

    writeln!(r, "\n## Moving\n").unwrap();
    header(&mut r, "", versions);
    let tallies = |v: &Version| {
        v.records
            .iter()
            .flat_map(|it| &it.tallies)
            .cloned()
            .collect::<Vec<_>>()
    };
    row(&mut r, "Boots off", versions, |v| {
        let all = tallies(v);
        percent(
            all.iter().map(|it| it.boots_off).sum(),
            all.iter().map(|it| it.alive).sum(),
        )
    });
    row(&mut r, "Average speed", versions, |v| {
        let all = tallies(v);
        let alive: f32 = all.iter().map(|it| it.alive).sum();
        format!(
            "{:.1} m/s",
            all.iter().map(|it| it.travelled).sum::<f32>() / alive
        )
    });
    row(&mut r, "Top speed, median of the bots", versions, |v| {
        let tops: Vec<f32> = tallies(v).iter().map(|it| it.top_speed).collect();
        format!("{:.0} m/s", part(&tops, 0.5))
    });
    row(&mut r, "Jump pak bursts a minute", versions, |v| {
        let all = tallies(v);
        let alive: f32 = all.iter().map(|it| it.alive).sum();
        format!(
            "{:.1}",
            all.iter().map(|it| it.bursts).sum::<u32>() as f32 / alive * 60.0
        )
    });
    row(&mut r, "Grapple hooks a minute", versions, |v| {
        let all = tallies(v);
        let alive: f32 = all.iter().map(|it| it.alive).sum();
        format!(
            "{:.1}",
            all.iter().map(|it| it.hooks).sum::<u32>() as f32 / alive * 60.0
        )
    });
    row(&mut r, "On the rope", versions, |v| {
        let all = tallies(v);
        percent(
            all.iter().map(|it| it.on_the_rope).sum(),
            all.iter().map(|it| it.alive).sum(),
        )
    });
    r
}

/// What one bot did in a mixed match, from what happened.
#[derive(Default, Clone)]
struct Deeds {
    alive: f32,
    seeing: f32,
    packs: u32,
    kills: u32,
    deaths: u32,
    /// Of whoever killed it last.
    revenge: u32,
    by_weapon: [u32; Weapon::ALL.len()],
    distances: Vec<f32>,
    /// Damage done, and the most that the shots could have done.
    damage: f32,
    most: f32,
}

impl Deeds {
    fn add(&mut self, other: &Deeds) {
        self.alive += other.alive;
        self.seeing += other.seeing;
        self.packs += other.packs;
        self.kills += other.kills;
        self.deaths += other.deaths;
        self.revenge += other.revenge;
        for (sum, it) in self.by_weapon.iter_mut().zip(other.by_weapon) {
            *sum += it;
        }
        self.distances.extend(&other.distances);
        self.damage += other.damage;
        self.most += other.most;
    }
}

fn deeds(record: &Record, tuning: &Tuning) -> Vec<(&'static str, Habit, Deeds)> {
    let most_damage = [
        tuning.rocket_damage,
        tuning.shotgun_damage * 12.0,
        tuning.revolver_damage,
        tuning.hammer_damage * tuning.hammer_swing,
    ];
    let mut last_killer: HashMap<Entity, Entity> = HashMap::default();
    let mut all: HashMap<Entity, Deeds> = HashMap::default();
    for wound in record.wounds.iter().filter(|it| it.killed) {
        all.entry(wound.victim).or_default().deaths += 1;
        let Some(killer) = wound.attacker.filter(|_| wound.by_another()) else {
            continue;
        };
        let deeds = all.entry(killer).or_default();
        deeds.kills += 1;
        if last_killer.get(&killer) == Some(&wound.victim) {
            deeds.revenge += 1;
        }
        if let Some(weapon) = wound.weapon.filter(|_| !wound.lost) {
            deeds.by_weapon[weapon as usize] += 1;
            if let Some(from) = wound.attacker_at {
                deeds.distances.push(from.distance(wound.victim_at));
            }
        }
        last_killer.insert(wound.victim, killer);
    }
    (record.cast.iter())
        .map(|cast| {
            let mut deeds = all.remove(&cast.who).unwrap_or_default();
            deeds.alive = cast.alive;
            deeds.seeing = cast.seeing;
            deeds.packs = cast.packs;
            for (i, used) in [cast.tally.rockets, cast.tally.shotgun, cast.tally.revolver]
                .into_iter()
                .enumerate()
            {
                deeds.damage += used.damage;
                deeds.most += used.shots as f32 * most_damage[i];
            }
            (cast.level, cast.habit, deeds)
        })
        .collect()
}

fn write_cast(mixed: &Version, tuning: &Tuning) -> String {
    let mut r = String::new();
    writeln!(
        r,
        "\n## Levels and habits\n\n{} more matches with cover {}, of four bots that differ. Over 15 \
         matches, every level meets every habit equally often.\n",
        mixed.records.len() + mixed.crashed.len(),
        mixed.cover,
    )
    .unwrap();
    for (seed, why) in &mixed.crashed {
        writeln!(r, "**Crashed:** match {seed}: {why}\n").unwrap();
    }
    let all: Vec<_> = mixed
        .records
        .iter()
        .flat_map(|it| deeds(it, tuning))
        .collect();
    let sum = |which: &dyn Fn(&'static str, Habit) -> bool| {
        let mut sum = Deeds::default();
        let mut bots = 0;
        for (level, habit, deeds) in &all {
            if which(level, *habit) {
                sum.add(deeds);
                bots += 1;
            }
        }
        (bots, sum)
    };
    let per_ten = |count: u32, deeds: &Deeds| format!("{:.1}", count as f32 / deeds.alive * 600.0);
    let ratio = |deeds: &Deeds| format!("{:.2}", deeds.kills as f32 / deeds.deaths.max(1) as f32);

    writeln!(
        r,
        "| Level | Bots | Kills a death | Kills in 10 min alive | Deaths in 10 min alive | Hits |"
    )
    .unwrap();
    writeln!(r, "|---|---|---|---|---|---|").unwrap();
    for (name, _) in Skill::LEVELS {
        let (bots, deeds) = sum(&|level, _| level == name);
        writeln!(
            r,
            "| {name} | {bots} | {} | {} | {} | {} |",
            ratio(&deeds),
            per_ten(deeds.kills, &deeds),
            per_ten(deeds.deaths, &deeds),
            percent(deeds.damage, deeds.most),
        )
        .unwrap();
    }

    writeln!(
        r,
        "\nEach habit should stand out in its own column: Grudge in revenge, Brawler in shotgun kills \
         and short distances, Marksman in revolver kills and long ones, Careful in health packs, \
         and the Rocketeer in rocket kills.\n"
    )
    .unwrap();
    writeln!(
        r,
        "| Habit | Kills a death | Revenge | Shotgun kills | Revolver kills | Rocket kills | Hammer kills | Kill distance | Packs in 10 min alive | Someone in view |"
    )
    .unwrap();
    writeln!(r, "|---|---|---|---|---|---|---|---|---|---|").unwrap();
    let habits = Habit::ALL.map(|it| (format!("{it:?}"), Some(it)));
    for (name, which) in habits.into_iter().chain([("Everyone".to_owned(), None)]) {
        let (_, deeds) = sum(&|_, habit| which.is_none_or(|it| it == habit));
        let weapon_kills: u32 = deeds.by_weapon.iter().sum();
        writeln!(
            r,
            "| {name} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            ratio(&deeds),
            percent(deeds.revenge as f32, deeds.kills as f32),
            percent(
                deeds.by_weapon[Weapon::Shotgun as usize] as f32,
                weapon_kills as f32
            ),
            percent(
                deeds.by_weapon[Weapon::Revolver as usize] as f32,
                weapon_kills as f32
            ),
            percent(
                deeds.by_weapon[Weapon::RocketLauncher as usize] as f32,
                weapon_kills as f32
            ),
            percent(
                deeds.by_weapon[Weapon::Hammer as usize] as f32,
                weapon_kills as f32
            ),
            seconds(part(&deeds.distances, 0.5), 0).replace(" s", " m"),
            per_ten(deeds.packs, &deeds),
            percent(deeds.seeing, deeds.alive),
        )
        .unwrap();
    }
    r
}
