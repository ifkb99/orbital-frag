//! Multiplayer, with lightyear.
//!
//! Every machine runs the whole simulation for every player, from inputs the host passes
//! around. The host's result is the real one. When a player who joined learns that their
//! own result was wrong, lightyear rewinds them to the last tick the host confirmed and
//! replays from there with the right inputs.
//!
//! That only works if everything the simulation remembers about a player is registered in
//! [`protocol`]. Playing alone is the same as hosting, without opening a port.
//!
//! Messages travel over UDP between desktops, and over WebSocket to a server that browsers
//! can reach. WebSocket never loses anything, but one late message holds up all the others.

use std::{
    fmt,
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};

use bevy::{ecs::entity::MapEntities, prelude::*};
use lightyear::{
    avian3d::plugin::LightyearAvianPlugin,
    connection::{client::DisconnectedReason, client_of::ClientOf},
    input::config::InputConfig,
    prediction::plugin::PredictionSystems,
    prelude::{
        client::{
            ClientPlugins, Connect, Connected, Disconnected, InputDelayConfig, InputTimelineConfig,
            NetcodeClient, input::InputSystems,
        },
        input::native::{ActionState, InputMarker, InputPlugin},
        server::{NetcodeServer, ServerPlugins, Start},
        *,
    },
};
use serde::{Deserialize, Serialize};

use crate::{
    CurrentTick, Simulation, TICK_RATE,
    combat::{Dead, Health, Hurt, Referee},
    input::{Controls, PlayerInput},
    player::{self, LocalPlayer, Player, SpawnPoint},
    tuning::Tuning,
    weapons::{Announced, Exploded, Gun, Rockets, Shot},
};

#[cfg(not(target_family = "wasm"))]
pub const DEFAULT_PORT: u16 = 5888;

/// Machines with different numbers here can't connect to each other. Change it whenever
/// anything in [`protocol`] changes.
const PROTOCOL: u64 = 0x0b17_a1f2_a600_0001;

/// There are this many places to start from.
pub const MOST_PLAYERS: usize = 8;

// Browsers can't host.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// Alone, with dummies.
    Solo,
    /// Plays, and lets others join.
    Host {
        port: u16,
    },
    Join {
        host: Address,
    },
    /// Lets others join, without a window or a player of its own. Over WebSocket if `web`,
    /// otherwise over UDP.
    Server {
        port: u16,
        web: bool,
    },
}

/// Where a host can be reached.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    Udp(SocketAddr),
    /// A WebSocket address, starting with `ws://` or `wss://`.
    Web(String),
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Address::Udp(address) => address.fmt(f),
            // The rest means nothing to players.
            Address::Web(url) => {
                let name = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
                f.write_str(name.split('/').next().unwrap_or(name))
            }
        }
    }
}

impl Mode {
    /// Whether this machine decides what really happens.
    pub fn decides(&self) -> bool {
        !matches!(self, Mode::Join { .. })
    }

    /// Whether someone is playing at this machine.
    fn plays(&self) -> bool {
        !matches!(self, Mode::Server { .. })
    }
}

/// A pretend bad connection, for testing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Trouble {
    /// Added to the time a message takes there and back, in milliseconds.
    pub ping_ms: u64,
    /// The part of all messages that get lost, from 0 to 1.
    pub loss: f32,
}

impl Trouble {
    /// Each side only delays what it receives, so each adds half the ping.
    fn conditioner(self) -> Option<RecvLinkConditioner> {
        if self == Self::default() {
            return None;
        }
        let one_way = Duration::from_millis(self.ping_ms / 2);
        Some(RecvLinkConditioner::new(LinkConditionerConfig {
            incoming_latency: one_way,
            // In whole milliseconds, because anything between 0 and 1 crashes lightyear.
            incoming_jitter: Duration::from_millis(self.ping_ms / 20),
            good_loss: self.loss,
            bad_loss: self.loss,
            good_to_bad: 0.0,
            bad_to_good: 1.0,
        }))
    }
}

/// Has to be added before the simulation.
pub struct NetPlugin {
    pub mode: Mode,
    pub trouble: Trouble,
}

#[derive(Resource, Clone)]
pub struct Session {
    pub mode: Mode,
    trouble: Trouble,
}

