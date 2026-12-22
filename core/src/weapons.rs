//! The weapons, and what they fire.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::{
    ecs::system::SystemParam,
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use crate::{
    combat::{Dead, Health, Hit, Hits},
    controls::PlayerInput,
    map::Built,
    player::{EYE_OFFSET, HITBOX, Hitbox, Player},
    simulation::{CurrentTick, TickRate},
    tuning::Tuning,
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Announced>()
        .add_message::<Shot>()
        .add_message::<Struck>()
        .add_message::<Exploded>();
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Reflect)]
pub enum Weapon {
    #[default]
    RocketLauncher,
    Shotgun,
    Revolver,
    /// Everything it does is in [`hammer`](crate::hammer).
    Hammer,
}

/// The numbers of one weapon, from the settings.
struct Stats {
    /// Of what it fires. 0 hits at once, except for rockets.
    speed: f32,
    delay: f32,
    recoil: f32,
    /// Of each projectile. Rockets have their own rules.
    damage: f32,
    knockback: f32,
    /// How often it can shoot before it has to be reloaded. 0 never has to.
    magazine: f32,
    /// Seconds for the whole magazine, or for each shot if it [loads one by
    /// one](Weapon::loads_one_by_one).
    reload: f32,
}

impl Weapon {
    pub const ALL: [Self; 4] = [
        Self::RocketLauncher,
        Self::Shotgun,
        Self::Revolver,
        Self::Hammer,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::RocketLauncher => "Rocket launcher",
            Self::Shotgun => "Shotgun",
            Self::Revolver => "Revolver",
            Self::Hammer => "Sledgehammer",
        }
    }

    fn stats(self, tuning: &Tuning) -> Stats {
        match self {
            Self::RocketLauncher => Stats {
                speed: tuning.rocket_speed,
                delay: tuning.rocket_delay,
                // What would push you back goes out of the back.
                recoil: 0.0,
                damage: tuning.rocket_damage,
                knockback: tuning.rocket_knockback,
                magazine: tuning.rocket_magazine,
                reload: tuning.rocket_reload,
            },
            Self::Shotgun => Stats {
                speed: tuning.shotgun_speed,
                delay: tuning.shotgun_delay,
                recoil: tuning.shotgun_recoil,
                damage: tuning.shotgun_damage,
                knockback: tuning.shotgun_knockback,
                magazine: tuning.shotgun_magazine,
                reload: tuning.shotgun_reload,
            },
            Self::Revolver => Stats {
                speed: tuning.revolver_speed,
                delay: tuning.revolver_delay,
                recoil: tuning.revolver_recoil,
                damage: tuning.revolver_damage,
                knockback: tuning.revolver_knockback,
                magazine: tuning.revolver_magazine,
                reload: tuning.revolver_reload,
            },
            // It fires nothing, and how hard it hits depends on more than settings.
            Self::Hammer => Stats {
                speed: 0.0,
                delay: tuning.hammer_delay,
                recoil: 0.0,
                damage: 0.0,
                knockback: 0.0,
                magazine: 0.0,
                reload: 0.0,
            },
        }
    }

    /// How fast what it fires is, in m/s. 0 hits at once.
    pub fn speed(self, tuning: &Tuning) -> f32 {
        self.stats(tuning).speed
    }

    /// How much a shot pushes whoever fires it, in m/s.
    pub fn recoil(self, tuning: &Tuning) -> f32 {
        self.stats(tuning).recoil
    }

    /// Of its pellets or bullets in flight, in m. The shorter, the fewer there are to keep
    /// track of. Rockets have none.
    fn range(self) -> f32 {
        match self {
            Self::RocketLauncher => f32::INFINITY,
            Self::Shotgun => 80.0,
            Self::Revolver => 160.0,
            Self::Hammer => 0.0,
        }
    }

    /// Whether each shot goes into the magazine on its own, instead of all at once. Then
    /// you can shoot as soon as there's one in.
    pub fn loads_one_by_one(self) -> bool {
        match self {
            Self::RocketLauncher => true,
            Self::Shotgun | Self::Revolver | Self::Hammer => false,
        }
    }

    fn projectiles(self) -> usize {
        match self {
            Self::Shotgun => PELLETS,
            Self::RocketLauncher | Self::Revolver => 1,
            Self::Hammer => 0,
        }
    }

    /// Where the given one of its projectiles goes.
    fn direction(self, look: Quat, projectile: usize, tuning: &Tuning) -> Vec3 {
        match self {
            Self::Shotgun => pellet_direction(look, projectile, tuning.shotgun_spread),
            Self::RocketLauncher | Self::Revolver | Self::Hammer => look * Vec3::NEG_Z,
        }
    }
}

