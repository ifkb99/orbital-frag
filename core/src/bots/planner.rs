//! Getting somewhere: tries out a few dozen ways of moving in its head, and does the best one.
//!
//! None of the moves are written down anywhere. A bot jumps off one asteroid and lands on the
//! next because that's what gets it there soonest by the rules as they are right now. So it
//! still knows how to move after someone changes the settings or the map.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::{
    Bot, Random,
    foresight::{Body, Foresight, Terrain, meets},
};
use crate::{
    combat::{Armor, Dead, Health},
    controls::{MOVEMENT_STEPS, PlayerInput},
    grapple::Grapple,
    later::Later,
    map::Map,
    movement,
    pak::Pak,
    player::{EYE_OFFSET, Number, RADIUS},
    simulation::CurrentTick,
    tuning::Tuning,
    weapons::{Gun, InFlight, Weapon},
};

/// How many [steps](crate::simulation::STEPS) pass from one plan to the next.
const THINKS_EVERY: u32 = 8;
// Or else two would share a turn, and one of them would never get it.
const _: () = assert!(crate::host::MOST_PLAYERS <= THINKS_EVERY as usize);
/// Seconds that making a plan may take. Often a frame has to catch up on two ticks at once, and
/// then a plan for the very next one would have to be waited for.
const PLANNING: f32 = 0.03;
/// How many seconds it looks ahead before it estimates the rest.
const HORIZON: f32 = 2.5;
/// Seconds that another plan has to be better by, or else it sticks to the one it has.
const STUBBORN: f32 = 0.3;
/// How many times it checks on the other one while it looks ahead in a fight.
const MOMENTS: u32 = 10;
/// Seconds that a plan may be behind the best one after a while before it's hopeless.
const CLEARLY: f32 = 1.5;
/// What a charge of the pak is worth, in seconds. Having one left gets you out of trouble.
const CHARGE: f32 = 0.3;
/// The same for a shot with the shotgun into the void.
const SHELL: f32 = 0.3;
/// Closer than this to where it wants to be, in m, it's there.
pub const THERE: f32 = 3.0;

/// Less than this, in m, isn't getting anywhere.
const SAME_PLACE: f32 = 4.0;

/// How many plans were made, how many were tried for them, and how many steps it looked ahead
/// for that, since the start. For `bots::speed`.
#[cfg(test)]
pub static LOOKED_AHEAD: [std::sync::atomic::AtomicU64; 3] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 3];

#[cfg(test)]
fn count(which: usize, how_many: u64) {
    LOOKED_AHEAD[which].fetch_add(how_many, std::sync::atomic::Ordering::Relaxed);
}

/// Where a bot is going, and how.
#[derive(Component, Debug)]
pub struct Planner {
    pub goal: Option<Vec3>,
    /// How close to it is close enough, in m.
    pub there: f32,
    /// What it keeps its eyes on, whichever way it moves. Or else it looks where it's going.
    pub watched: Option<Vec3>,
    /// Then it isn't about getting anywhere.
    pub fight: Option<Fight>,
    /// Where it will be when what it decides now counts.
    pub foreseen: Vec3,
    /// And how fast.
    pub speeding: Vec3,
    /// What it holds unless it needs another one to get somewhere.
    pub weapon: Weapon,
    pub tricks: Tricks,
    /// Whether it's about to fire at nobody, only to get somewhere.
    pub shooting: bool,
    plan: Option<Plan>,
    /// The next one, and in how many ticks it begins.
    next: Option<(u32, Later<(Plan, Random)>)>,
    /// Ticks since the plan began.
    age: u32,
    /// Where it was the last time it got anywhere, and the ticks since then.
    stayed: (Vec3, u32),
    /// What it never does, for `bots::duels` to see what that is worth.
    #[cfg(test)]
    pub never: Never,
    /// In place of [`Tricks::drifting`].
    #[cfg(test)]
    pub drifting: f32,
    random: Random,
}

impl Planner {
    pub fn new(seed: u64) -> Self {
        Self {
            goal: None,
            there: THERE,
            watched: None,
            fight: None,
            foreseen: Vec3::ZERO,
            speeding: Vec3::ZERO,
            weapon: Weapon::default(),
            tricks: Tricks::default(),
            shooting: false,
            plan: None,
            next: None,
            age: 0,
            stayed: (Vec3::ZERO, 0),
            #[cfg(test)]
            never: Never::default(),
            #[cfg(test)]
            drifting: 0.0,
            random: Random(seed),
        }
    }

    /// Whether it needs a new goal.
    pub fn arrived(&self) -> bool {
        (self.goal).is_none_or(|it| it.distance(self.foreseen) < self.there)
    }

    pub fn forget(&mut self) {
        *self = Self {
            #[cfg(test)]
            never: self.never,
            #[cfg(test)]
            drifting: self.drifting,
            ..Self::new(self.random.0)
        };
    }
}

/// What a bot thinks of shooting to get somewhere.
#[derive(Debug, Clone, Copy)]
pub struct Tricks {
    /// Seconds a rocket jump has to win for each point of health.
    pub price: f32,
    /// Health and armor that it wants to have left after one.
    pub spare: f32,
    /// Whether it uses the recoil of the shotgun.
    pub recoil: bool,
    /// How bad it is to drift in a straight line while the other one can see it. Compare
    /// [`Thought::trouble`].
    pub drifting: f32,
}

impl Default for Tricks {
    fn default() -> Self {
        Self {
            price: 0.04,
            spare: 45.0,
            recoil: true,
            drifting: 0.0,
        }
    }
}