/// How the connection is doing, for the player to read. Empty if there's nothing to say.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct ConnectionStatus(pub String);

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        let mode = &self.mode;
        let tick_duration = Duration::from_secs_f64(1.0 / TICK_RATE);
        if mode.decides() {
            app.add_plugins(ServerPlugins { tick_duration });
        }
        if mode.plays() {
            app.add_plugins(ClientPlugins { tick_duration });
        }
        app.add_plugins((protocol, LightyearAvianPlugin::default()))
            .insert_resource(Session {
                mode: mode.clone(),
                trouble: self.trouble,
            })
            .init_resource::<Controls>()
            .init_resource::<ConnectionStatus>()
            .add_systems(
                FixedPreUpdate,
                send_controls.in_set(InputSystems::WriteClientInputs),
            )
            .add_systems(
                FixedUpdate,
                (follow_tick, apply_inputs).chain().before(Simulation),
            )
            .add_systems(Update, smooth_between_ticks)
            .add_observer(notice_own_player);

        if mode.decides() {
            app.add_systems(Startup, open)
                .add_systems(Update, (share_tuning, share_news))
                .add_observer(welcome_machine)
                .add_observer(spawn_player);
        } else {
            app.insert_resource(PredictionManager::default())
                .insert_resource(
                    InputTimelineConfig::default()
                        .with_input_delay(InputDelayConfig::no_input_delay())
                        // How many ticks before they're needed our inputs should reach the
                        // host. Clocks may be one tick off before lightyear corrects them,
                        // so with the usual 1, some came too late even on a good network.
                        .with_sync_config(SyncConfig {
                            jitter_margin: 2.0,
                            ..default()
                        }),
                )
                // Before replaying a tick, lightyear 0.31 puts everyone where the host said
                // they were after that tick, so that they move twice. It happens when an
                // input arrives later than the host's result. Measured with a host who
                // also plays: errors of 16 cm, down to 1 cm without this step. Replays
                // start from what the host said anyway, which is enough.
                .configure_sets(
                    FixedPreUpdate,
                    PredictionSystems::SnapToConfirmed.run_if(|| false),
                )
                .add_systems(Startup, join)
                // After the simulation's own plugins have added it.
                .add_systems(PreStartup, |mut commands: Commands| {
                    commands.remove_resource::<Referee>()
                })
                .add_systems(PreUpdate, add_physics.after(ReplicationSystems::Receive))
                .add_systems(Update, (use_shared_tuning, hear_news))
                .add_observer(notice_connection)
                .add_observer(notice_disconnection);
        }
    }
}

// ---- What machines tell each other ----

/// The host's settings, on an entity of their own so that new players get them too.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SharedTuning(Tuning);

/// What happened, from the host to everyone else, for showing it on screen.
///
/// Shots and explosions are mostly shown before this arrives, because everyone simulates
/// them. But if the message with someone's shot gets lost, the host's next word is that
/// they have already fired, and then nobody else simulates them firing.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum News {
    Hurt(Hurt),
    Shot(Shot),
    Exploded(Exploded),
}

struct NewsChannel;

impl MapEntities for News {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        match self {
            News::Hurt(hurt) => {
                hurt.victim = mapper.get_mapped(hurt.victim);
                hurt.attacker = hurt.attacker.map(|attacker| mapper.get_mapped(attacker));
            }
            News::Shot(shot) => shot.shooter = mapper.get_mapped(shot.shooter),
            News::Exploded(explosion) => {
                explosion.shooter = mapper.get_mapped(explosion.shooter);
            }
        }
    }
}

impl MapEntities for PlayerInput {
    fn map_entities<M: EntityMapper>(&mut self, _: &mut M) {}
}

fn protocol(app: &mut App) {
    app.add_plugins(InputPlugin::<PlayerInput> {
        config: InputConfig {
            // Everyone simulates everyone.
            rebroadcast_inputs: true,
            ..default()
        },
    });

    // Facts that the simulation never changes, or that only the host decides.
    app.component::<Name>().replicate();
    app.component::<Player>().replicate();
    app.component::<SpawnPoint>().replicate();
    app.component::<SharedTuning>().replicate();
    app.component::<Health>().replicate();

    // What has to be rewound. LightyearAvianPlugin adds position, rotation and velocity.
    app.component::<Gun>().replicate().predict();
    app.component::<Dead>().replicate().predict();
    app.component::<Rockets>()
        .replicate()
        .predict()
        .with_rollback_condition(rockets_differ);

    app.add_channel::<NewsChannel>(ChannelSettings {
        mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
        ..default()
    })
    .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<News>()
        .add_map_entities()
        .add_direction(NetworkDirection::ServerToClient);
}

/// Players' places are allowed to differ a little, so where they shoot from is too. The
/// rest comes from their inputs, which are exact.
pub fn rockets_differ(confirmed: &Rockets, predicted: &Rockets) -> bool {
    confirmed.0.len() != predicted.0.len()
        || confirmed.0.iter().zip(&predicted.0).any(|(a, b)| {
            a.fired_at != b.fired_at || a.start.distance(b.start) > 0.02 || a.aim != b.aim
        })
}

