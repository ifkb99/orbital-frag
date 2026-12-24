//! What machines tell each other, with lightyear.
//!
//! Every machine runs the whole simulation for every player, from inputs the host passes
//! around. The host's result is the real one. When a player who joined learns that their
//! own result was wrong, lightyear rewinds them to the last tick the host confirmed and
//! replays from there with the right inputs.
//!
//! That only works if everything the simulation remembers about a player is registered in
//! [`protocol`]. Playing alone is the same as hosting, without opening a port.

use std::{net::SocketAddr, time::Duration};

use bevy::{
    ecs::{change_detection::Tick, component::Mutable, entity::MapEntities},
    prelude::*,
};
use bevy_replicon::server::ServerSystems;
use lightyear::{
    avian3d::plugin::LightyearAvianPlugin,
    core::{tick::TickDuration, timeline::SetTickDuration},
    input::{
        config::InputConfig,
        server::{InputValidationAppExt, authorize_controlled_targets},
    },
    prelude::{
        input::native::{ActionState, InputPlugin, NativeStateSequence},
        *,
    },
    transport::plugin::TransportSystems,
};
use serde::{Deserialize, Serialize};

use crate::{
    combat::{Armor, Dead, Health, Hurt},
    controls::PlayerInput,
    grapple::{Grapple, grapples_differ},
    hammer::Hammer,
    items::Items,
    map::Map,
    pak::Pak,
    player::{Player, SpawnPoint},
    rounded,
    rules::{Phase, Score},
    simulation::{CurrentTick, Simulation, TickRate},
    tuning::Tuning,
    vote::Ballot,
    weapons::{Exploded, Gun, InFlight, Shot},
};

pub const DEFAULT_PORT: u16 = 5888;

/// Machines with different numbers here can't connect to each other. Change it whenever
/// anything in [`protocol`] changes.
pub const PROTOCOL: u64 = 0x0b17_a1f2_a600_001a;

/// A way into a server that has a secret key, handed out by `tokens.rs` over HTTPS for each
/// join: where to go, and a connect token with keys for this one connection. Without one, the
/// key is all zeros, and anyone on the way could read and change what's sent.
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    pub address: SocketAddr,
    /// The connect token, as lightyear writes it.
    pub token: Vec<u8>,
}

impl Ticket {
    /// The address on one line, the token in hexadecimal on the next.
    pub fn to_text(&self) -> String {
        let token: String = self
            .token
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        format!("{}\n{token}\n", self.address)
    }

    /// The opposite of [`Self::to_text`]. None if it isn't one.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let address = lines.next()?.trim().parse().ok()?;
        let hex = lines.next()?.trim();
        if hex.len() % 2 != 0 || !hex.is_ascii() {
            return None;
        }
        let token = (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok())
            .collect::<Option<Vec<u8>>>()?;
        Some(Self { address, token })
    }
}

/// Never shows the token, which holds the keys.
impl std::fmt::Debug for Ticket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ticket {{ address: {}, .. }}", self.address)
    }
}

/// A pretend bad connection, for testing.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct Trouble {
    /// Added to the time a message takes there and back, in milliseconds.
    pub ping_ms: u64,
    /// The part of all messages that get lost, from 0 to 1.
    pub loss: f32,
}

