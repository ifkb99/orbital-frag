//! What would happen if: moves one body through the arena by the same rules as the game, only
//! much faster, because it leaves out everything else.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    arena::{Asteroid, Attraction, FLAT_ENOUGH, REACH, Rebuilt, strongest},
    controls::PlayerInput,
    grapple::{ARRIVED, Grapple},
    ground::Ground,
    map::Built,
    movement,
    pak::Pak,
    player::{EYE_OFFSET, Hitbox, RADIUS},
    simulation::{CurrentTick, TickRate},
    tuning::Tuning,
    weapons::{Gun, InFlight, Weapon},
};

/// Everything solid, where it can be asked quickly.
#[derive(Resource, Default, Clone)]
pub struct Terrain {
    /// With their middle and their shape.
    pub asteroids: Vec<(Entity, Vec3, Ground)>,
    built: Vec<Piece>,
    /// The ball around each of them, in the same order. Looking at all of them in every step
    /// of looking ahead is quicker this way, without the rest of each in between.
    balls: Vec<(Vec3, f32)>,
}

#[derive(Clone)]
struct Piece {
    collider: Collider,
    position: Vec3,
    rotation: Quat,
    /// A ball around all of it.
    middle: Vec3,
    reach: f32,
}

/// Only when something was built.
pub fn survey(
    rebuilt: Res<Rebuilt>,
    asteroids: Query<(Entity, &Position, &Asteroid)>,
    built: Query<(&Position, &Rotation, &Collider), With<Built>>,
    mut terrain: ResMut<Terrain>,
) {
    if !rebuilt.is_changed() && !terrain.asteroids.is_empty() {
        return;
    }
    terrain.asteroids = (asteroids.iter())
        .map(|(entity, position, asteroid)| (entity, position.0, asteroid.ground))
        .collect();
    // So that a bot decides the same in every run. Stretched ones come last, because most
    // questions are answered before it takes a look at those.
    (terrain.asteroids).sort_by(|a, b| {
        (b.2.is_ball().cmp(&a.2.is_ball()))
            .then(b.2.radius.total_cmp(&a.2.radius))
            .then(a.1.x.total_cmp(&b.1.x))
    });
    terrain.built = (built.iter())
        .map(|(position, rotation, collider)| {
            let bounds = collider.aabb(position.0, *rotation, 0.0);
            Piece {
                collider: collider.clone(),
                position: position.0,
                rotation: rotation.0,
                middle: bounds.center(),
                reach: bounds.size().length() / 2.0,
            }
        })
        .collect();
    terrain.balls = terrain.balls_of_built();
}

impl Terrain {
    fn balls_of_built(&self) -> Vec<(Vec3, f32)> {
        (self.built.iter())
            .map(|piece| (piece.middle, piece.reach))
            .collect()
    }

    /// Only what could matter to someone who doesn't get further than this.
    pub fn around(&self, at: Vec3, reach: f32) -> Self {
        let near = |piece: &&Piece| piece.middle.distance(at) < piece.reach + reach;
        let mut nearby = Self {
            asteroids: self.asteroids.clone(),
            built: self.built.iter().filter(near).cloned().collect(),
            balls: Vec::new(),
        };
        nearby.balls = nearby.balls_of_built();
        nearby
    }

    pub fn attraction(&self, from: Vec3) -> Option<Attraction> {
        strongest(self.asteroids.iter().copied(), from)
    }

    /// The middle and the shape of one of them.
    pub fn shape_of(&self, asteroid: Entity) -> Option<(Vec3, Ground)> {
        (self.asteroids.iter())
            .find(|it| it.0 == asteroid)
            .map(|it| (it.1, it.2))
    }

    /// Whether a ball fits there.
    pub fn is_free(&self, at: Vec3, radius: f32) -> bool {
        self.touching(at, radius).next().is_none()
            && (self.attraction(at)).is_none_or(|it| it.height > RADIUS - 0.1)
    }

    /// Whether someone who flies that far in a straight line doesn't touch anything.
    pub fn is_clear(&self, from: Vec3, direction: Vec3, way: f32) -> bool {
        let reaches = |middle: Vec3, ground: Ground| {
            let meets = ground.thicker(RADIUS).meets(from - middle, direction);
            meets.is_some_and(|it| it <= way)
        };
        !(self.asteroids.iter()).any(|(_, middle, ground)| reaches(*middle, *ground))
            && !(self.built.iter()).any(|it| reaches(it.middle, Ground::ball(it.reach)))
    }

    /// Whether nothing solid is between two places.
    pub fn sees(&self, from: Vec3, to: Vec3) -> bool {
        let (direction, distance) = (to - from).normalize_and_length();
        self.first_hit(from, direction, distance).is_none()
    }

    /// Where someone could stand who wants to be close to a place.
    pub fn ground_near(&self, place: Vec3) -> Vec3 {
        let height = |it: &Attraction| (it.height - RADIUS).max(0.0);
        self.attraction(place)
            .map_or(place, |it| place - it.up * height(&it))
    }

