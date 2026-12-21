//! Everything the client and the server share: the match as it's simulated, its settings,
//! what machines tell each other, and how to host. Nothing here draws or reads a keyboard.

#[cfg(not(target_family = "wasm"))]
pub mod admin;
pub mod arena;
pub mod bots;
#[cfg(not(target_family = "wasm"))]
pub mod browsers;
pub mod combat;
#[cfg(not(target_family = "wasm"))]
pub mod command_line;
#[cfg(not(target_family = "wasm"))]
pub mod config;
pub mod controls;
pub mod grapple;
pub mod health_packs;
pub mod host;
pub mod logging;
pub mod map;
#[cfg(test)]
mod map_tests;
pub mod movement;
pub mod net;
pub mod pak;
pub mod player;
pub mod rules;
#[cfg(test)]
mod rules_tests;
pub mod shapes;
pub mod simulation;
#[cfg(test)]
mod simulation_tests;
pub mod tally;
pub mod tuning;
pub mod weapons;
pub mod windowless;

use bevy::prelude::*;

/// The match, the same on every machine. Has to be added after lightyear's own plugins.
pub fn game(app: &mut App) {
    app.add_plugins((net::plugin, simulation::plugin));
}
