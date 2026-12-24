//! A tournament of bots, one against one, to find out which map makes the best duel. Two
//! equal bots win half of their matches on any map, so four different ones play:
//!
//! | | Uses gravity | Always has its boots on |
//! |---|---|---|
//! | Good aim | Ace | Shooter |
//! | Bad aim | Flyer | Beginner |
//!
//! Whoever always has its boots on still does everything else, from jumping to the grapple, but
//! never flies freely. So the difference is knowing when to let go. Everyone meets everyone, as often
//! on one side as on the other. Two equal ones of the middle level play too, for the pace.
//!
//! Those who fly don't do it like the bots in the game, who drift in plain sight and lose to
//! whoever keeps their boots on. They know that a straight line is easy to hit
//! ([`Tricks::drifting`](super::planner::Tricks::drifting)).
//!
//! The maps were tried out and changed with other chances first. What decides was fixed before
//! the matches that count:
//! 1. Whatever is broken is out: matches that crash or never end, more than 2% of the time
//!    stuck, more than 5% of the deaths lost in space, or more than 5 s (median) from
//!    appearing to seeing the other.
//! 2. *Aim* is the share of the kills that the better aim gets if everything else is the same.
//!    *Gravity* is the same for whoever uses it. The smaller one of these is the map's score,
//!    because both should count.
//! 3. If two are closer than they can be told apart, Shooter against Flyer decides: the
//!    closer to half, the better the two make up for each other.
//!
//! `ORBIFRAG_MAPS=hourglass,arch cargo test --release -p orbifrag-core duel_tournament -- --ignored --nocapture`
//!
//! Reads the maps from `maps/`, so they can change without building anything again. Writes
//! `target/reports/duels.md`. `ORBIFRAG_MATCHES` sets how many for each pair and map (4),
//! `ORBIFRAG_SEED` where the chances start, `ORBIFRAG_THREADS` how many at once (12), and
//! `ORBIFRAG_PAIRS` which pairs ("0,1,2,3,4,5,6").

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use super::{
    fighter::{Habit, Skill},
    planner::Never,
    report::{Mind, Record, number, part, percent, play_on},
};
use crate::{config, map::Map, tuning::Tuning};

const GOOD: Skill = with_aim_of(Skill::HARD);
const BAD: Skill = with_aim_of(Skill::EASY);

/// The middle level in everything else.
const fn with_aim_of(skill: Skill) -> Skill {
    Skill {
        first_error: skill.first_error,
        best_error: skill.best_error,
        settles_in: skill.settles_in,
        ..Skill::MIDDLE
    }
}

const fn who(skill: Skill, never: Never) -> Mind {
    Mind {
        skill,
        habit: Habit::None,
        never,
        drifting: 1.0,
    }
}

const FREE: Never = Never {
    boots_off: false,
    grapple: false,
    shooting: false,
};
const BOOTS_ON: Never = Never {
    boots_off: true,
    ..FREE
};

const ACE: (&str, Mind) = ("Ace", who(GOOD, FREE));
const SHOOTER: (&str, Mind) = ("Shooter", who(GOOD, BOOTS_ON));
const FLYER: (&str, Mind) = ("Flyer", who(BAD, FREE));
const BEGINNER: (&str, Mind) = ("Beginner", who(BAD, BOOTS_ON));
const EQUAL: (&str, Mind) = ("Equal", who(Skill::MIDDLE, FREE));

/// Without one of these each, to see what it is worth.
const NO_GRAPPLE: (&str, Mind) = (
    "No grapple",
    who(
        Skill::MIDDLE,
        Never {
            grapple: true,
            ..FREE
        },
    ),
);
const NO_SHOTS: (&str, Mind) = (
    "No shots to move",
    who(
        Skill::MIDDLE,
        Never {
            shooting: true,
            ..FREE
        },
    ),
);

/// As in the game, where they don't mind drifting in plain sight.
const TODAYS: (&str, Mind) = {
    let mut mind = who(Skill::MIDDLE, FREE);
    mind.drifting = 0.0;
    ("Today's", mind)
};

const PAIRS: [[(&str, Mind); 2]; 10] = [
    // Aim, twice.
    [ACE, FLYER],
    [SHOOTER, BEGINNER],
    // Gravity, twice.
    [ACE, SHOOTER],
    [FLYER, BEGINNER],
    // One against the other.
    [SHOOTER, FLYER],
    [ACE, BEGINNER],
    // For the pace.
    [EQUAL, EQUAL],
    // Only if asked for.
    [EQUAL, NO_GRAPPLE],
    [EQUAL, NO_SHOTS],
    [EQUAL, TODAYS],
];
const AIM: [usize; 2] = [0, 1];
const GRAVITY: [usize; 2] = [2, 3];
const CROSSED: usize = 4;
const MIRROR: usize = 6;

