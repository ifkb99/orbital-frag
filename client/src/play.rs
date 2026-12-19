//! Playing at this machine: alone, as the host, or in someone else's match.

use std::{net::SocketAddr, time::Duration};

use bevy::prelude::*;
use lightyear::prelude::{
    client::{ClientPlugins, Connect, input::InputSystems},
    input::native::{ActionState, InputMarker},
    server::NetcodeServer,
    *,
};
use orbifrag_core::{
    controls::{Controls, PlayerInput},
    host::{self, Host, MOST_PLAYERS},
    net::Trouble,
    player::{LocalPlayer, Player},
    simulation::TICK_RATE,
};

use crate::join::{Join, Way};

#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// Alone, with dummies.
    Solo,
    /// Plays, and lets others join. Browsers can't.
    #[cfg(not(target_family = "wasm"))]
    Host {
        port: u16,
    },
    Join {
        host: SocketAddr,
        way: Way,
    },
}

impl Mode {
    /// Whether this machine decides what really happens.
    pub fn decides(&self) -> bool {
        !matches!(self, Mode::Join { .. })
    }
}

/// The match, and someone at this machine who plays in it.
pub struct Play {
    pub mode: Mode,
    pub trouble: Trouble,
}

impl Plugin for Play {
    fn build(&self, app: &mut App) {
        let trouble = self.trouble;
        let port = match self.mode {
            #[cfg(not(target_family = "wasm"))]
            Mode::Host { port } => Some(port),
            _ => None,
        };
        // The order matters to lightyear: hosting, playing, then what's said between them.
        if self.mode.decides() {
            app.add_plugins(Host {
                port,
                guests: MOST_PLAYERS - 1,
                trouble,
            })
            .add_systems(Startup, take_part.after(host::open));
        }
        app.add_plugins(ClientPlugins {
            tick_duration: Duration::from_secs_f64(1.0 / TICK_RATE),
        });
        if let Mode::Join { host, way } = self.mode.clone() {
            app.add_plugins(Join { host, way, trouble });
        }
        app.add_plugins(orbifrag_core::game)
            .insert_resource(self.mode.clone())
            .init_resource::<Controls>()
            .add_systems(
                FixedPreUpdate,
                send_controls.in_set(InputSystems::WriteClientInputs),
            )
            .add_systems(Update, smooth_between_ticks)
            .add_observer(notice_own_player);
    }
}

/// The host plays too, without going through the network.
fn take_part(mut commands: Commands, server: Single<Entity, With<NetcodeServer>>) {
    let own = commands
        .spawn((
            Name::new("Own player"),
            Client,
            LinkOf { endpoint: *server },
        ))
        .id();
    commands.trigger(Connect { entity: own });
}

fn send_controls(
    controls: Res<Controls>,
    mut player: Query<&mut ActionState<PlayerInput>, With<InputMarker<PlayerInput>>>,
) {
    for mut state in &mut player {
        state.0 = controls.0.clone();
    }
}

fn notice_own_player(new: On<Add<Controlled>>, mut commands: Commands) {
    commands
        .entity(new.entity)
        .insert((LocalPlayer, InputMarker::<PlayerInput>::default()));
}

fn smooth_between_ticks(
    mut commands: Commands,
    players: Query<Entity, (With<Player>, Without<FrameInterpolate>)>,
) {
    for player in &players {
        commands.entity(player).insert(FrameInterpolate);
    }
}
