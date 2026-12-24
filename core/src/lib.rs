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
pub mod ground;
pub mod hammer;
pub mod host;
pub mod items;
mod later;
pub mod logging;
pub mod map;
#[cfg(test)]
mod map_tests;
pub mod maps;
pub mod movement;
pub mod net;
#[cfg(not(target_family = "wasm"))]
pub mod pace;
pub mod pak;
pub mod player;
#[cfg(feature = "profile")]
pub mod profiler;
#[cfg(not(target_family = "wasm"))]
pub mod recording;
mod rounded;
pub mod rules;
#[cfg(test)]
mod rules_tests;
pub mod shapes;
pub mod simulation;
#[cfg(test)]
mod simulation_tests;
pub mod tally;
#[cfg(not(target_family = "wasm"))]
pub mod tokens;
pub mod trial;
pub mod tuning;
pub mod vote;
pub mod weapons;
pub mod windowless;

use bevy::prelude::*;

/// Times the rest of the block for [`profiler`], in builds with the `profile` feature. Does
/// nothing in others.
#[macro_export]
macro_rules! measure {
    ($name:literal) => {
        #[cfg(feature = "profile")]
        let _measured = bevy::log::info_span!($name).entered();
    };
}

/// The match, the same on every machine. Has to be added after lightyear's own plugins.
pub fn game(app: &mut App) {
    app.add_plugins((net::plugin, simulation::plugin));
}
