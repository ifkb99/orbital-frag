//! The jump pak: a short, strong push. It changes where you're going, but can't hold you up.

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    arena::AsteroidField, combat::Dead, controls::PlayerInput, movement::near_ground,
    player::Player, rules, simulation::CurrentTick, tuning::Tuning,
};

/// Only changes when someone presses or lets go of the key, so it's rarely sent. Everything
/// in it follows exactly from the player's inputs, so that every machine agrees on it.
#[derive(Component, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pak {
    /// The tick on which all charges are back. One number is enough, because they come back
    /// one after the other.
    full_at: u32,
    /// The newest burst, even when it's over.
    pub burst: Option<Burst>,
    /// Whether the key is still down from a press that was already dealt with. Each burst
    /// takes a new one.
    held: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Burst {
    pub began_at: u32,
    pub direction: Vec3,
}

impl Default for Pak {
    fn default() -> Self {
        Self {
            full_at: 0,
            burst: None,
            // Still holding the key from your last life isn't a press.
            held: true,
        }
    }
}

impl Pak {
    /// How many charges there are, with the part of the next one that's already back.
    pub fn charges(&self, now: u32, tuning: &Tuning) -> f32 {
        let missing = self.full_at.saturating_sub(now) as f32 / refill_ticks(tuning) as f32;
        (tuning.pak_charges.round() - missing).max(0.0)
    }

    /// The way it's pushing right now.
    pub fn pushing(&self, now: u32, tuning: &Tuning) -> Option<Vec3> {
        let burst = self.burst?;
        let age = now.checked_sub(burst.began_at)?;
        (age < burst_ticks(tuning)).then_some(burst.direction)
    }
}

fn refill_ticks(tuning: &Tuning) -> u32 {
    rules::ticks(tuning.pak_refill).max(1)
}

fn burst_ticks(tuning: &Tuning) -> u32 {
    rules::ticks(tuning.pak_length).max(1)
}

pub fn push_players(
    mut players: Query<
        (&PlayerInput, &Position, &mut LinearVelocity, &mut Pak),
        (With<Player>, Without<Dead>),
    >,
    field: AsteroidField,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
) {
    let now = tick.0;
    for (input, position, mut velocity, mut pak) in &mut players {
        let mut next = *pak;
        // A press during a burst waits for its end, so that none is cut short.
        let busy = pak.pushing(now, &tuning).is_some();
        next.held = input.pak && (pak.held || !busy);
        if input.pak && !pak.held && !busy && pak.charges(now, &tuning) >= 1.0 {
            next.full_at = pak.full_at.max(now) + refill_ticks(&tuning);
            next.burst = Some(Burst {
                began_at: now,
                direction: wanted_direction(input),
            });
        }
        pak.set_if_neq(next);

        let Some(mut direction) = next.pushing(now, &tuning) else {
            continue;
        };
        // People look down a little when they run. The ground would swallow that part.
        if let Some(nearest) = field.attraction(position.0)
            && near_ground(&nearest)
            && direction.dot(nearest.up) < 0.0
        {
            direction = direction
                .reject_from(nearest.up)
                .try_normalize()
                .unwrap_or(direction);
        }
        velocity.0 += direction * tuning.pak_push / burst_ticks(&tuning) as f32;
    }
}

/// Where the movement keys point, or straight ahead without any.
fn wanted_direction(input: &PlayerInput) -> Vec3 {
    let keys = Vec3::new(input.movement.x, 0.0, -input.movement.y);
    input.look * keys.try_normalize().unwrap_or(Vec3::NEG_Z)
}
