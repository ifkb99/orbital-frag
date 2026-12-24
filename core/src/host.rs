//! Hosting a match: letting others join, and deciding what really happens.

use avian3d::prelude::{AngularVelocity, LinearVelocity, Position, Rotation};
use bevy::{ecs::system::SystemParam, prelude::*};
use lightyear::{
    connection::{client_of::ClientOf, host::HostClient},
    netcode::Key,
    prelude::{
        client::Connected,
        input::native::ActionState,
        server::{NetcodeServer, ServerPlugins, Start},
        *,
    },
    transport::plugin::PacketReceived,
};

use crate::{
    bots::{
        self, Bot,
        fighter::{Habit, Skill},
    },
    combat::{Hurt, Referee},
    controls::PlayerInput,
    items::Items,
    map::Map,
    maps::Atlas,
    net::{
        Chat, ChatChannel, Farewell, Introduction, Known, News, NewsChannel, PROTOCOL, Say,
        SharedMap, SharedTuning, Trouble, skip_what_stayed_the_same,
    },
    player::{self, Number, Player},
    rules::{self, Absent, Phase, Practice, Score},
    simulation::{CurrentTick, TickRate},
    tuning::Tuning,
    vote::{self, Ballot, Offered},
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
    /// For the tickets that `tokens.rs` hands out. All zeros lets anyone in.
    pub key: Key,
    /// The name of the map that comes first, if it isn't the first one (`maps.rs`).
    pub map: Option<String>,
}

