//! What lies around at the places the [`Map`] says, for whoever touches it: health, armor
//! and two rare upgrades for the jump pak.

use avian3d::prelude::Position;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    combat::{Armor, Dead, FULL_HEALTH, Health, heal},
    map::Map,
    pak::Pak,
    player::{Player, RADIUS},
    rules::Phase,
    simulation::CurrentTick,
    tuning::Tuning,
};

/// How close the middle of someone's body has to be, in m.
pub const REACH: f32 = RADIUS + 1.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Health,
    Armor,
    /// One more charge for the jump pak, until its owner dies.
    Charge,
    /// The jump pak's charges come back sooner, until its owner dies.
    Refill,
}

impl Item {
    pub const ALL: [Self; 4] = [Self::Health, Self::Armor, Self::Charge, Self::Refill];

    /// For telling people about it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Health => "health pack",
            Self::Armor => "armor pack",
            Self::Charge => "extra jump pak charge",
            Self::Refill => "faster jump pak refill",
        }
    }

    /// They come by the clock of the match, and everyone is told.
    pub fn is_rare(self) -> bool {
        matches!(self, Self::Charge | Self::Refill)
    }

    /// Whether the settings allow any.
    pub fn exists(self, tuning: &Tuning) -> bool {
        match self {
            Self::Health => tuning.health_pack > 0.0,
            Self::Armor => tuning.armor_pack > 0.0 && tuning.armor_most > 0.0,
            Self::Charge | Self::Refill => {
                tuning.pak_item_every > 0.0 && tuning.pak_charges.round() >= 1.0
            }
        }
    }

    /// Nobody takes one away without needing it.
    pub fn helps(self, health: &Health, armor: &Armor, pak: &Pak, tuning: &Tuning) -> bool {
        match self {
            Self::Health => health.0 < FULL_HEALTH,
            Self::Armor => armor.0 < tuning.armor_most,
            Self::Charge => !pak.has_extra(),
            Self::Refill => !pak.is_fast(),
        }
    }

    /// The tick that the next one comes on, after someone took it.
    fn next(self, phase: Phase, tick: CurrentTick, tuning: &Tuning) -> u32 {
        let every = tick.count(tuning.pak_item_every * 60.0).max(1);
        match (self, phase) {
            (Self::Health, _) => tick.after(tuning.health_pack_delay),
            (Self::Armor, _) => tick.after(tuning.armor_pack_delay),
            (_, Phase::Playing { .. }) => {
                // By the clock, however long the last one lay there.
                let first = self.first(phase, tick, tuning);
                let since = tick.0.saturating_sub(first);
                first.saturating_add((since / every + 1).saturating_mul(every))
            }
            _ => tick.0.saturating_add(every),
        }
    }

    /// The tick that the first one is there from.
    fn first(self, phase: Phase, tick: CurrentTick, tuning: &Tuning) -> u32 {
        match phase {
            _ if !self.is_rare() => 0,
            Phase::Playing { began_at, .. } => {
                began_at.saturating_add(tick.count(tuning.pak_item_first * 60.0))
            }
            // There's no clock to wait for, and practice is for trying things.
            Phase::Endless => 0,
            _ => NEVER,
        }
    }
}

const NEVER: u32 = u32::MAX;

/// One of the places.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    /// The tick that something is there from.
    pub from: u32,
    /// How many times someone took it in this match.
    pub taken: u32,
}

/// On the entity of the match: every place, in the order of [`Item::ALL`] and of the
/// [`Map`]. Like health itself, only the host decides this.
#[derive(Component, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Items([Vec<Spot>; 4]);

impl Items {
    /// Only these, for trying things out.
    pub fn of(item: Item, spots: Vec<Spot>) -> Self {
        let mut items = Self::default();
        items.0[item as usize] = spots;
        items
    }

    /// The map and this can arrive at different times, so there may be fewer.
    pub fn spots(&self, item: Item) -> &[Spot] {
        &self.0[item as usize]
    }

    /// Whether one is there now that wasn't when it was `before`. Not if it's only that we
    /// know about it now.
    pub fn appeared(
        &self,
        item: Item,
        before: &Self,
        last: CurrentTick,
        tick: CurrentTick,
    ) -> bool {
        (0..before.spots(item).len())
            .any(|which| self.is_there(item, which, tick) && !before.is_there(item, which, last))
    }

    pub fn is_there(&self, item: Item, which: usize, tick: CurrentTick) -> bool {
        match self.spots(item).get(which) {
            Some(spot) => tick.0 >= spot.from,
            None => !item.is_rare(),
        }
    }
}

/// Someone took one. Only for writing it down, on the host.
#[derive(Message, Debug, Clone)]
pub struct Taken {
    pub by: Entity,
    pub item: Item,
    /// Which of the map's places for it.
    pub which: usize,
}

/// Only on the host.
pub fn pick_up(
    mut items: Single<(&mut Items, &Phase)>,
    mut players: Query<
        (Entity, &Position, &mut Health, &mut Armor, &mut Pak),
        (With<Player>, Without<Dead>),
    >,
    map: Res<Map>,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
    mut taken: MessageWriter<Taken>,
) {
    let (items, phase) = &mut *items;
    let phase = **phase;
    let mut now = Items::clone(items);
    for item in Item::ALL {
        let first = item.first(phase, *tick, &tuning);
        let places = map.places(item);
        let spots = &mut now.0[item as usize];
        if phase.starts_on(tick.0) {
            spots.clear();
        }
        let fresh = Spot {
            from: first,
            taken: 0,
        };
        spots.resize(places.len(), fresh);
        for (which, (spot, place)) in spots.iter_mut().zip(places).enumerate() {
            // Before a match there are no rare ones, and after it they're gone.
            if first == NEVER || spot.from == NEVER {
                spot.from = first;
            }
            if tick.0 < spot.from || !item.exists(&tuning) {
                continue;
            }
            let place = map.standing(place);
            let nearest = (players.iter_mut())
                .map(|it| (it.1.distance(place), it))
                .filter(|(distance, (_, _, health, armor, pak))| {
                    *distance < REACH && item.helps(health, armor, pak, &tuning)
                })
                .min_by(|(a, _), (b, _)| a.total_cmp(b));
            let Some((_, (by, _, mut health, mut armor, mut pak))) = nearest else {
                continue;
            };
            match item {
                Item::Health => heal(&mut health, tuning.health_pack),
                Item::Armor => armor.0 = (armor.0 + tuning.armor_pack).min(tuning.armor_most),
                Item::Charge => pak.add_extra(),
                Item::Refill => pak.speed_up(*tick, &tuning),
            }
            spot.from = item.next(phase, *tick, &tuning);
            spot.taken += 1;
            taken.write(Taken { by, item, which });
        }
    }
    items.set_if_neq(now);
}
