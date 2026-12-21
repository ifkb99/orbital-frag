//! The jump pak: a short, strong push. It changes where you're going, but can't hold you up.

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    combat::Dead,
    controls::PlayerInput,
    player::{Footing, Player},
    simulation::{CurrentTick, TickRate},
    tuning::Tuning,
};

/// Only changes when someone presses or lets go of the key, or picks up an upgrade, so it's
/// rarely sent. Except for the upgrades, which the host decides, everything in it follows
/// exactly from the player's inputs, so that every machine agrees on it.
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
    /// Upgrades from the map. A new pak has none, so they're gone after dying.
    extra: bool,
    fast: bool,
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
            extra: false,
            fast: false,
        }
    }
}

impl Pak {
    /// How many charges there are, with the part of the next one that's already back.
    pub fn charges(&self, now: CurrentTick, tuning: &Tuning) -> f32 {
        let missing =
            self.full_at.saturating_sub(now.0) as f32 / self.refill_ticks(now, tuning) as f32;
        (self.room(tuning) - missing).max(0.0)
    }

    /// How many charges fit.
    pub fn room(&self, tuning: &Tuning) -> f32 {
        let usual = tuning.pak_charges.round();
        // A pak that's turned off stays off.
        let extra = self.extra && usual >= 1.0;
        usual + f32::from(u8::from(extra))
    }

    pub fn has_extra(&self) -> bool {
        self.extra
    }

    pub fn is_fast(&self) -> bool {
        self.fast
    }

    /// Room for one more charge, which is there at once.
    pub fn add_extra(&mut self) {
        self.extra = true;
    }

    /// From now on, charges come back sooner. What was already back of one stays.
    pub fn speed_up(&mut self, now: CurrentTick, tuning: &Tuning) {
        let before = self.refill_ticks(now, tuning);
        self.fast = true;
        let after = self.refill_ticks(now, tuning);
        let left = self.full_at.saturating_sub(now.0);
        if left > 0 {
            let left = u64::from(left) * u64::from(after) / u64::from(before);
            self.full_at = now.0 + left as u32;
        }
    }

    fn refill_ticks(&self, now: CurrentTick, tuning: &Tuning) -> u32 {
        let seconds = match self.fast {
            true => tuning.pak_item_refill.min(tuning.pak_refill),
            false => tuning.pak_refill,
        };
        now.count(seconds).max(1)
    }

    /// As if the match ran at [`STEPS`](crate::simulation::STEPS) all along.
    pub fn in_steps(self, rate: TickRate) -> Self {
        Self {
            full_at: rate.step(self.full_at),
            burst: self.burst.map(|burst| Burst {
                began_at: rate.step(burst.began_at),
                ..burst
            }),
            ..self
        }
    }

    /// What becomes of it in this tick.
    pub fn after(self, input: &PlayerInput, now: CurrentTick, tuning: &Tuning) -> Self {
        let mut next = self;
        // A press during a burst waits for its end, so that none is cut short.
        let busy = self.pushing(now, tuning).is_some();
        next.held = input.pak && (self.held || !busy);
        if input.pak && !self.held && !busy && self.charges(now, tuning) >= 1.0 {
            next.full_at = self.full_at.max(now.0) + self.refill_ticks(now, tuning);
            next.burst = Some(Burst {
                began_at: now.0,
                direction: wanted_direction(input),
            });
        }
        next
    }

    /// What it adds to the velocity in this tick.
    pub fn push(&self, footing: Option<Vec3>, now: CurrentTick, tuning: &Tuning) -> Option<Vec3> {
        let mut direction = self.pushing(now, tuning)?;
        // People look down a little when they run. The ground would swallow that part.
        if let Some(floor) = footing
            && direction.dot(floor) < 0.0
        {
            direction = direction
                .reject_from(floor)
                .try_normalize()
                .unwrap_or(direction);
        }
        Some(direction * tuning.pak_push / burst_ticks(now, tuning) as f32)
    }

    /// The way it's pushing right now.
    pub fn pushing(&self, now: CurrentTick, tuning: &Tuning) -> Option<Vec3> {
        let burst = self.burst?;
        let age = now.0.checked_sub(burst.began_at)?;
        (age < burst_ticks(now, tuning)).then_some(burst.direction)
    }
}

fn burst_ticks(now: CurrentTick, tuning: &Tuning) -> u32 {
    now.count(tuning.pak_length).max(1)
}

pub fn push_players(
    mut players: Query<
        (&PlayerInput, &Footing, &mut LinearVelocity, &mut Pak),
        (With<Player>, Without<Dead>),
    >,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
) {
    for (input, footing, mut velocity, mut pak) in &mut players {
        let next = pak.after(input, *tick, &tuning);
        pak.set_if_neq(next);
        if let Some(push) = next.push(footing.0, *tick, &tuning) {
            velocity.0 += push;
        }
    }
}

/// Where the movement keys point, or straight ahead without any.
fn wanted_direction(input: &PlayerInput) -> Vec3 {
    let keys = Vec3::new(input.movement.x, 0.0, -input.movement.y);
    input.look * keys.try_normalize().unwrap_or(Vec3::NEG_Z)
}