/// Where a fight should take place.
#[derive(Debug, Clone, Copy)]
pub struct Fight {
    /// Of the other one.
    pub place: Vec3,
    pub velocity: Vec3,
    /// How close to them and how far from them it wants to be, in m.
    pub near: f32,
    pub far: f32,
    /// How much it would rather not be seen. 0 wants to see them, whatever comes of it.
    pub hide: f32,
}

/// Keys to hold for a while.
#[derive(Debug, Clone, Copy)]
struct Part {
    seconds: f32,
    aim: Aim,
    run: bool,
    boots: bool,
    jump: bool,
    pak: bool,
    grapple: bool,
    /// Fires this as soon as it looks where it has to.
    fire: Option<Weapon>,
}

/// Where to look, and so also where to run and where the pak pushes.
#[derive(Debug, Clone, Copy)]
enum Aim {
    At(Vec3),
    Along(Vec3),
    /// Whichever way makes the pak change your course towards there.
    Course(Vec3),
    /// Runs there and looks at the ground, so that a rocket throws it there. 0 is straight
    /// down, and the further from that, in radians, the flatter it flies.
    Blast(Vec3, f32),
    /// Whichever way makes the shotgun's recoil change your course towards there.
    Recoil(Vec3),
}

/// The last part goes on until there's a new plan.
#[derive(Debug, Clone, Copy)]
struct Plan([Part; 3]);

impl Plan {
    /// What to hold after this time, for someone who keeps an eye on something or not.
    fn keys(
        &self,
        mut time: f32,
        body: &Body,
        up: Vec3,
        watched: Option<Vec3>,
        weapon: Weapon,
        tuning: &Tuning,
        dt: f32,
    ) -> PlayerInput {
        let mut part = &self.0[2];
        for earlier in &self.0[..2] {
            if time < earlier.seconds {
                part = earlier;
                break;
            }
            time -= earlier.seconds;
        }
        let way = match part.aim {
            Aim::Along(direction) => direction,
            Aim::At(place) | Aim::Blast(place, _) | Aim::Recoil(place) => place - body.position,
            Aim::Course(place) => correction(body.velocity, place - body.position, tuning.pak_push),
        };
        let way = way.try_normalize().unwrap_or(Vec3::NEG_Z);
        // The rope goes where you look.
        let throwing = part.grapple && body.grapple.hook.is_none();
        let shoots_at = match part.aim {
            Aim::Blast(_, lean) => {
                let (sin, cos) = lean.sin_cos();
                Some(-up * cos - way.reject_from(up).normalize_or_zero() * sin)
            }
            Aim::Recoil(place) => {
                let push = correction(body.velocity, place - body.position, tuning.shotgun_recoil);
                push.try_normalize().map(|it| -it)
            }
            _ => None,
        };
        let facing = match watched {
            _ if let Some(way) = shoots_at => way,
            Some(place) if !throwing => {
                let eye = body.position + up * EYE_OFFSET;
                (place - eye).normalize_or(way)
            }
            _ => way,
        };
        let look = turned(body.look, facing, up, dt);
        let (movement, fits) = if part.pak || !part.boots {
            towards(way, look * Vec3::X, look * Vec3::NEG_Z)
        } else {
            let right = (look * Vec3::X).reject_from(up).normalize_or_zero();
            let (movement, _) = towards(way.reject_from(up), right, up.cross(right));
            (movement, 1.0)
        };
        PlayerInput {
            look,
            movement: if part.run { movement } else { Vec2::ZERO },
            jump: part.jump,
            // It pushes along the keys, and those only go the ways they go from here.
            pak: part.pak && fits > 0.85,
            grapple: part.grapple && (!throwing || look.mul_vec3(Vec3::NEG_Z).dot(way) > 0.999),
            boots: part.boots,
            fire: part.fire.is_some()
                && shoots_at
                    .is_some_and(|it| look.mul_vec3(Vec3::NEG_Z).dot(it) > 0.99 * it.length()),
            weapon,
            ..default()
        }
    }

    fn boots_at(&self, time: f32) -> bool {
        let [first, second, last] = &self.0;
        match time {
            _ if time < first.seconds => first.boots,
            _ if time < first.seconds + second.seconds => second.boots,
            _ => last.boots,
        }
    }

    /// What it still wants to fire after this time, to get somewhere.
    fn fires(&self, time: f32) -> Option<Weapon> {
        let ends = [
            self.0[0].seconds,
            self.0[0].seconds + self.0[1].seconds,
            f32::INFINITY,
        ];
        let left = (self.0.iter().zip(ends)).filter(|(_, end)| time < *end);
        left.filter_map(|(part, _)| part.fire).next()
    }

    /// The seconds after which nothing pulls or pushes any more. Infinite if something does.
    fn drifts_after(&self) -> f32 {
        let last = &self.0[2];
        if last.boots || last.grapple || last.pak || last.fire.is_some() {
            return f32::INFINITY;
        }
        self.0[0].seconds + self.0[1].seconds
    }

    /// What's left of it after some time.
    fn after(mut self, mut time: f32) -> Self {
        for part in &mut self.0[..2] {
            let gone = time.min(part.seconds);
            part.seconds -= gone;
            time -= gone;
        }
        self
    }
}

/// Ways of getting somewhere. Without all of them it still runs, jumps and uses the pak.
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Never {
    pub boots_off: bool,
    pub grapple: bool,
    /// Rocket jumps, and the recoil of the shotgun.
    pub shooting: bool,
}

#[cfg(test)]
impl Plan {
    fn without(self, never: Never) -> Self {
        Self(self.0.map(|part| {
            let aim = match part.aim {
                // These are only ways to look for a shot.
                Aim::Blast(place, _) | Aim::Recoil(place) if never.shooting => Aim::At(place),
                aim => aim,
            };
            Part {
                aim,
                boots: part.boots || never.boots_off,
                grapple: part.grapple && !never.grapple,
                fire: part.fire.filter(|_| !never.shooting),
                ..part
            }
        }))
    }
}

