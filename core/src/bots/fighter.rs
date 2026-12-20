//! Whom a bot fights, with what, and how well it aims.

use bevy::prelude::*;

use super::{
    AHEAD, Bot, Random,
    foresight::Terrain,
    planner::{EAGER, Fight, Planner, THERE},
    senses::{Known, Senses},
};
use crate::{
    combat::{Dead, FULL_HEALTH, Health},
    health_packs::{self, HealthPacks},
    map::Map,
    player::{EYE_OFFSET, HITBOX, RADIUS},
    simulation::{CurrentTick, STEPS},
    tuning::Tuning,
    weapons::{Gun, Weapon},
};

/// What makes one bot better than another. Never health, damage or speed.
#[derive(Component, Debug, Clone)]
pub struct Skill {
    /// Seconds from seeing something until it acts on it.
    pub reaction: f32,
    /// How far off it aims at first, in degrees, and after getting used to the target.
    pub first_error: f32,
    pub best_error: f32,
    /// The seconds that takes.
    pub settles_in: f32,
}

impl Skill {
    pub const MIDDLE: Self = Self {
        reaction: 0.35,
        first_error: 5.0,
        best_error: 0.8,
        settles_in: 1.0,
    };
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
    /// Where it lost someone, and the steps that it keeps searching there.
    lost: (Vec3, u32),
    /// Something to look at when there's nobody to fight, and the steps until it's bored.
    glance: (Option<Vec3>, u32),
    /// For each health pack, the tick until which it doesn't count on it.
    gone: Vec<u32>,
    random: Random,
}

impl Fighter {
    pub fn new(seed: u64) -> Self {
        Self {
            why: String::new(),
            target: None,
            weapon: Weapon::MachineGun,
            content: 0,
            steady: 0.0,
            wobble: Vec2::ZERO,
            shoots_at: None,
            reload: false,
            lost: (Vec3::ZERO, 0),
            glance: (None, 0),
            gone: vec![],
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
/// How close it goes to a health pack, in m. Surely close enough to pick it up.
const TOUCHES: f32 = health_packs::REACH - 0.4;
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
            &Gun,
            &Health,
        ),
        (With<Bot>, Without<Dead>),
    >,
    names: Query<&Name>,
    packs: Option<Single<&HealthPacks>>,
    terrain: Res<Terrain>,
    map: Res<Map>,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
) {
    if !tick.begins_step() {
        return;
    }
    let age = |known: &Known| (tick.0 - known.tick) as f32 / tick.1.per_second() as f32;
    for (mut planner, mut fighter, mut senses, skill, gun, health) in &mut bots {
        let fighter = &mut *fighter;
        let here = planner.foreseen;
        planner.there = THERE;
        let pack = packs.as_ref().filter(|_| tuning.health_pack > 0.0);
        let pack = pack.and_then(|packs| {
            let wanted = planner.goal;
            nearest_pack(
                &mut fighter.gone,
                packs,
                wanted,
                here,
                &map,
                &terrain,
                *tick,
            )
        });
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
                let distance = known.position.distance(here) + stay;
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
            if let Some(pack) = pack.filter(|_| health.0 < WOUNDED) {
                (planner.goal, planner.there) = (Some(pack), TOUCHES);
                fighter.why = format!("getting a health pack, away from {name}");
            }
            continue;
        }

        let height = terrain.attraction(their_place).map_or(0.0, |it| it.height);
        let on_ground = height < RADIUS + 1.0;
        let is_empty = |it| (gun.loaded(it, &tuning)).is_some_and(|(left, _)| left == 0);
        fighter.content = fighter.content.saturating_sub(1);
        if fighter.content == 0 || is_empty(fighter.weapon) {
            let next = choose_weapon(fighter.weapon, gun, distance, on_ground, &tuning);
            if next != fighter.weapon {
                fighter.weapon = next;
                fighter.content = (CONTENT * STEPS as f32) as u32;
            }
        }
        let weapon = fighter.weapon;
        let empty = is_empty(weapon);
        fighter.reload = empty;
        let hurt = health.0 < HURT;
        let (near, far) = match weapon {
            _ if hurt => (30.0, 70.0),
            Weapon::Shotgun => (3.0, 10.0),
            Weapon::RocketLauncher => (9.0, 28.0),
            Weapon::MachineGun => (12.0, 45.0),
        };
        planner.goal = Some(terrain.ground_near(their_place));
        planner.fight = Some(Fight {
            place: their_place,
            velocity: known.velocity,
            near,
            far,
            hide: match (empty, hurt) {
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
            if weapon == Weapon::RocketLauncher && on_ground {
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
/// it, but has to come close to find out that someone else was faster.
fn nearest_pack(
    gone: &mut Vec<u32>,
    packs: &HealthPacks,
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

    gone.resize(map.health.len(), 0);
    (map.health.iter().enumerate())
        .map(|(which, place)| (which, map.standing(place)))
        .filter(|(which, place)| {
            let missing = !packs.is_there(*which, tick);
            if missing && place.distance(here) < NOTICES && terrain.sees(here, *place) {
                gone[*which] = tick.after(FORGETS);
            }
            tick.0 >= gone[*which]
        })
        .map(|(_, place)| place)
        .min_by_key(|place| {
            // So that it doesn't turn around halfway.
            let stay = if wanted == Some(*place) { -10.0 } else { 0.0 };
            ordered(place.distance(here) + stay)
        })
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

/// How good each weapon is right now. It takes a while to switch, so only for a good reason.
fn choose_weapon(
    held: Weapon,
    gun: &Gun,
    distance: f32,
    on_ground: bool,
    tuning: &Tuning,
) -> Weapon {
    let worth = |weapon: Weapon| {
        let fits = match weapon {
            Weapon::Shotgun => 1.1 - (distance - 10.0).max(0.0) / 14.0,
            Weapon::MachineGun => 0.7 - (distance - 80.0).max(0.0) / 120.0,
            // The slower it gets there, the less likely anyone is still there.
            Weapon::RocketLauncher if distance < 7.0 => 0.2,
            Weapon::RocketLauncher if on_ground => 1.0 - distance / 90.0,
            Weapon::RocketLauncher => 0.6 - distance / 60.0,
        };
        let empty = gun
            .loaded(weapon, tuning)
            .is_some_and(|(left, _)| left == 0);
        fits - if empty { 0.5 } else { 0.0 } + if weapon == held { 0.3 } else { 0.0 }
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
            Weapon::MachineGun => (0.0, 150.0),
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
