//! Hosting a match: letting others join, and deciding what really happens.

use avian3d::prelude::{AngularVelocity, LinearVelocity, Position, Rotation};
use bevy::{ecs::system::SystemParam, prelude::*};
use lightyear::{
    connection::{client_of::ClientOf, host::HostClient},
    prelude::{
        client::Connected,
        input::native::ActionState,
        server::{NetcodeServer, ServerPlugins, Start},
        *,
    },
    transport::plugin::PacketReceived,
};

use crate::{
    bots::{self, Bot},
    combat::{Hurt, Referee},
    controls::PlayerInput,
    health_packs::HealthPacks,
    map::Map,
    net::{
        Known, News, NewsChannel, PROTOCOL, SharedMap, SharedTuning, Trouble,
        skip_what_stayed_the_same,
    },
    player::{self, Number, Player},
    rules::{self, Absent, Phase, Practice, Score},
    simulation::TickRate,
    tuning::Tuning,
    weapons::{Exploded, Shot},
};
#[cfg(not(target_family = "wasm"))]
use crate::{browsers::Browsers, net::ConnectionStatus};

/// Every map has at least this many places to start from.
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
        app.add_plugins((crate::windowless::plugin, plugin, crate::game))
            .add_systems(Startup, move |world: &mut World| {
                open(world, host);
            });
        if let Some(browsers) = self.browsers.clone() {
            app.add_plugins(browsers);
        }
    }
}

/// How to open a match.
#[derive(Debug, Clone, Copy)]
pub struct Host {
    /// Where others can join. Nowhere, when playing alone.
    pub port: Option<u16>,
    /// How many can join, besides whoever plays at this machine.
    pub guests: usize,
    pub trouble: Trouble,
}

/// Being able to host. Nothing happens until [`open`]. Has to be added before
/// [`crate::game`].
pub fn plugin(app: &mut App) {
    app.add_plugins(ServerPlugins {
        tick_duration: TickRate::default().tick_length(),
    })
    .add_plugins(bots::plugin)
    .add_systems(
        Update,
        (
            share_tuning,
            share_map,
            share_news,
            notice_absence,
            fill_with_bots,
        )
            .run_if(resource_exists::<Referee>),
    )
    .add_systems(
        FixedLast,
        (
            skip_what_stayed_the_same::<Position>,
            skip_what_stayed_the_same::<Rotation>,
            skip_what_stayed_the_same::<LinearVelocity>,
            skip_what_stayed_the_same::<AngularVelocity>,
        )
            .run_if(resource_exists::<Referee>),
    )
    .add_observer(welcome_machine)
    .add_observer(hear)
    .add_observer(spawn_player);
}

/// Starts a match. Whoever plays at this machine can take part after this.
pub fn open(world: &mut World, host: Host) -> Entity {
    let tuning = world.resource::<Tuning>().clone();
    let map = world.resource::<Map>().clone();
    world.init_resource::<Referee>();
    let server = world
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
        udp::listen(&mut world.entity_mut(server), port);
        let invitation = udp::invitation(port);
        info!("{invitation}");
        world.resource_mut::<ConnectionStatus>().0 = invitation;
    }
    world.trigger(Start { entity: server });
    let mut shared = world.spawn((
        Name::new("Match"),
        // For the whole match, whatever happens to the setting.
        TickRate::closest_to(tuning.tick_rate),
        SharedTuning(tuning),
        SharedMap(map),
        Phase::Waiting,
        HealthPacks::default(),
        Replicate::to_clients(NetworkTarget::All),
    ));
    if host.port.is_none() {
        shared.insert((Practice, Phase::Endless));
    }
    server
}

fn welcome_machine(new: On<Add<LinkOf>>, time: Res<Time<Real>>, mut commands: Commands) {
    let now = time.elapsed_secs();
    commands.entity(new.entity).insert((
        ReplicationSender,
        Heard {
            first: now,
            last: now,
        },
    ));
}

/// When something arrived from a machine, in seconds.
#[derive(Component)]
struct Heard {
    first: f32,
    last: f32,
}

fn hear(packet: On<PacketReceived>, time: Res<Time<Real>>, mut machines: Query<&mut Heard>) {
    if let Ok(mut heard) = machines.get_mut(packet.entity) {
        heard.last = time.elapsed_secs();
    }
}

/// Whoever closes the game or reloads the page can't say goodbye, and stays in the match for
/// a few seconds. If they come back in the meantime, they're there twice, and a match would
/// start with just one person.
fn notice_absence(
    players: Query<(Entity, &ControlledBy, Has<Absent>), With<Player>>,
    machines: Query<&Heard, Without<HostClient>>,
    time: Res<Time<Real>>,
    mut commands: Commands,
) {
    /// Seconds without a word. Otherwise there are many each second.
    const SILENCE: f32 = 1.0;
    /// Seconds after joining. Has to be longer, so that the one they were before is silent.
    const SETTLED: f32 = 1.5;

    let now = time.elapsed_secs();
    // They may be gone before this happens, hence the "try".
    for (player, controlled, was_absent) in &players {
        // Whoever plays at this machine is always here.
        let absent = machines
            .get(controlled.owner)
            .is_ok_and(|heard| now - heard.last > SILENCE || now - heard.first < SETTLED);
        if absent && !was_absent {
            commands.entity(player).try_insert(Absent);
        } else if !absent && was_absent {
            commands.entity(player).try_remove::<Absent>();
        }
    }
}

