//! Whom a bot fights, with what, and how well it aims.

use bevy::prelude::*;

use super::{
    AHEAD, Bot, Random,
    foresight::Terrain,
    planner::{EAGER, Fight, Planner, THERE, Tricks},
    senses::{Known, Senses},
};
use crate::{
    combat::{Armor, Dead, FULL_HEALTH, Health, Hurt},
    items::{self, Item, Items},
    map::Map,
    pak::Pak,
    player::{EYE_OFFSET, HITBOX, RADIUS},
    simulation::{CurrentTick, STEPS},
    tuning::Tuning,
    weapons::{Gun, Weapon},
};

/// What makes one bot better than another. Never health, damage or speed.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Skill {
    /// Seconds from seeing something until it acts on it. Anything up to [`AHEAD`] is the
    /// same.
    pub reaction: f32,
    /// How far off it aims at first, in degrees, and after getting used to the target.
    pub first_error: f32,
    pub best_error: f32,
    /// The seconds that takes.
    pub settles_in: f32,
    /// Shoots rockets at the ground by the feet of whoever stands.
    pub at_feet: bool,
    pub when_hurt: WhenHurt,
}

/// What a bot does once its health is low.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenHurt {
    KeepsFighting,
    /// Keeps its distance, and goes for a health pack if there's one close by.
    BacksOff,
    /// Also gets out of sight, and reloads there.
    Hides,
}

impl Skill {
    pub const EASY: Self = Self {
        reaction: 0.45,
        first_error: 8.0,
        best_error: 1.4,
        settles_in: 1.3,
        at_feet: false,
        when_hurt: WhenHurt::KeepsFighting,
    };
    pub const MIDDLE: Self = Self {
        reaction: 0.35,
        first_error: 5.0,
        best_error: 0.8,
        settles_in: 1.0,
        at_feet: true,
        when_hurt: WhenHurt::BacksOff,
    };
    pub const HARD: Self = Self {
        reaction: 0.25,
        first_error: 3.0,
        best_error: 0.5,
        settles_in: 0.7,
        at_feet: true,
        when_hurt: WhenHurt::Hides,
    };
    pub const LEVELS: [(&str, Self); 3] = [
        ("easy", Self::EASY),
        ("middle", Self::MIDDLE),
        ("hard", Self::HARD),
    ];

    /// As `bot_level` in the settings says: 1, 2 or 3.
    pub fn level(level: f32) -> Self {
        let level = (level.round() as usize).clamp(1, Self::LEVELS.len());
        Self::LEVELS[level - 1].1
    }

    pub fn name(&self) -> &'static str {
        (Self::LEVELS.iter())
            .find(|(_, it)| it == self)
            .map_or("its own", |(name, _)| name)
    }
}

/// What each bot likes a little more than the others. One each, so that you can tell them
/// apart. It's only a different price on the same choices.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Habit {
    #[default]
    None,
    /// Goes for whoever killed it last.
    Grudge,
    /// Likes the shotgun, and being close.
    Brawler,
    /// Likes the revolver, and keeping its distance.
    Marksman,
    /// Goes for health early, and backs off sooner.
    Careful,
    /// Likes rockets.
    Rocketeer,
}

impl Habit {
    pub const ALL: [Self; 5] = [
        Self::Grudge,
        Self::Brawler,
        Self::Marksman,
        Self::Careful,
        Self::Rocketeer,
    ];

