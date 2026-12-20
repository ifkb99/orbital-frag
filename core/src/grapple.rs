//! The grapple: a rope to something solid that swings you around the point it holds on to. It
//! never pulls you in, so it can only turn you or slow you down.

use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};
use serde::{Deserialize, Serialize};

use crate::{
    arena::Solid,
    combat::Dead,
    controls::PlayerInput,
    player::{EYE_OFFSET, Player, RADIUS},
    simulation::{CurrentTick, TickRate},
    tuning::Tuning,
};

/// Closer than this to the hook, in m, you've arrived.
pub const ARRIVED: f32 = RADIUS + 1.5;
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

    /// As if the match ran at [`STEPS`](crate::simulation::STEPS) all along.
    pub fn in_steps(self, rate: TickRate) -> Self {
        Self {
            hook: self.hook.map(|hook| Hook {
                since: rate.step(hook.since),
                ..hook
            }),
            ready_at_tick: rate.step(self.ready_at_tick),
            ..self
        }
    }

    /// Hooks on or lets go. Where a hook would land and whether something is in the way of the
    /// rope is up to whoever asks, because bots look ahead with this too.
    pub fn advance(
        &mut self,
        input: &PlayerInput,
        position: Vec3,
        now: CurrentTick,
        tuning: &Tuning,
        aimed_at: impl FnOnce() -> Option<Vec3>,
        in_the_way: impl FnOnce(Vec3) -> bool,
    ) {
        if !input.grapple || tuning.grapple_range <= 0.0 {
            self.let_go(now, tuning);
            self.used = false;
        } else if let Some(hook) = self.hook {
            if position.distance(hook.at) < ARRIVED || in_the_way(hook.at) {
                self.let_go(now, tuning);
            }
        } else if !self.used
            && self.is_ready(now.0)
            && let Some(at) = aimed_at()
        {
            self.hook = Some(Hook {
                at,
                since: now.0,
                length: None,
            });
            self.used = true;
        }
    }

    /// The velocity that the rope leaves you, if it's tight.
    pub fn hold(&mut self, position: Vec3, velocity: Vec3, dt: f32) -> Option<Vec3> {
        let hook = self.hook.as_mut()?;
        let rope = hook.at - position;
        if velocity.dot(rope) > 0.0 {
            return None;
        }
        let length = *hook.length.get_or_insert(rope.length());
        Some(held_back(velocity, rope, length, dt))
    }

    fn let_go(&mut self, now: CurrentTick, tuning: &Tuning) {
        if self.hook.take().is_some() {
            self.ready_at_tick = now.after(tuning.grapple_delay);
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
    solid: Query<'w, 's, (&'static Position, &'static Rotation, &'static Collider), With<Solid>>,
}

impl Anchors<'_, '_> {
    /// Where a hook would land.
    pub fn aimed_at(&self, eye: Vec3, look: Quat, tuning: &Tuning) -> Option<Vec3> {
        let direction = Dir3::new(look * Vec3::NEG_Z).ok()?;
        let distance = self.first_hit(eye, direction, tuning.grapple_range, &|_| true)?;
        (distance > ARRIVED).then_some(eye + direction * distance)
    }

    /// Whatever the hook is in doesn't count. The rope is too short to cut far
    /// through it, and letting go at the horizon would end most swings early.
    fn in_the_way(&self, from: Vec3, hook: Vec3) -> bool {
        let another = |entity| {
            (self.solid.get(entity)).is_ok_and(|(position, rotation, collider)| {
                collider.distance_to_point(position.0, *rotation, hook, true) > 0.5
            })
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
    for (input, position, rotation, mut velocity, mut grapple) in &mut players {
        let eye = position.0 + rotation.0 * Vec3::Y * EYE_OFFSET;
        let mut next = *grapple;
        next.advance(
            input,
            position.0,
            *tick,
            &tuning,
            || anchors.aimed_at(eye, input.look, &tuning),
            |hook| anchors.in_the_way(position.0, hook),
        );
        if let Some(held) = next.hold(position.0, velocity.0, time.delta_secs()) {
            velocity.0 = held;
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