#[cfg(not(target_family = "wasm"))]
impl Plugin for DedicatedServer {
    fn build(&self, app: &mut App) {
        let host = Host {
            port: Some(self.port),
            guests: MOST_PLAYERS,
            trouble: self.trouble,
            key: self.key,
        };
        let first = self.map.clone();
        app.insert_resource(Dedicated)
            .add_plugins((
                crate::windowless::plugin,
                crate::pace::plugin,
                plugin,
                crate::game,
            ))
            .add_systems(Startup, move |world: &mut World| {
                // Only now, as the map files have been read.
                if let Some(first) = &first {
                    world.resource_scope(|world, mut atlas: Mut<Atlas>| {
                        match atlas.position(first) {
                            Some(first) => atlas.switch(first, &mut world.resource_mut::<Map>()),
                            // Its file may be gone in the meantime. Any map is better than none.
                            None => warn!("There's no map called {first}"),
                        }
                    });
                }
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
    /// What players' tickets have to be made with. All zeros, the default, lets anyone make
    /// their own, and anyone on the way read and change the messages.
    pub key: Key,
}

/// Being able to host. Nothing happens until [`open`]. Has to be added before
/// [`crate::game`].
pub fn plugin(app: &mut App) {
    app.add_plugins(ServerPlugins {
        tick_duration: TickRate::default().tick_length(),
    })
    .add_plugins(bots::plugin)
    .add_message::<vote::Asked>()
    .add_systems(
        Update,
        (
            share_tuning,
            share_map,
            share_news,
            notice_absence,
            fill_with_bots.run_if(resource_exists::<Dedicated>),
            hear_introductions,
            name_players,
            (pass_on_chat, vote::hear_asking, say_so).chain(),
            vote::hear_votes,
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
                // for many servers that share a key. Ours is this server's alone (`tokens.rs`).
                server_addr_check: false,
                max_clients: host.guests,
                private_key: host.key,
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
        (Ballot::default(), Offered::default()),
        Items::default(),
        Replicate::to_clients(NetworkTarget::All),
    ));
    if host.port.is_none() {
        shared.insert((Practice, Phase::Endless));
    }
    server
}

/// Tells everyone why they have to leave. Their games do when they hear it, so this machine has
/// to go on until nobody [`is_connected`].
pub fn say_goodbye(world: &mut World, reason: &str) {
    let farewell = Farewell {
        reason: reason.into(),
    };
    let sent = world.run_system_cached_with(
        |In(farewell): In<Farewell>,
         server: Single<&Endpoint, With<NetcodeServer>>,
         mut sender: ServerMultiMessageSender| {
            sender.send::<_, ChatChannel>(&farewell, *server, &NetworkTarget::All)
        },
        farewell,
    );
    match sent {
        Ok(Ok(())) => {}
        Ok(Err(error)) => warn!("Can't say goodbye: {error}"),
        Err(error) => warn!("Can't say goodbye: {error}"),
    }
}

/// Whether anyone else's machine is in the match.
pub fn is_connected(machines: Query<(), (With<ClientOf>, With<Connected>)>) -> bool {
    !machines.is_empty()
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

/// For `run_system_cached`, on the host. Of the level that `bot_level` says.
pub fn add_bot(
    mut newcomers: Newcomers,
    habits: Query<&Habit, With<Bot>>,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
) {
    let taken = habits.iter().copied().collect();
    spawn_bot(&mut newcomers, taken, &tuning, *tick);
}

/// With a habit that none of the others has, while there are any, picked by chance.
fn spawn_bot(newcomers: &mut Newcomers, taken: Vec<Habit>, tuning: &Tuning, tick: CurrentTick) {
    let free: Vec<Habit> = (Habit::ALL.into_iter())
        .filter(|it| !taken.contains(it))
        .collect();
    let choices = if free.is_empty() {
        Habit::ALL.to_vec()
    } else {
        free
    };
    let chance = (u64::from(tick.0).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as usize;
    let habit = choices[chance % choices.len()];
    let mut spawned = newcomers.spawn_as(habit.name());
    let seed = spawned.id().index_u32();
    let skill = Skill::level(tuning.bot_level);
    spawned.insert(bots::mind_of(seed.into(), skill, habit));
}

/// The longest name, in characters.
pub const LONGEST_NAME: usize = 20;

/// What someone asked to be called, kept on their connection until they have a player.
#[derive(Component)]
struct Introduced(String);

/// On a connection whose player has been named. Once per connection, so that nobody can
/// fill the log or the kill feed by renaming themselves all the time.
#[derive(Component)]
struct Named;

fn hear_introductions(
    mut machines: Query<(Entity, &mut MessageReceiver<Introduction>, Has<Named>)>,
    mut commands: Commands,
) {
    for (machine, mut receiver, named) in &mut machines {
        // Only the newest counts, and only before it was used.
        if let Some(introduction) = receiver.receive().last()
            && !named
        {
            commands
                .entity(machine)
                .insert(Introduced(introduction.name));
        }
    }
}

fn name_players(
    machines: Query<(Entity, &Introduced)>,
    mut players: Query<(Entity, &ControlledBy, &mut Name), With<Player>>,
    mut commands: Commands,
) {
    for (machine, wanted) in &machines {
        let Some(player) = (players.iter())
            .find(|(_, controlled, _)| controlled.owner == machine)
            .map(|(player, ..)| player)
        else {
            // Not there yet.
            continue;
        };
        commands
            .entity(machine)
            .remove::<Introduced>()
            .insert(Named);
        let Some(wanted) = clean_name(&wanted.0) else {
            continue;
        };
        let taken: Vec<String> = (players.iter())
            .filter(|(other, ..)| *other != player)
            .map(|(.., name)| name.as_str().to_owned())
            .collect();
        let name = unique_name(&wanted, &taken);
        let (.., mut old) = players.get_mut(player).expect("found above");
        if old.as_str() != name {
            info!("{} is now called {name}", old.as_str());
            *old = Name::new(name);
        }
    }
}

/// The most characters in a line of chat.
pub const LONGEST_LINE: usize = 120;

/// A line of chat from the game itself, for the host to send.
#[derive(Message, Debug, Clone, PartialEq)]
pub struct Tell {
    /// The connection it's for. Everyone, if there's none.
    to: Option<Entity>,
    text: String,
}

impl Tell {
    pub fn all(text: impl Into<String>) -> Self {
        Self {
            to: None,
            text: text.into(),
        }
    }

    pub fn one(machine: Entity, text: impl Into<String>) -> Self {
        Self {
            to: Some(machine),
            text: text.into(),
        }
    }
}

fn say_so(
    mut lines: MessageReader<Tell>,
    machines: Query<(Option<&RemoteId>, Has<HostClient>)>,
    server: Single<&Endpoint, With<NetcodeServer>>,
    mut sender: ServerMultiMessageSender,
    mut shown: MessageWriter<Chat>,
) {
    for Tell { to, text } in lines.read() {
        let chat = Chat {
            from: None,
            text: text.clone(),
        };
        let to = match to {
            None => {
                shown.write(chat.clone());
                NetworkTarget::All
            }
            Some(machine) => match machines.get(*machine) {
                Ok((_, true)) => {
                    shown.write(chat);
                    continue;
                }
                Ok((Some(remote), _)) => NetworkTarget::Single(remote.0),
                // Gone in the meantime.
                _ => continue,
            },
        };
        if let Err(error) = sender.send::<_, ChatChannel>(&chat, *server, &to) {
            error!("Can't say \"{text}\": {error}");
        }
    }
}

/// How much someone may say: this many lines at once, and then one every so many seconds.
const LINES_AT_ONCE: f32 = 4.0;
const SECONDS_A_LINE: f32 = 2.0;

/// On a connection that has said something: how many lines it may say right now, and whether
/// it was told to slow down since its last line that went through.
#[derive(Component, Clone, Copy)]
struct Allowance {
    lines: f32,
    since: f32,
    warned: bool,
}

/// Passes on what people say, under the name that this host knows them by, and does what they
/// ask for with a `/`. Every line is written to the host's log.
fn pass_on_chat(
    mut machines: Query<(Entity, &mut MessageReceiver<Say>, Option<&mut Allowance>)>,
    players: Query<(Entity, &ControlledBy, &Name), With<Player>>,
    server: Single<&Endpoint, With<NetcodeServer>>,
    mut sender: ServerMultiMessageSender,
    mut shown: MessageWriter<Chat>,
    mut asked: MessageWriter<vote::Asked>,
    mut tell: MessageWriter<Tell>,
    time: Res<Time<Real>>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs();
    for (machine, mut receiver, stored) in &mut machines {
        let said: Vec<Say> = receiver.receive().collect();
        if said.is_empty() {
            continue;
        }
        let Some((player, name)) = (players.iter())
            .find(|(_, controlled, _)| controlled.owner == machine)
            .map(|(player, _, name)| (player, name.to_string()))
        else {
            continue;
        };
        let mut allowance = stored.as_deref().copied().unwrap_or(Allowance {
            lines: LINES_AT_ONCE,
            since: now,
            warned: false,
        });
        allowance.lines =
            (allowance.lines + (now - allowance.since) / SECONDS_A_LINE).min(LINES_AT_ONCE);
        allowance.since = now;
        for Say { text } in said {
            // Over the allowance, a line costs nothing more than receiving it, however many
            // a changed game sends.
            if allowance.lines < 1.0 {
                if !allowance.warned {
                    allowance.warned = true;
                    info!("{name} is saying too much");
                    let warning = "Too fast. Wait a moment before you say more.";
                    tell.write(Tell::one(machine, warning));
                }
                continue;
            }
            let Some(text) = clean_line(&text) else {
                continue;
            };
            allowance.lines -= 1.0;
            allowance.warned = false;
            info!("{name}: {text}");
            // Nobody else sees commands.
            if let Some(command) = text.strip_prefix('/') {
                match command.trim().to_ascii_lowercase().as_str() {
                    "rtv" => {
                        asked.write(vote::Asked { player, machine });
                    }
                    _ => {
                        let answer = format!("There's no {text}. /help says what there is.");
                        tell.write(Tell::one(machine, answer));
                    }
                }
                continue;
            }
            let chat = Chat {
                from: Some(name.clone()),
                text,
            };
            if let Err(error) = sender.send::<_, ChatChannel>(&chat, *server, &NetworkTarget::All) {
                error!("Can't pass on what {name} said: {error}");
            }
            shown.write(chat);
        }
        match stored {
            Some(mut stored) => *stored = allowance,
            None => {
                commands.entity(machine).try_insert(allowance);
            }
        }
    }
}

/// A line of chat from a stranger, made safe to show: on one line, with only the characters
/// that the game's font has, and not too long. None if nothing is left.
pub fn clean_line(raw: &str) -> Option<String> {
    let mut line = String::new();
    for c in raw.chars().take(LONGEST_LINE * 4) {
        let c = if c.is_whitespace() || c.is_control() {
            ' '
        } else {
            c
        };
        if !(c.is_ascii_graphic() || c == ' ') || (c == ' ' && line.ends_with(' ')) {
            continue;
        }
        line.push(c);
    }
    let line: String = line.trim().chars().take(LONGEST_LINE).collect();
    let line = line.trim_end().to_owned();
    (!line.is_empty()).then_some(line)
}

/// A name from a stranger, made safe to show everywhere: in the game, in logs and later on
/// web pages. Plain letters and digits, spaces, and a little punctuation, on one line and
/// not too long. Everything else goes: symbols, characters that hide or turn text around,
/// marks piled on top of letters, and letters of other alphabets. The game's font has
/// nothing else, so two such names would look the same, and letters that look like ours
/// could pass for someone else.
pub fn clean_name(raw: &str) -> Option<String> {
    /// Enough for any honest name, so that a huge one is no work.
    const LONGEST_RAW: usize = 200;
    const PUNCTUATION: &str = "-_.'!?#&+*()[]";
    let kept: String = (raw.chars().take(LONGEST_RAW))
        .filter_map(|c| {
            if c.is_ascii_alphanumeric() || PUNCTUATION.contains(c) {
                Some(c)
            } else if c.is_whitespace() || c.is_control() {
                Some(' ')
            } else {
                None
            }
        })
        .collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    let name: String = words.join(" ").chars().take(LONGEST_NAME).collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}

/// `wanted`, or with a number after it if someone else has that name already. Names that
/// only differ in capitals count as the same.
pub fn unique_name(wanted: &str, taken: &[String]) -> String {
    let is_taken = |name: &str| {
        taken
            .iter()
            .any(|it| it.to_lowercase() == name.to_lowercase())
    };
    if !is_taken(wanted) {
        return wanted.to_owned();
    }
    (2..)
        .map(|number| format!("{wanted} {number}"))
        .find(|name| !is_taken(name))
        .expect("there are fewer players than numbers")
}

/// On a server without a window, whose bots come and go by themselves. Everywhere else,
/// whoever plays adds them in the menu.
#[derive(Resource)]
pub struct Dedicated;

/// How [`Tuning::bots`] is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotMode {
    /// Bots until there are that many players. They make room for each person who joins.
    Seeding,
    /// That many bots, as long as there's room for them.
    Active,
}

impl BotMode {
    pub fn of(tuning: &Tuning) -> Self {
        if tuning.bot_mode.round() >= 1.0 {
            Self::Active
        } else {
            Self::Seeding
        }
    }
}

/// Whether a server adds and removes its bots by itself. Otherwise, they're up to whoever adds
/// them.
pub fn bots_come_and_go(tuning: &Tuning) -> bool {
    tuning.bots.round() >= 1.0
}

/// How many bots there should be with this many people, on a map with this many places. None
/// without people.
pub fn bots_wanted(people: usize, places: usize, tuning: &Tuning) -> usize {
    let bots = tuning.bots.round().clamp(0.0, MOST_PLAYERS as f32) as usize;
    match BotMode::of(tuning) {
        _ if people == 0 => 0,
        BotMode::Seeding => bots.min(places).saturating_sub(people),
        BotMode::Active => bots.min(places.saturating_sub(people)),
    }
}

/// Keeps the number of bots at [`bots_wanted`], by adding or removing one at a time. People
/// count from the moment they join, and until they're gone, so that a bad connection
/// doesn't swap bots in and out.
fn fill_with_bots(
    mut newcomers: Newcomers,
    bots: Query<(Entity, &Score, &Habit), With<Bot>>,
    people: Query<(), (With<Player>, Without<Bot>)>,
    atlas: Res<Atlas>,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
) {
    if !bots_come_and_go(&tuning) {
        return;
    }
    let wanted = bots_wanted(people.iter().len(), atlas.playing().places(), &tuning);
    let present = bots.iter().len();
    if present < wanted {
        let taken = bots.iter().map(|(.., habit)| *habit).collect();
        spawn_bot(&mut newcomers, taken, &tuning, *tick);
    } else if present > wanted {
        // Whoever is out or else furthest behind, so that the match changes as little as possible.
        let leaving = (bots.iter())
            .max_by_key(|(bot, score, _)| (score.lives == 0, rules::rank(score), *bot))
            .map(|(bot, ..)| bot);
        if let Some(bot) = leaving {
            info!("A bot leaves, to make room");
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
    players: Query<
        'w,
        's,
        (
            &'static Number,
            &'static Position,
            &'static Score,
            &'static Name,
        ),
    >,
    phase: Single<'w, 's, &'static Phase>,
    map: Res<'w, Map>,
    tuning: Res<'w, Tuning>,
    commands: Commands<'w, 's>,
}

impl Newcomers<'_, '_> {
    /// Called "Player 3", for example, if it's the third.
    fn spawn(&mut self, kind: &str) -> EntityCommands<'_> {
        self.spawn_named(|number| format!("{kind} {}", number + 1))
    }

    /// Called that, or "that 2" if someone else is.
    fn spawn_as(&mut self, name: &str) -> EntityCommands<'_> {
        self.spawn_named(|_| name.to_owned())
    }

    fn spawn_named(&mut self, name: impl FnOnce(usize) -> String) -> EntityCommands<'_> {
        let players = &self.players;
        let number = (0..MOST_PLAYERS)
            .find(|number| !players.iter().any(|(taken, ..)| taken.0 == *number))
            .unwrap_or_default();
        let place = rules::safest_place(
            &self.map,
            players.iter().map(|(_, position, ..)| position.0),
        )
        .unwrap_or(self.map.start(0));
        let lives = match **self.phase {
            Phase::Playing { .. } => {
                rules::lives_for_latecomer(players.iter().map(|(_, _, score, _)| *score))
            }
            _ => 0,
        };
        let taken: Vec<String> = players
            .iter()
            .map(|(.., name)| name.as_str().to_owned())
            .collect();
        let score = Score::with_lives(lives, &self.tuning);
        let name = unique_name(&name(number), &taken);
        info!("{name} joined");
        let mut spawned = self.commands.spawn((
            Name::new(name),
            Number(number),
            player::body(place),
            ActionState::<PlayerInput>::default(),
            shared_player(),
        ));
        // Not together with the body, which has a score of its own.
        spawned.insert(score);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_is_cleaned_up() {
        let clean = |raw: &str| clean_line(raw);
        assert_eq!(
            clean("gg, nice shot: 3/4 \"close\" ;)").as_deref(),
            Some("gg, nice shot: 3/4 \"close\" ;)")
        );
        // One line, without anything that hides or turns text around.
        assert_eq!(
            clean("  one\ntwo\t\tthree\u{202e}four\u{200b}  ").as_deref(),
            Some("one two threefour")
        );
        // Only what the font has.
        assert_eq!(clean("héllo wörld 🚀").as_deref(), Some("hllo wrld"));
        assert_eq!(clean(" \n\u{202e} 🚀 "), None);
        let long = "a".repeat(1000);
        assert_eq!(clean(&long).map(|it| it.len()), Some(LONGEST_LINE));
    }

    #[test]
    fn names_are_cleaned_up() {
        let clean = |raw: &str| clean_name(raw).unwrap_or_default();
        assert_eq!(clean("  Ana  "), "Ana");
        assert_eq!(clean("Ana\n\tthe rocket"), "Ana the rocket");
        // Hidden characters, and ones that turn text around.
        assert_eq!(clean("\u{202e}An\u{200b}a\u{2066}"), "Ana");
        assert_eq!(clean_name(" \u{feff}\u{200d} "), None);
        // Marks piled on letters, symbols, and what would mean something on a web page.
        assert_eq!(clean("A\u{301}\u{300}\u{336}na™ ★"), "Ana");
        assert_eq!(clean("<b>Ana</b> & \"co\""), "bAnab & co");
        // Letters the game's font can't draw, which would look like nothing or like ours.
        assert_eq!(clean("Zoë 東京 [x]"), "Zo [x]");
        assert_eq!(clean("\u{410}na"), "na");
        assert_eq!(clean_name("\u{3164}\u{115f}\u{1160}\u{ffa0}"), None);
        assert_eq!(clean(&"x".repeat(40)).chars().count(), LONGEST_NAME);
        assert_eq!(clean_name(&" ".repeat(1_000_000)), None);
    }

    #[test]
    fn seeding_bots_make_room_and_active_ones_stay() {
        let tuning = |bots, bot_mode| Tuning {
            bots,
            bot_mode,
            ..default()
        };
        let seeding = tuning(4.0, 0.0);
        let wanted = |tuning: &Tuning| {
            (0..=8)
                .map(|people| bots_wanted(people, MOST_PLAYERS, tuning))
                .collect::<Vec<_>>()
        };
        assert_eq!(wanted(&seeding), [0, 3, 2, 1, 0, 0, 0, 0, 0]);
        // Until the server is full: 8 players.
        assert_eq!(wanted(&tuning(4.0, 1.0)), [0, 4, 4, 4, 4, 3, 2, 1, 0]);
        assert_eq!(wanted(&tuning(0.0, 1.0)), [0; 9]);
        // A duel stays one.
        let in_duel = |tuning: &Tuning| [0, 1, 2, 3].map(|it| bots_wanted(it, 2, tuning));
        assert_eq!(in_duel(&seeding), [0, 1, 0, 0]);
        assert_eq!(in_duel(&tuning(4.0, 1.0)), [0, 1, 0, 0]);
    }

    #[test]
    fn the_same_name_twice_gets_a_number() {
        let taken = |names: &[&str]| names.iter().map(|it| it.to_string()).collect::<Vec<_>>();
        assert_eq!(unique_name("Ana", &taken(&["Bot 2"])), "Ana");
        assert_eq!(unique_name("Ana", &taken(&["Ana"])), "Ana 2");
        assert_eq!(unique_name("ana", &taken(&["Ana", "Ana 2"])), "ana 3");
        assert_eq!(unique_name("Player 2", &taken(&["Player 2"])), "Player 2 2");
    }
}