impl Trouble {
    /// Each side only delays what it receives, so each adds half the ping.
    pub fn conditioner(self) -> Option<RecvLinkConditioner> {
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

/// How the connection is doing, for the player to read. Empty if there's nothing to say.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct ConnectionStatus(pub String);

/// Has to be added after lightyear's own plugins, and before the simulation.
pub fn plugin(app: &mut App) {
    let physics = LightyearAvianPlugin {
        // Including what the physics remembers about who touches what. Without that, replays
        // while running came out up to 3 cm off, which caused more replays.
        rollback_resources: true,
        ..default()
    };
    app.add_plugins((protocol, physics, rounded::plugin))
        .init_resource::<ConnectionStatus>()
        .add_observer(adopt_tick_rate)
        // Messages go out together, once per step. The server looks for new ones more often
        // than that, and used to pass each on in a packet of its own.
        .configure_sets(
            RunFixedMainLoop,
            ServerSystems::IncrementTick.run_if(step_began),
        )
        .configure_sets(PostUpdate, TransportSystems::Send.run_if(step_began))
        .add_systems(
            FixedUpdate,
            (follow_tick, apply_inputs).chain().before(Simulation),
        );
}

// ---- What machines tell each other ----

/// The host's settings, on an entity of their own so that new players get them too.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedTuning(pub Tuning);

/// Like [`SharedTuning`].
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedMap(pub Map);

/// What happened, from the host to everyone else, for showing it on screen.
///
/// Shots and explosions are mostly shown before this arrives, because everyone simulates
/// them. But if the message with someone's shot gets lost, the host's next word is that
/// they have already fired, and then nobody else simulates them firing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum News {
    Hurt(Hurt),
    Shot(Shot),
    Exploded(Exploded),
}

pub struct NewsChannel;

/// What someone who joins wants to be called. The server decides what they're really called.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Introduction {
    pub name: String,
}

pub struct IntroductionChannel;

/// A line that someone typed, from their machine to the host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Say {
    pub text: String,
}

pub struct SayChannel;

/// A line of chat, with the name that the host knows the sender by, never one taken from
/// what they sent. From the host to everyone, and a message on every machine for showing it.
/// Without a sender, it's from the game.
#[derive(Message, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    pub from: Option<String>,
    pub text: String,
}

pub struct ChatChannel;

/// Which of [`MAPS`](crate::vote::MAPS) someone wants next, from their machine to the host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vote {
    pub map: u8,
}

pub struct VoteChannel;

/// From the host to someone it removes from the match, with why. Their game leaves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Farewell {
    pub reason: String,
}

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
    // Each machine only for its own player. Lightyear lets anyone send inputs for anyone,
    // unless told otherwise, so a changed game could steer someone else.
    app.add_input_validator(authorize_controlled_targets::<NativeStateSequence<PlayerInput>>);

    // Facts that the simulation never changes, or that only the host decides.
    app.component::<Name>().replicate();
    app.component::<Player>().replicate();
    app.component::<SpawnPoint>().replicate();
    app.component::<SharedTuning>().replicate();
    app.component::<TickRate>().replicate();
    app.component::<SharedMap>().replicate();
    app.component::<Health>().replicate();
    app.component::<Armor>().replicate();
    app.component::<Items>().replicate();
    app.component::<Phase>().replicate();
    app.component::<Ballot>().replicate();
    app.component::<Score>().replicate();

    // What has to be rewound. LightyearAvianPlugin adds position, rotation and velocity.
    app.component::<Gun>().replicate().predict();
    app.component::<Pak>().replicate().predict();
    app.component::<Hammer>().replicate().predict();
    app.component::<Grapple>()
        .replicate()
        .predict()
        .with_rollback_condition(grapples_differ);
    app.component::<Dead>().replicate().predict();
    app.component::<InFlight>()
        .replicate()
        .predict()
        .with_rollback_condition(shots_differ);

    app.add_channel::<NewsChannel>(ChannelSettings {
        mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
        ..default()
    })
    .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<News>()
        .add_map_entities()
        .add_direction(NetworkDirection::ServerToClient);

    app.add_channel::<IntroductionChannel>(ChannelSettings {
        mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
        ..default()
    })
    .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<Introduction>()
        .add_direction(NetworkDirection::ClientToServer);

    app.add_channel::<SayChannel>(ChannelSettings {
        mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
        ..default()
    })
    .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<Say>()
        .add_direction(NetworkDirection::ClientToServer);
    app.add_channel::<VoteChannel>(ChannelSettings {
        mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
        ..default()
    })
    .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<Vote>()
        .add_direction(NetworkDirection::ClientToServer);
    app.add_channel::<ChatChannel>(ChannelSettings {
        mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
        ..default()
    })
    .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<Chat>()
        .add_direction(NetworkDirection::ServerToClient);
    // On the same channel, so it comes after what was said before.
    app.register_message::<Farewell>()
        .add_direction(NetworkDirection::ServerToClient);
    app.add_message::<Chat>();
}