    /// What it's called, with "Bot" in it, so that nobody takes it for a person.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "Bot",
            Self::Grudge => "Grudge Bot",
            Self::Brawler => "Brawler Bot",
            Self::Marksman => "Marksman Bot",
            Self::Careful => "Careful Bot",
            Self::Rocketeer => "Rocket Bot",
        }
    }

    /// Its own idea of what's close and far, compared to everyone's.
    fn range(self) -> f32 {
        match self {
            Self::Brawler => 0.7,
            Self::Marksman => 1.4,
            _ => 1.0,
        }
    }

    fn likes(self) -> Option<Weapon> {
        match self {
            Self::Brawler => Some(Weapon::Shotgun),
            Self::Marksman => Some(Weapon::Revolver),
            Self::Rocketeer => Some(Weapon::RocketLauncher),
            _ => None,
        }
    }

    /// Everyone knows how to rocket jump, but not everyone likes to pay for it.
    fn tricks(self) -> Tricks {
        let usual = Tricks::default();
        match self {
            Self::Rocketeer => Tricks {
                price: usual.price / 2.0,
                ..usual
            },
            Self::Careful => Tricks {
                price: usual.price * 2.0,
                spare: 70.0,
                ..usual
            },
            _ => usual,
        }
    }

    /// Health below which it backs off, and below which it would rather heal than search.
    fn hurt_below(self) -> (f32, f32) {
        if self == Self::Careful {
            (55.0, 85.0)
        } else {
            (HURT, WOUNDED)
        }
    }
}

/// Who killed this bot last. Remembered across lives, unlike everything in [`Fighter`].
#[derive(Component, Debug, Default)]
pub struct KilledBy(pub Option<Entity>);

pub fn remember_killers(mut hurt: MessageReader<Hurt>, mut bots: Query<&mut KilledBy>) {
    for hurt in hurt.read() {
        if hurt.killed
            && let Some(attacker) = hurt.attacker.filter(|it| *it != hurt.victim)
            && let Ok(mut killed_by) = bots.get_mut(hurt.victim)
        {
            killed_by.0 = Some(attacker);
        }
    }
}

#[derive(Component, Debug)]
pub struct Fighter {
    /// What it's doing right now, for people.
    pub why: String,
    target: Option<Entity>,
    weapon: Weapon,
    /// Steps until it would think about another one.
    content: u32,
    /// From 0, when it has just seen someone, to 1.
    steady: f32,
    /// Which way its aim is off, and how far compared to usual. Wanders around.
    wobble: Vec2,
    /// Whether it wants to shoot, at something this far away.
    shoots_at: Option<f32>,
    reload: bool,
    /// How fast it's about to run into someone with the hammer, in m/s.
    charge: Option<f32>,
    /// Where it lost someone, and the steps that it keeps searching there.
    lost: (Vec3, u32),
    /// Something to look at when there's nobody to fight, and the steps until it's bored.
    glance: (Option<Vec3>, u32),
    /// For each health pack, the tick until which it doesn't count on it.
    gone: [Vec<u32>; 4],
    random: Random,
}

impl Fighter {
    pub fn new(seed: u64) -> Self {
        Self {
            why: String::new(),
            target: None,
            weapon: Weapon::Revolver,
            content: 0,
            steady: 0.0,
            wobble: Vec2::ZERO,
            shoots_at: None,
            reload: false,
            charge: None,
            lost: (Vec3::ZERO, 0),
            glance: (None, 0),
            gone: default(),
            random: Random(seed ^ 0xf1_94e5),
        }
    }
}

/// How long it goes after someone it lost sight of, in seconds.
const REMEMBERS: f32 = 8.0;
/// How long it searches where it lost someone, in seconds.
const SEARCHES: f32 = 8.0;
/// How long it can tell where they must be by now.
const CHASES: f32 = 2.0;
/// How long it keeps a weapon at least, in seconds, unless that's empty.
const CONTENT: f32 = 3.0;
/// How long it charges at someone with the hammer at most, in seconds.
const CHARGES: f32 = 2.5;
/// How close it goes to an item, in m. Surely close enough to pick it up.
const TOUCHES: f32 = items::REACH - 0.4;
/// How far it goes for a health pack while someone is shooting at it, in m.
const RUNS_FOR_HEALTH: f32 = 45.0;
/// Below this health it keeps its distance.
const HURT: f32 = 35.0;
/// Below this health it would rather heal than go after someone it can't see.
const WOUNDED: f32 = 60.0;

