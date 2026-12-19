//! Hosting a match: letting others join, and deciding what really happens.

use std::time::Duration;

use bevy::prelude::*;
use lightyear::{
    connection::client_of::ClientOf,
    prelude::{
        client::Connected,
        input::native::ActionState,
        server::{NetcodeServer, ServerPlugins, Start},
        *,
    },
};

#[cfg(not(target_family = "wasm"))]
use crate::{browsers::Browsers, net::ConnectionStatus};
use crate::{
    combat::{Hurt, Referee},
    controls::PlayerInput,
    net::{News, NewsChannel, PROTOCOL, SharedTuning, Trouble},
    player::{self, SpawnPoint},
    simulation::TICK_RATE,
    tuning::Tuning,
    weapons::{Exploded, Shot},
};

/// There are this many places to start from.
pub const MOST_PLAYERS: usize = 8;

/// A match that others can join, on a machine where nobody plays.
#[cfg(not(target_family = "wasm"))]
pub struct DedicatedServer {
    pub port: u16,
    /// Lets browsers join too.
    pub browsers: Option<Browsers>,
    pub trouble: Trouble,
}

#[cfg(not(target_family = "wasm"))]
impl Plugin for DedicatedServer {
    fn build(&self, app: &mut App) {
        let host = Host {
            port: Some(self.port),
            guests: MOST_PLAYERS,
            trouble: self.trouble,
        };
        app.add_plugins((crate::windowless::plugin, host, crate::game));
        if let Some(browsers) = self.browsers.clone() {
            app.add_plugins(browsers);
        }
    }
}

/// Has to be added before [`crate::game`].
#[derive(Resource, Debug, Clone)]
pub struct Host {
    /// Where others can join. Nowhere, when playing alone.
    pub port: Option<u16>,
    /// How many can join, besides whoever plays at this machine.
    pub guests: usize,
    pub trouble: Trouble,
}

impl Plugin for Host {
    fn build(&self, app: &mut App) {
        app.add_plugins(ServerPlugins {
            tick_duration: Duration::from_secs_f64(1.0 / TICK_RATE),
        })
        .insert_resource(self.clone())
        .init_resource::<Referee>()
        .add_systems(Startup, open)
        .add_systems(Update, (share_tuning, share_news))
        .add_observer(welcome_machine)
        .add_observer(spawn_player);

        #[cfg(not(target_family = "wasm"))]
        app.add_systems(Startup, invite);
    }
}

/// Starts the match. Whoever plays at this machine can take part after this.
pub fn open(mut commands: Commands, host: Res<Host>, tuning: Res<Tuning>) {
    let server = commands
        .spawn((
            Name::new("Server"),
            Endpoint::new(host.trouble.conditioner()),
            NetcodeServer::new(lightyear::prelude::server::NetcodeConfig {
                protocol_id: PROTOCOL,
                // Otherwise only this machine itself can join: we listen on all of our addresses,
                // and lightyear expects to be reached at the one we listen on. It's a protection
                // for logins handed out by a central server, which we don't have.
                server_addr_check: false,
                max_clients: host.guests,
                ..default()
            }),
        ))
        .id();
    #[cfg(not(target_family = "wasm"))]
    if let Some(port) = host.port {
        udp::listen(&mut commands.entity(server), port);
    }
    commands.trigger(Start { entity: server });
    commands.spawn((
        Name::new("Settings"),
        SharedTuning(tuning.clone()),
        Replicate::to_clients(NetworkTarget::All),
    ));
}

#[cfg(not(target_family = "wasm"))]
fn invite(host: Res<Host>, mut status: ResMut<ConnectionStatus>) {
    if let Some(port) = host.port {
        status.0 = udp::invitation(port);
        info!("{}", status.0);
    }
}

fn welcome_machine(new: On<Add<LinkOf>>, mut commands: Commands) {
    commands.entity(new.entity).insert(ReplicationSender);
}

fn spawn_player(
    new: On<Add<Connected>>,
    machines: Query<&RemoteId, With<ClientOf>>,
    players: Query<&SpawnPoint, With<ControlledBy>>,
    mut commands: Commands,
) {
    if !machines.contains(new.entity) {
        return;
    }
    // The first place nobody else has.
    let taken = |place: Vec3| players.iter().any(|spawn| spawn.0.distance(place) < 1.0);
    let number = (0..MOST_PLAYERS)
        .find(|&number| !taken(player::spawn_point(number)))
        .unwrap_or_default();
    info!("Player {} joined", number + 1);
    commands.spawn((
        Name::new(format!("Player {}", number + 1)),
        player::body(player::spawn_point(number)),
        ActionState::<PlayerInput>::default(),
        ControlledBy {
            owner: new.entity,
            lifetime: default(),
        },
        shared_player(),
    ));
}

/// Makes a player exist on every machine.
fn shared_player() -> impl Bundle {
    (
        Replicate::to_clients(NetworkTarget::All),
        PredictionTarget::to_clients(NetworkTarget::All),
        // What players look like is up to each machine.
        DisableReplicateHierarchy,
    )
}

fn share_tuning(tuning: Res<Tuning>, mut shared: Single<&mut SharedTuning>) {
    if tuning.is_changed() {
        shared.set_if_neq(SharedTuning(tuning.clone()));
    }
}

fn share_news(
    mut hurt: MessageReader<Hurt>,
    mut shots: MessageReader<Shot>,
    mut explosions: MessageReader<Exploded>,
    mut sender: ServerMultiMessageSender,
    server: Single<&Endpoint, With<NetcodeServer>>,
) {
    let news = (shots.read().cloned().map(News::Shot))
        .chain(explosions.read().cloned().map(News::Exploded))
        .chain(hurt.read().cloned().map(News::Hurt));
    for news in news {
        if let Err(error) = sender.send::<_, NewsChannel>(&news, *server, &NetworkTarget::All) {
            error!("Can't tell the others what happened: {error}");
        }
    }
}

#[cfg(not(target_family = "wasm"))]
pub use udp::own_address;

#[cfg(not(target_family = "wasm"))]
mod udp {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

    use bevy::prelude::*;
    use lightyear::prelude::{LocalAddr, server::ServerUdpIo};

    pub fn listen(server: &mut EntityCommands, port: u16) {
        let address = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), port);
        server.insert((LocalAddr(address), ServerUdpIo));
    }

    /// What the others have to type to join.
    pub fn invitation(port: u16) -> String {
        let address = own_address().map_or("ADDRESS".into(), |address| address.to_string());
        let port = match port {
            crate::net::DEFAULT_PORT => String::new(),
            port => format!(":{port}"),
        };
        format!("Others can join with:\norbifrag join {address}{port}")
    }

    /// This machine's address on the local network, if it has one.
    pub fn own_address() -> Option<IpAddr> {
        // Connecting a UDP socket sends nothing, it only picks which of our addresses would
        // be used. This one is reserved for examples, so it never belongs to anyone.
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
        Some(socket.local_addr().ok()?.ip())
    }
}