fn spawn_player(
    new: On<Add<Connected>>,
    machines: Query<&RemoteId, With<ClientOf>>,
    mut newcomers: Newcomers,
) {
    if !machines.contains(new.entity) {
        return;
    }
    newcomers.spawn("Player").insert((
        ControlledBy {
            owner: new.entity,
            lifetime: default(),
        },
        Absent,
    ));
}

/// For `run_system_cached`, on the host.
pub fn add_bot(mut newcomers: Newcomers) {
    let mut spawned = newcomers.spawn("Bot");
    let seed = spawned.id().index_u32();
    spawned.insert(bots::mind(seed.into()));
}

/// Keeps a match others can join at [`Tuning::bots`] players while anyone is there, by adding
/// or removing one bot at a time. People count from the moment they join, and until they're
/// gone, so that a bad connection doesn't swap bots in and out.
fn fill_with_bots(
    mut newcomers: Newcomers,
    bots: Query<(Entity, &Score), With<Bot>>,
    people: Query<(), (With<Player>, Without<Bot>)>,
    practice: Query<(), With<Practice>>,
    tuning: Res<Tuning>,
) {
    let wanted = tuning.bots.round().clamp(0.0, MOST_PLAYERS as f32) as usize;
    if wanted == 0 || !practice.is_empty() {
        return;
    }
    let people = people.iter().len();
    let wanted = if people == 0 {
        0
    } else {
        wanted.saturating_sub(people)
    };
    let present = bots.iter().len();
    if present < wanted {
        add_bot(newcomers);
    } else if present > wanted {
        // Whoever is furthest behind, so that the match changes as little as possible.
        let leaving = (bots.iter())
            .min_by_key(|(bot, score)| (score.lives, score.kills, std::cmp::Reverse(*bot)))
            .map(|(bot, _)| bot);
        if let Some(bot) = leaving {
            info!("A bot leaves, to keep the match at {} players", tuning.bots);
            newcomers.commands.entity(bot).despawn();
        }
    }
}

/// All of them.
pub fn remove_bots(mut commands: Commands, bots: Query<Entity, With<Bot>>) {
    for bot in &bots {
        commands.entity(bot).despawn();
    }
}

#[derive(SystemParam)]
pub struct Newcomers<'w, 's> {
    players: Query<'w, 's, (&'static Number, &'static Position, &'static Score)>,
    phase: Single<'w, 's, &'static Phase>,
    map: Res<'w, Map>,
    commands: Commands<'w, 's>,
}

impl Newcomers<'_, '_> {
    fn spawn(&mut self, kind: &str) -> EntityCommands<'_> {
        let players = &self.players;
        let number = (0..MOST_PLAYERS)
            .find(|number| !players.iter().any(|(taken, ..)| taken.0 == *number))
            .unwrap_or_default();
        let place =
            rules::safest_place(&self.map, players.iter().map(|(_, position, _)| position.0))
                .unwrap_or(self.map.start(0));
        let lives = match **self.phase {
            Phase::Playing { .. } => {
                rules::lives_for_latecomer(players.iter().map(|(.., score)| *score))
            }
            _ => 0,
        };
        let name = format!("{kind} {}", number + 1);
        info!("{name} joined");
        let mut spawned = self.commands.spawn((
            Name::new(name),
            Number(number),
            player::body(place),
            ActionState::<PlayerInput>::default(),
            shared_player(),
        ));
        // Not together with the body, which has a score of its own.
        spawned.insert(Score { lives, kills: 0 });
        spawned
    }
}

/// Makes a player exist on every machine.
fn shared_player() -> impl Bundle {
    (
        Replicate::to_clients(NetworkTarget::All),
        PredictionTarget::to_clients(NetworkTarget::All),
        // What players look like is up to each machine.
        DisableReplicateHierarchy,
        (
            Known::<Position>::default(),
            Known::<Rotation>::default(),
            Known::<LinearVelocity>::default(),
            Known::<AngularVelocity>::default(),
        ),
    )
}

fn share_tuning(tuning: Res<Tuning>, mut shared: Single<&mut SharedTuning>) {
    if tuning.is_changed() {
        shared.set_if_neq(SharedTuning(tuning.clone()));
    }
}

fn share_map(map: Res<Map>, mut shared: Single<&mut SharedMap>) {
    if map.is_changed() {
        shared.set_if_neq(SharedMap(map.clone()));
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

    pub fn listen(server: &mut EntityWorldMut, port: u16) {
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
        format!("Others can join at {address}{port}")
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