pub fn forget_when_dead(
    mut dead: Query<(&mut Bot, &mut Planner, &mut Fighter, &mut Senses), With<Dead>>,
) {
    for (mut bot, mut planner, mut fighter, mut senses) in &mut dead {
        if !senses.others.is_empty() || bot.keys != default() {
            bot.keys = default();
            planner.forget();
            senses.others.clear();
            *fighter = Fighter {
                why: "waiting to come back".into(),
                ..Fighter::new(fighter.random.0)
            };
        }
    }
}

/// Once a step: whom to fight, where to go, and where to aim.
pub fn choose(
    mut bots: Query<
        (
            &mut Planner,
            &mut Fighter,
            &mut Senses,
            &Skill,
            (&Habit, &KilledBy),
            &Gun,
            (&Health, &Armor, &Pak),
        ),
        (With<Bot>, Without<Dead>),
    >,
    names: Query<&Name>,
    items: Option<Single<&Items>>,
    terrain: Res<Terrain>,
    map: Res<Map>,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
) {
    if !tick.begins_step() {
        return;
    }
    let age = |known: &Known| (tick.0 - known.tick) as f32 / tick.1.per_second() as f32;
    for (mut planner, mut fighter, mut senses, skill, (habit, killed_by), gun, body) in &mut bots {
        let (health, armor, pak) = body;
        let fighter = &mut *fighter;
        let habit = *habit;
        let (hurt_below, wounded_below) = habit.hurt_below();
        let here = planner.foreseen;
        planner.there = THERE;
        planner.weapon = fighter.weapon;
        planner.tricks = habit.tricks();
        let mut nearest = |wanted: &[Item]| {
            let kinds = (wanted.iter().copied())
                .filter(|it| it.exists(&tuning) && it.helps(health, armor, pak, &tuning));
            nearest_item(
                &mut fighter.gone,
                items.as_deref()?,
                kinds,
                planner.goal,
                here,
                &map,
                &terrain,
                *tick,
            )
        };
        let pack = nearest(&[Item::Health]);
        let extra = nearest(&[Item::Armor, Item::Charge, Item::Refill]);
        let target = (senses.others.iter())
            .filter_map(|it| Some((it, it.known?)))
            .filter(|(_, known)| age(known) < REMEMBERS)
            .min_by_key(|(other, known)| {
                // Whoever is close, unless it's already fighting someone.
                let stay = if fighter.target == Some(other.who) {
                    -15.0
                } else {
                    0.0
                };
                let grudge = if habit == Habit::Grudge && killed_by.0 == Some(other.who) {
                    -40.0
                } else {
                    0.0
                };
                let distance = known.position.distance(here) + stay + grudge;
                ordered(distance + age(known) * 15.0)
            });
        let Some((other, known)) = target else {
            if let Some(last) = fighter.target.take()
                && !senses.others.iter().any(|it| it.who == last)
            {
                // Dead or gone. No point in searching for them here.
                fighter.lost.1 = 0;
            }
            fighter.shoots_at = None;
            look_around(fighter, &mut planner, &map, &terrain);
            fighter.reload = has_room(gun, fighter.weapon, &tuning);
            fighter.why = match fighter.reload {
                true => "looking around while reloading".into(),
                false => "looking around".into(),
            };
            if fighter.lost.1 > 0 {
                fighter.why += ", someone must be close";
            }
            if let Some(pack) = pack.filter(|_| health.0 < FULL_HEALTH * 0.9) {
                (planner.goal, planner.there) = (Some(pack), TOUCHES);
                fighter.why = "getting a health pack".into();
            } else if let Some(extra) = extra {
                (planner.goal, planner.there) = (Some(extra), TOUCHES);
                fighter.why = "getting armor or an upgrade".into();
            }
            continue;
        };
        if fighter.target != Some(other.who) {
            fighter.target = Some(other.who);
            fighter.steady = 0.0;
        }
        let name = names.get(other.who).map_or("someone", |it| it.as_str());
        // In the moment that what it decides now will count.
        let since = age(&known) + AHEAD;
        let their_place = known.later(&terrain, since.min(CHASES));
        let distance = their_place.distance(here);
        let visible = known.seen && other.in_view > 0.0;

        let step = 1.0 / STEPS as f32;
        wobble(fighter, step);
        if visible {
            // Someone who changes course has to be found again.
            fighter.steady -= other.surprise * 0.03;
            fighter.steady += step / skill.settles_in;
        } else {
            fighter.steady -= step / 2.0;
        }
        fighter.steady = fighter.steady.clamp(0.0, 1.0);

        if !visible {
            let who = other.who;
            fighter.shoots_at = None;
            fighter.reload = has_room(gun, fighter.weapon, &tuning);
            planner.fight = None;
            planner.watched = Some(their_place);
            planner.goal = Some(terrain.ground_near(their_place));
            fighter.why = match known.seen {
                true => format!("looking for {name}, whom it saw {:.0} s ago", age(&known)),
                false => format!("going after a noise by {name}"),
            };
            // It sees the place, and nobody is there.
            if age(&known) > 1.0
                && here.distance(their_place) < 25.0
                && terrain.sees(here, their_place)
                && let Some(other) = senses.others.iter_mut().find(|it| it.who == who)
            {
                // Not here any more.
                other.known = None;
                fighter.lost = (their_place, (SEARCHES * STEPS as f32) as u32);
                planner.goal = None;
            }
            if let Some(pack) = pack.filter(|_| health.0 < wounded_below) {
                (planner.goal, planner.there) = (Some(pack), TOUCHES);
                fighter.why = format!("getting a health pack, away from {name}");
            }
            continue;
        }

        let height = terrain.attraction(their_place).map_or(0.0, |it| it.height);
        let on_ground = height < RADIUS + 1.0;
        let is_empty = |it| (gun.loaded(it, &tuning)).is_some_and(|(left, _)| left == 0);
        fighter.content = fighter.content.saturating_sub(1);
        let hurt = health.0 < hurt_below && skill.when_hurt != WhenHurt::KeepsFighting;
        let charging = fighter.weapon == Weapon::Hammer;
        fighter.charge = charge(
            their_place - here,
            planner.speeding - known.velocity,
            charging,
            habit,
            pak.charges(*tick, &tuning) >= 1.0,
        )
        // Not forever, if they keep getting away.
        .filter(|_| !hurt && (!charging || fighter.content > 0));
        if fighter.charge.is_some() {
            if !charging {
                fighter.weapon = Weapon::Hammer;
                fighter.content = (CHARGES * STEPS as f32) as u32;
            }
        } else if charging {
            fighter.weapon =
                choose_weapon(fighter.weapon, gun, distance, on_ground, habit, &tuning);
            fighter.content = (CONTENT * STEPS as f32) as u32;
        } else if fighter.content == 0 || is_empty(fighter.weapon) {
            let next = choose_weapon(fighter.weapon, gun, distance, on_ground, habit, &tuning);
            if next != fighter.weapon {
                fighter.weapon = next;
                fighter.content = (CONTENT * STEPS as f32) as u32;
            }
        }
        let weapon = fighter.weapon;
        let empty = is_empty(weapon);
        let hides = hurt && skill.when_hurt == WhenHurt::Hides;
        fighter.reload = empty || (hides && has_room(gun, weapon, &tuning));
        let (near, far) = match weapon {
            _ if hurt => (30.0, 70.0),
            Weapon::Shotgun => (3.0, 10.0),
            Weapon::RocketLauncher => (9.0, 28.0),
            Weapon::Revolver => (10.0, 32.0),
            Weapon::Hammer => (0.0, 3.0),
        };
        let (near, far) = match hurt {
            true => (near, far),
            false => (near * habit.range(), far * habit.range()),
        };
        planner.goal = Some(terrain.ground_near(their_place));
        planner.fight = Some(Fight {
            place: their_place,
            velocity: known.velocity,
            near,
            far,
            hide: match (empty || hides, hurt) {
                (true, _) => 0.6,
                (false, true) => 0.2,
                (false, false) => 0.0,
            },
        });

        // Still shooting at them on the way.
        let pack = pack.filter(|it| hurt && it.distance(here) < RUNS_FOR_HEALTH);
        if let Some(pack) = pack {
            (planner.goal, planner.there) = (Some(pack), TOUCHES);
            planner.fight = None;
        }

        let speed = weapon.speed(&tuning);
        let flight = flight_time(their_place - here, known.velocity, speed);
        let mut aim = known.later(&terrain, since + flight);
        if let Some(ground) = terrain.attraction(aim) {
            // Nobody flies through the ground.
            aim += ground.up * (RADIUS - ground.height).max(0.0);
            if weapon == Weapon::RocketLauncher && on_ground && skill.at_feet {
                // Next to their feet is as good as a hit.
                aim -= ground.up * RADIUS;
            }
        }
        let degrees = skill.first_error.lerp(skill.best_error, fighter.steady);
        let way = (aim - here).normalize_or(Vec3::Y);
        let right = way.any_orthonormal_vector();
        let off = (right * fighter.wobble.x + way.cross(right) * fighter.wobble.y)
            * degrees.to_radians()
            * distance;
        // A view that follows something always trails a little behind, so it looks ahead by as
        // much.
        let ahead = (known.velocity - planner.speeding) / EAGER;
        planner.watched = Some(aim + off + ahead);
        fighter.shoots_at = Some(distance);
        fighter.why = format!(
            "{} {name} at {distance:.0} m with the {}{}",
            match (pack, hurt) {
                (Some(_), _) => "getting a health pack while fighting",
                (None, true) => "keeping away from",
                (None, false) => "fighting",
            },
            weapon.name().to_lowercase(),
            if empty { ", which is empty" } else { "" },
        );
    }
}