// ---- Every machine ----

fn follow_tick(timeline: Res<LocalTimeline>, mut tick: ResMut<CurrentTick>) {
    tick.0 = timeline.tick().0;
}

/// In a replay, lightyear puts the inputs of that old tick in [`ActionState`] first.
fn apply_inputs(mut players: Query<(&ActionState<PlayerInput>, &mut PlayerInput)>) {
    for (state, mut input) in &mut players {
        input.set_if_neq(state.0.clone());
    }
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
    session: Res<Session>,
) {
    if !session.mode.plays() {
        return;
    }
    for player in &players {
        commands.entity(player).insert(FrameInterpolate);
    }
}

// ---- The host ----

fn open(
    mut commands: Commands,
    session: Res<Session>,
    tuning: Res<Tuning>,
    mut status: ResMut<ConnectionStatus>,
) {
    let web = matches!(session.mode, Mode::Server { web: true, .. });
    let mut server = commands.spawn((
        Name::new("Server"),
        Endpoint::new(session.trouble.conditioner()),
        NetcodeServer::new(lightyear::prelude::server::NetcodeConfig {
            protocol_id: PROTOCOL,
            max_clients: MOST_PLAYERS,
            // Behind a web server, nobody knows this machine's own address.
            server_addr_check: !web,
            ..default()
        }),
    ));
    match session.mode {
        Mode::Server { port, web: true } => {
            web::listen(&mut server, port);
            info!("Waiting for players over WebSocket, on port {port}");
        }
        Mode::Host { port } | Mode::Server { port, .. } => {
            udp::listen(&mut server, port);
            status.0 = udp::invitation(port);
            info!("{}", status.0);
        }
        Mode::Solo | Mode::Join { .. } => {}
    }
    let server = server.id();
    commands.trigger(Start { entity: server });
    commands.spawn((
        Name::new("Settings"),
        SharedTuning(tuning.clone()),
        Replicate::to_clients(NetworkTarget::All),
    ));
    if session.mode.plays() {
        let own = commands
            .spawn((Name::new("Own player"), Client, LinkOf { endpoint: server }))
            .id();
        commands.trigger(Connect { entity: own });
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
    server: Single<&Endpoint>,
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

// ---- Those who join ----

fn join(
    mut commands: Commands,
    session: Res<Session>,
    mut status: ResMut<ConnectionStatus>,
) -> Result {
    let Mode::Join { host } = &session.mode else {
        return Ok(());
    };
    let udp_address = match host {
        Address::Udp(address) => *address,
        // Has to be something, but isn't used.
        Address::Web(_) => SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0),
    };
    let login = Authentication::Manual {
        server_addr: udp_address,
        // Only has to differ from everyone else's. The standard library's randomness is the
        // same every time in browsers, so it can't come from there.
        client_id: getrandom::u64()?,
        private_key: default(),
        protocol_id: PROTOCOL,
    };
    let config = lightyear::prelude::client::NetcodeConfig {
        client_timeout_secs: 5,
        token_expire_secs: -1,
        ..default()
    };
    let mut client = commands.spawn((
        Name::new("Connection"),
        Client,
        ReplicationReceiver,
        Link::default().with_conditioner(session.trouble.conditioner()),
        LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
        PeerAddr(udp_address),
        NetcodeClient::new(login, config)?,
    ));
    match host {
        Address::Udp(_) => udp::reach_out(&mut client),
        Address::Web(url) => web::reach_out(&mut client, url),
    }
    let client = client.id();
    commands.trigger(Connect { entity: client });
    status.0 = format!("Joining {host}...");
    info!("{}", status.0);
    Ok(())
}

fn notice_connection(_: On<Add<Connected>>, mut status: ResMut<ConnectionStatus>) {
    info!("Joined the match");
    status.0.clear();
}

fn notice_disconnection(
    lost: On<Add<Disconnected>>,
    connections: Query<&Disconnected>,
    session: Res<Session>,
    mut status: ResMut<ConnectionStatus>,
) {
    let (Mode::Join { host }, Ok(lost)) = (&session.mode, connections.get(lost.entity)) else {
        return;
    };
    // Every connection starts out like this, before it's first made.
    if matches!(lost.reason, DisconnectedReason::Unknown) {
        return;
    }
    let again = if cfg!(target_family = "wasm") {
        "Reload the page"
    } else {
        "Start the game again"
    };
    status.0 = if status.0.is_empty() {
        format!("Lost the connection to {host}.\n{again} to rejoin.")
    } else if matches!(&lost.reason, DisconnectedReason::TransportError(why) if why == "ConnectionDenied")
    {
        format!("The match at {host} is full.\n{again} to try once more.")
    } else if matches!(host, Address::Web(_)) {
        format!(
            "Can't join {host}.\nThe server may be down or restarting.\n{again} to try once more."
        )
    } else {
        format!("Can't join {host}.\nIs someone hosting there,\nwith the same version of the game?")
    };
    warn!("{} ({})", status.0, lost.reason);
}

fn add_physics(
    mut commands: Commands,
    players: Query<
        Entity,
        (
            With<Player>,
            With<Predicted>,
            Without<avian3d::prelude::RigidBody>,
        ),
    >,
) {
    for player in &players {
        commands.entity(player).insert(player::physics());
    }
}

fn use_shared_tuning(
    shared: Query<&SharedTuning, Changed<SharedTuning>>,
    mut tuning: ResMut<Tuning>,
) {
    for shared in &shared {
        tuning.set_if_neq(shared.0.clone());
    }
}

fn hear_news(
    mut receivers: Query<&mut MessageReceiver<News>>,
    mut announced: ResMut<Announced>,
    tick: Res<CurrentTick>,
    mut hurt: MessageWriter<Hurt>,
    mut shots: MessageWriter<Shot>,
    mut explosions: MessageWriter<Exploded>,
) {
    for news in receivers
        .iter_mut()
        .flat_map(|mut it| it.receive().collect::<Vec<_>>())
    {
        match news {
            News::Hurt(news) => {
                hurt.write(news);
            }
            News::Shot(news) => {
                if announced.is_new_shot(news.shooter, news.fired_at, tick.0) {
                    shots.write(news);
                }
            }
            News::Exploded(news) => {
                if announced.is_new_explosion(&news, tick.0) {
                    explosions.write(news);
                }
            }
        }
    }
}

#[cfg(not(target_family = "wasm"))]
mod udp {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

    use bevy::prelude::*;
    use lightyear::prelude::{LocalAddr, UdpIo, server::ServerUdpIo};

    pub fn listen(server: &mut EntityCommands, port: u16) {
        let address = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), port);
        server.insert((LocalAddr(address), ServerUdpIo));
    }

    pub fn reach_out(client: &mut EntityCommands) {
        client.insert(UdpIo::default());
    }

    /// What the others have to type to join.
    pub fn invitation(port: u16) -> String {
        let address = own_address().map_or("ADDRESS".into(), |address| address.to_string());
        let port = match port {
            super::DEFAULT_PORT => String::new(),
            port => format!(":{port}"),
        };
        format!("Others can join with:\norbital-frag join {address}{port}")
    }

    /// This machine's address on the local network, if it has one.
    fn own_address() -> Option<IpAddr> {
        // Connecting a UDP socket sends nothing, it only picks which of our addresses would
        // be used. This one is reserved for examples, so it never belongs to anyone.
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
        Some(socket.local_addr().ok()?.ip())
    }
}

