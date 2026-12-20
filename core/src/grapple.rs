//! The grapple: a rope to an asteroid that swings you around the point it holds on to. It
//! never pulls you in, so it can only turn you or slow you down.

use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};
use serde::{Deserialize, Serialize};

use crate::{
    arena::Asteroid,
    combat::Dead,
    controls::PlayerInput,
    player::{EYE_OFFSET, Player, RADIUS},
    rules,
    simulation::CurrentTick,
    tuning::Tuning,
};

/// Closer than this to the hook, in m, you've arrived.
const ARRIVED: f32 = RADIUS + 1.5;
#[derive(Component, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Grapple {
    pub hook: Option<Hook>,
    ready_at_tick: u32,
    /// Whether the key is still down from a press that already had its hook. Each one
    /// takes a new press.
    used: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hook {
    pub at: Vec3,
    pub since: u32,
    /// Loose while you're still getting closer. Where you stop doing that, it gets its
    /// length, and keeps it. So flying past something turns you smoothly, and getting
    /// closer later on doesn't leave you with a shorter rope.
    pub length: Option<f32>,
}

impl Default for Grapple {
    fn default() -> Self {
        Self {
            hook: None,
            ready_at_tick: 0,
            // Still holding the key from your last life isn't a press.
            used: true,
        }
    }
}

impl Grapple {
    pub fn is_ready(&self, now: u32) -> bool {
        self.hook.is_none() && now >= self.ready_at_tick
    }

    fn let_go(&mut self, now: u32, tuning: &Tuning) {
        if self.hook.take().is_some() {
            self.ready_at_tick = now + rules::ticks(tuning.grapple_delay);
        }
    }
}

/// Players' places are allowed to differ a little, so where they hook on to is too.
pub fn grapples_differ(confirmed: &Grapple, predicted: &Grapple) -> bool {
    let far_apart = match (confirmed.hook, predicted.hook) {
        (Some(a), Some(b)) => {
            let lengths_differ = match (a.length, b.length) {
                (Some(a), Some(b)) => (a - b).abs() > 0.05,
                (a, b) => a.is_some() != b.is_some(),
            };
            a.since != b.since || a.at.distance(b.at) > 0.05 || lengths_differ
        }
        (a, b) => a.is_some() != b.is_some(),
    };
    far_apart
        || confirmed.ready_at_tick != predicted.ready_at_tick
        || confirmed.used != predicted.used
}

/// What a rope can hold on to, and what it can't go through. Players are neither.
#[derive(SystemParam)]
pub struct Anchors<'w, 's> {
    space: SpatialQuery<'w, 's>,
    solid: Query<'w, 's, (&'static Position, &'static Asteroid)>,
}

impl Anchors<'_, '_> {
    /// Where a hook would land.
    pub fn aimed_at(&self, eye: Vec3, look: Quat, tuning: &Tuning) -> Option<Vec3> {
        let direction = Dir3::new(look * Vec3::NEG_Z).ok()?;
        let distance = self.first_hit(eye, direction, tuning.grapple_range, &|_| true)?;
        (distance > ARRIVED).then_some(eye + direction * distance)
    }

    /// The asteroid that the hook is in doesn't count. The rope is too short to cut far
    /// through it, and letting go at the horizon would end most swings early.
    fn in_the_way(&self, from: Vec3, hook: Vec3) -> bool {
        let holds_the_hook = |position: &Position, asteroid: &Asteroid| {
            (position.distance(hook) - asteroid.radius).abs() < 0.5
        };
        let another = |entity| {
            (self.solid.get(entity)).is_ok_and(|(position, it)| !holds_the_hook(position, it))
        };
        Dir3::new_and_length(hook - from).is_ok_and(|(direction, distance)| {
            (self.first_hit(from, direction, distance, &another)).is_some()
        })
    }

    fn first_hit(
        &self,
        from: Vec3,
        direction: Dir3,
        range: f32,
        counts: &dyn Fn(Entity) -> bool,
    ) -> Option<f32> {
        let filter = SpatialQueryFilter::default();
        let solid = |entity| self.solid.contains(entity) && counts(entity);
        (self.space)
            .cast_ray_predicate(from, direction, range, true, &filter, &solid)
            .map(|hit| hit.distance)
    }
}

pub fn hold_players(
    mut players: Query<
        (
            &PlayerInput,
            &Position,
            &Rotation,
            &mut LinearVelocity,
            &mut Grapple,
        ),
        (With<Player>, Without<Dead>),
    >,
    anchors: Anchors,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    let now = tick.0;
    for (input, position, rotation, mut velocity, mut grapple) in &mut players {
        let eye = position.0 + rotation.0 * Vec3::Y * EYE_OFFSET;
        let mut next = *grapple;
        if !input.grapple || tuning.grapple_range <= 0.0 {
            next.let_go(now, &tuning);
            next.used = false;
        } else if let Some(hook) = next.hook {
            if position.distance(hook.at) < ARRIVED || anchors.in_the_way(position.0, hook.at) {
                next.let_go(now, &tuning);
            }
        } else if !next.used
            && next.is_ready(now)
            && let Some(at) = anchors.aimed_at(eye, input.look, &tuning)
        {
            next.hook = Some(Hook {
                at,
                since: now,
                length: None,
            });
            next.used = true;
        }
        if let Some(hook) = &mut next.hook {
            let rope = hook.at - position.0;
            if velocity.dot(rope) <= 0.0 {
                let length = *hook.length.get_or_insert(rope.length());
                velocity.0 = held_back(velocity.0, rope, length, time.delta_secs());
            }
        }
        grapple.set_if_neq(next);
    }
}

/// The velocity of someone who is flying away from the hook.
fn held_back(velocity: Vec3, rope: Vec3, length: f32, dt: f32) -> Vec3 {
    /// The part of your speed that may point away from the hook when the rope goes tight
    /// without slowing you down.
    const GENTLE: f32 = 0.1;

    let Ok((towards, distance)) = Dir3::new_and_length(rope) else {
        return velocity;
    };
    if distance < length {
        return velocity;
    }
    let away = -velocity.dot(*towards);
    let sideways = velocity + towards * away;
    let speed = if away < GENTLE * velocity.length() {
        velocity.length()
    } else {
        sideways.length()
    };
    // Half of what it takes to go around in a circle, as the other half comes from going
    // in a straight line until the next tick.
    let turn = speed * speed / (2.0 * length.max(ARRIVED)) * dt;
    (sideways + towards * turn).normalize_or_zero() * speed
}