/// The closest one that it thinks is there. It knows the map like everyone who has played on
/// it, but has to come close to find out that someone else was faster. Except for the rare
/// ones: everyone is told when those come and go.
#[allow(clippy::too_many_arguments)]
fn nearest_item(
    gone: &mut [Vec<u32>; 4],
    items: &Items,
    kinds: impl Iterator<Item = Item>,
    wanted: Option<Vec3>,
    here: Vec3,
    map: &Map,
    terrain: &Terrain,
    tick: CurrentTick,
) -> Option<Vec3> {
    /// In m.
    const NOTICES: f32 = 25.0;
    /// Seconds until it has another look.
    const FORGETS: f32 = 12.0;

    /// How much further it goes for a rare one, in m.
    const RARE: f32 = 40.0;

    kinds
        .flat_map(|item| {
            let places = map.places(item).iter().enumerate();
            places.map(move |(which, place)| (item, which, map.standing(place)))
        })
        .filter(|(item, which, place)| {
            let missing = !items.is_there(*item, *which, tick);
            if item.is_rare() {
                return !missing;
            }
            let gone = &mut gone[*item as usize];
            gone.resize(map.places(*item).len(), 0);
            if missing && place.distance(here) < NOTICES && terrain.sees(here, *place) {
                gone[*which] = tick.after(FORGETS);
            }
            tick.0 >= gone[*which]
        })
        .min_by_key(|(item, _, place)| {
            // So that it doesn't turn around halfway.
            let stay = if wanted == Some(*place) { -10.0 } else { 0.0 };
            let rare = if item.is_rare() { -RARE } else { 0.0 };
            ordered(place.distance(here) + stay + rare)
        })
        .map(|(_, _, place)| place)
}