/// What came of one match, for the first of the pair and the second.
struct Match {
    record: Record,
    kills: [f32; 2],
    won: f32,
    /// Who killed the other, one after the other.
    order: Vec<usize>,
}

impl Match {
    fn new(record: Record, swapped: bool) -> Self {
        let mut players = record.players.clone();
        if swapped {
            players.reverse();
        }
        let killers = (record.wounds.iter())
            .filter(|it| it.killed && it.by_another())
            .filter_map(|it| players.iter().position(|who| Some(*who) == it.attacker));
        let order: Vec<usize> = killers.collect();
        let kills = [0, 1].map(|who| order.iter().filter(|it| **it == who).count() as f32);
        let won = match kills[0].total_cmp(&kills[1]) {
            std::cmp::Ordering::Greater => 1.0,
            std::cmp::Ordering::Equal => 0.5,
            std::cmp::Ordering::Less => 0.0,
        };
        Self {
            record,
            kills,
            won,
            order,
        }
    }

    /// Of the first one, from 0 to 1.
    fn share(&self) -> f32 {
        self.kills[0] / (self.kills[0] + self.kills[1]).max(1.0)
    }
}

/// The average and how far off it may be: twice its standard error.
fn average(values: &[f32]) -> (f32, f32) {
    let count = values.len().max(1) as f32;
    let mean = values.iter().sum::<f32>() / count;
    let spread = values.iter().map(|it| (it - mean).powi(2)).sum::<f32>();
    (mean, 2.0 * (spread / (count - 1.0).max(1.0) / count).sqrt())
}

/// Everything on one map.
struct Course {
    name: String,
    map: Map,
    pairs: Vec<Vec<Match>>,
    crashed: Vec<String>,
}

impl Course {
    fn all(&self) -> impl Iterator<Item = &Match> {
        self.pairs.iter().flatten()
    }

    /// The share of the kills that the first ones of these pairs got.
    fn share(&self, pairs: &[usize]) -> (f32, f32) {
        let shares = pairs
            .iter()
            .flat_map(|it| self.pairs[*it].iter().map(Match::share));
        average(&shares.collect::<Vec<_>>())
    }

    fn sum(&self, of: impl Fn(&Record) -> f32) -> f32 {
        self.all().map(|it| of(&it.record)).sum()
    }

    fn collected(&self, of: impl Fn(&Record) -> Vec<f32>) -> Vec<f32> {
        self.all().flat_map(|it| of(&it.record)).collect()
    }

    /// Of all deaths, the part that were like this.
    fn deaths(&self, like: impl Fn(&super::report::Wound) -> bool) -> f32 {
        let deaths = |record: &Record| record.wounds.iter().filter(|it| it.killed).count() as f32;
        let these = |record: &Record| {
            let these = record.wounds.iter().filter(|it| it.killed && like(it));
            these.count() as f32
        };
        self.sum(these) / self.sum(deaths).max(1.0)
    }

    fn stuck(&self) -> f32 {
        self.sum(|it| it.stuck.iter().map(|it| it.seconds).sum()) / self.sum(|it| it.alive)
    }

    fn first_sight(&self) -> f32 {
        part(&self.collected(|it| it.first_sight.clone()), 0.5)
    }

    fn broken(&self) -> Vec<&'static str> {
        let never_ended = self.all().any(|it| it.record.never_ended);
        [
            (!self.crashed.is_empty(), "crashes"),
            (never_ended, "never ends"),
            (self.stuck() > 0.02, "stuck"),
            (self.deaths(|it| it.lost) > 0.05, "lost in space"),
            (self.first_sight() > 5.0, "hard to find each other"),
        ]
        .into_iter()
        .filter_map(|(is, what)| is.then_some(what))
        .collect()
    }

    /// How high above the ground.
    fn height(&self, place: bevy::math::Vec3) -> f32 {
        self.map.describe(place).height
    }
}

fn load(name: &str) -> Map {
    let path = match name {
        "arch" => "../map.toml".into(),
        name => format!("../maps/{name}.toml"),
    };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|why| panic!("{path}: {why}"));
    Map::read(&text).unwrap_or_else(|why| panic!("{path}: {why}"))
}