/// What a player's weapons are doing. The default is ready to shoot, with everything loaded.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Gun {
    /// All weapons share it, so switching back and forth is never a way to shoot faster.
    ready_at_tick: u32,
    /// Shots missing from each weapon's magazine, in the order of [`Weapon::ALL`].
    used: [u16; Weapon::ALL.len()],
    /// The weapon in hand. None in a new life, so that the first one is ready at once.
    held: Option<Weapon>,
    /// Until it's done, the weapon in hand can't shoot or be reloaded.
    switch: Option<Switch>,
    pub reload: Option<Reload>,
}

/// Taking another weapon in hand.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Switch {
    began_at: u32,
    done_at: u32,
}

/// How much of the time from one tick to another has passed, from 0 to 1.
fn part_done(began_at: u32, done_at: u32, now: u32) -> f32 {
    let takes = done_at.saturating_sub(began_at).max(1);
    (now.saturating_sub(began_at) as f32 / takes as f32).min(1.0)
}

/// Fills the whole magazine when it's done. If the weapon loads one by one, it adds a single
/// shot, and the next reload begins on the same tick until the magazine is full.
///
/// Switching weapons cancels it, and so does shooting what's already in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Reload {
    pub weapon: Weapon,
    pub began_at: u32,
    pub done_at: u32,
}

impl Reload {
    /// From 0 to 1.
    pub fn progress(&self, now: u32) -> f32 {
        part_done(self.began_at, self.done_at, now)
    }
}

impl Gun {
    /// How many shots are left in a weapon's magazine, and how many fit. None if it never
    /// has to be reloaded.
    pub fn loaded(&self, weapon: Weapon, tuning: &Tuning) -> Option<(u32, u32)> {
        let fit = weapon.stats(tuning).magazine.round() as u32;
        let used = u32::from(self.used[weapon as usize]);
        (fit > 0).then_some((fit.saturating_sub(used), fit))
    }

    /// How far a weapon has been brought up, from 0 to 1. Only at 1 can it shoot.
    pub fn raised(&self, weapon: Weapon, now: u32) -> f32 {
        if self.held.is_some_and(|held| held != weapon) {
            return 0.0;
        }
        (self.switch).map_or(1.0, |it| part_done(it.began_at, it.done_at, now))
    }

    /// Whether the last shot or swing was long enough ago.
    pub fn is_ready(&self, now: u32) -> bool {
        now >= self.ready_at_tick
    }

    /// Nothing can shoot or swing before this tick.
    pub fn wait_until(&mut self, tick: u32) {
        self.ready_at_tick = self.ready_at_tick.max(tick);
    }

    /// Starts or finishes switching weapons. Switching back takes just as long.
    fn take_in_hand(&mut self, weapon: Weapon, now: CurrentTick, tuning: &Tuning) {
        if self.held.is_some_and(|held| held != weapon) {
            self.reload = None;
            self.switch = Some(Switch {
                began_at: now.0,
                done_at: now.after(tuning.weapon_switch),
            });
        }
        self.held = Some(weapon);
        self.switch = self.switch.filter(|it| now.0 < it.done_at);
    }

    /// Finishes or starts reloading.
    fn handle_magazine(
        &mut self,
        wanted: bool,
        weapon: Weapon,
        now: u32,
        dt: f32,
        tuning: &Tuning,
    ) {
        let mut goes_on = false;
        if self.reload.is_some_and(|reload| now >= reload.done_at) {
            let missing = (self.loaded(weapon, tuning)).map_or(0, |(left, fit)| fit - left);
            goes_on = weapon.loads_one_by_one();
            self.used[weapon as usize] = match goes_on {
                true => missing.saturating_sub(1) as u16,
                false => 0,
            };
            self.reload = None;
        }
        if self.reload.is_none()
            && let Some((left, fit)) = self.loaded(weapon, tuning)
            && (left == 0 || ((wanted || goes_on) && left < fit))
        {
            let takes = (weapon.stats(tuning).reload / dt).round().max(1.0) as u32;
            self.reload = Some(Reload {
                weapon,
                began_at: now,
                done_at: now + takes,
            });
        }
    }

