//! What players want to do, whether it comes from a keyboard, the network or a test.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::weapons::Weapon;

/// What a player wants to do. Everything here is a state rather than an event, so a
/// lost or repeated network packet does no harm, and quick key presses between
/// simulation ticks aren't missed.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize, Reflect)]
pub struct PlayerInput {
    /// Where the player is looking, in world space.
    pub look: Quat,
    /// Right and forward, each from -1 to 1, relative to `look`.
    pub movement: Vec2,
    /// Held down: jumps again on every landing.
    pub jump: bool,
    /// Held down, but only the press counts: one burst of the jump pak.
    pub pak: bool,
    /// Held down: hooks on to the asteroid you aim at, until you let go of the key.
    pub grapple: bool,
    /// Whether the mag boots are on.
    pub boots: bool,
    /// Held down: shoots as often as the weapon allows.
    pub fire: bool,
    /// Held down: starts reloading, unless the magazine is full.
    pub reload: bool,
    pub weapon: Weapon,
}

impl Default for PlayerInput {
    fn default() -> Self {
        Self {
            look: Quat::IDENTITY,
            movement: Vec2::ZERO,
            jump: false,
            pak: false,
            grapple: false,
            boots: true,
            fire: false,
            reload: false,
            weapon: Weapon::default(),
        }
    }
}

/// What the local player wants right now, updated every frame. Each tick takes a copy as
/// that player's [`PlayerInput`]. They are separate because networking rewinds
/// [`PlayerInput`] to replay old ticks, and that must never move the view.
#[derive(Resource, Debug, Default, Deref, DerefMut)]
pub struct Controls(pub PlayerInput);