fn ordered(number: f32) -> i64 {
    (number * 1000.0) as i64
}

fn has_room(gun: &Gun, weapon: Weapon, tuning: &Tuning) -> bool {
    (gun.loaded(weapon, tuning)).is_some_and(|(left, fit)| left < fit)
}

/// Its aim swims around the target, about once in half a second.
fn wobble(fighter: &mut Fighter, step: f32) {
    const SWIMS: f32 = 0.5;
    let mut kick = || fighter.random.between(-1.0, 1.0) * 3.0_f32.sqrt();
    let kick = Vec2::new(kick(), kick());
    let part = step / SWIMS;
    // Stays at about 1 in all directions together.
    fighter.wobble += -fighter.wobble * part + kick * part.sqrt();
}

/// Wanders from place to place, and looks at others on the way.
fn look_around(fighter: &mut Fighter, planner: &mut Planner, map: &Map, terrain: &Terrain) {
    planner.fight = None;
    let (lost, searching) = &mut fighter.lost;
    *searching = searching.saturating_sub(1);
    let around = (*searching > 0).then_some(*lost);
    let any = |random: &mut Random| match around {
        Some(place) => {
            let off = random.direction() * random.between(8.0, 22.0);
            terrain.ground_near(place + off)
        }
        None => map.start((random.part() * map.starts.len() as f32) as usize),
    };
    if planner.arrived() {
        planner.goal = Some(any(&mut fighter.random));
    }
    let (glance, bored_in) = &mut fighter.glance;
    *bored_in = bored_in.saturating_sub(1);
    if *bored_in == 0 {
        let seconds = fighter.random.between(0.7, 2.0);
        *bored_in = (seconds * STEPS as f32) as u32;
        *glance = fighter.random.chance(0.6).then(|| any(&mut fighter.random));
    }
    planner.watched = *glance;
}