#[test]
#[ignore = "plays hundreds of matches"]
fn duel_tournament() {
    let list = |name: &str, usual: &str| -> Vec<String> {
        let list = std::env::var(name).unwrap_or(usual.into());
        list.split(',').map(|it| it.trim().to_owned()).collect()
    };
    let names = list("ORBIFRAG_MAPS", "hourglass,perigee,spindle,arch,two_worlds");
    let pairs = list("ORBIFRAG_PAIRS", "0,1,2,3,4,5,6");
    let pairs: Vec<usize> = pairs.iter().map(|it| it.parse().unwrap()).collect();
    let matches = number("ORBIFRAG_MATCHES", 4.0) as u64;
    let first_seed = number("ORBIFRAG_SEED", 0.0) as u64;
    let threads = number("ORBIFRAG_THREADS", 12.0) as usize;
    let mut tuning = Tuning::default();
    let problems = config::read(&mut tuning, include_str!("../../../server.toml"));
    assert!(problems.is_empty(), "{problems:?}");

    let mut courses: Vec<Course> = (names.iter())
        .map(|name| Course {
            name: name.clone(),
            map: load(name),
            pairs: PAIRS.map(|_| vec![]).into(),
            crashed: vec![],
        })
        .collect();
    let games: Vec<(usize, usize, u64)> = (0..matches)
        .flat_map(|n| pairs.iter().map(move |pair| (*pair, first_seed + n)))
        .flat_map(|(pair, seed)| (0..names.len()).map(move |map| (map, pair, seed)))
        .collect();
    let next = AtomicUsize::new(0);
    let done = Mutex::new(vec![]);
    let started = std::time::Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let work = || {
                while let Some(&(map, pair, seed)) = games.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    let swapped = seed % 2 == 1;
                    let mut minds = PAIRS[pair].map(|it| it.1);
                    if swapped {
                        minds.reverse();
                    }
                    let map_file = &courses[map].map;
                    let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        play_on(map_file, seed, &tuning, &minds, false)
                    }));
                    let result = played
                        .map(|record| Match::new(record, swapped))
                        .map_err(|_| format!("pair {pair}, seed {seed}"));
                    done.lock().unwrap().push((map, pair, seed, result));
                }
            };
            (std::thread::Builder::new().stack_size(64 << 20))
                .spawn_scoped(scope, work)
                .unwrap();
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|it| (it.0, it.1, it.2));
    for (map, pair, _, result) in done {
        match result {
            Ok(it) => courses[map].pairs[pair].push(it),
            Err(why) => courses[map].crashed.push(why),
        }
    }
    let mut report = write(&courses, matches, first_seed);
    let took = started.elapsed().as_secs_f32();
    writeln!(report, "\n{} matches in {took:.0} s.", games.len()).unwrap();
    std::fs::create_dir_all("../target/reports").unwrap();
    std::fs::write("../target/reports/duels.md", &report).unwrap();
    print!("{report}");
}