/// The keys that go this way, for someone whose keys go right and forward like that. Also how
/// well they can, from 0 to 1.
fn towards(way: Vec3, right: Vec3, forward: Vec3) -> (Vec2, f32) {
    let keys = Vec2::new(way.dot(right), way.dot(forward));
    let fits = keys.length() / way.length().max(1e-3);
    // As they arrive on other machines.
    let steps = MOVEMENT_STEPS;
    ((keys.normalize_or_zero() * steps).round() / steps, fits)
}

/// The part of what's left that a view turns in a second.
pub const EAGER: f32 = 16.0;

/// Turns the view the way a hand does: fast at first, then slower as it gets there.
pub fn turned(look: Quat, facing: Vec3, up: Vec3, dt: f32) -> Quat {
    /// In radians/s.
    const FASTEST: f32 = 11.0;
    let wanted = Transform::default().looking_to(facing, up).rotation;
    // Bots do this thousands of times to look ahead, so it's close to the real angle but
    // without any sines.
    let left = (8.0 * (1.0 - look.dot(wanted).abs())).max(0.0).sqrt();
    let step = (left * EAGER).min(FASTEST) * dt;
    if left <= step.max(1e-3) {
        wanted
    } else {
        look.lerp(wanted, step / left)
    }
}

/// Which way to push so that you end up flying towards something, as fast as possible.
fn correction(velocity: Vec3, towards: Vec3, push: f32) -> Vec3 {
    let Some(towards) = towards.try_normalize() else {
        return -velocity;
    };
    let along = velocity.dot(towards);
    let sideways = velocity - towards * along;
    let left = push * push - sideways.length_squared();
    towards * left.max(0.0).sqrt() - sideways
}

/// What's left between a place and the goal, guessed from distances only.
struct Route {
    goal: Vec3,
    /// How close to it is close enough.
    there: f32,
    goal_asteroid: usize,
    /// From each asteroid, on the way to the goal's.
    from: Vec<Leg>,
}

struct Leg {
    /// Until it's on the goal's asteroid.
    seconds: f32,
    next: usize,
    /// The ground that's closest to the next one, from the middle.
    leave: Vec3,
    /// Seconds on foot after landing. Which side you land on only matters on the last one.
    last: f32,
}

impl Route {
    fn new(terrain: &Terrain, tuning: &Tuning, goal: Vec3, there: f32) -> Self {
        // Never better than what it can really do. Or else staying where it is and dreaming of
        // a fast jump always looks better than jumping.
        let push = if tuning.pak_charges >= 1.0 {
            tuning.pak_push
        } else {
            0.0
        };
        let speed = (tuning.jump_speed + 0.4 * push).max(3.0);
        let asteroids = &terrain.asteroids;
        let height = |i: usize| asteroids[i].2.height(goal - asteroids[i].1);
        let goal_asteroid = (0..asteroids.len())
            .min_by(|a, b| height(*a).total_cmp(&height(*b)))
            .unwrap_or_default();
        let leave = |a: usize, b: usize| asteroids[a].2.nearest(asteroids[b].1 - asteroids[a].1);
        let jumps: Vec<f32> = (0..asteroids.len())
            .flat_map(|a| (0..asteroids.len()).map(move |b| (a, b)))
            .map(|(a, b)| {
                let from = asteroids[a].1 + leave(a, b);
                let gap = asteroids[b].2.height(from - asteroids[b].1).max(0.0);
                // Long jumps go wrong more often.
                2.0 + gap / speed + (gap / 60.0).powi(2)
            })
            .collect();
        let mut from = vec![(f32::INFINITY, goal_asteroid); asteroids.len()];
        from[goal_asteroid].0 = 0.0;
        for _ in 0..asteroids.len() {
            for a in 0..asteroids.len() {
                for b in 0..asteroids.len() {
                    let through = from[b].0 + jumps[a * asteroids.len() + b];
                    if through < from[a].0 {
                        from[a] = (through, b);
                    }
                }
            }
        }
        let run_speed = tuning.run_speed.max(1.0);
        let from = (from.iter().enumerate())
            .map(|(i, &(seconds, next))| {
                let (_, middle, ground) = asteroids[next];
                let last = if next == goal_asteroid && next != i {
                    ground.way_around(leave(next, i), goal - middle) / run_speed
                } else {
                    0.0
                };
                Leg {
                    seconds,
                    next,
                    leave: leave(i, next),
                    last,
                }
            })
            .collect();
        Self {
            goal,
            there,
            goal_asteroid,
            from,
        }
    }

    /// Where to head for from this asteroid.
    fn next_stop(&self, terrain: &Terrain, asteroid: usize) -> Vec3 {
        if asteroid == self.goal_asteroid {
            self.goal
        } else {
            terrain.asteroids[self.from[asteroid].next].1
        }
    }

    /// Seconds from a place on an asteroid.
    fn on_foot(&self, foresight: &Foresight, asteroid: usize, place: Vec3) -> f32 {
        let (_, middle, ground) = foresight.terrain.asteroids[asteroid];
        let speed = foresight.tuning.run_speed.max(1.0);
        let place = place - middle;
        if asteroid == self.goal_asteroid {
            let goal = self.goal - middle;
            let height = (ground.height(place) - ground.height(goal)).abs();
            return (ground.way_around(place, goal) + height) / speed;
        }
        let leg = &self.from[asteroid];
        // You can see the next one from here, and so jump there, unless it's far around.
        let around = (ground.way_around(place, leg.leave) - 0.6 * ground.radius).max(0.0);
        around / speed + leg.seconds + leg.last
    }