/// How long something this fast takes to meet someone who goes straight on.
fn flight_time(way: Vec3, velocity: Vec3, speed: f32) -> f32 {
    if speed <= 0.0 {
        return 0.0;
    }
    let mut time = way.length() / speed;
    for _ in 0..3 {
        time = ((way + velocity * time).length() / speed).min(3.0);
    }
    time
}

/// How fast it closes in on someone who is this way, if it's worth charging at them with the
/// hammer. Mostly it only notices when it's fast already. For a Brawler with a burst left in
/// the jump pak, being close is enough.
fn charge(way: Vec3, passing: Vec3, charging: bool, habit: Habit, burst: bool) -> Option<f32> {
    /// In m/s. With a swing, that does about as much as the shotgun.
    const FAST: f32 = 14.0;
    /// In m. Closer, there's no time to take it in hand, and further away they'd dodge.
    const AWAY: std::ops::Range<f32> = 7.0..28.0;
    /// How far past them its course may lead, in m. It steers on the way.
    const OFF: f32 = 8.0;

    let (towards, distance) = way.normalize_and_length();
    let closing = passing.dot(towards);
    let misses_by = passing.reject_from_normalized(towards).length() * distance / closing.max(0.1);
    let worth_it = match charging {
        // Until it's past them.
        true => closing > 0.0 || distance > AWAY.start,
        false => {
            let fast = closing > FAST && misses_by < OFF;
            let eager = habit == Habit::Brawler && burst && distance < 18.0;
            AWAY.contains(&distance) && (fast || eager)
        }
    };
    worth_it.then_some(closing.max(0.0))
}