    /// Pieces that are closer than this, with the way from them to the place and how far
    /// it is. Less than 0 inside.
    fn touching(&self, at: Vec3, closer_than: f32) -> impl Iterator<Item = (Vec3, f32)> {
        let close = self
            .balls
            .iter()
            .enumerate()
            .filter(move |(_, (middle, reach))| {
                let far = reach + closer_than;
                middle.distance_squared(at) <= far * far
            });
        close.filter_map(move |(i, _)| {
            let piece = &self.built[i];
            let (nearest, inside) =
                (piece.collider).project_point(piece.position, piece.rotation, at, false);
            let side = if inside { -1.0 } else { 1.0 };
            let (away, distance) = Dir3::new_and_length((at - nearest) * side).ok()?;
            (distance * side < closer_than).then_some((*away, distance * side))
        })
    }

    /// The first thing a line meets, and where.
    pub fn first_hit(
        &self,
        from: Vec3,
        direction: Vec3,
        range: f32,
    ) -> Option<(f32, Option<usize>)> {
        let asteroids = (self.asteroids.iter())
            .filter_map(|(_, middle, ground)| ground.meets(from - *middle, direction))
            .map(|distance| (distance, None));
        let built = (self.built.iter().enumerate())
            .filter(|(_, it)| meets(from, direction, it.middle, it.reach).is_some())
            .filter_map(|(i, it)| {
                let hit = (it.collider).cast_ray(
                    it.position,
                    it.rotation,
                    from,
                    direction,
                    range,
                    true,
                )?;
                Some((hit.0, Some(i)))
            });
        (asteroids.chain(built))
            .filter(|(distance, _)| *distance <= range)
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// How far along a line, with a direction that's 1 long, a ball begins. 0 from inside.
pub fn meets(from: Vec3, direction: Vec3, middle: Vec3, radius: f32) -> Option<f32> {
    let offset = middle - from;
    let along = offset.dot(direction);
    let outside = offset.length_squared() - radius * radius;
    if outside <= 0.0 {
        return Some(0.0);
    }
    let reach = along * along - outside;
    (along > 0.0 && reach >= 0.0).then(|| along - reach.sqrt())
}

/// Everything about someone that decides where they're going.
#[derive(Debug, Clone, Copy)]
pub struct Body {
    pub position: Vec3,
    pub velocity: Vec3,
    pub pak: Pak,
    pub grapple: Grapple,
    pub gun: Gun,
    /// Of their own rocket, if it goes off close by.
    pub blast: Option<Blast>,
    /// How much their own rockets hurt them on the way.
    pub hurt: f32,
    /// How often they fired the shotgun on the way.
    pub shells: u32,
    /// Only for whoever decides on the keys.
    pub look: Quat,
    /// What pulls it where it is, and the way the ground faces if it stands on any. Asking
    /// takes the most time of all, so everyone shares the answer.
    ground: Option<(Attraction, Option<Vec3>)>,
}

/// Where and when a rocket goes off, and which way it was going.
#[derive(Debug, Clone, Copy)]
pub struct Blast {
    at: Vec3,
    direction: Vec3,
    tick: u32,
}

impl Body {
    pub fn new(position: Vec3, velocity: Vec3, pak: Pak, grapple: Grapple) -> Self {
        Self {
            position,
            velocity,
            pak,
            grapple,
            gun: Gun::default(),
            blast: None,
            hurt: 0.0,
            shells: 0,
            look: Quat::IDENTITY,
            ground: None,
        }
    }

    /// As if the match ran at [`STEPS`](crate::simulation::STEPS) all along. Looking ahead in
    /// smaller steps than that takes longer and shows nothing new.
    pub fn in_steps(self, now: CurrentTick) -> (Self, CurrentTick) {
        let body = Self {
            pak: self.pak.in_steps(now.1),
            grapple: self.grapple.in_steps(now.1),
            gun: self.gun.in_steps(now.1),
            blast: self.blast.map(|it| Blast {
                tick: now.1.step(it.tick),
                ..it
            }),
            ..self
        };
        (body, CurrentTick(now.1.step(now.0), TickRate::default()))
    }

    /// Somewhere else, at the same speed.
    pub fn place(&mut self, at: Vec3) {
        self.position = at;
        self.ground = None;
    }
}

/// The rules that a body moves by.
#[derive(Clone, Copy)]
pub struct Foresight<'a> {
    pub terrain: &'a Terrain,
    pub tuning: &'a Tuning,
}

impl Foresight<'_> {
    /// What pulls someone, and which way the ground under their feet faces, if they touch any.
    pub fn ground(&self, body: &mut Body) -> Option<(Attraction, Option<Vec3>)> {
        if body.ground.is_none() {
            self.bump(body, false);
        }
        body.ground
    }

    /// What someone's rocket from here does to themselves, if it does anything.
    fn blast(&self, from: Vec3, direction: Vec3, now: CurrentTick) -> Option<Blast> {
        /// In m. Nobody catches up with one that goes off further away.
        const CLOSE: f32 = 15.0;

        let (distance, _) = self.terrain.first_hit(from, direction, CLOSE)?;
        let step = self.tuning.rocket_speed / now.1.per_second() as f32;
        Some(Blast {
            at: from + direction * distance,
            direction,
            tick: now.0 + (distance / step.max(0.01)) as u32,
        })
    }

