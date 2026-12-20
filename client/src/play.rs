//! Playing at this machine: alone, as the host, or in someone else's match. One can follow
//! the other without starting the game again.

use std::{net::SocketAddr, time::Duration};

use bevy::prelude::*;
use lightyear::prelude::{
    client::{ClientPlugins, Connect, Disconnect, NetcodeClient, input::InputSystems},
    input::native::{ActionState, InputMarker},
    server::{NetcodeServer, Stop},
    *,
};
use orbifrag_core::{
    combat::{Hits, Referee},
    controls::{Controls, PlayerInput},
    host::{self, Host, MOST_PLAYERS},
    map::Map,
    net::{ConnectionStatus, SharedTuning, Trouble},
    player::{LocalPlayer, Player},
    simulation::TICK_RATE,
    tuning::Tuning,
    weapons::Announced,
};

use crate::{
    dummies,
    join::{self, Way},
};

#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// Not playing.
    Menu,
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

/// How to leave one [`Mode`] for another.
#[derive(Resource, Default)]
pub struct Switch {
    to: Option<Mode>,
    /// Updates since the others were told that we're leaving.
    waited: u32,
}

impl Switch {
    pub fn to(&mut self, mode: Mode) {
        self.to = Some(mode);
    }

    #[cfg(test)]
    pub fn is_waiting(&self) -> bool {
        self.to.is_some()
    }
}

/// This machine's own settings and map, while the ones of someone else's match are in use.
#[derive(Resource)]
struct Own(Tuning, Map);

/// Being able to play in every [`Mode`], starting with this one.
pub struct Play {
    pub mode: Mode,
    pub trouble: Trouble,
}

impl Plugin for Play {
    fn build(&self, app: &mut App) {
        // The order matters to lightyear: hosting, playing, then what's said between them.
        app.add_plugins((
            host::plugin,
            ClientPlugins {
                tick_duration: Duration::from_secs_f64(1.0 / TICK_RATE),
            },
            join::plugin,
            orbifrag_core::game,
            dummies::plugin,
        ))
        .insert_resource(Mode::Menu)
        .insert_resource(Switch {
            to: Some(self.mode.clone()),
            waited: 0,
        })
        .insert_resource(self.trouble)
        .init_resource::<Controls>()
        .add_systems(
            FixedPreUpdate,
            send_controls.in_set(InputSystems::WriteClientInputs),
        )
        // Not every frame: without a new tick, there's nothing new to say.
        .configure_sets(
            PostUpdate,
            InputSystems::PrepareInputMessage.run_if(has_ticked),
        )
        // Before messages go out in PostUpdate. A host's goodbye gets lost if it has to
        // wait for the next frame.
        .add_systems(Update, (smooth_between_ticks, switch))
        .add_observer(notice_own_player);
    }
}

/// Everything that only exists during a match.
type OfTheMatch = Or<(
    With<Player>,
    With<SharedTuning>,
    With<NetcodeServer>,
    With<Client>,
    With<LinkOf>,
)>;

fn switch(world: &mut World) {
    /// Updates it takes at most to say goodbye to everyone.
    const PATIENCE: u32 = 10;

    let Some(next) = world.resource::<Switch>().to.clone() else {
        return;
    };
    let waited = world.resource::<Switch>().waited;
    if waited == 0 {
        let servers: Vec<_> = world
            .query_filtered::<Entity, With<NetcodeServer>>()
            .iter(world)
            .collect();
        for entity in servers {
            world.trigger(Stop { entity });
        }
        let connections: Vec<_> = world
            .query_filtered::<Entity, With<NetcodeClient>>()
            .iter(world)
            .collect();
        for entity in connections {
            world.trigger(Disconnect { entity });
        }
    }
    let connected = world
        .query_filtered::<(), Or<(With<Player>, With<Client>, With<NetcodeServer>)>>()
        .iter(world)
        .next()
        .is_some();
    if connected && waited < PATIENCE {
        world.resource_mut::<Switch>().waited += 1;
        return;
    }
    world.insert_resource(Switch::default());
    leave(world);
    if let Err(error) = enter(world, &next) {
        error!("Can't start {next:?}: {error}");
        world.resource_mut::<ConnectionStatus>().0 = error.to_string();
        return;
    }
    world.insert_resource(next);
}

fn leave(world: &mut World) {
    let left: Vec<_> = world
        .query_filtered::<Entity, OfTheMatch>()
        .iter(world)
        .collect();
    for entity in left {
        // Some take others with them.
        if let Ok(entity) = world.get_entity_mut(entity) {
            entity.despawn();
        }
    }
    join::forget(world);
    world.remove_resource::<Referee>();
    world.insert_resource(Hits::default());
    world.insert_resource(Announced::default());
    world.insert_resource(ConnectionStatus::default());
    world.insert_resource(Controls::default());
    world.insert_resource(Mode::Menu);
    if let Some(Own(tuning, map)) = world.remove_resource() {
        world.insert_resource(tuning);
        world.insert_resource(map);
    }
}

fn enter(world: &mut World, mode: &Mode) -> Result {
    let port = match mode {
        Mode::Menu => return Ok(()),
        Mode::Solo => None,
        #[cfg(not(target_family = "wasm"))]
        Mode::Host { port } => Some(*port),
        Mode::Join { host, way } => {
            let tuning = world.resource::<Tuning>().clone();
            let map = world.resource::<Map>().clone();
            world.insert_resource(Own(tuning, map));
            return join::start(world, *host, way);
        }
    };
    let trouble = *world.resource::<Trouble>();
    let server = host::open(
        world,
        Host {
            port,
            guests: MOST_PLAYERS - 1,
            trouble,
        },
    );
    // The host plays too, without going through the network.
    let own = world
        .spawn((Name::new("Own player"), Client, LinkOf { endpoint: server }))
        .id();
    world.trigger(Connect { entity: own });
    if *mode == Mode::Solo {
        world.run_system_cached(dummies::spawn)?;
    }
    Ok(())
}

/// Whether there was a tick since the last frame.
fn has_ticked(timeline: Res<LocalTimeline>, mut last: Local<Option<u32>>) -> bool {
    let tick = timeline.tick().0;
    last.replace(tick) != Some(tick)
}

fn send_controls(
    controls: Res<Controls>,
    mut player: Query<&mut ActionState<PlayerInput>, With<InputMarker<PlayerInput>>>,
) {
    for mut state in &mut player {
        state.0 = controls.rounded();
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