/// How good each weapon is right now. It takes a while to switch, so only for a good reason.
fn choose_weapon(
    held: Weapon,
    gun: &Gun,
    distance: f32,
    on_ground: bool,
    habit: Habit,
    tuning: &Tuning,
) -> Weapon {
    let worth = |weapon: Weapon| {
        let fits = match weapon {
            Weapon::Shotgun => 1.1 - (distance - 10.0).max(0.0) / 14.0,
            Weapon::Revolver => 0.7 - (distance - 80.0).max(0.0) / 120.0,
            // Only for a charge, which is decided elsewhere.
            Weapon::Hammer => f32::NEG_INFINITY,
            // The slower it gets there, the less likely anyone is still there.
            Weapon::RocketLauncher if distance < 7.0 => 0.2,
            Weapon::RocketLauncher if on_ground => 1.0 - distance / 90.0,
            Weapon::RocketLauncher => 0.6 - distance / 60.0,
        };
        let empty = gun
            .loaded(weapon, tuning)
            .is_some_and(|(left, _)| left == 0);
        let liked = if habit.likes() == Some(weapon) {
            0.3
        } else {
            0.0
        };
        fits - if empty { 0.5 } else { 0.0 } + if weapon == held { 0.3 } else { 0.0 } + liked
    };
    let best = |a: &Weapon, b: &Weapon| worth(*a).total_cmp(&worth(*b));
    Weapon::ALL.into_iter().max_by(best).unwrap_or(held)
}

/// After it knows where it looks: whether to pull the trigger.
pub fn shoot(
    mut bots: Query<(&mut Bot, &Planner, &Fighter), Without<Dead>>,
    terrain: Res<Terrain>,
    tuning: Res<Tuning>,
) {
    for (mut bot, planner, fighter) in &mut bots {
        if planner.shooting {
            // It needs its gun to get somewhere.
            continue;
        }
        bot.keys.weapon = fighter.weapon;
        bot.keys.reload = fighter.reload;
        bot.keys.fire = false;
        let (Some(distance), Some(aim)) = (fighter.shoots_at, planner.watched) else {
            continue;
        };
        let here = planner.foreseen;
        let up = terrain.attraction(here).map_or(Vec3::Y, |it| it.up);
        let eye = here + up * EYE_OFFSET;
        let forward = bot.keys.look * Vec3::NEG_Z;
        let off = forward.angle_between(aim - eye);
        // People shoot when it looks right to them, not when it is.
        let wide = (HITBOX.x * 1.5 / distance.max(1.0)).atan().max(0.02);
        let (spread, reach) = match fighter.weapon {
            Weapon::Shotgun => (0.05, 30.0),
            Weapon::Revolver => (0.0, 150.0),
            // Early enough that it comes down on them.
            Weapon::Hammer => (
                0.5,
                tuning.hammer_reach + fighter.charge.unwrap_or(0.0) * 0.1,
            ),
            Weapon::RocketLauncher => (0.03, 90.0),
        };
        let safe = match fighter.weapon {
            Weapon::RocketLauncher => tuning.rocket_blast_radius + 1.0,
            _ => 0.0,
        };
        // Hitting the ground just in front of them is bad aim, not a wall.
        let way = distance * 0.7;
        bot.keys.fire = off < wide + spread
            && distance < reach
            && distance > safe
            && terrain.sees(eye, eye + forward * way.max(safe));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_charge_needs_speed_or_an_eager_brawler() {
        let way = Vec3::X * 15.0;
        let starts = |speed: Vec3, habit, burst| charge(way, speed, false, habit, burst).is_some();
        assert!(starts(Vec3::X * 20.0, Habit::None, false));
        assert!(!starts(Vec3::X * 9.0, Habit::None, true), "too slow");
        assert!(
            !starts(Vec3::new(15.0, 15.0, 0.0), Habit::None, false),
            "past them"
        );
        assert!(starts(Vec3::X * 5.0, Habit::Brawler, true));
        assert!(!starts(Vec3::X * 5.0, Habit::Brawler, false));
        // Too close to take it in hand, and over once it's past them.
        let near = Vec3::X * 4.0;
        assert_eq!(
            charge(near, Vec3::X * 20.0, false, Habit::None, false),
            None
        );
        assert_eq!(
            charge(near, Vec3::X * 20.0, true, Habit::None, false),
            Some(20.0)
        );
        assert_eq!(
            charge(near, Vec3::X * -20.0, true, Habit::None, false),
            None
        );
    }
}