    /// Seconds from any place in space, at any speed.
    fn estimate(&self, foresight: &Foresight, arena: (Vec3, f32), body: &Body) -> f32 {
        let Some(attraction) = foresight.terrain.attraction(body.position) else {
            return 0.0;
        };
        let asteroids = &foresight.terrain.asteroids;
        let index = |entity| asteroids.iter().position(|it| it.0 == entity);
        let nearest = index(attraction.asteroid).unwrap_or_default();
        let (_, middle, ground) = asteroids[nearest];

        // Turning on the boots, and falling to whatever is nearest.
        let pull = movement::pull(&attraction, foresight.tuning).max(0.1);
        let rising = body.velocity.dot(attraction.up);
        let height = (attraction.height - RADIUS).max(0.0);
        let fall = (rising + (rising * rising + 2.0 * pull * height).sqrt()) / pull;
        let sliding = body.velocity - attraction.up * rising;
        let landing = middle + ground.nearest(body.position + sliding * fall - middle);
        let falling = fall + self.on_foot(foresight, nearest, landing);

        // Or flying on in a straight line.
        let (direction, speed) = body.velocity.normalize_and_length();
        let flying = (asteroids.iter().enumerate())
            .filter_map(|(i, (_, middle, ground))| {
                let way = (ground.thicker(RADIUS)).meets(body.position - *middle, direction)?;
                (speed > 0.5).then_some((way, i))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(way, i)| {
                let landing = body.position + direction * way;
                way / speed + self.on_foot(foresight, i, landing)
            });

        // Nobody comes back from out there.
        let (arena_middle, arena_radius) = arena;
        let out = body.position.distance(arena_middle) / arena_radius;
        let danger = 60.0 * (out - 0.7).max(0.0);
        falling.min(flying.unwrap_or(f32::INFINITY)) + danger
    }
}

/// Who makes a plan in this tick: at most this many, because eight in the same one took longer
/// than a tick has. Everyone has a turn of their own every [`THINKS_EVERY`] steps, never two at
/// once. What's left goes to whoever has no plan yet, as after coming back.
fn whose_turn(
    bots: impl Iterator<Item = (Entity, usize, bool)> + Clone,
    tick: CurrentTick,
    most: usize,
) -> Vec<Entity> {
    let step = tick.1.step(tick.0);
    let regular = |number: usize| {
        tick.begins_step() && step % THINKS_EVERY == (number as u32 * 3) % THINKS_EVERY
    };
    let on_time = bots.clone().filter(|(_, number, _)| regular(*number));
    let without = bots.filter(|(_, number, has_plan)| !has_plan && !regular(*number));
    (on_time.chain(without))
        .map(|(bot, ..)| bot)
        .take(most)
        .collect()
}

/// Decides what every bot presses [`AHEAD`](super::AHEAD) seconds from now.
///
/// Making a plan takes a while, a tenth of a tick on a fast computer and most of one on a small
/// one. So it's made on another thread, and begins [`PLANNING`] seconds later.
pub fn think(
    mut bots: Query<
        (
            Entity,
            &mut Bot,
            &mut Planner,
            &Number,
            &Position,
            &LinearVelocity,
            (&Pak, &Grapple),
            (&Gun, &InFlight, &Health, &Armor),
        ),
        Without<Dead>,
    >,
    terrain: Res<Terrain>,
    tuning: Res<Tuning>,
    map: Res<Map>,
    tick: Res<CurrentTick>,
) {
    let arena = (map.middle, tuning.arena_radius);
    for (_, _, mut planner, ..) in &mut bots {
        let planner = &mut *planner;
        if let Some((left, _)) = &mut planner.next {
            *left -= 1;
        }
        if let Some((_, next)) = planner.next.take_if(|(left, _)| *left == 0) {
            let (plan, random) = next.take();
            (planner.plan, planner.random) = (Some(plan), random);
            planner.age = 0;
        }
    }
    let turns = whose_turn(
        (bots.iter())
            .filter(|(_, _, planner, ..)| planner.next.is_none())
            .map(|(entity, _, planner, number, ..)| (entity, number.0, planner.plan.is_some())),
        *tick,
        (tuning.bot_plans.round() as usize).max(1),
    );
    for (entity, mut bot, mut planner, _, position, velocity, moves, armed) in &mut bots {
        let (pak, grapple) = moves;
        let (gun, in_flight, health, armor) = armed;
        let mut body = Body::new(position.0, velocity.0, *pak, *grapple);
        body.look = bot.keys.look;
        // What it already decided can't be changed any more. So it thinks about where that
        // leaves it.
        let everything = Foresight {
            terrain: &terrain,
            tuning: &tuning,
        };
        let mut now = *tick;
        everything.arm(&mut body, *gun, in_flight, now);
        for keys in &bot.decided {
            everything.step(&mut body, keys, now);
            now.0 += 1;
        }
        let Some((attraction, _)) = everything.ground(&mut body) else {
            continue;
        };

        let planner = &mut *planner;
        planner.foreseen = body.position;
        planner.speeding = body.velocity;
        planner.stayed.1 += 1;
        if body.position.distance(planner.stayed.0) > SAME_PLACE {
            planner.stayed = (body.position, 0);
        }
        let dt = 1.0 / tick.1.per_second() as f32;
        // What the plan says to press when it's this many ticks old.
        let keys = |plan: &Plan, age: u32, body: &Body, up: Vec3| {
            let seconds = age as f32 * dt;
            let fires = plan.fires(seconds);
            let weapon = fires.unwrap_or(planner.weapon);
            let mut keys = plan.keys(seconds, body, up, planner.watched, weapon, &tuning, dt);
            // Whoever fights decides on that later.
            keys.reload = fires.is_none();
            keys
        };
        if let Some(plan) = &planner.plan {
            bot.keys = keys(plan, planner.age, &body, attraction.up);
        }
        let turn = turns.contains(&entity);
        let begins = tick.count(PLANNING).max(1);
        if turn {
            // The next plan is about where the one it has gets it until then.
            for later in 0..begins {
                let Some((attraction, _)) = everything.ground(&mut body) else {
                    break;
                };
                let pressed = match &planner.plan {
                    Some(plan) => keys(plan, planner.age + later, &body, attraction.up),
                    None => bot.keys.clone(),
                };
                body.look = pressed.look;
                everything.step(&mut body, &pressed, now);
                now.0 += 1;
            }
        }
        if let Some(plan) = planner.plan {
            planner.shooting = plan.fires(planner.age as f32 * dt).is_some();
            planner.age += 1;
        }
        if !turn {
            continue;
        }

        let reach = body.velocity.length() * HORIZON + 30.0;
        let question = Question {
            terrain: terrain.around(body.position, reach),
            tuning: tuning.clone(),
            arena,
            goal: planner.goal.unwrap_or(body.position),
            there: planner.there,
            watched: planner.watched,
            fight: planner.fight,
            weapon: planner.weapon,
            #[cfg(not(test))]
            tricks: planner.tricks,
            #[cfg(test)]
            tricks: Tricks {
                drifting: planner.drifting.max(planner.tricks.drifting),
                ..planner.tricks
            },
            #[cfg(test)]
            never: planner.never,
            health: health.0 + armor.0,
            restless: planner.stayed.1 as f32 * dt,
            old: (planner.plan).map(|plan| plan.after((planner.age + begins - 1) as f32 * dt)),
            body,
            now,
            random: planner.random.clone(),
        };
        planner.next = Some((begins, Later::new(move || question.answer())));
    }
}

/// Everything it takes to make a plan, wherever that happens.
struct Question {
    /// What's nearby.
    terrain: Terrain,
    tuning: Tuning,
    arena: (Vec3, f32),
    goal: Vec3,
    there: f32,
    watched: Option<Vec3>,
    fight: Option<Fight>,
    weapon: Weapon,
    tricks: Tricks,
    #[cfg(test)]
    never: Never,
    /// With armor.
    health: f32,
    restless: f32,
    /// What's left of the plan it has.
    old: Option<Plan>,
    /// When the plan begins.
    body: Body,
    now: CurrentTick,
    random: Random,
}

impl Question {
    fn answer(self) -> (Plan, Random) {
        crate::measure!("new plan");
        #[cfg(test)]
        count(0, 1);
        let foresight = Foresight {
            terrain: &self.terrain,
            tuning: &self.tuning,
        };
        let (mut body, now) = self.body.in_steps(self.now);
        let thought = Thought {
            foresight,
            arena: self.arena,
            route: Route::new(&self.terrain, &self.tuning, self.goal, self.there),
            watched: self.watched,
            fight: self.fight,
            weapon: self.weapon,
            tricks: self.tricks,
            #[cfg(test)]
            never: self.never,
            // What it can lose from here on.
            health: self.health - body.hurt,
            now,
            restless: self.restless,
        };
        (body.hurt, body.shells) = (0.0, 0);
        let mut random = self.random;
        let plan = thought.best(&body, self.old, &mut random);
        (plan, random)
    }
}

struct Thought<'a> {
    foresight: Foresight<'a>,
    arena: (Vec3, f32),
    route: Route,
    watched: Option<Vec3>,
    fight: Option<Fight>,
    weapon: Weapon,
    tricks: Tricks,
    #[cfg(test)]
    never: Never,
    health: f32,
    now: CurrentTick,
    /// Seconds since it got anywhere. The longer, the less it likes to stay, whatever it
    /// thinks that is good for.
    restless: f32,
}

