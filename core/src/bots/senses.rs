//! What a bot knows about the others: what it sees in front of it, what it hears, and what it
//! remembers. Nothing else in its head may look at other players, so it can't cheat.

use std::collections::VecDeque;

use avian3d::prelude::*;
use bevy::prelude::*;

use super::{AHEAD, Bot, Random, fighter::Skill, foresight::Terrain};
use crate::{
    combat::{Dead, Hurt},
    player::{EYE_OFFSET, Player, RADIUS},
    simulation::{CurrentTick, STEPS},
    weapons::Shot,
};

/// Half of how wide it sees. The cosine of 60 degrees, a little more than a screen shows.
const IN_VIEW: f32 = 0.5;
/// Nobody sneaks past closer than this, in m.
const BY_YOUR_SIDE: f32 = 6.0;
/// How far away shots can be heard, in m.
const EARSHOT: f32 = 80.0;

/// From how close it hears someone who's faster than this, in m and m/s.
const STEPS_HEARD: f32 = 8.0;
const LOUD: f32 = 5.0;

#[derive(Component, Debug)]
pub struct Senses {
    pub others: Vec<Other>,
    random: Random,
}

impl Senses {
    pub fn new(seed: u64) -> Self {
        Self {
            others: vec![],
            random: Random(seed ^ 0x5e_45e5),
        }
    }
}

/// Someone a bot knows something about.
#[derive(Debug)]
pub struct Other {
    pub who: Entity,
    /// What it sees but hasn't taken in yet.
    coming: VecDeque<Known>,
    pub known: Option<Known>,
    /// Seconds that it had them in view without a break.
    pub in_view: f32,
    /// How much their speed just changed, in m/s, compared to the last time it looked.
    pub surprise: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Known {
    pub tick: u32,
    pub position: Vec3,
    pub velocity: Vec3,
    /// Or else it only heard them, and the place is a guess.
    pub seen: bool,
}

impl Known {
    /// Where they'd be a while later, if they went on like that: straight through space, or
    /// along the ground.
    pub fn later(&self, terrain: &Terrain, seconds: f32) -> Vec3 {
        let straight = self.position + self.velocity * seconds;
        let Some(ground) = terrain.attraction(self.position) else {
            return straight;
        };
        let rising = self.velocity.dot(ground.up);
        if ground.height > RADIUS + 0.5 || rising.abs() > 2.0 {
            return straight;
        }
        if let Some((middle, shape)) = terrain.shape_of(ground.asteroid)
            && !shape.is_ball()
        {
            // Straight on, and then back down to the ground.
            let (up, height) = shape.above(straight - middle);
            return straight + up * (ground.height - height);
        }
        let from_middle = ground.radius + ground.height;
        let sliding = self.velocity - ground.up * rising;
        let turned = sliding.length() * seconds / from_middle;
        let ahead = sliding.normalize_or_zero();
        let middle = self.position - ground.up * from_middle;
        middle + (ground.up * turned.cos() + ahead * turned.sin()) * from_middle
    }
}

pub fn notice(
    mut bots: Query<(Entity, &Bot, &Position, &Skill, &mut Senses), Without<Dead>>,
    players: Query<(Entity, &Position, &LinearVelocity), (With<Player>, Without<Dead>)>,
    mut shots: MessageReader<Shot>,
    mut hurt: MessageReader<Hurt>,
    terrain: Res<Terrain>,
    tick: Res<CurrentTick>,
) {
    if !tick.begins_step() {
        return;
    }
    let shots: Vec<_> = shots.read().map(|it| (it.shooter, it.from)).collect();
    let hurt: Vec<_> = (hurt.read())
        .filter_map(|it| Some((it.victim, it.attacker?)))
        .collect();
    for (bot, keys, position, skill, mut senses) in &mut bots {
        let Senses { others, random } = &mut *senses;
        // Whoever is dead has to be found again.
        others.retain(|other| players.contains(other.who));
        let up = terrain.attraction(position.0).map_or(Vec3::Y, |it| it.up);
        let eye = position.0 + up * EYE_OFFSET;
        let forward = keys.keys.look * Vec3::NEG_Z;
        // Deciding ahead is a part of reacting.
        let takes = tick.count((skill.reaction - AHEAD).max(0.0));
        for (who, place, velocity) in players.iter().filter(|it| it.0 != bot) {
            let index = others.iter().position(|it| it.who == who);
            let index = index.unwrap_or_else(|| {
                others.push(Other {
                    who,
                    coming: VecDeque::new(),
                    known: None,
                    in_view: 0.0,
                    surprise: 0.0,
                });
                others.len() - 1
            });
            let other = &mut others[index];

            let (way, distance) = (place.0 - eye).normalize_and_length();
            let faces = way.dot(forward) > IN_VIEW || distance < BY_YOUR_SIDE;
            // Heads show first over the horizon.
            let head =
                place.0 + terrain.attraction(place.0).map_or(Vec3::Y, |it| it.up) * EYE_OFFSET;
            if faces && (terrain.sees(eye, place.0) || terrain.sees(eye, head)) {
                other.coming.push_back(Known {
                    tick: tick.0,
                    position: place.0,
                    velocity: velocity.0,
                    seen: true,
                });
            }
            let step = 1.0 / STEPS as f32;
            let arrived = (other.coming.front()).is_some_and(|it| it.tick + takes <= tick.0);
            if arrived && let Some(now) = other.coming.pop_front() {
                let before = other.known.filter(|it| it.seen && other.in_view > 0.0);
                other.surprise = before.map_or(0.0, |it| it.velocity.distance(now.velocity));
                other.in_view += step;
                other.known = Some(now);
                continue;
            }
            other.in_view = 0.0;
            other.surprise = 0.0;

            // Like players, it hears footsteps from close by.
            let loud = velocity.0.length() > LOUD && distance < STEPS_HEARD;
            let loud = loud
                && other
                    .known
                    .is_none_or(|it| it.tick + tick.count(0.5) < tick.0);
            // A shot gives away about where they are, and so does getting hit by one.
            let fired = shots.iter().find(|it| it.0 == who).map(|it| it.1);
            let fired = fired.filter(|from| from.distance(eye) < EARSHOT);
            let hit = (loud || hurt.contains(&(bot, who))).then_some(place.0);
            if let Some(from) = hit.or(fired) {
                let off = random.direction() * from.distance(eye) * 0.08;
                other.known = Some(Known {
                    tick: tick.0,
                    position: from + off,
                    velocity: Vec3::ZERO,
                    seen: false,
                });
            }
        }
    }
}