    /// What becomes of it in this tick, and whether it shoots. With the hammer it never does.
    pub fn after(
        mut self,
        input: &PlayerInput,
        now: CurrentTick,
        dt: f32,
        tuning: &Tuning,
    ) -> (Self, bool) {
        let weapon = input.weapon;
        self.take_in_hand(weapon, now, tuning);
        if self.switch.is_none() {
            self.handle_magazine(input.reload, weapon, now.0, dt, tuning);
        }
        if weapon == Weapon::Hammer || !input.fire || !self.can_shoot(weapon, now.0, tuning) {
            return (self, false);
        }
        self.reload = None;
        let used = &mut self.used[weapon as usize];
        *used = used.saturating_add(1);
        let delay = weapon.stats(tuning).delay;
        self.ready_at_tick = now.0 + (delay / dt).round().max(1.0) as u32;
        (self, true)
    }

    /// Seconds until a weapon could shoot, if it's taken in hand now. Also if it has to be
    /// loaded first.
    pub fn ready_in(&self, weapon: Weapon, now: CurrentTick, tuning: &Tuning) -> f32 {
        let in_hand = match self.switch {
            _ if self.held.is_some_and(|held| held != weapon) => now.after(tuning.weapon_switch),
            Some(switch) => switch.done_at,
            None => now.0,
        };
        let empty = (self.loaded(weapon, tuning)).is_some_and(|(left, _)| left == 0);
        let loaded = match self.reload.filter(|it| it.weapon == weapon) {
            Some(reload) if empty || !weapon.loads_one_by_one() => reload.done_at,
            None if empty => in_hand + now.count(weapon.stats(tuning).reload),
            _ => in_hand,
        };
        now.seconds_until(in_hand.max(loaded).max(self.ready_at_tick)) as f32
    }

    /// As if the match ran at [`STEPS`](crate::simulation::STEPS) all along.
    pub fn in_steps(self, rate: TickRate) -> Self {
        Self {
            ready_at_tick: rate.step(self.ready_at_tick),
            switch: self.switch.map(|it| Switch {
                began_at: rate.step(it.began_at),
                done_at: rate.step(it.done_at),
            }),
            reload: self.reload.map(|it| Reload {
                began_at: rate.step(it.began_at),
                done_at: rate.step(it.done_at),
                ..it
            }),
            ..self
        }
    }

    fn can_shoot(&self, weapon: Weapon, now: u32, tuning: &Tuning) -> bool {
        let any_in = || (self.loaded(weapon, tuning)).is_none_or(|(left, _)| left > 0);
        now >= self.ready_at_tick
            && self.switch.is_none()
            && (self.reload.is_none() || (weapon.loads_one_by_one() && any_in()))
    }
}

/// A player's shots that are still in flight. They are notes on the player rather than
/// things of their own, so rewinding a player for networking rewinds their shots too.
#[derive(Component, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct InFlight(pub Vec<Volley>);

/// Everything that left the gun at once: one rocket, one bullet, or all pellets.
///
/// Only `flying` ever changes: where the rest is follows from when it was fired.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "Packed", into = "Packed")]
pub struct Volley {
    pub weapon: Weapon,
    pub start: Vec3,
    /// The way the player was looking.
    pub aim: Quat,
    pub speed: f32,
    /// Also tells a player's volleys apart, as nobody fires twice in one tick.
    pub fired_at: u32,
    /// One bit for each projectile that hasn't hit anything yet.
    pub flying: u16,
}

/// How machines send a [`Volley`]. With everyone shooting, the same few dozen go around
/// up to 64 times a second, so every byte counts. Whole numbers take fewer, the smaller
/// they are.
#[derive(Serialize, Deserialize)]
struct Packed {
    weapon: Weapon,
    /// In 1/256 m.
    start: [i32; 3],
    /// In 1/32767. As bytes, because numbers this large would take three each.
    aim: [[u8; 2]; 4],
    /// In 1/16 m/s.
    speed: u32,
    fired_at: u32,
    flying: u16,
}