/// Players' places are allowed to differ a little, so where they shoot from is too. The
/// rest comes from their inputs, which are exact.
pub fn shots_differ(confirmed: &InFlight, predicted: &InFlight) -> bool {
    confirmed.0.len() != predicted.0.len()
        || confirmed.0.iter().zip(&predicted.0).any(|(a, b)| {
            a.fired_at != b.fired_at
                || a.weapon != b.weapon
                || a.flying != b.flying
                || a.start.distance(b.start) > 0.02
                || a.aim != b.aim
        })
}

/// Whether another [step](TickRate::step) began since the last time. Each use keeps its
/// own count.
pub fn step_began(
    timeline: Res<LocalTimeline>,
    tick: Res<CurrentTick>,
    mut last: Local<Option<u32>>,
) -> bool {
    let step = tick.1.step(timeline.tick().0);
    last.replace(step) != Some(step)
}

/// On the host when the match opens, and on every other machine as soon as it hears.
fn adopt_tick_rate(new: On<Insert<TickRate>>, rates: Query<&TickRate>, mut commands: Commands) {
    if let Ok(rate) = rates.get(new.entity) {
        let rate = rate.checked();
        info!("{} ticks a second", rate.per_second());
        commands.queue(move |world: &mut World| use_tick_rate(world, rate));
    }
}

/// Seconds of inputs in every message, in case others got lost.
pub const REPEATED: f32 = 0.08;

pub fn use_tick_rate(world: &mut World, rate: TickRate) {
    let mut tick = world.resource_mut::<CurrentTick>();
    tick.1 = rate;
    let repeated = tick.count(REPEATED) as u16;
    world
        .resource_mut::<InputConfig<PlayerInput>>()
        .packet_redundancy = repeated;
    world.insert_resource(TickDuration(rate.tick_length()));
    world.trigger(SetTickDuration(rate.tick_length()));
}

/// The last value of a part of something that really was different, and when that was.
#[derive(Component)]
pub struct Known<C>(Option<(C, Tick)>);

impl<C> Default for Known<C> {
    fn default() -> Self {
        Self(None)
    }
}

/// Everything that counts as changed gets sent, even if it was only overwritten with the
/// same value. Our own systems and the physics do that on every tick. Others take silence
/// as "still the same", so whoever was wrong finds out anyway.
pub fn skip_what_stayed_the_same<C: Component<Mutability = Mutable> + Clone + PartialEq>(
    mut all: Query<(&mut C, &mut Known<C>), Changed<C>>,
) {
    for (mut now, mut known) in &mut all {
        match &known.0 {
            Some((value, since)) if *value == *now => now.set_last_changed(*since),
            _ => known.0 = Some((now.clone(), now.last_changed())),
        }
    }
}

fn follow_tick(timeline: Res<LocalTimeline>, mut tick: ResMut<CurrentTick>) {
    tick.0 = timeline.tick().0;
}

