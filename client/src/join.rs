//! Playing in someone else's match.

use std::net::{Ipv4Addr, SocketAddr};

use avian3d::prelude::Position;
use bevy::prelude::*;
#[cfg(any(target_family = "wasm", test))]
use lightyear::prelude::client::WebTransportClientIo;
use lightyear::{
    connection::client::DisconnectedReason,
    netcode::ConnectToken,
    prediction::plugin::PredictionSystems,
    prelude::{
        client::{
            Connect, Connected, Disconnect, Disconnected, InputDelayConfig, InputTimelineConfig,
            NetcodeClient,
        },
        *,
    },
};
use orbifrag_core::{
    combat::Hurt,
    map::Map,
    net::{
        Chat, ConnectionStatus, Farewell, News, PROTOCOL, SharedMap, SharedTuning, Ticket, Trouble,
    },
    player::{self, Player},
    simulation::{CurrentTick, STEPS, TickRate},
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
    /// With a ticket from a website. Without one, some servers never answer.
    ticket: bool,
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
        (
            use_shared_tuning,
            use_shared_map,
            hear_news,
            hear_chat,
            hear_farewell,
        )
            .run_if(joined),
    )
    .add_systems(
        PostUpdate,
        jump_when_far
            .before(RollbackSystems::VisualCorrection)
            .run_if(joined),
    )
    .add_observer(adopt_tick_rate)
    .add_observer(notice_connection)
    .add_observer(notice_disconnection);
}

/// Whoever turns out to be somewhere else glides there on screen. That hides small mistakes, but
/// after moving to another map everyone would fly across it for two seconds.
fn jump_when_far(gliding: Query<(Entity, &VisualCorrection<Position>)>, mut commands: Commands) {
    /// In m. More than anyone is off by on a bad connection.
    const FAR: f32 = 10.0;

    for (player, correction) in &gliding {
        if correction.error.length() > FAR {
            commands
                .entity(player)
                .remove::<VisualCorrection<Position>>();
        }
    }
}

/// Undoes what [`start`] changed.
pub fn forget(world: &mut World) {
    world.remove_resource::<Joined>();
    world.remove_resource::<PredictionManager>();
    world.insert_resource(InputTimelineConfig::default());
}

pub fn start(world: &mut World, host: SocketAddr, way: &Way, ticket: Option<&Ticket>) -> Result {
    world.insert_resource(Joined {
        host,
        ticket: ticket.is_some(),
    });
    world.insert_resource(PredictionManager::default());
    predict(world, TickRate::default());
    let trouble = *world.resource::<Trouble>();
    let authentication = match ticket {
        // Made by the server, with keys for this connection alone.
        Some(ticket) => Authentication::Token(ConnectToken::try_from_bytes(&ticket.token)?),
        // Made here, with the key everyone knows.
        None => Authentication::Manual {
            server_addr: host,
            // Only has to differ from everyone else's. The standard library's randomness is
            // the same every time in browsers, so it can't come from there.
            client_id: getrandom::u64()?,
            private_key: default(),
            protocol_id: PROTOCOL,
        },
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
            NetcodeClient::new(authentication, config)?,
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

/// The host's tick rate also decides about how we predict.
fn adopt_tick_rate(new: On<Insert<TickRate>>, rates: Query<&TickRate>, mut commands: Commands) {
    if let Ok(rate) = rates.get(new.entity) {
        let rate = rate.checked();
        commands.queue(move |world: &mut World| {
            if world.contains_resource::<Joined>() {
                predict(world, rate);
            }
        });
    }
}

fn predict(world: &mut World, rate: TickRate) {
    /// In seconds. Whatever the host says about longer ago is ignored, and then others are
    /// shown metres away from where they are. So this has to be longer than the slowest
    /// connection that should still work, there and back, and twice that just after joining,
    /// as our clock starts out too far ahead.
    const FURTHEST_REPLAY: f64 = 0.75;

    let mut predictions = world.resource_mut::<PredictionManager>();
    predictions.rollback_policy.max_rollback_ticks = (FURTHEST_REPLAY * rate.per_second()) as u16;
    // How many ticks before they're needed our inputs should reach the host. Clocks may be
    // one tick off before lightyear corrects them, so with the usual 1, some came too late
    // even on a good network. And some wait for the next step before they leave.
    let ticks_per_step = rate.per_second() as f32 / STEPS as f32;
    let jitter_margin = 1.0 + ticks_per_step;
    // Right after joining, our clock is too far ahead and slows down for a few seconds. If
    // it's off by more than this many ticks, it jumps instead, and then the host already has
    // other inputs for the ticks that come again. lightyear's 10 are meant for 64 a second.
    let max_error_margin = 10.0 * ticks_per_step;
    world.insert_resource(
        InputTimelineConfig::default()
            .with_input_delay(InputDelayConfig::no_input_delay())
            .with_sync_config(SyncConfig {
                jitter_margin,
                max_error_margin,
                ..default()
            }),
    );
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
    } else if target.ticket {
        format!("Can't join {host}.\nIs someone hosting there,\nwith the same version of the game?")
    } else {
        // A server that wants tickets can't say so: it ignores whoever has none.
        format!(
            "Can't join {host}.\nIs someone hosting there,\nwith the same version of the game?\n\
             If the server has a website, join\nby the website's name instead."
        )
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

/// What the host passes on, as if it was said here.
fn hear_chat(mut receivers: Query<&mut MessageReceiver<Chat>>, mut chat: MessageWriter<Chat>) {
    for mut receiver in &mut receivers {
        chat.write_batch(receiver.receive());
    }
}

/// The host removed us. Leaves, and says why, as for a lost connection.
fn hear_farewell(
    mut receivers: Query<(Entity, &mut MessageReceiver<Farewell>), With<NetcodeClient>>,
    mut status: ResMut<ConnectionStatus>,
    mut commands: Commands,
) {
    for (connection, mut receiver) in &mut receivers {
        if let Some(Farewell { reason }) = receiver.receive().last() {
            warn!("{reason}");
            status.0 = reason;
            commands.trigger(Disconnect { entity: connection });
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