impl From<Volley> for Packed {
    fn from(volley: Volley) -> Self {
        Self {
            weapon: volley.weapon,
            start: (volley.start.to_array()).map(|it| (it * 256.0).round() as i32),
            aim: (volley.aim.to_array()).map(|it| ((it * 32767.0).round() as i16).to_le_bytes()),
            speed: (volley.speed * 16.0).round() as u32,
            fired_at: volley.fired_at,
            flying: volley.flying,
        }
    }
}

impl From<Packed> for Volley {
    fn from(packed: Packed) -> Self {
        let aim = (packed.aim).map(|it| f32::from(i16::from_le_bytes(it)) / 32767.0);
        Self {
            weapon: packed.weapon,
            start: Vec3::from_array(packed.start.map(|it| it as f32 / 256.0)),
            aim: Quat::from_array(aim),
            speed: packed.speed as f32 / 16.0,
            fired_at: packed.fired_at,
            flying: packed.flying,
        }
    }
}

impl Volley {
    pub fn new(weapon: Weapon, start: Vec3, aim: Quat, speed: f32, fired_at: u32) -> Self {
        let exact = Self {
            weapon,
            start,
            aim,
            speed,
            fired_at,
            flying: (1 << weapon.projectiles()) - 1,
        };
        // Rounded like the ones that are sent, or no two machines would agree on it.
        Packed::from(exact).into()
    }

    /// The ones that are still flying, by number, and which way each one goes.
    pub fn projectiles(&self, tuning: &Tuning) -> impl Iterator<Item = (usize, Vec3)> {
        (0..self.weapon.projectiles())
            .filter(|i| self.is_flying(*i))
            .map(|i| (i, self.weapon.direction(self.aim, i, tuning)))
    }

    pub fn is_flying(&self, projectile: usize) -> bool {
        self.flying & (1 << projectile) != 0
    }

    pub fn position_after(&self, direction: Vec3, seconds: f32) -> Vec3 {
        self.start + direction * self.speed * seconds
    }
}

/// Which shots and explosions were already shown, by who fired what and when. Networking
/// replays recent ticks to correct mistakes, and that shouldn't flash and bang all over
/// again.
#[derive(Resource, Default)]
pub struct Announced {
    /// With the weapon: if others guessed that you'd go on with the last one, they still
    /// have to see the real shot.
    shots: HashSet<(Entity, Weapon, u32)>,
    /// And where they were.
    explosions: HashMap<(Entity, u32), Vec3>,
    /// Of pellets and bullets, with the number of the projectile.
    strikes: HashSet<(Entity, u32, usize)>,
}

impl Announced {
    /// Longer than anything flies and any replay goes back, at every rate.
    const REMEMBER_TICKS: u32 = 2000;

    /// Whether this is news. It isn't anymore the next time.
    pub fn is_new_shot(&mut self, shot: &Shot, now: u32) -> bool {
        self.shots
            .retain(|(.., fired_at)| now.saturating_sub(*fired_at) < Self::REMEMBER_TICKS);
        self.shots
            .insert((shot.shooter, shot.weapon, shot.fired_at))
    }

    fn is_new_strike(&mut self, shooter: Entity, fired_at: u32, which: usize, now: u32) -> bool {
        self.strikes
            .retain(|(_, fired_at, _)| now.saturating_sub(*fired_at) < Self::REMEMBER_TICKS);
        self.strikes.insert((shooter, fired_at, which))
    }

    /// Whether this is news. If it turns out that a rocket didn't go off where it was shown
    /// to, then the real explosion is news as well.
    pub fn is_new_explosion(&mut self, explosion: &Exploded, now: u32) -> bool {
        const SAME_PLACE: f32 = 2.0;
        self.explosions
            .retain(|(_, fired_at), _| now.saturating_sub(*fired_at) < Self::REMEMBER_TICKS);
        let rocket = (explosion.shooter, explosion.fired_at);
        match self.explosions.get(&rocket) {
            Some(shown) if shown.distance(explosion.at) < SAME_PLACE => false,
            _ => {
                self.explosions.insert(rocket, explosion.at);
                true
            }
        }
    }
}