fn write(courses: &[Course], matches: u64, seed: u64) -> String {
    let mut r = String::new();
    writeln!(
        r,
        "# Duels\n\n{matches} matches for each pair and map, from seed {seed}, with `server.toml` as it is. \
         ± is twice the standard error.\n"
    )
    .unwrap();
    let names: Vec<&str> = courses.iter().map(|it| it.name.as_str()).collect();
    writeln!(r, "| | {} |", names.join(" | ")).unwrap();
    writeln!(r, "|---|{}", "---|".repeat(names.len())).unwrap();
    let mut row = |what: &str, of: &dyn Fn(&Course) -> String| {
        let cells: Vec<String> = courses.iter().map(of).collect();
        writeln!(r, "| {what} | {} |", cells.join(" | ")).unwrap();
    };
    let share = |(mean, off): (f32, f32)| format!("{:.0}% ±{:.0}", mean * 100.0, off * 100.0);
    row("Broken", &|it| match it.broken() {
        broken if broken.is_empty() => "no".into(),
        broken => broken.join(", "),
    });
    row("**Score**, the smaller of the next two", &|it| {
        let score = it.share(&AIM).0.min(it.share(&GRAVITY).0);
        format!("**{:.0}%**", score * 100.0)
    });
    row("Aim: kills by the better aim", &|it| share(it.share(&AIM)));
    row("Gravity: kills by whoever uses it", &|it| {
        share(it.share(&GRAVITY))
    });
    row("Shooter's kills against Flyer", &|it| {
        share(it.share(&[CROSSED]))
    });
    for (i, pair) in PAIRS.iter().enumerate() {
        if i == MIRROR || courses.iter().all(|it| it.pairs[i].is_empty()) {
            continue;
        }
        let what = format!("{} – {}: matches won, kills", pair[0].0, pair[1].0);
        row(&what, &|it| {
            let won: f32 = it.pairs[i].iter().map(|it| it.won).sum();
            format!("{won} of {}, {}", it.pairs[i].len(), share(it.share(&[i])))
        });
    }
    let everyone = |what: &str| format!("All: {what}");
    row(&everyone("kills a minute"), &|it| {
        let kills: usize = it.all().map(|it| it.order.len()).sum();
        format!("{:.1}", kills as f32 / it.sum(|it| it.length) * 60.0)
    });
    row(&everyone("length, median"), &|it| {
        format!(
            "{:.1} min",
            part(&it.collected(|it| vec![it.length]), 0.5) / 60.0
        )
    });
    row(&everyone("from appearing to seeing the other"), &|it| {
        let all = it.collected(|it| it.first_sight.clone());
        format!("{:.1} s, 1 in 10 {:.0} s", part(&all, 0.5), part(&all, 0.9))
    });
    row(&everyone("time with the other in view"), &|it| {
        percent(it.sum(|it| it.seeing), it.sum(|it| it.alive))
    });
    row(&everyone("kill distance"), &|it| {
        let all = it.collected(|record| {
            (record.wounds.iter())
                .filter(|it| it.killed && it.by_another())
                .filter_map(|it| Some(it.attacker_at?.distance(it.victim_at)))
                .collect()
        });
        format!("{:.0} m, 1 in 10 {:.0} m", part(&all, 0.5), part(&all, 0.9))
    });
    row(&everyone("killed more than 3 m up"), &|it| {
        percent(it.deaths(|wound| it.height(wound.victim_at) > 3.0), 1.0)
    });
    row(&everyone("killed from more than 3 m up"), &|it| {
        let up = |at| it.height(at) > 3.0;
        percent(
            it.deaths(|wound| wound.by_another() && wound.attacker_at.is_some_and(up)),
            1.0,
        )
    });
    row(&everyone("boots off, of those who can"), &|it| {
        let free = it.pairs[0].iter().chain(&it.pairs[MIRROR]);
        let tallies: Vec<_> = free.flat_map(|it| &it.record.tallies).collect();
        percent(
            tallies.iter().map(|it| it.boots_off).sum(),
            tallies.iter().map(|it| it.alive).sum(),
        )
    });
    row(&everyone("lost in space"), &|it| {
        format!("{:.1}%", it.deaths(|it| it.lost) * 100.0)
    });
    row(&everyone("stuck"), &|it| {
        format!("{:.1}%", it.stuck() * 100.0)
    });
    row(&everyone("kills by weapon"), &|it| {
        let mut kills = [0.0; 4];
        for tally in it.all().flat_map(|it| &it.record.tallies) {
            for (sum, used) in
                (kills.iter_mut()).zip([tally.rockets, tally.shotgun, tally.revolver, tally.hammer])
            {
                *sum += used.kills as f32;
            }
        }
        let all = kills.iter().sum();
        let [rockets, shotgun, revolver, hammer] = kills.map(|it| percent(it, all));
        format!("rockets {rockets}, shotgun {shotgun}, revolver {revolver}, hammer {hammer}")
    });
    row("Equal: the last to score scores again", &|it| {
        let (mut again, mut all) = (0.0, 0.0);
        for order in it.pairs[MIRROR].iter().map(|it| &it.order) {
            all += order.windows(2).count() as f32;
            again += order.windows(2).filter(|it| it[0] == it[1]).count() as f32;
        }
        percent(again, all)
    });
    row("Equal: changes of the lead, a match", &|it| {
        let changes = |order: &[usize]| {
            let (mut ahead, mut lead, mut changes) = (0_i32, 0, 0.0);
            for who in order {
                ahead += if *who == 0 { 1 } else { -1 };
                if ahead != 0 && ahead.signum() != lead {
                    changes += if lead == 0 { 0.0 } else { 1.0 };
                    lead = ahead.signum();
                }
            }
            changes
        };
        let all = &it.pairs[MIRROR];
        let sum: f32 = all.iter().map(|it| changes(&it.order)).sum();
        format!("{:.1}", sum / all.len().max(1) as f32)
    });
    for course in courses {
        let mut time = BTreeMap::<&str, f32>::new();
        for (region, seconds) in course.all().flat_map(|it| &it.record.regions) {
            *time.entry(region).or_default() += seconds;
        }
        let alive = course.sum(|it| it.alive);
        let time: Vec<String> = (time.iter())
            .map(|(region, seconds)| format!("{region} {}", percent(*seconds, alive)))
            .collect();
        let games = course.all().count().max(1) as f32;
        let mut items = vec![];
        for item in crate::items::Item::ALL {
            for (i, place) in course.map.places(item).iter().enumerate() {
                let taken = course.sum(|it| it.items_taken[item as usize][i] as f32) / games;
                items.push(format!(
                    "{item:?} on {} {:?}: {taken:.1}",
                    place.on, place.at
                ));
            }
        }
        writeln!(
            r,
            "\n**{}.** Time: {}. Items taken, a match: {}.",
            course.name,
            time.join(", "),
            items.join(", ")
        )
        .unwrap();
        if !course.crashed.is_empty() {
            writeln!(r, "Crashed: {}.", course.crashed.join("; ")).unwrap();
        }
    }
    r
}