impl Thought<'_> {
    /// What it takes for shooting to get somewhere, in seconds.
    fn pain(&self, body: &Body) -> f32 {
        let deadly = body.hurt > 0.0 && self.health - body.hurt < self.tricks.spare;
        body.hurt * self.tricks.price
            + if deadly { 1000.0 } else { 0.0 }
            + body.shells as f32 * SHELL
    }

    /// Seconds until it's there, with everything that speaks against it. Doesn't look closer
    /// at what's clearly worse than the best so far.
    fn cost(&self, plan: &Plan, body: &Body, best: f32) -> f32 {
        crate::measure!("Thought::cost");
        #[cfg(test)]
        count(1, 1);
        let tuning = self.foresight.tuning;
        let start = body.position;
        let mut body = *body;
        let mut now = self.now;
        let before = body.pak.charges(now, tuning).floor();
        let rate = now.1.per_second() as f32;
        let mut used = 0.0;
        let drifts_after = plan.drifts_after();
        let ticks = (HORIZON * rate) as u32;
        let moment = ticks / MOMENTS;
        // Added up over the moments of a fight.
        let mut trouble = 0.0;
        let mut moments = 0.0;
        for tick in 0..ticks {
            let seconds = tick as f32 / rate;
            #[cfg(test)]
            count(2, 1);
            if let Some(fight) = &self.fight
                && tick % moment == moment - 1
            {
                trouble += self.trouble(fight, &body, seconds, !plan.boots_at(seconds));
                moments += 1.0;
            }
            if tick == ticks * 2 / 5 {
                let guess = match self.fight {
                    Some(_) => trouble / moments * HORIZON + used * CHARGE,
                    None => seconds + self.route.estimate(&self.foresight, self.arena, &body),
                } + self.pain(&body);
                if guess > best + CLEARLY {
                    return guess;
                }
            }
            if self.fight.is_none()
                && seconds > drifts_after
                && body.pak.pushing(now, tuning).is_none()
                && body.blast.is_none()
                && let Some(arrives) = self.drift(&mut body, HORIZON - seconds)
            {
                if let Some(arrives) = arrives {
                    return seconds + arrives + used * CHARGE + self.pain(&body);
                }
                break;
            }
            let Some((attraction, _)) = self.foresight.ground(&mut body) else {
                break;
            };
            let keys = plan.keys(
                seconds,
                &body,
                attraction.up,
                self.watched,
                plan.fires(seconds).unwrap_or(self.weapon),
                tuning,
                1.0 / rate,
            );
            body.look = keys.look;
            let began = body.pak.burst.map(|it| it.began_at);
            self.foresight.step(&mut body, &keys, now);
            if body.pak.burst.map(|it| it.began_at) != began {
                used += 1.0;
            }
            now.0 += 1;
            if self.fight.is_none() && body.position.distance(self.route.goal) < self.route.there {
                return seconds + 1.0 / rate + used * CHARGE + self.pain(&body);
            }
        }
        // The last charge is worth the most.
        let price = if used >= before { 2.0 } else { 1.0 };
        let staying = (1.0 - body.position.distance(start) / (2.0 * SAME_PLACE)).max(0.0);
        let rest = self.route.estimate(&self.foresight, self.arena, &body);
        let common = self.restless * staying + used * CHARGE * price + self.pain(&body);
        let Some(fight) = &self.fight else {
            return HORIZON + common + rest;
        };
        // Being far away is fine, but not being on the way to somewhere else.
        let far = body.position.distance(fight.place) > fight.far;
        let rest = if far { rest } else { (rest - 6.0).max(0.0) };
        trouble / moments.max(1.0) * HORIZON + common + rest * 0.4
    }

    /// How bad a moment in a fight is, from about -1 to 3.
    fn trouble(&self, fight: &Fight, body: &Body, seconds: f32, drifting: bool) -> f32 {
        let them = fight.place + fight.velocity * seconds.min(1.0);
        let (way, distance) = (them - body.position).normalize_and_length();
        let too_close = (1.0 - distance / fight.near).max(0.0);
        let too_far = ((distance - fight.far) / fight.far).clamp(0.0, 1.5);
        let visible = self.foresight.terrain.sees(body.position, them);
        let cover = match (visible, fight.hide > 0.0) {
            (true, _) => fight.hide,
            (false, true) => 0.0,
            (false, false) => 1.0,
        };
        // Whoever crosses their view quickly is hard to hit.
        let crossing = (body.velocity - fight.velocity).reject_from(way).length();
        // But whoever charges wants to meet them.
        let crossing = if fight.near < 1.0 {
            0.0
        } else {
            crossing.min(20.0)
        };
        // But whoever flies in a straight line isn't, however fast.
        let easy = if drifting && visible {
            self.tricks.drifting
        } else {
            0.0
        };
        too_close + too_far + cover + easy - crossing * 0.04
    }

    /// With nothing to pull or push it, everything that happens for a while is a straight
    /// line. None if there's something in the way, or else when it arrives, if it does.
    fn drift(&self, body: &mut Body, seconds: f32) -> Option<Option<f32>> {
        let (direction, speed) = body.velocity.normalize_and_length();
        let way = speed * seconds;
        if !(self.foresight.terrain).is_clear(body.position, direction, way) {
            return None;
        }
        let arrives = meets(body.position, direction, self.route.goal, self.route.there);
        let arrives = arrives.filter(|it| *it < way).map(|it| it / speed);
        body.place(body.position + direction * way);
        Some(arrives)
    }

    fn best(&self, body: &Body, old: Option<Plan>, random: &mut Random) -> Plan {
        let old = old.map(|plan| (self.cost(&plan, body, f32::INFINITY), plan));
        let mut tried: Vec<(f32, Plan)> = old.into_iter().collect();
        let mut best = old.map_or(f32::INFINITY, |it| it.0);
        let mut try_out = |plan: Plan, tried: &mut Vec<(f32, Plan)>| {
            #[cfg(test)]
            let plan = plan.without(self.never);
            let cost = self.cost(&plan, body, best);
            best = best.min(cost);
            tried.push((cost, plan));
        };
        for plan in self.obvious(body) {
            try_out(plan, &mut tried);
        }
        for plan in self.rocket_jumps(body, random) {
            try_out(plan, &mut tried);
        }
        for plan in self.recoils(body, random) {
            try_out(plan, &mut tried);
        }
        for _ in 0..16 {
            try_out(self.anything(body, random), &mut tried);
        }
        for _ in 0..4 {
            if let Some(plan) = self.swing(body, random) {
                try_out(plan, &mut tried);
            }
        }
        // Then a little different from what worked best.
        for _ in 0..2 {
            tried.sort_by(|a, b| a.0.total_cmp(&b.0));
            for i in 0..6 {
                let plan = varied(tried[i / 3].1, random);
                try_out(plan, &mut tried);
            }
        }
        let best = (tried.iter()).min_by(|a, b| a.0.total_cmp(&b.0));
        let (cost, plan) = *best.expect("there's always something obvious");
        match old {
            Some((before, old)) if before < cost + STUBBORN => old,
            _ => plan,
        }
    }

    fn next_stop(&self, body: &Body) -> (Vec3, Vec3) {
        let terrain = self.foresight.terrain;
        let attraction = terrain.attraction(body.position);
        let nearest = attraction.and_then(|it| {
            let mut asteroids = terrain.asteroids.iter();
            asteroids.position(|asteroid| asteroid.0 == it.asteroid)
        });
        let up = attraction.map_or(Vec3::Y, |it| it.up);
        (
            self.route.next_stop(terrain, nearest.unwrap_or_default()),
            up,
        )
    }

    /// What anyone would think of first.
    fn obvious(&self, body: &Body) -> Vec<Plan> {
        let (stop, up) = self.next_stop(body);
        let terrain = self.foresight.terrain;
        let ground =
            (terrain.attraction(body.position)).and_then(|it| terrain.shape_of(it.asteroid));
        let there = ground.map_or(Vec3::ZERO, |(middle, ground)| {
            ground.towards(body.position - middle, stop - middle)
        });
        let part = Part {
            seconds: 0.0,
            aim: Aim::At(stop),
            run: true,
            boots: true,
            jump: false,
            pak: false,
            grapple: false,
            fire: None,
        };
        let mut plans = vec![
            Plan([part; 3]),
            Plan(
                [Part {
                    boots: false,
                    ..part
                }; 3],
            ),
            Plan([Part { jump: true, ..part }; 3]),
        ];
        // To the other side of something flat, looking at the goal only leads to right above it.
        if ground.is_some_and(|it| !it.1.is_ball()) {
            let around = Part {
                seconds: 0.7,
                aim: Aim::Along(there),
                ..part
            };
            plans.push(Plan([around, around, part]));
        }
        // Around whatever is in the way.
        for degrees in [-100.0_f32, -60.0, -30.0, 30.0, 60.0, 100.0] {
            let aside = Quat::from_axis_angle(up, degrees.to_radians()) * there;
            let first = Part {
                seconds: 0.7,
                aim: Aim::Along(aside),
                ..part
            };
            plans.push(Plan([first, part, part]));
        }
        // Off to another asteroid, or just correcting the course.
        for wait in [0.0, 0.15, 0.4] {
            let first = Part {
                seconds: wait,
                jump: true,
                ..part
            };
            let push = Part {
                seconds: 0.5,
                aim: Aim::Course(stop),
                boots: false,
                pak: true,
                ..part
            };
            let fly = Part { pak: false, ..push };
            plans.push(Plan([first, push, fly]));
            plans.push(Plan([first, fly, fly]));
            plans.push(Plan([first, push, Part { boots: true, ..fly }]));
        }
        // With a run-up, for when the pak is empty. Coming down on the far side is sure,
        // staying in the air in between isn't, so there are a few to choose from.
        for (run_up, aim) in [(0.4, stop), (1.0, stop), (0.4, stop + up * 20.0)] {
            let aim = Aim::At(aim);
            let first = Part {
                seconds: run_up,
                aim,
                ..part
            };
            let leap = Part {
                seconds: 0.1,
                jump: true,
                ..first
            };
            let fly = Part {
                boots: false,
                ..first
            };
            plans.push(Plan([first, leap, fly]));
        }
        plans
    }

    fn anything(&self, body: &Body, random: &mut Random) -> Plan {
        let (stop, _) = self.next_stop(body);
        let towards = (stop - body.position).normalize_or(Vec3::Y);
        Plan([(); 3].map(|()| Part {
            seconds: random.between(0.05, 1.2),
            aim: if random.chance(0.4) {
                Aim::Course(stop)
            } else {
                Aim::Along(
                    (towards + random.direction() * random.between(0.0, 2.0)).normalize_or(towards),
                )
            },
            run: true,
            boots: random.chance(0.5),
            jump: random.chance(0.4),
            pak: random.chance(0.35),
            grapple: false,
            fire: None,
        }))
    }
}