    /// Takes the gun in hand as it is, with the rocket that's on its way.
    pub fn arm(&self, body: &mut Body, gun: Gun, in_flight: &InFlight, now: CurrentTick) {
        body.gun = gun;
        let rockets = in_flight.0.iter().rev();
        body.blast = rockets
            .filter(|it| it.weapon == Weapon::RocketLauncher)
            // The others are far away already.
            .take_while(|it| now.0.saturating_sub(it.fired_at) < now.count(0.5))
            .filter_map(|it| {
                let fired = CurrentTick(it.fired_at, now.1);
                self.blast(it.start, it.aim * Vec3::NEG_Z, fired)
            })
            .find(|it| it.tick >= now.0);
    }

    /// Shoots, and gets pushed by the rocket when it goes off, as in
    /// [`weapons`](crate::weapons). Everything else it fires matters only to others.
    fn shoot(&self, body: &mut Body, input: &PlayerInput, up: Vec3, now: CurrentTick, dt: f32) {
        let (gun, shoots) = body.gun.after(input, now, dt, self.tuning);
        body.gun = gun;
        if shoots {
            let direction = input.look * Vec3::NEG_Z;
            body.velocity -= direction * input.weapon.recoil(self.tuning);
            body.shells += u32::from(input.weapon == Weapon::Shotgun);
            if input.weapon == Weapon::RocketLauncher {
                let eye = body.position + up * EYE_OFFSET;
                body.blast = self.blast(eye, direction, now).or(body.blast);
            }
        }
        let Some(blast) = body.blast.filter(|it| it.tick <= now.0) else {
            return;
        };
        body.blast = None;
        let upright = Quat::from_rotation_arc(Vec3::Y, up);
        let hitbox = Hitbox::new(body.position, upright, input.look);
        let gap = hitbox.closest(blast.at).distance(blast.at);
        let strength = 1.0 - gap / self.tuning.rocket_blast_radius.max(0.01);
        if strength > 0.0 {
            let away = (hitbox.middle - blast.at).normalize_or(-blast.direction);
            body.velocity += away * self.tuning.rocket_knockback * strength;
            body.hurt += self.tuning.rocket_damage * self.tuning.rocket_self_damage * strength;
        }
    }

    /// One tick, in the same order as the simulation. `now` is the tick that's simulated.
    pub fn step(&self, body: &mut Body, input: &PlayerInput, now: CurrentTick) {
        let dt = (1.0 / now.1.per_second()) as f32;
        let Some((attraction, footing)) = self.ground(body) else {
            return;
        };

        body.pak = body.pak.after(input, now, self.tuning);
        if let Some(push) = body.pak.push(footing, now, self.tuning) {
            body.velocity += push;
        }

        let eye = body.position + attraction.up * EYE_OFFSET;
        body.grapple.advance(
            input,
            body.position,
            now,
            self.tuning,
            || {
                let direction = input.look * Vec3::NEG_Z;
                let range = self.tuning.grapple_range;
                let (distance, _) = self.terrain.first_hit(eye, direction, range)?;
                (distance > ARRIVED).then_some(eye + direction * distance)
            },
            // Close enough to the far end, it's what the hook is in.
            |hook| {
                let (direction, range) = (hook - body.position).normalize_and_length();
                let hit = (self.terrain).first_hit(body.position, direction, range);
                hit.is_some_and(|(distance, _)| distance < range - 3.0)
            },
        );
        if let Some(held) = body.grapple.hold(body.position, body.velocity, dt) {
            body.velocity = held;
        }

        if input.boots && (body.grapple.hook.is_none() || footing.is_some()) {
            let pushed = body.pak.pushing(now, self.tuning).is_some();
            (body.velocity, _) = movement::with_boots(
                input,
                body.velocity,
                footing,
                &attraction,
                pushed,
                now,
                self.tuning,
                dt,
            );
        }

        self.shoot(body, input, attraction.up, now, dt);

        body.position += body.velocity * dt;
        self.bump(body, true);
    }

    /// Nothing bounces and nothing rubs, so it only loses the speed that points into what
    /// it touches. Also looks for ground to stand on.
    fn bump(&self, body: &mut Body, solid: bool) {
        let Some(attraction) = self.terrain.attraction(body.position) else {
            return;
        };
        let up = attraction.up;
        let mut footing = None;
        let asteroid = (attraction.height - RADIUS < REACH).then_some((up, attraction.height));
        let built = self.terrain.touching(body.position, RADIUS + REACH);
        for (away, distance) in asteroid.into_iter().chain(built) {
            if footing.is_none() && away.dot(up) > FLAT_ENOUGH {
                footing = Some(away);
            }
            let deep = RADIUS - distance;
            if solid && deep > 0.0 {
                body.position += away * deep;
                body.velocity -= away * body.velocity.dot(away).min(0.0);
            }
        }
        body.ground = Some((attraction, footing));
    }
}