mod web {
    use bevy::prelude::*;
    use lightyear::prelude::client::{ClientConfig, WebSocketClientIo};

    #[cfg(not(target_family = "wasm"))]
    pub fn listen(server: &mut EntityCommands, port: u16) {
        use lightyear::prelude::{
            LocalAddr,
            server::{ServerConfig, WebSocketEndpoint},
        };

        let address = (std::net::Ipv4Addr::UNSPECIFIED, port).into();
        // The web server in front of it takes care of encryption.
        let config = ServerConfig::builder()
            .with_bind_address(address)
            .with_no_encryption();
        server.insert((LocalAddr(address), WebSocketEndpoint { config }));
    }

    #[cfg(target_family = "wasm")]
    pub fn listen(_: &mut EntityCommands, _: u16) {}

    pub fn reach_out(client: &mut EntityCommands, url: &str) {
        #[cfg(not(target_family = "wasm"))]
        let config = ClientConfig::builder().with_native_certs().disable_nagle();
        // The browser takes care of it.
        #[cfg(target_family = "wasm")]
        let config = ClientConfig;
        client.insert(WebSocketClientIo::from_url(config, url));
    }
}

/// Browsers don't have UDP.
#[cfg(target_family = "wasm")]
mod udp {
    use bevy::prelude::*;

    pub fn listen(_: &mut EntityCommands, _: u16) {}

    pub fn reach_out(_: &mut EntityCommands) {}

    pub fn invitation(_: u16) -> String {
        String::new()
    }
}