/// Someone fired. For showing it on screen; the simulation doesn't listen.
#[derive(Message, Debug, Clone, Serialize, Deserialize)]
pub struct Shot {
    pub shooter: Entity,
    pub weapon: Weapon,
    pub fired_at: u32,
    pub from: Vec3,
    /// Where each projectile ended up, if they hit at once. Otherwise they're
    /// [`InFlight`], and this is empty.
    pub ends: Vec<Vec3>,
}

/// A pellet or bullet in flight hit something. Every machine finds out for itself, as
/// there are too many of them to send messages about.
#[derive(Message, Debug, Clone)]
pub struct Struck {
    pub at: Vec3,
}

/// A rocket went off. Also only for showing it.
#[derive(Message, Debug, Clone, Serialize, Deserialize)]
pub struct Exploded {
    pub shooter: Entity,
    pub fired_at: u32,
    pub at: Vec3,
}

const PELLETS: usize = 12;
/// Of pellets and bullets that hit at once, in m.
const INSTANT_RANGE: f32 = 200.0;
/// Of anything in flight, in seconds.
const LIFETIME: f32 = 8.0;

/// Everyone who can be hit right now, and where.
#[derive(SystemParam)]
pub struct Targets<'w, 's> {
    players: Query<
        'w,
        's,
        (
            Entity,
            &'static Position,
            &'static Rotation,
            &'static PlayerInput,
        ),
        (With<Health>, Without<Dead>),
    >,
    bodies: Query<'w, 's, (), With<Player>>,
    space: SpatialQuery<'w, 's>,
}

impl Targets<'_, '_> {
    pub fn hitboxes(&self) -> Vec<(Entity, Hitbox)> {
        (self.players.iter())
            .map(|(player, position, rotation, input)| {
                (player, Hitbox::new(position.0, rotation.0, input.look))
            })
            .collect()
    }

    /// Whether nothing solid is between two places. Players don't count.
    pub fn is_open(&self, from: Vec3, to: Vec3) -> bool {
        let filter = SpatialQueryFilter::default();
        let solid = |entity| !self.bodies.contains(entity);
        Dir3::new_and_length(to - from).map_or(true, |(direction, distance)| {
            (self.space)
                .cast_ray_predicate(from, direction, distance, true, &filter, &solid)
                .is_none()
        })
    }

