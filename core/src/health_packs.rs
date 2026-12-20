//! Health that lies around at the places the [`Map`] says. Whoever is hurt picks it up by
//! touching it, and after a while it's back.

use avian3d::prelude::Position;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    combat::{Dead, FULL_HEALTH, Health, heal},
    map::Map,
    player::{Player, RADIUS},
    rules::Phase,
    simulation::CurrentTick,
    tuning::Tuning,
};

/// How close the middle of someone's body has to be, in m.
pub const REACH: f32 = RADIUS + 1.1;

/// On the entity of the match: the tick that each pack is back on, in the order of
/// [`Map::health`]. Like health itself, only the host decides this.
#[derive(Component, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthPacks(pub Vec<u32>);

impl HealthPacks {
    /// The map and this can arrive at different times, so any number is fine.
    pub fn is_there(&self, which: usize, tick: CurrentTick) -> bool {
        self.0.get(which).is_none_or(|back_on| tick.0 >= *back_on)
    }
}

/// Only on the host.
pub fn pick_up(
    mut packs: Single<(&mut HealthPacks, &Phase)>,
    mut players: Query<(&Position, &mut Health), (With<Player>, Without<Dead>)>,
    map: Res<Map>,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
) {
    let (packs, phase) = &mut *packs;
    if packs.0.len() != map.health.len() || phase.starts_on(tick.0) {
        packs.set_if_neq(HealthPacks(vec![0; map.health.len()]));
    }
    if tuning.health_pack <= 0.0 {
        return;
    }
    for (which, place) in map.health.iter().enumerate() {
        if !packs.is_there(which, *tick) {
            continue;
        }
        let place = map.standing(place);
        let nearest = (players.iter_mut())
            .map(|(position, health)| (position.distance(place), health))
            // Nobody takes one away without needing it.
            .filter(|(distance, health)| *distance < REACH && health.0 < FULL_HEALTH)
            .min_by(|(a, _), (b, _)| a.total_cmp(b));
        if let Some((_, mut health)) = nearest {
            heal(&mut health, tuning.health_pack);
            packs.0[which] = tick.after(tuning.health_pack_delay);
        }
    }
}
