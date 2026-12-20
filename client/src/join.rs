//! Playing in someone else's match.

use std::net::{Ipv4Addr, SocketAddr};

use bevy::prelude::*;
#[cfg(any(target_family = "wasm", test))]
use lightyear::prelude::client::WebTransportClientIo;
use lightyear::{
    connection::client::DisconnectedReason,
    prediction::plugin::PredictionSystems,
    prelude::{
        client::{
            Connect, Connected, Disconnected, InputDelayConfig, InputTimelineConfig, NetcodeClient,
        },
        *,
    },
};
use orbifrag_core::{
    combat::Hurt,
    map::Map,
    net::{ConnectionStatus, News, PROTOCOL, SharedMap, SharedTuning, Trouble},
    player::{self, Player},
    simulation::CurrentTick,
    tuning::Tuning,
    weapons::{Announced, Exploded, Shot},
};

/// How messages travel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Way {
    #[cfg(not(target_family = "wasm"))]
    Udp,
    /// The only way for browsers. See the core's `browsers.rs`.
    #[cfg(any(target_family = "wasm", test))]
    WebTransport {
        /// Of the server's certificate, in hexadecimal.
        fingerprint: String,
    },
}

/// Present while taking part in someone else's match, or trying to.
#[derive(Resource, Debug, Clone)]
struct Joined {
    host: SocketAddr,
}

/// Being able to join. Nothing happens until [`start`]. Has to be added after lightyear's
/// own plugins, and before [`orbifrag_core::game`].
pub fn plugin(app: &mut App) {
    let joined = resource_exists::<Joined>;
    // Before replaying a tick, lightyear 0.31 puts everyone where the host said they were
    // after that tick, so that they move twice. It happens when an input arrives later than
    // the host's result. Measured with a host who also plays: errors of 16 cm, down to 1 cm
    // without this step. Replays start from what the host said anyway, which is enough.
    app.configure_sets(
        FixedPreUpdate,
        PredictionSystems::SnapToConfirmed.run_if(|| false),
    )
    .add_systems(
        PreUpdate,
        add_physics
            .after(ReplicationSystems::Receive)
            .run_if(joined),
    )
    .add_systems(
        Update,
        (use_shared_tuning, use_shared_map, hear_news).run_if(joined),
    )
    .add_observer(notice_connection)
    .add_observer(notice_disconnection);
}

/// Undoes what [`start`] changed.
pub fn forget(world: &mut World) {
    world.remove_resource::<Joined>();
    world.remove_resource::<PredictionManager>();
    world.insert_resource(InputTimelineConfig::default());
}

pub fn start(world: &mut World, host: SocketAddr, way: &Way) -> Result {
    world.insert_resource(Joined { host });
    world.insert_resource(PredictionManager::default());
    world.insert_resource(
        InputTimelineConfig::default()
            .with_input_delay(InputDelayConfig::no_input_delay())
            // How many ticks before they're needed our inputs should reach the host.
            // Clocks may be one tick off before lightyear corrects them, so with the
            // usual 1, some came too late even on a good network.
            .with_sync_config(SyncConfig {
                jitter_margin: 2.0,
                ..default()
            }),
    );
    let trouble = *world.resource::<Trouble>();
    let login = Authentication::Manual {
        server_addr: host,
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
    let client = world
        .spawn((
            Name::new("Connection"),
            Client,
            ReplicationReceiver,
            Link::default().with_conditioner(trouble.conditioner()),
            LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
            PeerAddr(host),
            NetcodeClient::new(login, config)?,
        ))
        .id();
    let mut connection = world.entity_mut(client);
    match way {
        #[cfg(not(target_family = "wasm"))]
        Way::Udp => connection.insert(UdpIo::default()),
        #[cfg(any(target_family = "wasm", test))]
        Way::WebTransport { fingerprint } => connection.insert(WebTransportClientIo {
            certificate_digest: fingerprint.clone(),
            target: None,
        }),
    };
    world.trigger(Connect { entity: client });
    let status = format!("Joining {host}...");
    info!("{status}");
    world.resource_mut::<ConnectionStatus>().0 = status;
    Ok(())
}

fn notice_connection(
    made: On<Add<Connected>>,
    own: Query<(), With<NetcodeClient>>,
    mut status: ResMut<ConnectionStatus>,
) {
    // A host gets to see everyone else's connections too.
    if own.contains(made.entity) {
        info!("Joined the match");
        status.0.clear();
    }
}

fn notice_disconnection(
    lost: On<Add<Disconnected>>,
    connections: Query<&Disconnected, With<NetcodeClient>>,
    target: Option<Res<Joined>>,
    mut status: ResMut<ConnectionStatus>,
) {
    let (Ok(lost), Some(target)) = (connections.get(lost.entity), target) else {
        return;
    };
    let host = target.host;
    // Every connection starts out like this, before it's first made.
    let on_purpose = matches!(lost.reason, DisconnectedReason::UserRequested(_));
    if on_purpose || matches!(lost.reason, DisconnectedReason::Unknown) {
        return;
    }
    status.0 = if status.0.is_empty() {
        format!("Lost the connection to {host}.")
    } else if lost.reason == DisconnectedReason::TransportError("ConnectionDenied".into()) {
        format!("The match at {host} is full.")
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

fn use_shared_map(shared: Query<&SharedMap, Changed<SharedMap>>, mut map: ResMut<Map>) {
    for SharedMap(shared) in &shared {
        match shared.problems() {
            problems if problems.is_empty() => {
                map.set_if_neq(shared.clone());
            }
            problems => error!("Can't use the host's map: {}", problems.join("\n")),
        }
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
                if announced.is_new_shot(&news, tick.0) {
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