/// Seconds that turning around takes.
const TURNS: f32 = 0.3;
/// In m. Further up, the ground is out of reach for a rocket jump.
const LOW: f32 = 4.0;

impl Thought<'_> {
    /// Fires the shotgun the other way. It works anywhere, also in flight, where there's nothing
    /// for a rocket to go off at, and costs no health. But it takes a while to turn around, and
    /// there are only two shells.
    fn recoils(&self, body: &Body, random: &mut Random) -> Vec<Plan> {
        /// Seconds. Waiting longer than this for a shell is no plan.
        const PATIENCE: f32 = 1.6;

        let tuning = self.foresight.tuning;
        let shotgun = Weapon::Shotgun;
        let ready = body.gun.ready_in(shotgun, self.now, tuning).max(TURNS);
        if !self.tricks.recoil
            || tuning.shotgun_recoil <= 0.0
            || ready > PATIENCE
            || (self.fight.is_some() && self.weapon != shotgun)
        {
            return Vec::new();
        }
        let (stop, up) = self.next_stop(body);
        let low = (self.foresight.terrain).first_hit(body.position, -up, 2.0 * RADIUS);
        let plan = |wait: f32, boots: bool, pak: bool| {
            let turn = Part {
                seconds: ready + wait,
                aim: Aim::Recoil(stop),
                run: true,
                // On the ground until then, or in flight all along.
                boots: low.is_some(),
                jump: false,
                pak: false,
                grapple: false,
                fire: None,
            };
            let shoot = Part {
                seconds: 0.12,
                boots: false,
                jump: low.is_some(),
                fire: Some(shotgun),
                ..turn
            };
            let fly = Part {
                aim: Aim::Course(stop),
                boots,
                pak,
                fire: None,
                ..turn
            };
            Plan([turn, shoot, fly])
        };
        vec![
            plan(0.0, false, false),
            plan(0.0, true, false),
            plan(
                random.between(0.0, 0.8),
                random.chance(0.3),
                random.chance(0.4),
            ),
        ]
    }

    /// Looks at the ground, jumps and fires a rocket at it, all while running on. None if it
    /// can't or wouldn't.
    fn rocket_jumps(&self, body: &Body, random: &mut Random) -> Vec<Plan> {
        let tuning = self.foresight.tuning;
        let launcher = Weapon::RocketLauncher;
        let costs = tuning.rocket_damage * tuning.rocket_self_damage;
        if body.blast.is_some()
            || self.health - costs * 0.8 < self.tricks.spare
            // Nobody puts their weapon away in a fight for this.
            || (self.fight.is_some() && self.weapon != launcher)
        {
            return Vec::new();
        }
        let (stop, up) = self.next_stop(body);
        if (self.foresight.terrain)
            .first_hit(body.position, -up, LOW)
            .is_none()
        {
            return Vec::new();
        }
        let ready = body.gun.ready_in(launcher, self.now, tuning).max(TURNS);
        let plan = |lean: f32, wait: f32, boots: bool, pak: bool| {
            let turn = Part {
                seconds: ready + wait,
                aim: Aim::Blast(stop, lean),
                run: true,
                boots: true,
                jump: false,
                pak: false,
                grapple: false,
                fire: None,
            };
            let jump = Part {
                seconds: 0.12,
                jump: true,
                fire: Some(launcher),
                ..turn
            };
            let fly = Part {
                aim: Aim::Course(stop),
                boots,
                pak,
                ..turn
            };
            Plan([turn, jump, fly])
        };
        vec![
            plan(0.2, 0.0, false, false),
            plan(0.6, 0.0, false, false),
            plan(0.6, 0.0, true, false),
            plan(0.4, 0.0, false, true),
            plan(
                random.between(0.0, 1.2),
                random.between(0.0, 0.6),
                random.chance(0.3),
                random.chance(0.3),
            ),
        ]
    }

    /// On to the rope somewhere along the way, around, and off again.
    fn swing(&self, body: &Body, random: &mut Random) -> Option<Plan> {
        let range = self.foresight.tuning.grapple_range;
        if range <= 0.0 || body.velocity.length() < 5.0 {
            return None;
        }
        let wait = random.between(0.0, 0.8);
        let from = body.position + body.velocity * wait;
        let (stop, _) = self.next_stop(body);
        let asteroids = &self.foresight.terrain.asteroids;
        let (_, middle, ground) = asteroids[(random.part() * asteroids.len() as f32) as usize];
        let side = ground.on_ball(ground.nearest(from - middle)) + random.direction() * 0.5;
        // Half a metre deep, so that it surely meets the ground.
        let point = ground.point(side.normalize_or(Vec3::Y));
        let hook = middle + point - ground.up_at(point) * 0.5;
        if hook.distance(from) > range {
            return None;
        }
        let before = Part {
            seconds: wait,
            aim: Aim::At(hook),
            run: false,
            boots: false,
            jump: false,
            pak: false,
            grapple: false,
            fire: None,
        };
        let on = Part {
            seconds: random.between(0.2, 1.5),
            grapple: true,
            ..before
        };
        let after = Part {
            aim: Aim::Course(stop),
            run: true,
            boots: random.chance(0.5),
            ..before
        };
        Some(Plan([before, on, after]))
    }
}

