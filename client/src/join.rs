//! Playing in someone else's match.

use std::{
    hash::{BuildHasher, Hasher, RandomState},
    net::{Ipv4Addr, SocketAddr},
};

use bevy::prelude::*;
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
    net::{ConnectionStatus, News, PROTOCOL, SharedTuning, Trouble},
    player::{self, Player},
    simulation::CurrentTick,
    tuning::Tuning,
    weapons::{Announced, Exploded, Shot},
};

/// Has to be added after lightyear's own plugins, and before [`orbifrag_core::game`].
#[derive(Resource, Debug, Clone, Copy)]
pub struct Join {
    pub host: SocketAddr,
    pub trouble: Trouble,
}

impl Plugin for Join {
    fn build(&self, app: &mut App) {
        app.insert_resource(*self)
            .insert_resource(PredictionManager::default())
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
            .add_systems(PreUpdate, add_physics.after(ReplicationSystems::Receive))
            .add_systems(Update, (use_shared_tuning, hear_news))
            .add_observer(notice_connection)
            .add_observer(notice_disconnection);
    }
}

fn join(mut commands: Commands, target: Res<Join>, mut status: ResMut<ConnectionStatus>) -> Result {
    let host = target.host;
    let login = Authentication::Manual {
        server_addr: host,
        // Only has to differ from everyone else's.
        client_id: RandomState::new().build_hasher().finish(),
        private_key: default(),
        protocol_id: PROTOCOL,
    };
    let config = lightyear::prelude::client::NetcodeConfig {
        client_timeout_secs: 5,
        token_expire_secs: -1,
        ..default()
    };
    let client = commands
        .spawn((
            Name::new("Connection"),
            Client,
            ReplicationReceiver,
            Link::default().with_conditioner(target.trouble.conditioner()),
            LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
            PeerAddr(host),
            NetcodeClient::new(login, config)?,
        ))
        .id();
    // Browsers don't have UDP. Until they get another way to connect, they play alone.
    #[cfg(not(target_family = "wasm"))]
    commands.entity(client).insert(UdpIo::default());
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
    target: Res<Join>,
    mut status: ResMut<ConnectionStatus>,
) {
    let Ok(lost) = connections.get(lost.entity) else {
        return;
    };
    let host = target.host;
    // Every connection starts out like this, before it's first made.
    if matches!(lost.reason, DisconnectedReason::Unknown) {
        return;
    }
    status.0 = if status.0.is_empty() {
        format!("Lost the connection to {host}.\nStart the game again to rejoin.")
    } else if lost.reason == DisconnectedReason::TransportError("ConnectionDenied".into()) {
        format!("The match at {host} is full.\nStart the game again to try once more.")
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