    /// The first thing a line meets: anything solid, or someone other than `shooter`. Bodies
    /// are only for bumping into each other, and hitboxes take their place.
    fn first_hit(
        &self,
        hitboxes: &[(Entity, Hitbox)],
        from: Vec3,
        direction: Dir3,
        range: f32,
        shooter: Entity,
    ) -> Option<(f32, Option<Entity>)> {
        let filter = SpatialQueryFilter::default();
        let solid = |entity| !self.bodies.contains(entity);
        let world = (self.space)
            .cast_ray_predicate(from, direction, range, true, &filter, &solid)
            .map(|hit| (hit.distance, None));
        let players = (hitboxes.iter())
            .filter(|(player, _)| *player != shooter)
            .filter_map(|(player, hitbox)| {
                Some((hitbox.hit(from, *direction, range)?, Some(*player)))
            });
        world
            .into_iter()
            .chain(players)
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// What someone gets from all projectiles that hit them in the same tick: damage and push.
type Victims = HashMap<Entity, (f32, Vec3)>;

fn strike(victims: &mut Victims, victim: Entity, direction: Vec3, stats: &Stats) {
    let (damage, push) = victims.entry(victim).or_default();
    *damage += stats.damage;
    *push += direction * stats.knockback;
}

fn add_hits(hits: &mut Hits, victims: Victims, shooter: Entity, weapon: Weapon) {
    // A fixed order, so that every machine gets the same result.
    let mut victims: Vec<_> = victims.into_iter().collect();
    victims.sort_by_key(|(victim, _)| *victim);
    for (victim, (damage, push)) in victims {
        hits.0.push(Hit {
            victim,
            attacker: Some(shooter),
            weapon: Some(weapon),
            damage,
            push,
        });
    }
}

pub fn fire(
    mut players: Query<
        (
            Entity,
            &PlayerInput,
            &Position,
            &Rotation,
            &mut LinearVelocity,
            &mut Gun,
            &mut InFlight,
        ),
        (With<Player>, Without<Dead>),
    >,
    targets: Targets,
    mut hits: ResMut<Hits>,
    mut shots: MessageWriter<Shot>,
    mut announced: ResMut<Announced>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    for (shooter, input, position, rotation, mut velocity, mut gun, mut in_flight) in &mut players {
        let weapon = input.weapon;
        let (handled, shoots) = gun.after(input, *tick, time.delta_secs(), &tuning);
        gun.set_if_neq(handled);
        if !shoots {
            continue;
        }
        let eye = position.0 + rotation.0 * Vec3::Y * EYE_OFFSET;
        let stats = weapon.stats(&tuning);
        let mut ends = Vec::new();

        if weapon == Weapon::RocketLauncher || stats.speed > 0.0 {
            // They go exactly where you aim, whatever your own speed, as in Quake.
            let volley = Volley::new(weapon, eye, input.look, stats.speed, tick.0);
            in_flight.0.push(volley);
            if weapon == Weapon::RocketLauncher {
                blow_back(&targets, &mut hits, shooter, eye, input.look, &tuning);
            }
        } else {
            let hitboxes = targets.hitboxes();
            let mut victims = Victims::default();
            for i in 0..weapon.projectiles() {
                let Ok(direction) = Dir3::new(weapon.direction(input.look, i, &tuning)) else {
                    continue;
                };
                let hit = targets.first_hit(&hitboxes, eye, direction, INSTANT_RANGE, shooter);
                let distance = hit.map_or(INSTANT_RANGE, |hit| hit.0);
                ends.push(eye + direction * distance);
                if let Some((_, Some(victim))) = hit {
                    strike(&mut victims, victim, *direction, &stats);
                }
            }
            add_hits(&mut hits, victims, shooter, weapon);
        }

        velocity.0 -= input.look * Vec3::NEG_Z * stats.recoil;
        let shot = Shot {
            shooter,
            weapon,
            fired_at: tick.0,
            from: eye,
            ends,
        };
        if announced.is_new_shot(&shot, tick.0) {
            shots.write(shot);
        }
    }
}

/// How far to the side the fire out of the back of a rocket launcher goes. The cosine of the
/// angle.
pub const BACKBLAST_WIDE: f32 = 0.85;

/// What the back of a rocket launcher does to whoever is there. Never to the one who fires it,
/// not even with their back to a wall.
fn blow_back(
    targets: &Targets,
    hits: &mut Hits,
    shooter: Entity,
    eye: Vec3,
    look: Quat,
    tuning: &Tuning,
) {
    /// In m/s, from right behind.
    const PUSH: f32 = 10.0;

    let back = look * Vec3::Z;
    for (victim, hitbox) in targets.hitboxes() {
        let at = hitbox.closest(eye + back * hitbox.middle.distance(eye));
        let (way, distance) = (at - eye).normalize_and_length();
        let strength = 1.0 - distance / tuning.rocket_backblast_reach.max(0.01);
        if victim == shooter
            || strength <= 0.0
            || way.dot(back) < BACKBLAST_WIDE
            || !targets.is_open(eye, at)
        {
            continue;
        }
        hits.0.push(Hit {
            victim,
            attacker: Some(shooter),
            weapon: Some(Weapon::RocketLauncher),
            damage: tuning.rocket_backblast * strength,
            push: back * PUSH * strength,
        });
    }
}

/// The same even pattern every time, so a good aim is always rewarded.
fn pellet_direction(look: Quat, pellet: usize, spread_degrees: f32) -> Vec3 {
    let widest = spread_degrees.clamp(0.0, 80.0).to_radians().tan();
    // Turning by the golden angle each time spreads points evenly over a disc.
    let golden_angle = PI * (3.0 - 5.0_f32.sqrt());
    let out = widest * ((pellet as f32 + 0.5) / PELLETS as f32).sqrt();
    let (sin, cos) = (pellet as f32 * golden_angle).sin_cos();
    (look * Vec3::new(out * cos, out * sin, -1.0)).normalize_or_zero()
}

pub fn fly(
    mut shooters: Query<(Entity, &mut InFlight)>,
    targets: Targets,
    structures: Query<(), With<Built>>,
    mut hits: ResMut<Hits>,
    mut explosions: MessageWriter<Exploded>,
    mut strikes: MessageWriter<Struck>,
    mut announced: ResMut<Announced>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    let hitboxes = targets.hitboxes();
    for (owner, mut in_flight) in &mut shooters {
        let mut left = Vec::new();
        for volley in &in_flight.0 {
            let weapon = volley.weapon;
            let stats = weapon.stats(&tuning);
            let age = tick.0.saturating_sub(volley.fired_at) as f32 * dt;
            let spent = age > LIFETIME || age * volley.speed > weapon.range();
            let mut flying = volley.flying;
            let mut victims = Victims::default();
            for (which, course) in volley.projectiles(&tuning) {
                let from = volley.position_after(course, age);
                let step = volley.position_after(course, age + dt) - from;
                let Ok((direction, distance)) = Dir3::new_and_length(step) else {
                    flying &= !(1 << which);
                    continue;
                };
                // Check the whole path, so that nothing fast can skip through anything.
                let hit = targets.first_hit(&hitboxes, from, direction, distance, owner);
                let Some((how_far, victim)) = hit else {
                    if spent {
                        flying &= !(1 << which);
                    }
                    continue;
                };
                flying &= !(1 << which);
                let at = from + direction * how_far;

                if weapon != Weapon::RocketLauncher {
                    if let Some(victim) = victim {
                        strike(&mut victims, victim, *direction, &stats);
                    }
                    if announced.is_new_strike(owner, volley.fired_at, which, tick.0) {
                        strikes.write(Struck { at });
                    }
                    continue;
                }

                let explosion = Exploded {
                    shooter: owner,
                    fired_at: volley.fired_at,
                    at,
                };
                if announced.is_new_explosion(&explosion, tick.0) {
                    explosions.write(explosion);
                }
                for &(victim, hitbox) in &hitboxes {
                    let away = hitbox.middle - at;
                    // Measured to the hitbox, so a direct hit is always full strength.
                    let gap = hitbox.closest(at).distance(at);
                    let strength = 1.0 - gap / tuning.rocket_blast_radius.max(0.01);
                    if strength <= 0.0 {
                        continue;
                    }
                    let sheltered = |entity| structures.contains(entity);
                    if !reaches(&targets.space, &sheltered, at - direction * 0.05, &hitbox) {
                        continue;
                    }
                    let own = if victim == owner {
                        tuning.rocket_self_damage
                    } else {
                        1.0
                    };
                    hits.0.push(Hit {
                        victim,
                        attacker: Some(owner),
                        weapon: Some(weapon),
                        damage: stats.damage * strength * own,
                        push: away.normalize_or(-*direction) * stats.knockback * strength,
                    });
                }
            }
            add_hits(&mut hits, victims, owner, weapon);
            if flying != 0 {
                left.push(Volley { flying, ..*volley });
            }
        }
        // Only touch the list when it changes, so that it's only sent when it changes.
        if in_flight.0 != left {
            in_flight.0 = left;
        }
    }
}

/// Whether a blast gets to any part of someone's body past everything that shelters them.
/// The ground never does: it's too curved to say where the shelter ends.
fn reaches(
    space: &SpatialQuery,
    shelters: &dyn Fn(Entity) -> bool,
    from: Vec3,
    hitbox: &Hitbox,
) -> bool {
    let body = hitbox.middle;
    let Ok(towards) = Dir3::new(body - from) else {
        return true;
    };
    let (a, b) = towards.any_orthonormal_pair();
    let filter = SpatialQueryFilter::default();
    [Vec3::ZERO, a, -a, b, -b].into_iter().any(|side| {
        let part = hitbox.closest(body + side * HITBOX.y * 0.8);
        Dir3::new_and_length(part - from).is_ok_and(|(direction, distance)| {
            (space.cast_ray_predicate(from, direction, distance, true, &filter, shelters)).is_none()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explosion_is_shown_once_unless_it_was_really_elsewhere() {
        let mut announced = Announced::default();
        let mut is_new = |fired_at, at| {
            let explosion = Exploded {
                shooter: Entity::PLACEHOLDER,
                fired_at,
                at,
            };
            announced.is_new_explosion(&explosion, 100)
        };
        assert!(is_new(90, Vec3::ZERO));
        assert!(!is_new(90, Vec3::X * 0.3));
        assert!(is_new(90, Vec3::X * 20.0));
        assert!(!is_new(90, Vec3::X * 20.0));
        assert!(is_new(91, Vec3::ZERO));
    }
}