/// In a replay, lightyear puts the inputs of that old tick in [`ActionState`] first.
fn apply_inputs(mut players: Query<(&ActionState<PlayerInput>, &mut PlayerInput)>) {
    for (state, mut input) in &mut players {
        input.set_if_neq(state.0.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::{SharedMap, Ticket};
    use crate::map::{BUILT_IN, Map};

    /// The map reaches each player in one message, in pieces of about 1100 bytes, and the
    /// patched lightyear in vendor/ turns away a message of more than 128 pieces. Our map stays
    /// far below that, so that maps people make can be much bigger and still arrive.
    #[test]
    fn the_map_arrives_in_a_few_pieces() {
        let map = SharedMap(Map::read(BUILT_IN).unwrap());
        let bytes = postcard::experimental::serialized_size(&map).unwrap();
        let pieces = bytes.div_ceil(1100);
        assert!(
            pieces <= 128 / 8,
            "the map is {bytes} bytes, in {pieces} pieces"
        );
    }

    #[test]
    fn a_ticket_survives_being_written_down() {
        let ticket = Ticket {
            address: "203.0.113.7:5888".parse().unwrap(),
            token: (0..=255).cycle().take(2048).collect(),
        };
        assert_eq!(Ticket::from_text(&ticket.to_text()), Some(ticket.clone()));
        assert!(!format!("{ticket:?}").contains("ff"));
        for nonsense in [
            "",
            "5888",
            "203.0.113.7:5888",
            "203.0.113.7:5888\nabc",
            "x\n00",
        ] {
            assert_eq!(Ticket::from_text(nonsense), None, "{nonsense:?}");
        }
        assert!(Ticket::from_text("203.0.113.7:5888\n\u{e9}").is_none());
    }

    /// What a changed game can send as its messages: whatever the bytes, decoding them the
    /// way lightyear does doesn't panic, and nothing reserves more room than the bytes need.
    /// Real messages, changed at random, and noise.
    #[test]
    fn nonsense_messages_decode_harmlessly() {
        use bevy::prelude::{Entity, default};
        use lightyear::{
            input::input_message::InputMessage, prelude::input::native::NativeStateSequence,
        };
        use serde::Serialize;

        use super::{Introduction, Say};
        use crate::controls::{PlayerInput, scrambled};

        type Inputs = InputMessage<NativeStateSequence<PlayerInput>>;
        // The same shape as an input message, to make real ones with.
        #[derive(Serialize)]
        enum Target {
            Entity(Entity),
            #[expect(unused)]
            PreSpawned(u64),
        }
        #[derive(Serialize)]
        enum State {
            #[expect(unused)]
            Absent,
            SameAsPrecedent,
            Input(PlayerInput),
        }
        #[derive(Serialize)]
        struct Shape {
            interpolation_delay: Option<()>,
            end_tick: u32,
            inputs: Vec<(Target, Vec<State>)>,
            rebroadcast: bool,
        }
        let inputs = Shape {
            interpolation_delay: None,
            end_tick: 1234,
            inputs: vec![(
                Target::Entity(Entity::from_raw_u32(7).unwrap()),
                vec![
                    State::Input(PlayerInput::default()),
                    State::SameAsPrecedent,
                    State::Input(PlayerInput {
                        jump: true,
                        ..default()
                    }),
                    State::SameAsPrecedent,
                    State::SameAsPrecedent,
                ],
            )],
            rebroadcast: false,
        };
        fn pack(value: &impl Serialize) -> Vec<u8> {
            let mut buffer = [0; 256];
            postcard::to_slice(value, &mut buffer).unwrap().to_vec()
        }
        let real = [
            pack(&inputs),
            pack(&Say {
                text: "gg wp".into(),
            }),
            pack(&Introduction { name: "Ana".into() }),
        ];
        let message = postcard::from_bytes::<Inputs>(&real[0]).unwrap();
        assert_eq!(message.end_tick.0, 1234);

        let mut state = 0x6a09_e667_f3bc_c908;
        let mut random = |below: usize| (scrambled(&mut state) % below.max(1) as u64) as usize;
        let mut decoded = [0; 3];
        for _ in 0..300_000 {
            let mut bytes = real[random(3)].clone();
            match random(5) {
                0 => {
                    for _ in 0..=random(3) {
                        let at = random(bytes.len());
                        bytes[at] ^= 1 << random(8);
                    }
                }
                1 => {
                    let at = random(bytes.len());
                    bytes[at] = random(256) as u8;
                }
                2 => bytes.truncate(random(bytes.len())),
                3 => {
                    let at = random(bytes.len() + 1);
                    bytes.insert(at, random(256) as u8);
                }
                _ => bytes = (0..random(200)).map(|_| random(256) as u8).collect(),
            }
            decoded[0] += usize::from(postcard::from_bytes::<Say>(&bytes).is_ok());
            decoded[1] += usize::from(postcard::from_bytes::<Introduction>(&bytes).is_ok());
            decoded[2] += usize::from(postcard::from_bytes::<Inputs>(&bytes).is_ok());
        }
        // Many made sense, so the decoding was really tried.
        assert!(decoded.iter().all(|&it| it > 1000), "{decoded:?}");
    }
}