fn varied(mut plan: Plan, random: &mut Random) -> Plan {
    for part in &mut plan.0 {
        part.seconds = (part.seconds + random.between(-0.2, 0.2)).max(0.0);
        if let Aim::Along(direction) = &mut part.aim {
            *direction = (*direction + random.direction() * 0.3).normalize_or(*direction);
        }
        if let Aim::Blast(_, lean) = &mut part.aim {
            *lean = (*lean + random.between(-0.2, 0.2)).max(0.0);
        }
    }
    let part = &mut plan.0[(random.part() * 3.0) as usize];
    if random.chance(0.3) {
        part.boots = !part.boots;
    } else if random.chance(0.3) {
        part.pak = !part.pak;
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{host::MOST_PLAYERS, simulation::TickRate};

    /// However many can plan in a tick, eight bots without a plan all have one an eighth of a
    /// second later, and after that each gets another one just as often.
    #[test]
    fn bots_take_turns_to_plan() {
        let mut world = World::new();
        let bots: Vec<Entity> = (0..MOST_PLAYERS)
            .map(|_| world.spawn_empty().id())
            .collect();
        for rate in [64.0, 96.0, 128.0].map(TickRate::closest_to) {
            let round = (rate.per_second() / 8.0) as u32;
            for (most, start) in (1..=8).flat_map(|it| (1000..1000 + round).map(move |at| (it, at)))
            {
                let mut plans = [0; MOST_PLAYERS];
                for tick in start..start + 5 * round {
                    let all = (bots.iter().enumerate()).map(|(i, bot)| (*bot, i, plans[i] > 0));
                    let turns = whose_turn(all, CurrentTick(tick, rate), most);
                    assert!(turns.len() <= most);
                    for (i, bot) in bots.iter().enumerate() {
                        plans[i] += turns.iter().filter(|it| *it == bot).count();
                    }
                    let all_at_once = most == MOST_PLAYERS && tick == start;
                    if all_at_once || tick == start + round - 1 {
                        assert!(
                            plans.iter().all(|it| *it > 0),
                            "{most}, {rate:?}: {plans:?}"
                        );
                    }
                }
                let usual = plans.iter().all(|it| (5..=6).contains(it));
                assert!(usual, "{most}, {rate:?}: {plans:?}");
            }
        }
    }

    /// Someone alone doesn't wait for a turn.
    #[test]
    fn a_bot_alone_plans_at_once() {
        let bot = World::new().spawn_empty().id();
        for tick in 0..16 {
            let tick = CurrentTick(tick, TickRate::default());
            assert_eq!(whose_turn([(bot, 0, false)].into_iter(), tick, 1), [bot]);
        }
    }
}
