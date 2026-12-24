//! Joins several copies of the game over real UDP connections on this machine, and checks
//! that they all see the same match. These run in real time.

use std::{
    collections::{HashMap, HashSet},
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::Path,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicU16, Ordering},
    },
    thread::{available_parallelism, sleep},
    time::{Duration, Instant},
};

use avian3d::prelude::*;
use bevy::{app::Plugins, prelude::*};
use lightyear::{
    link::{Link, LinkSystems},
    prediction::diagnostics::PredictionMetrics,
    prelude::input::native::InputMarker,
    transport::plugin::TransportSystems,
};
use orbifrag_core::{
    admin,
    bots::{AHEAD, Bot, planner::Planner},
    browsers::Browsers,
    combat::{Dead, FULL_HEALTH, Health, Hit, Hits, Hurt},
    controls::{Controls, PlayerInput},
    grapple::Grapple,
    host::{self, DedicatedServer, MOST_PLAYERS, own_address},
    items::{Item, Items},
    map::{Built, FOR_TESTS, Map, Place},
    maps,
    net::{
        Chat, ConnectionStatus, Introduction, IntroductionChannel, Say, SayChannel, Trouble,
        shots_differ,
    },
    pak::Pak,
    player::{self, LocalPlayer, Player, SpawnPoint},
    recording::{NOTICE, Recorder},
    rules::{Phase, Score},
    shapes::Kind,
    simulation::{CurrentTick, STEPS, Simulation},
    tokens::Tokens,
    tuning::Tuning,
    vote::{Ballot, WantsVote},
    weapons::{Exploded, Gun, InFlight, Shot, Volley, Weapon},
    windowless,
};

use crate::{
    join::Way,
    play::{Mode, Play, Switch},
    settings::LocalSettings,
    sound::{self, Played},
    synth::Sound,
};

/// Where everyone was on every tick. A replay replaces what it corrects.
#[derive(Resource, Default)]
struct Trace(HashMap<u32, HashMap<String, Vec3>>);

/// The same, but as it was first shown, before any replay.
#[derive(Resource, Default)]
struct FirstGuess(HashMap<u32, HashMap<String, Vec3>>);

/// What would have been shown on screen.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
struct Shown {
    /// Who, when and with what.
    fired: Vec<(String, u32, Weapon)>,
    shots: usize,
    /// Who fired it, when, and where it went off.
    explosions: Vec<(String, u32, Vec3)>,
    hurt: Vec<(String, String, bool)>,
    /// Where the pellets of the last shot ended up.
    pellets: Vec<Vec3>,
}

/// Every line of chat this machine would show.
#[derive(Resource, Default)]
struct Heard(Vec<Chat>);

fn listen(mut chat: MessageReader<Chat>, mut heard: ResMut<Heard>) {
    heard.0.extend(chat.read().cloned());
}

/// What everyone did on every tick, as this machine simulated it.
#[derive(Resource, Default)]
struct Inputs(HashMap<u32, HashMap<String, PlayerInput>>);

/// Has to happen during a tick. Between ticks, positions are only smoothed for show.
#[derive(Resource, Default)]
struct Moves(Vec<(Entity, Vec3, Vec3)>);

fn make_moves(mut moves: ResMut<Moves>, mut players: Query<(&mut Position, &mut LinearVelocity)>) {
    for (player, at, speed) in moves.0.drain(..) {
        let (mut position, mut velocity) = players.get_mut(player).unwrap();
        (position.0, velocity.0) = (at, speed);
    }
}

fn record(
    players: Query<(&Name, &Position, &PlayerInput), With<Player>>,
    tick: Res<CurrentTick>,
    mut trace: ResMut<Trace>,
    mut first: ResMut<FirstGuess>,
    mut inputs: ResMut<Inputs>,
) {
    let places = players.iter().map(|(name, at, _)| (name.to_string(), at.0));
    let places: HashMap<_, _> = places.collect();
    first.0.entry(tick.0).or_insert_with(|| places.clone());
    trace.0.insert(tick.0, places);
    let did = (players.iter()).map(|(name, _, input)| (name.to_string(), input.clone()));
    inputs.0.insert(tick.0, did.collect());
}

fn watch(
    mut shots: MessageReader<Shot>,
    mut explosions: MessageReader<Exploded>,
    mut hurt: MessageReader<Hurt>,
    names: Query<&Name>,
    mut shown: ResMut<Shown>,
) {
    let name = |who| names.get(who).map_or("?".into(), Name::to_string);
    for shot in shots.read() {
        shown.shots += 1;
        shown
            .fired
            .push((name(shot.shooter), shot.fired_at, shot.weapon));
        shown.pellets = shot.ends.clone();
    }
    for it in explosions.read() {
        shown
            .explosions
            .push((name(it.shooter), it.fired_at, it.at));
    }
    for hurt in hurt.read() {
        let attacker = hurt.attacker.map_or("nobody".into(), name);
        shown.hurt.push((attacker, name(hurt.victim), hurt.killed));
    }
}

/// Bytes and packets that arrived.
#[derive(Resource, Default, Clone, Copy)]
struct Traffic {
    bytes: usize,
    packets: usize,
}

fn count_traffic(mut links: Query<&mut Link>, mut traffic: ResMut<Traffic>) {
    for mut link in &mut links {
        let packets: Vec<_> = link.recv.drain().collect();
        for packet in packets {
            traffic.bytes += packet.len();
            traffic.packets += 1;
            link.recv.push_raw(packet);
        }
    }
}

/// Someone who plays, without a window.
fn player(mode: Mode, trouble: Trouble) -> App {
    machine((windowless::plugin, Play { mode, trouble }))
}

fn join(host: SocketAddr) -> Mode {
    Mode::Join {
        host,
        way: Way::Udp,
        ticket: None,
        from: None,
    }
}

/// The same server as `orbifrag-server`, letting in anyone.
fn server(port: u16, browsers: Option<Browsers>, trouble: Trouble) -> App {
    machine(DedicatedServer {
        port,
        browsers,
        trouble,
        key: default(),
        map: None,
    })
}

fn test_map() -> Map {
    Map::read(FOR_TESTS).unwrap()
}

fn endless() -> Tuning {
    Tuning {
        lives: 0.0,
        // Tests add their own.
        bots: 0.0,
        ..default()
    }
}

/// These tests run in real time, so they only work while the computer keeps up. At most half
/// as many as it has cores run at once, each until its thread ends.
fn wait_for_a_turn() {
    static RUNNING: Mutex<usize> = Mutex::new(0);
    static ENDED: Condvar = Condvar::new();
    struct Turn;
    impl Drop for Turn {
        fn drop(&mut self) {
            *RUNNING.lock().unwrap() -= 1;
            ENDED.notify_one();
        }
    }
    thread_local!(static TURN: Turn = {
        let most = available_parallelism().map_or(1, |cores| (cores.get() / 2).max(1));
        let running = RUNNING.lock().unwrap();
        *ENDED.wait_while(running, |running| *running >= most).unwrap() += 1;
        Turn
    });
    TURN.with(|_| ());
}

/// One that nobody uses, and neither the one after it. Never the same twice, because many
/// tests run at once. And below those that the system gives to whoever joins.
fn free_port() -> u16 {
    wait_for_a_turn();
    static TAKEN: AtomicU16 = AtomicU16::new(0);
    // Someone may run the tests twice at the same time.
    let first = 12_000 + (std::process::id() % 100) as u16 * 200;
    loop {
        let port = first + TAKEN.fetch_add(2, Ordering::Relaxed);
        let is_free = |port| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok();
        if is_free(port) && is_free(port + 1) {
            return port;
        }
    }
}

fn machine<M>(game: impl Plugins<M>) -> App {
    let mut app = App::new();
    app.add_plugins(game)
        // Most of these are about what happens during a fight, so no match gets in between.
        .insert_resource(endless())
        .insert_resource(test_map())
        .init_resource::<Trace>()
        .init_resource::<FirstGuess>()
        .init_resource::<Inputs>()
        .init_resource::<Shown>()
        .init_resource::<Moves>()
        .init_resource::<Traffic>()
        .init_resource::<Heard>()
        .add_systems(Last, listen)
        .add_systems(FixedUpdate, make_moves.before(Simulation))
        .add_systems(FixedLast, record)
        .add_systems(
            PreUpdate,
            count_traffic
                .after(LinkSystems::Receive)
                .before(TransportSystems::Receive),
        )
        .add_systems(Update, watch);
    app.finish();
    app.cleanup();
    app
}

struct Match {
    /// The host is first.
    machines: Vec<App>,
}

impl Match {
    fn new(dedicated: bool, guests: usize, trouble: Trouble) -> Self {
        Self::at(64, dedicated, guests, trouble)
    }

    fn at(tick_rate: u32, dedicated: bool, guests: usize, trouble: Trouble) -> Self {
        let port = free_port();
        let address = (Ipv4Addr::LOCALHOST, port).into();
        let host = if dedicated {
            server(port, None, trouble)
        } else {
            player(Mode::Host { port }, trouble)
        };
        let mut machines = vec![host];
        let mut tuning = machines[0].world_mut().resource_mut::<Tuning>();
        tuning.tick_rate = tick_rate as f32;
        machines[0].update();
        machines.extend((0..guests).map(|_| player(join(address), trouble)));
        let mut game = Self { machines };
        let players = guests + usize::from(!dedicated);
        game.run_until("everyone to join", |game| {
            (0..game.machines.len()).all(|i| {
                let own = usize::from(i > 0 || !dedicated);
                game.count::<With<Player>>(i) == players
                    && game.count::<With<LocalPlayer>>(i) == own
            })
        });
        // Let the clocks settle.
        game.run(1.0);
        game
    }

    fn count<F: bevy::ecs::query::QueryFilter>(&mut self, machine: usize) -> usize {
        let world = self.machines[machine].world_mut();
        world.query_filtered::<(), F>().iter(world).count()
    }

    fn step(&mut self) {
        for machine in &mut self.machines {
            machine.update();
        }
        sleep(Duration::from_millis(2));
    }

    fn run(&mut self, seconds: f32) {
        let start = Instant::now();
        while start.elapsed().as_secs_f32() < seconds {
            self.step();
        }
    }

    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(start.elapsed().as_secs() < 8, "gave up waiting for {what}");
            self.step();
        }
    }

    fn control(&mut self, machine: usize, change: impl FnOnce(&mut Controls)) {
        change(
            &mut self.machines[machine]
                .world_mut()
                .resource_mut::<Controls>(),
        );
    }

    /// The player with this name, as this machine sees them.
    fn find(&mut self, machine: usize, name: &str) -> Entity {
        let world = self.machines[machine].world_mut();
        let mut players = world.query_filtered::<(Entity, &Name), With<Player>>();
        let found = players.iter(world).find(|(_, it)| it.as_str() == name);
        found.unwrap_or_else(|| panic!("no {name}")).0
    }

    fn get<C: Component + Clone>(&mut self, machine: usize, name: &str) -> Option<C> {
        let player = self.find(machine, name);
        self.machines[machine].world().get::<C>(player).cloned()
    }

    fn shown(&self, machine: usize) -> &Shown {
        self.machines[machine].world().resource()
    }

    /// Puts a player somewhere, as only the host can.
    fn place(&mut self, name: &str, at: Vec3, velocity: Vec3) {
        let player = self.find(0, name);
        let world = self.machines[0].world_mut();
        world.resource_mut::<Moves>().0.push((player, at, velocity));
    }

    /// Where a player really is on a machine. Between ticks, `Position` is smoothed.
    fn whereabouts(&self, machine: usize, name: &str) -> Vec3 {
        let trace = &self.machines[machine].world().resource::<Trace>().0;
        trace[&self.tick(machine)][name]
    }

    fn aim(&mut self, machine: usize, from: Vec3, to: Vec3) {
        let aim = to - from;
        let look = Transform::default().looking_to(aim, aim.any_orthonormal_vector());
        self.control(machine, |controls| controls.look = look.rotation);
    }

    /// How far off everyone who joined was, for every player on every tick, sorted. First
    /// about themselves, then about the others. Half a second of ticks is left out, as
    /// corrections could still be on their way.
    fn mistakes(&mut self, since: u32) -> (Vec<f32>, Vec<f32>) {
        let settled = self.tick(0) - self.ticks(0) / 2;
        let (mut own, mut others) = (Vec::new(), Vec::new());
        for machine in 1..self.machines.len() {
            let me = self.own_name(machine);
            let truth = &self.machines[0].world().resource::<Trace>().0;
            let theirs = &self.machines[machine].world().resource::<Trace>().0;
            for tick in since..settled {
                let (Some(truth), Some(theirs)) = (truth.get(&tick), theirs.get(&tick)) else {
                    continue;
                };
                for (name, place) in truth {
                    let off = theirs[name].distance(*place);
                    if *name == me { &mut own } else { &mut others }.push(off);
                }
            }
        }
        own.sort_by(f32::total_cmp);
        others.sort_by(f32::total_cmp);
        (own, others)
    }

    /// Ticks for which the host didn't have the input of someone who joined, and made do
    /// with their last one.
    fn late_inputs(&mut self, since: u32) -> Vec<(String, u32)> {
        let names: Vec<_> = (0..self.machines.len())
            .map(|i| (i > 0).then(|| self.own_name(i)))
            .collect();
        let inputs = |i: usize| &self.machines[i].world().resource::<Inputs>().0;
        let mut late = Vec::new();
        for (machine, name) in names.into_iter().enumerate() {
            let Some(name) = name else {
                continue;
            };
            for tick in since..self.tick(0) {
                let (Some(host), Some(own)) = (inputs(0).get(&tick), inputs(machine).get(&tick))
                else {
                    continue;
                };
                if host.get(&name) != own.get(&name) {
                    late.push((name.clone(), tick));
                }
            }
        }
        late
    }

    fn tick(&self, machine: usize) -> u32 {
        self.machines[machine].world().resource::<CurrentTick>().0
    }

    /// In a second.
    fn ticks(&self, machine: usize) -> u32 {
        let tick = self.machines[machine].world().resource::<CurrentTick>();
        tick.count(1.0)
    }

    /// Of whoever plays at that machine.
    fn own_name(&mut self, machine: usize) -> String {
        let world = self.machines[machine].world_mut();
        let mut me = world.query_filtered::<&Name, With<LocalPlayer>>();
        me.single(world).unwrap().to_string()
    }

    /// Whether they really let go of the trigger, reloaded or switched weapons just before
    /// that tick.
    fn just_changed_their_mind(&self, who: &str, tick: u32) -> bool {
        let inputs = &self.machines[0].world().resource::<Inputs>().0;
        let did = |tick: u32| {
            let input = inputs.get(&tick)?.get(who)?;
            Some((input.fire, input.reload, input.weapon))
        };
        let recent = self.ticks(0) / 4;
        (tick.saturating_sub(recent)..tick).any(|before| did(before) != did(tick))
    }

    fn replays(&self, machine: usize) -> (u32, u32) {
        let metrics = self.machines[machine]
            .world()
            .get_resource::<PredictionMetrics>();
        metrics.map_or((0, 0), |it| (it.rollbacks, it.rollback_ticks))
    }
}

const BAD_WIFI: Trouble = Trouble {
    ping_ms: 60,
    loss: 0.03,
};

/// Three players run, turn, jump, and switch their boots.
fn move_about(dedicated: bool, trouble: Trouble) {
    move_about_in(Match::new(dedicated, 2, trouble), dedicated, trouble);
}

fn move_about_in(mut game: Match, dedicated: bool, trouble: Trouble) {
    let since = game.tick(0);
    // Nobody plays at a dedicated server.
    let players = usize::from(dedicated)..game.machines.len();
    for step in 0..12_u32 {
        for machine in players.clone() {
            let n = step + machine as u32;
            game.control(machine, |controls| {
                controls.movement = [Vec2::Y, Vec2::ONE, Vec2::NEG_X, Vec2::ZERO][n as usize % 4];
                controls.jump = n.is_multiple_of(3);
                controls.boots = !n.is_multiple_of(5);
                controls.pak = n % 4 == 1;
                controls.grapple = n % 4 == 2;
                controls.look *= Quat::from_rotation_y(0.4);
            });
        }
        game.run(0.3);
    }
    for machine in players {
        game.control(machine, |controls| {
            controls.movement = Vec2::ZERO;
            controls.jump = false;
            controls.pak = false;
            controls.grapple = false;
            controls.boots = true;
        });
    }
    game.run(2.0);
    let (own, others) = game.mistakes(since);
    let at = |sorted: &[f32], part: f32| sorted[((sorted.len() - 1) as f32 * part) as usize];
    println!(
        "{trouble:?}, dedicated {dedicated}: m off about yourself {:.3} at worst; about others \
         {:.3} typically, {:.3} in the worst 1%, {:.3} at worst. {} ticks, replays and replayed \
         ticks {:?}",
        at(&own, 1.0),
        at(&others, 0.5),
        at(&others, 0.99),
        at(&others, 1.0),
        own.len(),
        game.replays(1)
    );
    println!("late inputs: {:?}", game.late_inputs(since));
    assert!(own.len() > 400, "only {} ticks to compare", own.len());
    // Nobody should be pulled back, as they know their own inputs. Unless the host didn't
    // get them in time, which happens now and then when the computer is busy.
    if game.late_inputs(since).is_empty() {
        assert!(at(&own, 1.0) < 0.05);
    }
    assert!(at(&others, 0.5) < 0.02);
    assert!(at(&others, 1.0) < 1.5);
    // Standing still again, nothing is left of any mistake.
    for machine in 1..game.machines.len() {
        for name in ["Player 1", "Player 2"] {
            let (a, b) = (game.whereabouts(0, name), game.whereabouts(machine, name));
            assert!(a.distance(b) < 0.02, "{name}: {a} and {b}");
        }
    }
}

/// What the bots on this machine are called, which depends on their habits.
fn bot_names(machine: &mut App) -> Vec<String> {
    let world = machine.world_mut();
    let mut bots = world.query_filtered::<&Name, With<Bot>>();
    let mut names: Vec<String> = bots.iter(world).map(Name::to_string).collect();
    names.sort();
    names
}

/// Someone watches a person and a bot who press the same keys.
fn watch_a_bot(tick_rate: u32, dedicated: bool, trouble: Trouble) {
    let mut game = Match::at(tick_rate, dedicated, 2, trouble);
    let players = if dedicated { 3 } else { 4 };
    let world = game.machines[0].world_mut();
    // Many shots, to have many to compare.
    world.resource_mut::<Tuning>().revolver_delay = 0.14;
    world.run_system_cached(host::add_bot).unwrap();
    // It only presses what it's told to here.
    let mut planners = world.query_filtered::<Entity, With<Planner>>();
    let planner = planners.single(world).unwrap();
    world.entity_mut(planner).remove::<Planner>();
    game.run_until("the bot", |game| {
        (0..3).all(|machine| game.count::<With<Player>>(machine) == players)
    });
    let names = bot_names(&mut game.machines[0]);
    let bot = names[0].as_str();
    game.run(1.0);
    // On a busy computer, clocks can begin further ahead of the host than bots decide. Then
    // their keys come too late, like those of people, until the clock has settled.
    let early = |game: &Match| {
        let lead = (game.tick(2) - game.tick(0)) as f32 / tick_rate as f32;
        lead + (trouble.ping_ms / 2) as f32 / 1000.0 < AHEAD - 0.01
    };
    let near = trouble.ping_ms <= 60;
    game.run_until("the clock", |game| early(game) || !near);
    let mut always_early = true;
    let since = game.tick(0);
    for step in 0..20_u32 {
        let mut keys = PlayerInput {
            look: Quat::from_rotation_y(0.4 * step as f32),
            movement: [Vec2::Y, Vec2::ONE, Vec2::NEG_X, Vec2::ZERO][step as usize % 4],
            jump: step.is_multiple_of(3),
            boots: !step.is_multiple_of(5),
            pak: step % 4 == 1,
            grapple: step % 4 == 2,
            // Away from each other, so that nobody dies.
            fire: step % 6 == 4,
            weapon: Weapon::Revolver,
            ..default()
        };
        game.control(1, |controls| controls.0 = keys.clone());
        keys.look *= Quat::from_rotation_y(0.1);
        press(&mut game, bot, &keys);
        game.run(0.25);
        always_early &= early(&game);
    }
    game.control(1, |controls| controls.0 = default());
    press(&mut game, bot, &default());
    game.run(2.0);

    let person = game.own_name(1);
    let seen = |machine: usize, name: &str| {
        let truth = &game.machines[0].world().resource::<Trace>().0;
        let guesses = &game.machines[machine].world().resource::<FirstGuess>().0;
        let mut off: Vec<_> = (since..game.tick(0) - game.ticks(0) / 2)
            .filter_map(|tick| {
                let (truth, seen) = (truth.get(&tick)?, guesses.get(&tick)?);
                Some(truth.get(name)?.distance(*seen.get(name)?))
            })
            .collect();
        off.sort_by(f32::total_cmp);
        off
    };
    let at = |sorted: &[f32], part: f32| sorted[((sorted.len() - 1) as f32 * part) as usize];
    let (about_bot, about_person) = (seen(2, bot), seen(2, &person));
    for (who, off) in [("bot", &about_bot), ("person", &about_person)] {
        println!(
            "{tick_rate} ticks, {trouble:?}: m off about the {who}: {:.3} typically, {:.3} in \
             the worst 1%, {:.3} at worst, {} ticks",
            at(off, 0.5),
            at(off, 0.99),
            at(off, 1.0),
            off.len()
        );
    }
    println!(
        "replays: {:?} next to the bot, {:?} next to both",
        game.replays(1),
        game.replays(2)
    );
    assert!(about_bot.len() > game.ticks(0) as usize * 4);
    let fired = |machine: usize| {
        let fired = game.shown(machine).fired.iter();
        let ticks = fired.filter(|(name, ..)| *name == bot);
        ticks.map(|(_, tick, _)| *tick).collect::<Vec<_>>()
    };
    assert!(fired(0).len() > 3, "the bot fired on {:?}", fired(0));
    // People always know too late what others do. They know what bots do in time, unless
    // they're far away.
    if near && !always_early {
        println!("the clock jumped in the meantime, so this says nothing");
    } else if near {
        assert!(at(&about_bot, 0.99) < 0.02);
        assert_eq!(fired(0), fired(2));
    } else {
        assert!(at(&about_bot, 0.99) < at(&about_person, 0.99));
    }
}

#[test]
fn one_person_and_a_bot_are_enough_for_a_match() {
    let mut game = Match::at(64, true, 1, default());
    let phase = |game: &mut Match| {
        let world = game.machines[1].world_mut();
        *world.query::<&Phase>().single(world).unwrap()
    };
    let mut tuning = game.machines[0].world_mut().resource_mut::<Tuning>();
    (tuning.lives, tuning.countdown) = (5.0, 0.5);
    game.run(1.0);
    assert_eq!(phase(&mut game), Phase::Waiting, "alone");
    let world = game.machines[0].world_mut();
    world.run_system_cached(host::add_bot).unwrap();
    game.run_until("the match", |game| {
        matches!(phase(game), Phase::Playing { .. })
    });
    // Without it, there's nobody left to play against.
    let world = game.machines[0].world_mut();
    world.run_system_cached(host::remove_bots).unwrap();
    game.run_until("the end", |game| {
        !matches!(phase(game), Phase::Playing { .. })
    });
}

/// As on the real server: one person and three bots, until a friend takes the place of one.
#[test]
fn bots_keep_a_server_full_while_anyone_is_there() {
    let port = free_port();
    let address = (Ipv4Addr::LOCALHOST, port).into();
    let mut game = Match {
        machines: vec![server(port, None, default())],
    };
    let mut tuning = game.machines[0].world_mut().resource_mut::<Tuning>();
    (tuning.bots, tuning.lives, tuning.countdown) = (4.0, 5.0, 0.5);
    game.run(1.0);
    assert_eq!(
        game.count::<With<Player>>(0),
        0,
        "bots without anyone to play with"
    );
    let counts = |game: &mut Match| {
        let bots = game.count::<With<Bot>>(0);
        (game.count::<With<Player>>(0) - bots, bots)
    };
    game.machines.push(player(join(address), default()));
    game.run_until("bots for the first one", |game| counts(game) == (1, 3));
    let phase = |game: &mut Match| {
        let world = game.machines[0].world_mut();
        *world.query::<&Phase>().single(world).unwrap()
    };
    game.run_until("the match", |game| {
        matches!(phase(game), Phase::Playing { .. })
    });
    game.machines.push(player(join(address), default()));
    game.run_until("a bot to make room", |game| counts(game) == (2, 2));
    // And they stay that way.
    game.run(1.0);
    assert_eq!(counts(&mut game), (2, 2));
    assert!(matches!(phase(&mut game), Phase::Playing { .. }));
    game.machines.truncate(1);
    game.run_until("everyone to go", |game| counts(game) == (0, 0));
}

/// Whoever hosts from the menu adds bots there, whatever the setting says.
#[test]
fn a_match_hosted_from_the_menu_gets_no_bots_by_itself() {
    let port = free_port();
    let mut game = Match {
        machines: vec![player(Mode::Host { port }, default())],
    };
    game.machines[0].world_mut().resource_mut::<Tuning>().bots = 4.0;
    game.run_until("the host", |game| game.count::<With<Player>>(0) == 1);
    game.run(1.0);
    assert_eq!(game.count::<With<Bot>>(0), 0);
}

/// Everyone sees the name each person chose, the host's own too, and a second "Ana" isn't
/// mistaken for the first.
#[test]
fn everyone_sees_the_names_people_chose() {
    let port = free_port();
    let address = (Ipv4Addr::LOCALHOST, port).into();
    let named = |mode, name: &str| {
        let mut machine = player(mode, default());
        machine.insert_resource(LocalSettings {
            name: name.into(),
            ..default()
        });
        machine
    };
    let mut game = Match {
        machines: vec![named(Mode::Host { port }, "Ana")],
    };
    let names = |game: &mut Match, machine: usize| {
        let world = game.machines[machine].world_mut();
        let mut names: Vec<String> = (world.query_filtered::<&Name, With<Player>>().iter(world))
            .map(|name| name.as_str().to_owned())
            .collect();
        names.sort();
        names
    };
    game.run_until("the host's name", |game| names(game, 0) == ["Ana"]);
    // One after the other, so that it's clear who comes second.
    for (name, becomes) in [
        ("Ana", "Ana 2"),
        (" ana\u{200b}", "ana 3"),
        ("", "Player 4"),
    ] {
        game.machines.push(named(join(address), name));
        game.run_until(becomes, |game| {
            names(game, 0).iter().any(|it| it == becomes)
        });
    }
    let wanted = ["Ana", "Ana 2", "Player 4", "ana 3"]
        .map(String::from)
        .to_vec();
    game.run_until("the names everywhere", |game| {
        (0..4).all(|machine| names(game, machine) == wanted)
    });
    // Choosing again doesn't count: names change once per connection.
    let world = game.machines[1].world_mut();
    let mut sender = (world.query_filtered::<&mut lightyear::prelude::MessageSender<Introduction>, With<lightyear::prelude::Client>>())
        .single_mut(world)
        .unwrap();
    sender.send::<IntroductionChannel>(Introduction {
        name: "Someone else".into(),
    });
    game.run(1.0);
    assert_eq!(names(&mut game, 0), wanted);
}

fn say(game: &mut Match, machine: usize, text: &str) {
    let world = game.machines[machine].world_mut();
    let mut senders = world.query_filtered::<&mut lightyear::prelude::MessageSender<Say>, With<lightyear::prelude::Client>>();
    let mut sender = senders.single_mut(world).unwrap();
    sender.send::<SayChannel>(Say { text: text.into() });
}

fn heard(game: &Match, machine: usize) -> Vec<(Option<String>, String)> {
    let heard = game.machines[machine].world().resource::<Heard>();
    (heard.0.iter())
        .map(|it| (it.from.clone(), it.text.clone()))
        .collect()
}

/// What someone says reaches everyone once, the host too, under the name the host knows them
/// by and cleaned up. Whoever says too much is told so, and only they are.
#[test]
fn everyone_hears_what_people_say() {
    let mut game = Match::new(false, 2, default());
    let names: Vec<String> = (0..3).map(|machine| game.own_name(machine)).collect();
    say(&mut game, 1, "gg\nwp \u{202e}");
    game.run_until("the guest's line", |game| {
        (0..3).all(|machine| !heard(game, machine).is_empty())
    });
    say(&mut game, 0, "thanks!");
    game.run(1.0);
    let both = vec![
        (Some(names[1].clone()), "gg wp".to_owned()),
        (Some(names[0].clone()), "thanks!".to_owned()),
    ];
    for machine in 0..3 {
        assert_eq!(heard(&game, machine), both, "on machine {machine}");
    }

    // A flood, as only a changed game can send: a few lines go through, then one warning, to
    // them alone.
    for line in 0..2000 {
        say(&mut game, 2, &format!("spam {line}"));
    }
    game.run(1.0);
    let from_them = |game: &Match, machine| {
        (heard(game, machine).into_iter().skip(2))
            .map(|(from, text)| (from.is_some(), text))
            .collect::<Vec<_>>()
    };
    let passed: Vec<_> = (0..4).map(|line| (true, format!("spam {line}"))).collect();
    let mut warned = passed.clone();
    warned.push((false, "Too fast. Wait a moment before you say more.".into()));
    assert_eq!(from_them(&game, 0), passed);
    assert_eq!(from_them(&game, 1), passed);
    assert_eq!(from_them(&game, 2), warned);
}

/// Playing alone, what you type still shows, so it doesn't seem broken.
#[test]
fn someone_practising_alone_sees_their_own_line() {
    let mut game = Match {
        machines: vec![player(Mode::Solo, default())],
    };
    game.run_until("the player", |game| game.count::<With<LocalPlayer>>(0) == 1);
    let name = game.own_name(0);
    say(&mut game, 0, "anyone?");
    game.run_until("the line", |game| !heard(game, 0).is_empty());
    assert_eq!(heard(&game, 0), [(Some(name), "anyone?".into())]);
}

/// The same on a dedicated server, which has nobody of its own to say anything.
#[test]
fn people_hear_each_other_on_a_server() {
    let mut game = Match::new(true, 2, default());
    let name = game.own_name(1);
    say(&mut game, 1, "hi");
    game.run_until("the line", |game| {
        (1..3).all(|machine| !heard(game, machine).is_empty())
    });
    game.run(0.5);
    for machine in 1..3 {
        assert_eq!(heard(&game, machine), [(Some(name.clone()), "hi".into())]);
    }
}

/// Whoever runs the server removes someone: their game leaves and says why, and everyone
/// else is told.
#[test]
fn a_kicked_player_leaves_and_knows_why() {
    let mut game = Match::new(true, 2, default());
    let name = game.own_name(1);
    let answer = admin::run(game.machines[0].world_mut(), &format!("kick {name}"));
    assert!(answer.starts_with(&format!("Kicked {name}.")), "{answer}");
    // Their own game has left the match, so it shows nobody.
    let counts = |game: &mut Match| -> Vec<usize> {
        (0..3).map(|m| game.count::<With<Player>>(m)).collect()
    };
    game.run_until("them to be gone", |game| counts(game) == [1, 0, 1]);
    game.run(1.0);
    let status = &game.machines[1].world().resource::<ConnectionStatus>().0;
    assert_eq!(status, "The server removed you from the match.");
    let left = (None, format!("{name} was removed from the match."));
    assert_eq!(heard(&game, 2), [left]);
    // Their game said goodbye, so the server doesn't wait for them.
    let world = game.machines[0].world_mut();
    let connections = world
        .query_filtered::<(), With<lightyear::prelude::Connected>>()
        .iter(world)
        .count();
    assert_eq!(connections, 1, "only the one who stayed");
}

/// The server knows how long messages take to everyone, and says so.
#[test]
fn the_server_knows_everyones_ping() {
    let mut game = Match::new(true, 2, BAD_WIFI);
    game.run(2.0);
    let status = admin::run(game.machines[0].world_mut(), "status");
    let pings: Vec<u32> = (status.lines().skip(2))
        .filter_map(|line| line.trim_end().strip_suffix(" ms"))
        .filter_map(|line| line.rsplit(' ').next()?.parse().ok())
        .collect();
    assert_eq!(pings.len(), 2, "{status}");
    // There and back, on top of what this machine takes.
    assert!(
        pings.iter().all(|ping| (60..300).contains(ping)),
        "{status}"
    );
}

/// As when you host, add a bot, and then a friend comes along.
#[test]
fn whoever_joins_later_sees_the_bots_too() {
    let port = free_port();
    let address = (Ipv4Addr::LOCALHOST, port).into();
    let mut game = Match {
        machines: vec![player(Mode::Host { port }, default())],
    };
    game.run_until("the host", |game| game.count::<With<Player>>(0) == 1);
    let world = game.machines[0].world_mut();
    world.run_system_cached(host::add_bot).unwrap();
    game.run(1.0);
    let bot = bot_names(&mut game.machines[0]).remove(0);
    game.machines.push(player(join(address), BAD_WIFI));
    game.run_until("the friend", |game| {
        (0..2).all(|machine| game.count::<With<Player>>(machine) == 3)
    });
    game.run(1.5);
    let since = game.tick(0);
    let before = game.replays(1);
    game.run(6.0);
    let until = game.tick(0) - 10;
    let truth = &game.machines[0].world().resource::<Trace>().0;
    let guesses = &game.machines[1].world().resource::<FirstGuess>().0;
    let mut off: Vec<_> = (since..until)
        .filter_map(|tick| {
            Some(
                truth
                    .get(&tick)?
                    .get(bot.as_str())?
                    .distance(*guesses.get(&tick)?.get(bot.as_str())?),
            )
        })
        .collect();
    off.sort_by(f32::total_cmp);
    let replays = game.replays(1).0 - before.0;
    println!(
        "{} ticks, {:.3} m off at worst, {replays} replays",
        off.len(),
        off[off.len() - 1]
    );
    assert!(off.len() > 300 && off[(off.len() - 1) * 95 / 100] < 0.1);
}

#[test]
fn bots_play_against_someone_who_practises_alone() {
    let mut machine = player(Mode::Solo, default());
    let players = |machine: &mut App| {
        let world = machine.world_mut();
        let mut players = world.query_filtered::<&Name, With<Player>>();
        let mut names: Vec<_> = (players.iter(world)).map(Name::to_string).collect();
        names.sort();
        names
    };
    for _ in 0..200 {
        machine.update();
        sleep(Duration::from_millis(2));
    }
    assert_eq!(players(&mut machine).len(), 7, "with dummies");
    for _ in 0..2 {
        let world = machine.world_mut();
        world.run_system_cached(host::add_bot).unwrap();
        world.flush();
    }
    let start = Instant::now();
    let mut hurt = 0.0_f32;
    while start.elapsed() < Duration::from_secs(25) && hurt < 50.0 {
        machine.update();
        sleep(Duration::from_millis(2));
        let world = machine.world_mut();
        for health in world.query::<&Health>().iter(world) {
            hurt = hurt.max(100.0 - health.0);
        }
    }
    let mut everyone = bot_names(&mut machine);
    assert_eq!(everyone.len(), 2);
    assert!(
        everyone.iter().all(|it| it.ends_with(" Bot")),
        "{everyone:?}"
    );
    everyone.push("Player 1".into());
    everyone.sort();
    assert_eq!(players(&mut machine), everyone);
    println!("someone lost {hurt} health after {:?}", start.elapsed());
    assert!(hurt >= 50.0, "nobody fought");
    machine
        .world_mut()
        .run_system_cached(host::remove_bots)
        .unwrap();
    machine.update();
    assert_eq!(players(&mut machine), ["Player 1"]);
}

#[test]
fn the_time_trial_has_its_own_map_and_settings_and_nobody_else() {
    use orbifrag_core::trial::Trial;

    let mut machine = player(Mode::Solo, default());
    let mine = Tuning {
        gravity: 11.0,
        ..default()
    };
    machine.insert_resource(mine.clone());
    let my_map = machine.world().resource::<Map>().clone();
    assert_ne!(my_map, Map::default(), "tests have a map of their own");
    let update = |machine: &mut App, times: usize| {
        for _ in 0..times {
            machine.update();
            sleep(Duration::from_millis(2));
        }
    };
    let go = |machine: &mut App, mode: Mode| {
        machine.world_mut().resource_mut::<Switch>().to(mode);
        for _ in 0..500 {
            machine.update();
            sleep(Duration::from_millis(2));
            if !machine.world().resource::<Switch>().is_waiting() {
                break;
            }
        }
        update(machine, 150);
    };
    go(&mut machine, Mode::Trial);
    let world = machine.world_mut();
    assert_eq!(*world.resource::<Map>(), Map::default());
    assert_eq!(
        world.resource::<Tuning>().gravity,
        Tuning::default().gravity
    );
    let me = (world.query_filtered::<Entity, With<Player>>())
        .single(world)
        .expect("nobody but you");
    let places = world.resource::<Trial>().places().to_vec();
    let start = world.get::<Position>(me).unwrap().0;
    assert!(start.distance(Map::default().start(0)) < 0.1);
    machine.init_resource::<LocalSettings>();
    machine.world_mut().spawn(Camera3d::default());
    sound::listening(&mut machine);
    crate::trial::with_ghost(&mut machine);
    let count = |machine: &App, wanted: &[Sound], from_somewhere: bool| {
        let played = &machine.world().resource::<Played>().0;
        (played.iter())
            .filter(|(sound, place)| wanted.contains(sound) && place.is_some() == from_somewhere)
            .count()
    };
    let ghostly = [
        Sound::BootsOn,
        Sound::BootsOff,
        Sound::Burst,
        Sound::Explosion,
        Sound::Rocket,
        Sound::Shotgun,
    ];
    // The ghost is picked before the clock starts.
    update(&mut machine, 5);
    let world = machine.world_mut();
    world.resource_mut::<Controls>().movement = Vec2::Y;
    update(&mut machine, 20);
    assert!(machine.world().resource::<Trial>().began().is_some());
    machine.world_mut().resource_mut::<Controls>().movement = Vec2::ZERO;
    let listen_for = |machine: &mut App, seconds: f32| {
        let start = Instant::now();
        while start.elapsed().as_secs_f32() < seconds {
            update(machine, 1);
        }
    };
    // You hear the ghost, unless it's off.
    listen_for(&mut machine, 5.0);
    let heard = count(&machine, &ghostly, true);
    assert!(heard >= 2, "only {heard} sounds from the ghost");
    machine.world_mut().resource_mut::<LocalSettings>().ghost = false;
    update(&mut machine, 5);
    let heard = count(&machine, &ghostly, true);
    listen_for(&mut machine, 5.0);
    assert_eq!(count(&machine, &ghostly, true), heard);
    for place in places.iter().rev() {
        let mut moves = machine.world_mut().resource_mut::<Moves>();
        moves.0.push((me, *place, Vec3::ZERO));
        update(&mut machine, 40);
    }
    assert!(machine.world().resource::<Trial>().finished);
    assert!(count(&machine, &[Sound::Upgrade], false) >= places.len() - 1);
    assert_eq!(count(&machine, &[Sound::MatchOver], false), 1);
    // And back to how it was.
    go(&mut machine, Mode::Menu);
    let world = machine.world();
    assert!(world.get_resource::<Trial>().is_none());
    assert_eq!(*world.resource::<Tuning>(), mine);
    assert_eq!(*world.resource::<Map>(), my_map);
}

/// Bots that go wherever they like, with someone watching from a ping of 60 ms.
#[test]
fn bots_that_think_are_easy_to_follow_too() {
    let mut game = Match::at(64, true, 1, BAD_WIFI);
    for _ in 0..3 {
        let world = game.machines[0].world_mut();
        world.run_system_cached(host::add_bot).unwrap();
        world.flush();
    }
    game.run_until("the bots", |game| {
        (0..2).all(|machine| game.count::<With<Player>>(machine) == 4)
    });
    game.run(1.0);
    let before = game.replays(1);
    let since = game.tick(0);
    game.run(12.0);
    let after = game.replays(1);
    println!("replays: {:?}", (after.0 - before.0, after.1 - before.1));
    let bots = bot_names(&mut game.machines[0]);
    let truth = &game.machines[0].world().resource::<Trace>().0;
    let guesses = &game.machines[1].world().resource::<FirstGuess>().0;
    for bot in bots {
        let bot = bot.as_str();
        let place = |trace: &HashMap<u32, HashMap<String, Vec3>>, tick| {
            trace.get(&tick).and_then(|it| it.get(bot)).copied()
        };
        let until = game.tick(0);
        let mut off: Vec<f32> = (since..until)
            .filter_map(|tick| Some(place(truth, tick)?.distance(place(guesses, tick)?)))
            .collect();
        off.sort_by(f32::total_cmp);
        let way: f32 = (since..until)
            .filter_map(|tick| Some(place(truth, tick)?.distance(place(truth, tick + 1)?)))
            .sum();
        println!(
            "{bot} went {way:.0} m, m off in the worst 1%: {:.3}, {} ticks",
            off[(off.len() - 1) * 99 / 100],
            off.len()
        );
        assert!(way > 60.0 && off.len() > 500);
        assert!(off[(off.len() - 1) * 95 / 100] < 0.1);
    }
}

fn press(game: &mut Match, bot: &str, keys: &PlayerInput) {
    let bot = game.find(0, bot);
    let world = game.machines[0].world_mut();
    world.get_mut::<Bot>(bot).unwrap().keys = keys.clone();
}

#[test]
fn a_bot_is_easy_to_follow() {
    watch_a_bot(64, true, default());
}

#[test]
fn a_bot_is_easy_to_follow_at_128_ticks() {
    watch_a_bot(128, true, default());
}

#[test]
fn a_bot_is_easy_to_follow_when_the_host_plays_too() {
    watch_a_bot(64, false, default());
}

#[test]
fn a_bot_is_easy_to_follow_on_a_bad_connection() {
    watch_a_bot(64, true, BAD_WIFI);
}

#[test]
fn a_bot_is_easy_to_follow_from_far_away() {
    let ping_ms = 200;
    watch_a_bot(64, true, Trouble { ping_ms, loss: 0.0 });
}

#[test]
fn everyone_sees_the_same_match() {
    move_about(false, Trouble::default());
}

#[test]
fn everyone_sees_the_same_match_on_a_bad_connection() {
    move_about(false, BAD_WIFI);
}

#[test]
fn everyone_sees_the_same_match_at_96_ticks() {
    move_about_in(Match::at(96, false, 2, BAD_WIFI), false, BAD_WIFI);
}

#[test]
fn everyone_sees_the_same_match_at_128_ticks() {
    move_about_in(Match::at(128, false, 2, BAD_WIFI), false, BAD_WIFI);
}

/// Like between continents. When replays couldn't go back far enough, others were metres
/// away from where they should be.
#[test]
fn everyone_sees_the_same_match_from_far_away() {
    let trouble = Trouble {
        ping_ms: 300,
        loss: 0.01,
    };
    for tick_rate in [64, 128] {
        let game = Match::at(tick_rate, true, 2, trouble);
        move_about_in(game, true, trouble);
    }
}

/// Puts everyone on the real map, with all of its cover.
fn use_the_real_map(game: &mut Match) {
    let host = game.machines[0].world_mut();
    host.insert_resource(Map::default());
    host.resource_mut::<Tuning>().cover = 3.0;
    let all = Map::default().built(3).count();
    for machine in 0..game.machines.len() {
        game.run_until("the map", |game| game.count::<With<Built>>(machine) == all);
        assert_eq!(
            *game.machines[machine].world().resource::<Map>(),
            Map::default()
        );
    }
}

#[test]
fn everyone_sees_the_same_match_between_roofs_and_walls() {
    let mut game = Match::new(false, 2, BAD_WIFI);
    use_the_real_map(&mut game);
    let map = Map::default();
    // On a roof, in front of its ramp, and on something that floats.
    let roof = map.structures.iter().find(|it| it.kind == Kind::Deck);
    let roof = roof.unwrap();
    let on_the_roof = |at: [f32; 2], height: f32| {
        map.standing(&Place {
            on: roof.on.clone(),
            at,
            height,
        })
    };
    game.place(
        "Player 1",
        on_the_roof([roof.at[0] + 4.0, roof.at[1]], roof.size.y + 0.1),
        Vec3::ZERO,
    );
    game.place(
        "Player 2",
        on_the_roof([roof.at[0] - 22.0, roof.at[1]], 0.0),
        Vec3::ZERO,
    );
    let slab = map.floating[0].position;
    game.place("Player 3", slab + Vec3::Y * 3.0, Vec3::ZERO);
    game.run(1.0);
    move_about_in(game, false, BAD_WIFI);
}

#[test]
fn the_hosts_map_counts_until_you_leave() {
    let mut game = Match::new(false, 1, BAD_WIFI);
    use_the_real_map(&mut game);
    // A change while playing.
    let mut changed = Map::default();
    changed.structures.truncate(3);
    changed.floating.clear();
    game.machines[0].insert_resource(changed);
    game.run_until("the change", |game| game.count::<With<Built>>(1) == 3);

    let mut switch = game.machines[1].world_mut().resource_mut::<Switch>();
    switch.to(Mode::Solo);
    game.run_until("their own map", |game| {
        game.count::<With<Built>>(1) == 0 && game.count::<With<Player>>(1) == 7
    });
    assert_eq!(*game.machines[1].world().resource::<Map>(), test_map());
}

/// That's when clocks are still settling. If one jumps, the host has other inputs for a few
/// ticks. These differ on every tick, as otherwise it wouldn't show.
#[test]
fn inputs_are_on_time_right_after_joining_at_any_rate() {
    let trouble = Trouble {
        ping_ms: 300,
        loss: 0.0,
    };
    for tick_rate in [64, 96, 128] {
        let mut game = Match::at(tick_rate, true, 1, trouble);
        let since = game.tick(0);
        for _ in 0..300 {
            game.control(1, |controls| {
                controls.look *= Quat::from_rotation_y(0.05);
            });
            game.step();
        }
        // Until the last of them had time to arrive.
        let until = game.tick(0);
        game.run(0.4);
        let late = game.late_inputs(since);
        let late = late.iter().filter(|(_, tick)| *tick < until).count();
        println!(
            "{late} of {} inputs late at {tick_rate} ticks",
            until - since
        );
        assert!(late < (until - since) as usize / 30);
    }
}

#[test]
fn any_ping_can_be_pretended() {
    for ping_ms in [1, 10, 19, 20] {
        Match::new(false, 1, Trouble { ping_ms, loss: 0.0 });
    }
}

#[test]
fn a_full_match_says_so() {
    for dedicated in [true, false] {
        let guests = MOST_PLAYERS - usize::from(!dedicated);
        let mut game = Match::new(dedicated, guests, Trouble::default());
        let places: HashSet<_> = (1..=MOST_PLAYERS)
            .map(|n| game.get::<SpawnPoint>(0, &format!("Player {n}")).unwrap())
            .map(|place| place.0.to_array().map(f32::to_bits))
            .collect();
        assert_eq!(places.len(), MOST_PLAYERS);

        let same = game.machines[1].world().resource::<Mode>().clone();
        game.machines.push(player(same, Trouble::default()));
        let last = game.machines.len() - 1;
        game.run_until("the last one to be refused", |game| {
            let status = game.machines[last].world().resource::<ConnectionStatus>();
            status.0.contains("is full")
        });
        assert_eq!(game.count::<With<Player>>(0), MOST_PLAYERS);
    }
}

#[test]
fn everyone_sees_the_same_match_on_a_server_without_a_window() {
    move_about(true, Trouble::default());
}

/// Where someone who joined stands, a health pack appears. Everyone sees it taken.
#[test]
fn everyone_sees_who_takes_a_health_pack() {
    let mut game = Match::new(false, 1, BAD_WIFI);
    for machine in &mut game.machines {
        machine.init_resource::<LocalSettings>();
        machine.world_mut().spawn(Camera3d::default());
        sound::listening(machine);
    }
    let guest = "Player 2";
    let victim = game.find(0, guest);
    let world = game.machines[0].world_mut();
    world.resource_mut::<Hits>().0.push(Hit {
        victim,
        attacker: None,
        weapon: None,
        damage: 70.0,
        push: Vec3::ZERO,
    });
    game.run(0.5);
    let here = game.whereabouts(0, guest);
    let world = game.machines[0].world_mut();
    let place = world.resource::<Map>().describe(here);
    world.resource_mut::<Map>().health = vec![place];
    game.run(1.0);
    for machine in 0..2 {
        assert_eq!(game.get::<Health>(machine, guest), Some(Health(80.0)));
        let world = game.machines[machine].world_mut();
        let tick = *world.resource::<CurrentTick>();
        let packs = world.query::<&Items>().single(world).unwrap();
        assert!(
            !packs.is_there(Item::Health, 0, tick),
            "on machine {machine}"
        );
        let heard = world
            .resource::<Played>()
            .0
            .iter()
            .filter(|it| it.0 == Sound::Heal);
        assert_eq!(heard.count(), 1, "on machine {machine}");
    }
}

/// Someone who joined takes the extra charge, uses both and dies. Every machine agrees all
/// along, though only the host knew about the charge at first.
#[test]
fn everyone_agrees_on_an_upgraded_jump_pak() {
    let mut game = Match::new(false, 1, BAD_WIFI);
    let guest = "Player 2";
    game.run(0.5);
    let here = game.whereabouts(0, guest);
    let world = game.machines[0].world_mut();
    let place = world.resource::<Map>().describe(here);
    world.resource_mut::<Map>().pak_charge = vec![place];
    game.run(1.0);
    let charges = |game: &mut Match, machine: usize| {
        let tick = *game.machines[machine].world().resource::<CurrentTick>();
        let pak = game.get::<Pak>(machine, guest).unwrap();
        pak.charges(tick, &Tuning::default())
    };
    for machine in 0..2 {
        assert_eq!(charges(&mut game, machine), 2.0, "on machine {machine}");
    }
    let before = game.whereabouts(0, guest);
    for _ in 0..2 {
        game.control(1, |controls| controls.pak = true);
        game.run(0.15);
        game.control(1, |controls| controls.pak = false);
        game.run(0.25);
    }
    game.run(0.5);
    let places = [0, 1].map(|machine| game.whereabouts(machine, guest));
    assert!(places[0].distance(before) > 3.0, "{places:?}");
    assert!(places[0].distance(places[1]) < 1.5, "{places:?}");
    for machine in 0..2 {
        let left = charges(&mut game, machine);
        assert!(left < 0.3, "{left} on machine {machine}");
    }

    let victim = game.find(0, guest);
    let world = game.machines[0].world_mut();
    world.resource_mut::<Map>().pak_charge.clear();
    world.resource_mut::<Hits>().0.push(Hit {
        victim,
        attacker: None,
        weapon: None,
        damage: 1000.0,
        push: Vec3::ZERO,
    });
    game.run(Tuning::default().respawn_delay + 1.0);
    for machine in 0..2 {
        assert!(game.get::<Dead>(machine, guest).is_none());
        assert_eq!(charges(&mut game, machine), 1.0, "on machine {machine}");
    }
}

/// A changed game that sends its inputs for someone else's player too. Only its own player
/// does what it wants. The other one stands still on the host, on their own machine and on a
/// bystander's. Only the cheat's own screen shows them moving, until the host corrects it.
#[test]
fn nobody_can_steer_someone_else() {
    let mut game = Match::new(true, 3, Trouble::default());
    let own = |game: &mut Match, machine: usize| {
        let world = game.machines[machine].world_mut();
        let mut own = world.query_filtered::<&Name, With<LocalPlayer>>();
        own.single(world).unwrap().to_string()
    };
    let (victim, cheat) = (own(&mut game, 1), own(&mut game, 2));
    let target = game.find(2, &victim);
    game.machines[2]
        .world_mut()
        .entity_mut(target)
        .insert(InputMarker::<PlayerInput>::default());
    let before = [0, 1, 2, 3].map(|machine| game.whereabouts(machine, &victim));
    let cheat_before = game.whereabouts(0, &cheat);
    game.control(2, |controls| controls.movement = Vec2::Y);
    game.run(2.0);
    // Its own player walked, so the inputs went out.
    assert!(game.whereabouts(0, &cheat).distance(cheat_before) > 3.0);
    for machine in [0, 1, 3] {
        let moved = game.whereabouts(machine, &victim).distance(before[machine]);
        assert!(moved < 0.5, "{victim} moved {moved} m on machine {machine}");
    }
}

/// Player 2, who joined, kills the host with rockets.
fn shoot_the_host(trouble: Trouble) {
    let mut game = Match::new(false, 1, trouble);
    let (host, guest) = ("Player 1", "Player 2");
    let floor = test_map().start(0);
    game.place(guest, floor + Vec3::new(8.0, -0.9, 0.0), Vec3::ZERO);
    game.run(0.5);

    let shoot = |game: &mut Match| {
        let from = game.whereabouts(1, guest);
        let up = game.get::<Rotation>(1, guest).unwrap().0 * Vec3::Y;
        let target = game.whereabouts(1, host);
        game.aim(1, from + up * player::EYE_OFFSET, target);
        game.control(1, |controls| controls.fire = true);
        game.run(0.1);
        game.control(1, |controls| controls.fire = false);
        game.run(0.7);
    };
    shoot(&mut game);
    for machine in 0..2 {
        let shown = game.shown(machine).clone();
        assert_eq!(
            (shown.shots, shown.explosions.len()),
            (1, 1),
            "on machine {machine}"
        );
        assert_eq!(shown.hurt, [(guest.into(), host.into(), false)]);
        let health = game.get::<Health>(machine, host).unwrap().0;
        assert!((health - 10.0).abs() < 1.0, "{health} on machine {machine}");
        assert_eq!(game.get::<InFlight>(machine, guest).unwrap().0.len(), 0);
    }

    shoot(&mut game);
    for machine in 0..2 {
        assert!(game.get::<Dead>(machine, host).is_some(), "on {machine}");
        assert!(game.shown(machine).hurt.last().unwrap().2);
    }
    game.run(Tuning::default().respawn_delay + 0.3);
    for machine in 0..2 {
        assert!(game.get::<Dead>(machine, host).is_none(), "on {machine}");
        assert_eq!(game.get::<Health>(machine, host), Some(Health(FULL_HEALTH)));
        let back = game.get::<Position>(machine, host).unwrap().0;
        // Away from whoever did it, and on every machine in the same place.
        let place = game.get::<SpawnPoint>(0, host).unwrap().0;
        assert!(back.distance(place) < 1.0, "at {back} on {machine}");
        assert!(back.distance(floor) > 10.0, "at {back} on {machine}");
    }
}

#[test]
fn a_hit_happens_once_on_every_machine() {
    shoot_the_host(Trouble::default());
}

#[test]
fn a_hit_happens_once_on_every_machine_on_a_bad_connection() {
    shoot_the_host(BAD_WIFI);
}

/// Corrections replay recent ticks, and that mustn't make any sound play again.
#[test]
fn everything_sounds_once_on_a_bad_connection() {
    let mut game = Match::new(false, 1, BAD_WIFI);
    let (host, guest) = ("Player 1", "Player 2");
    for machine in &mut game.machines {
        machine.init_resource::<LocalSettings>();
        machine.world_mut().spawn(Camera3d::default());
        sound::listening(machine);
    }
    let heard = |game: &mut Match, machine: usize, sound: Sound| {
        let played = game.machines[machine].world().resource::<Played>();
        played.0.iter().filter(|it| it.0 == sound).count()
    };
    let floor = test_map().start(0);
    game.place(guest, floor + Vec3::new(8.0, -0.9, 0.0), Vec3::ZERO);
    game.run(0.5);

    // Both hop around for a while.
    let before = [0, 1].map(|machine| heard(&mut game, machine, Sound::Land));
    for machine in 0..2 {
        game.control(machine, |controls| controls.jump = true);
    }
    game.run(4.0);
    for machine in 0..2 {
        game.control(machine, |controls| controls.jump = false);
    }
    game.run(1.5);
    let hops = [0, 1].map(|machine| heard(&mut game, machine, Sound::Land) - before[machine]);
    println!("heard {hops:?} taps");
    assert!(hops[0] > 4 && hops[0].abs_diff(hops[1]) <= 2, "{hops:?}");

    game.place(guest, floor + Vec3::new(8.0, -0.9, 0.0), Vec3::ZERO);
    game.place(host, floor, Vec3::ZERO);
    game.run(0.5);
    let from = game.whereabouts(1, guest);
    let up = game.get::<Rotation>(1, guest).unwrap().0 * Vec3::Y;
    let target = game.whereabouts(1, host);
    game.aim(1, from + up * player::EYE_OFFSET, target);
    game.control(1, |controls| controls.fire = true);
    game.run(0.1);
    game.control(1, |controls| controls.fire = false);
    game.run(0.7);
    game.control(1, |controls| controls.weapon = Weapon::Shotgun);
    game.run(1.5);
    for (sound, times) in [
        (Sound::Rocket, [1, 1]),
        (Sound::Explosion, [1, 1]),
        (Sound::Hurt, [1, 0]),
        (Sound::Alarm, [1, 0]),
        (Sound::Hit, [0, 1]),
        (Sound::Draw, [0, 1]),
        (Sound::Ready, [0, 1]),
        (Sound::Charge, [0, 0]),
    ] {
        let heard = [0, 1].map(|machine| heard(&mut game, machine, sound));
        assert_eq!(heard, times, "{sound:?}");
    }
}

#[test]
fn the_host_sees_the_shots_of_others_and_they_see_the_hosts() {
    let mut game = Match::new(false, 1, BAD_WIFI);
    for shooter in 0..2 {
        game.control(shooter, |controls| controls.weapon = Weapon::Shotgun);
        game.run(1.5);
        let before = [game.shown(0).shots, game.shown(1).shots];
        game.control(shooter, |controls| controls.fire = true);
        game.run(1.5);
        game.control(shooter, |controls| controls.fire = false);
        game.run(0.5);
        for (machine, before) in before.into_iter().enumerate() {
            assert_eq!(game.shown(machine).shots - before, 2, "on {machine}");
        }
    }
}

/// You hit what you see, even if it's fast and the connection is bad: everyone is shown
/// where they are now, not where they were when their last message left.
/// With pellets that take a while, you have to aim ahead of them.
fn shoot_someone_flying_past(shooter: usize, pellet_speed: f32) {
    const SPEED: f32 = 30.0;
    let mut game = Match::new(false, 1, BAD_WIFI);
    let mut tuning = game.machines[0].world_mut().resource_mut::<Tuning>();
    tuning.shotgun_speed = pellet_speed;
    let names = ["Player 1", "Player 2"];
    let (me, target) = (names[shooter], names[1 - shooter]);
    let floor = test_map().start(0);
    game.control(1 - shooter, |controls| controls.boots = false);
    game.control(shooter, |controls| controls.weapon = Weapon::Shotgun);
    game.place(me, floor + Vec3::new(8.0, -0.9, 0.0), Vec3::ZERO);
    game.run(0.5);
    game.place(target, floor + Vec3::new(-12.0, 6.0, -6.0), Vec3::X * SPEED);
    game.run(0.6);

    let up = game.get::<Rotation>(shooter, me).unwrap().0 * Vec3::Y;
    let eye = game.whereabouts(shooter, me) + up * player::EYE_OFFSET;
    let at = game.whereabouts(shooter, target);
    println!(
        "{me} shoots at {:.1} m, {:.1} m after the start",
        at.distance(eye),
        at.x - floor.x + 12.0
    );
    let ahead = if pellet_speed > 0.0 {
        Vec3::X * SPEED * at.distance(eye) / pellet_speed
    } else {
        Vec3::ZERO
    };
    game.aim(shooter, eye, at + ahead);
    game.control(shooter, |controls| controls.fire = true);
    game.run(0.1);
    game.control(shooter, |controls| controls.fire = false);
    // Until the last pellet that missed is gone.
    game.run(1.0);

    let shown = [game.shown(0).clone(), game.shown(1).clone()];
    assert_eq!(shown[0].hurt, shown[1].hurt);
    let hits = shown[0].hurt.len();
    // Flying pellets don't all arrive in the same tick.
    assert!(hits == 1 || (pellet_speed > 0.0 && hits > 1), "{hits} hits");
    for machine in 0..2 {
        assert!(game.get::<InFlight>(machine, me).unwrap().0.is_empty());
    }
    let apart = (shown[0].pellets.iter().zip(&shown[1].pellets))
        .map(|(a, b)| a.distance(*b))
        .filter(|apart| *apart > 0.3)
        .count();
    let health = game.get::<Health>(0, target).unwrap().0;
    println!(
        "{me}: pellets at {pellet_speed} m/s, {hits} hits, {apart} of 12 differ, {health} health left"
    );
    assert!(health <= 60.0, "{health} health left");
    assert!(apart <= 2, "{apart} pellets ended up somewhere else");
}

#[test]
fn you_hit_what_you_see() {
    shoot_someone_flying_past(1, 0.0);
}

#[test]
fn flying_pellets_hit_on_a_bad_connection() {
    shoot_someone_flying_past(0, 120.0);
    shoot_someone_flying_past(1, 120.0);
}

#[test]
fn the_host_hits_what_it_sees() {
    shoot_someone_flying_past(0, 0.0);
}

/// Someone who joined empties a revolver and reloads it, and everyone counts the same.
#[test]
fn everyone_agrees_on_when_a_gun_is_reloaded() {
    let mut game = Match::new(false, 1, BAD_WIFI);
    let me = "Player 2";
    let since = game.tick(0);
    game.aim(1, Vec3::ZERO, Vec3::NEG_Y);
    game.control(1, |controls| {
        controls.weapon = Weapon::Revolver;
        controls.fire = true;
    });
    game.run_until("the magazine to be empty", |game| {
        [0, 1].iter().all(|i| {
            let gun = game.get::<Gun>(*i, me).unwrap();
            gun.reload.is_some()
        })
    });
    let guns = [0, 1].map(|i| game.get::<Gun>(i, me).unwrap());
    assert_eq!(guns[0], guns[1]);
    game.run(2.5);
    game.control(1, |controls| controls.fire = false);
    game.run(0.5);
    let guns = [0, 1].map(|i| game.get::<Gun>(i, me).unwrap());
    assert_eq!(guns[0], guns[1]);
    let shots = [0, 1].map(|i| {
        let fired = &game.shown(i).fired;
        fired.iter().filter(|(_, tick, _)| *tick >= since).count()
    });
    // More than a magazine holds.
    let magazine = Tuning::default().revolver_magazine as usize;
    assert!(shots[1] > magazine, "only {} shots", shots[1]);
    // The host is told everything, so it never guesses for long.
    assert!(shots[0].abs_diff(shots[1]) <= 2, "{shots:?} shots");
}

/// Rockets go in one by one, and shooting interrupts that.
#[test]
fn everyone_agrees_on_how_many_rockets_are_in() {
    let mut game = Match::new(false, 1, BAD_WIFI);
    let me = "Player 2";
    let guns = |game: &mut Match| [0, 1].map(|i| game.get::<Gun>(i, me).unwrap());
    let left = |gun: &Gun| {
        (gun.loaded(Weapon::RocketLauncher, &Tuning::default()))
            .unwrap()
            .0
    };
    game.aim(1, Vec3::ZERO, Vec3::Y);
    game.control(1, |controls| controls.fire = true);
    game.run_until("the launcher to be empty", |game| {
        guns(game).iter().all(|gun| gun.reload.is_some())
    });
    game.control(1, |controls| controls.fire = false);
    game.run_until("two rockets", |game| {
        guns(game).iter().all(|gun| left(gun) == 2)
    });
    let both = guns(&mut game);
    assert_eq!(both[0], both[1]);
    game.control(1, |controls| controls.fire = true);
    game.run_until("a shot", |game| left(&guns(game)[1]) == 1);
    game.control(1, |controls| controls.fire = false);
    game.run(1.5);
    let both = guns(&mut game);
    assert_eq!(both[0], both[1]);
    assert_eq!((left(&both[0]), both[0].reload), (1, None));
}

/// Whoever stays where they are isn't sent again and again, so a machine that got it wrong
/// can't count on being told. It has to notice that nothing changed.
#[test]
fn being_wrong_about_someone_who_stays_put_is_corrected() {
    for (dedicated, floating) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut game = Match::new(dedicated, 2, BAD_WIFI);
        let names = [game.own_name(1), game.own_name(2)];
        if floating {
            for machine in 1..=2 {
                game.control(machine, |controls| controls.boots = false);
            }
            // Or the boots would still pull for a moment after they're put there.
            game.run(0.3);
            for (machine, name) in names.iter().enumerate() {
                let at = Vec3::new(machine as f32 * 20.0, -100.0, 0.0);
                game.place(name, at, Vec3::ZERO);
            }
        }
        game.run(1.0);
        for who in &names {
            let player = game.find(1, who);
            let place = game.whereabouts(0, who);
            let world = game.machines[1].world_mut();
            let wrong = (player, place + Vec3::splat(2.0), Vec3::ZERO);
            world.resource_mut::<Moves>().0.push(wrong);
            game.run_until("the mistake", |game| {
                game.machines[1].world().resource::<Moves>().0.is_empty()
            });
            let off = |game: &Match| game.whereabouts(1, who).distance(place);
            assert!(off(&game) > 1.0, "it never got {who} wrong");
            game.run(1.0);
            let off = off(&game);
            assert!(
                off < 0.05,
                "still {off} m off about {who}, floating: {floating}"
            );
        }
    }
}

/// As many as the game is made for, all holding the trigger, on a server of their own.
#[test]
fn four_people_shooting_do_not_flood_the_network() {
    let measure = |tick_rate, (weapon, pellet_speed): (Option<Weapon>, f32)| {
        let mut game = Match::at(tick_rate, true, 4, BAD_WIFI);
        let mut tuning = game.machines[0].world_mut().resource_mut::<Tuning>();
        tuning.shotgun_speed = pellet_speed;
        // The worst case: many bullets, and nobody ever has to stop.
        tuning.revolver_delay = 0.14;
        tuning.shotgun_magazine = 0.0;
        tuning.revolver_magazine = 0.0;
        for guest in 1..=4 {
            game.place(
                &format!("Player {guest}"),
                test_map().start(guest),
                Vec3::ZERO,
            );
        }
        game.run(0.5);
        for guest in 1..=4 {
            // Up and away from everything else, so that nothing ends early. They don't always
            // join in the same order.
            let who = game.own_name(guest);
            let up = game.get::<Rotation>(0, &who).unwrap().0 * Vec3::Y;
            let out = game.whereabouts(0, &who) - test_map().middle;
            game.aim(guest, Vec3::ZERO, up + out.normalize());
            game.control(guest, |controls| {
                controls.fire = weapon.is_some();
                controls.weapon = weapon.unwrap_or_default();
            });
        }
        // Until as many are in flight as there can be.
        game.run(2.5);
        let count = |game: &Match, i: usize| *game.machines[i].world().resource::<Traffic>();
        let before = [0, 1, 2, 3, 4].map(|i| count(&game, i));
        let start = Instant::now();
        game.run(3.0);
        let seconds = start.elapsed().as_secs_f32();
        let in_flight: usize = (1..=4)
            .map(|guest| format!("Player {guest}"))
            .map(|who| game.get::<InFlight>(0, &who).unwrap().0.len())
            .sum();
        if weapon == Some(Weapon::Revolver) {
            let names = [1, 2, 3, 4].map(|guest| game.own_name(guest));
            // Each flies 160 m. Most of what four can have in flight at once.
            let tuning = game.machines[0].world().resource::<Tuning>();
            let each = 160.0 / tuning.revolver_speed / tuning.revolver_delay;
            assert!(
                in_flight as f32 > 4.0 * each * 0.75,
                "only {in_flight} bullets in flight from {names:?}"
            );
        }
        let rates = [0, 1, 2, 3, 4].map(|i| {
            let after = count(&game, i);
            let bytes = (after.bytes - before[i].bytes) as f32 / seconds / 1000.0;
            let packets = (after.packets - before[i].packets) as f32 / seconds;
            (bytes, packets)
        });
        println!(
            "{tick_rate} ticks, {weapon:?}, {in_flight} in flight, pellets at {pellet_speed} m/s: the server gets {:.1} kB/s in {:.0} \
             packets, a player {:.1} kB/s in {:.0}. Replays and replayed ticks: {:?}",
            rates[0].0,
            rates[0].1,
            rates[1].0,
            rates[1].1,
            game.replays(1)
        );
        // One for each step, and a few that the connection itself needs. Many bullets don't
        // fit into one.
        let packets = rates[1].1;
        assert!(
            weapon.is_some() || packets < STEPS as f32 * 1.2,
            "{packets} packets a second"
        );
        rates[1].0
    };
    let calm = measure(64, (None, 0.0));
    // Nobody moves, so hardly anything changes. It was 45 when all of it was sent anyway.
    assert!(calm < 30.0, "{calm} kB/s while nothing happens");
    let faster = measure(128, (None, 0.0));
    assert!(faster < 40.0, "{faster} kB/s while nothing happens");
    for case in [(Weapon::Revolver, 0.0), (Weapon::Shotgun, 120.0)] {
        let extra = measure(64, (Some(case.0), case.1)) - calm;
        println!("{extra:.1} kB/s more than when nobody shoots");
        // On a busy computer, this varies by 20.
        assert!(extra < 120.0, "{extra} kB/s more with {case:?}");
    }
}

/// What someone downloads in a full match: them and seven bots, who run, jump and shoot at each
/// other all the time. Most of it is everyone's keys and where everyone is.
#[test]
fn a_full_match_fits_through_a_slow_connection() {
    const SECONDS: f32 = 6.0;
    let mut game = Match::new(true, 1, BAD_WIFI);
    let world = game.machines[0].world_mut();
    for _ in 1..host::MOST_PLAYERS {
        world.run_system_cached(host::add_bot).unwrap();
    }
    game.run(3.0);
    let traffic = |game: &Match| *game.machines[1].world().resource::<Traffic>();
    let since = game.tick(0);
    let (before, start, replays) = (traffic(&game), Instant::now(), game.replays(1));
    game.run(SECONDS);
    let seconds = start.elapsed().as_secs_f32();
    let after = traffic(&game);
    let (own, others) = game.mistakes(since);
    let at = |off: &[f32], part: f32| off[((off.len() - 1) as f32 * part) as usize] * 1000.0;
    println!(
        "Off by, in mm, typical and 1 in 100: themselves {:.2} and {:.1}, others {:.2} and {:.1}",
        at(&own, 0.5),
        at(&own, 0.99),
        at(&others, 0.5),
        at(&others, 0.99),
    );
    let each = (after.bytes - before.bytes) as f32 / seconds / 1000.0;
    // Everyone works with the same rounded numbers, so nothing is lost on the way.
    assert!(at(&others, 0.5) < 0.1);
    println!(
        "{each:.1} kB/s in {:.0} packets a second. Replays and replayed ticks: {replays:?} to {:?}",
        (after.packets - before.packets) as f32 / seconds,
        game.replays(1),
    );
    assert!(each < 60.0, "{each} kB/s");
}

/// Bullets take a while to arrive, so whoever fires them has to aim ahead. What they see
/// has to be good enough for that.
#[test]
fn aiming_ahead_works_on_a_bad_connection() {
    const SPEED: f32 = 20.0;
    for shooter in 0..2 {
        let mut game = Match::new(false, 1, BAD_WIFI);
        let names = ["Player 1", "Player 2"];
        let (me, target) = (names[shooter], names[1 - shooter]);
        let floor = test_map().start(0);
        game.control(1 - shooter, |controls| controls.boots = false);
        game.control(shooter, |controls| controls.weapon = Weapon::Revolver);
        game.place(me, floor + Vec3::new(8.0, -0.9, 0.0), Vec3::ZERO);
        game.run(0.5);
        game.place(
            target,
            floor + Vec3::new(-14.0, 8.0, -22.0),
            Vec3::X * SPEED,
        );
        game.run(0.6);

        let up = game.get::<Rotation>(shooter, me).unwrap().0 * Vec3::Y;
        game.control(shooter, |controls| controls.fire = true);
        // A few bullets, with the aim corrected all the time, like a person would.
        for _ in 0..40 {
            let eye = game.whereabouts(shooter, me) + up * player::EYE_OFFSET;
            let at = game.whereabouts(shooter, target);
            let flight = at.distance(eye) / Tuning::default().revolver_speed;
            game.aim(shooter, eye, at + Vec3::X * SPEED * flight);
            game.run(0.02);
        }
        game.control(shooter, |controls| controls.fire = false);
        game.run(0.8);
        let shown = [game.shown(0).clone(), game.shown(1).clone()];
        println!(
            "{me}: {} bullets, {} hits, {} health left",
            shown[0].shots,
            shown[0].hurt.len(),
            game.get::<Health>(0, target).unwrap().0
        );
        assert_eq!(shown[0].hurt, shown[1].hurt);
        assert!(shown[0].hurt.len() * 4 >= shown[0].shots * 3);
    }
}

/// Once as the host, and once as someone who joined.
#[test]
fn everyone_sees_the_same_swing_on_a_bad_connection() {
    for swinger in 0..2 {
        let mut game = Match::new(false, 1, BAD_WIFI);
        let names = ["Player 1", "Player 2"];
        let me = names[swinger];
        game.control(swinger, |controls| controls.boots = false);
        game.run(0.3);
        let since = game.tick(0);
        game.place(me, Vec3::new(-14.0, -50.0, 0.0), Vec3::X * 35.0);
        game.run(0.3);
        let from = game.whereabouts(swinger, me);
        game.aim(swinger, from, Vec3::new(0.0, -29.0, 0.0));
        game.control(swinger, |controls| controls.grapple = true);
        game.run(0.5);
        let hooks = [0, 1].map(|i| game.get::<Grapple>(i, me).unwrap().hook.expect("no rope"));
        assert_eq!(hooks[0].since, hooks[1].since);
        assert!(hooks[0].at.distance(hooks[1].at) < 0.1, "{hooks:?}");
        game.run(0.2);
        game.control(swinger, |controls| controls.grapple = false);
        game.run(0.2);
        let velocity = game.get::<LinearVelocity>(0, me).unwrap().0;
        // Long enough for every correction to arrive.
        game.run(0.6);

        let (own, others) = game.mistakes(since);
        let all = if swinger == 0 { &others } else { &own };
        // Nobody but the host knows about being put somewhere else.
        let off = all[all.len() * 9 / 10];
        println!("{me}: {velocity:.1} after it, {off:.3} m off in the worst tenth");
        assert!(velocity.y > 20.0 && (velocity.length() - 35.0).abs() < 0.5);
        assert!(off < 0.05);
    }
}

#[test]
fn identical_shots_never_cause_a_replay() {
    for step in 0..1000 {
        let turn = step as f32 * 0.37;
        let aim = Quat::from_euler(EulerRot::YXZ, turn, turn * 0.3, turn * 0.7);
        let rocket = Volley::new(Weapon::RocketLauncher, Vec3::splat(turn), aim, 50.0, step);
        // What arrives on the other side gets rounded once more.
        let sent = Volley::new(rocket.weapon, rocket.start, rocket.aim, rocket.speed, step);
        assert_eq!(rocket, sent);
        let shots = InFlight(vec![rocket]);
        assert!(!shots_differ(&shots, &shots.clone()), "{rocket:?}");
    }
}

#[test]
fn the_hosts_settings_count_for_everyone() {
    let mut game = Match::new(false, 1, Trouble::default());
    let mut tuning = game.machines[0].world_mut().resource_mut::<Tuning>();
    tuning.jump_speed = 12.5;
    // This one only counts for the next match.
    tuning.tick_rate = 128.0;
    game.run(0.5);
    assert_eq!((game.ticks(0), game.ticks(1)), (64, 64));
    assert_eq!(
        game.machines[1].world().resource::<Tuning>().jump_speed,
        12.5
    );
}

#[test]
fn players_disappear_when_they_leave() {
    let mut game = Match::new(false, 2, Trouble::default());
    game.machines.pop();
    game.run_until("the others to notice", |game| {
        game.count::<With<Player>>(0) == 2 && game.count::<With<Player>>(1) == 2
    });
    // And when the host leaves, the guest is told.
    drop(game.machines.remove(0));
    game.run_until("the guest to notice", |game| {
        let status = game.machines[0].world().resource::<ConnectionStatus>();
        status.0.starts_with("Lost the connection")
    });
}

/// The other tests all join through 127.0.0.1, which lightyear treats differently.
#[test]
fn others_can_join_through_the_address_they_are_told() {
    let port = free_port();
    let Some(address) = own_address() else {
        println!("Not on a network, so there is nothing to test");
        return;
    };
    assert!(!address.is_loopback());
    let host = (address, port).into();
    let mut machines = vec![server(port, None, Trouble::default())];
    machines[0].update();
    machines.push(player(join(host), Trouble::default()));
    Match { machines }.run_until("the guest to join", |game| {
        game.count::<With<LocalPlayer>>(1) == 1
    });
}

/// Joins as the browser version does, but without a browser. Also returns the fingerprint.
fn join_like_a_browser(file: &Path) -> (App, String) {
    let text = std::fs::read_to_string(file).unwrap();
    let words: Vec<&str> = text.split('"').collect();
    let ["address", _, address, _, "fingerprint", _, fingerprint] = words[1..8] else {
        panic!("the page can't understand {text}");
    };
    let mode = Mode::Join {
        host: address.parse().unwrap(),
        way: Way::WebTransport {
            fingerprint: fingerprint.into(),
        },
        ticket: None,
        from: None,
    };
    (player(mode, Trouble::default()), fingerprint.into())
}

#[test]
fn browsers_join_the_same_match_and_a_new_certificate_bothers_nobody() {
    let port = free_port();
    let folder = std::env::temp_dir().join(format!("orbifrag-test-{port}"));
    let browsers = Browsers {
        file: Some(folder.join("server.json")),
        renew_after: Duration::from_secs(1),
        ..Browsers::new(Ipv4Addr::LOCALHOST, port)
    };
    let file = browsers.file.clone().unwrap();
    let mut machines = vec![server(port, Some(browsers), Trouble::default())];
    machines[0].update();
    let host = (Ipv4Addr::LOCALHOST, port).into();
    machines.push(player(join(host), Trouble::default()));
    let (browser, first_fingerprint) = join_like_a_browser(&file);
    machines.push(browser);
    let mut game = Match { machines };
    let everyone = |game: &mut Match| (0..3).all(|i| game.count::<With<Player>>(i) == 2);
    game.run_until("both to join", everyone);
    game.run(1.0);

    let since = game.tick(0);
    for machine in 1..3 {
        game.control(machine, |controls| {
            controls.movement = Vec2::Y;
            controls.fire = true;
        });
    }
    game.run(2.0);
    for machine in 1..3 {
        game.control(machine, |controls| controls.fire = false);
    }
    game.run(1.0);
    let (own, others) = game.mistakes(since);
    let worst = (*own.last().unwrap(), *others.last().unwrap());
    println!("at worst, {worst:?} m off about yourself and others");
    assert!(own.len() > 200 && worst.0 < 0.05 && worst.1 < 1.5);
    let shots = [0, 1, 2].map(|i| game.shown(i).shots);
    assert!(shots[0] > 4 && shots == [shots[0]; 3], "{shots:?} shots");
    // The certificate is old by now, but someone still depends on it.
    let fingerprint = |file: &Path| join_like_a_browser(file).1;
    assert_eq!(fingerprint(&file), first_fingerprint);

    // The browser is closed without saying goodbye.
    game.machines.pop();
    game.run_until("the one who left to be gone", |game| {
        (0..2).all(|i| game.count::<With<Player>>(i) == 1)
    });
    game.run_until("a new certificate", |_| {
        fingerprint(&file) != first_fingerprint
    });
    let (browser, _) = join_like_a_browser(&file);
    game.machines.push(browser);
    game.run_until("the next browser to join", everyone);

    // It leaves and comes back, without loading the page again.
    let mode = game.machines[2].world().resource::<Mode>().clone();
    for (next, players) in [(Mode::Menu, 1), (mode, 2)] {
        let mut switch = game.machines[2].world_mut().resource_mut::<Switch>();
        switch.to(next);
        game.run_until("the server to notice", |game| {
            game.count::<With<Player>>(0) == players
        });
    }
    game.run_until("the browser to be back", everyone);
    let status = &game.machines[1].world().resource::<ConnectionStatus>().0;
    assert_eq!(status, "", "the one who never left");
    std::fs::remove_dir_all(folder).unwrap();
}

/// A server with a key of its own lets in only those with a ticket it made: not those with the
/// key everyone knows, nor those with another server's. As on the public server.
#[test]
fn only_those_with_a_ticket_get_in() {
    let port = free_port();
    let host = (Ipv4Addr::LOCALHOST, port).into();
    let browsers = (Ipv4Addr::LOCALHOST, port + 1).into();
    let tokens = Tokens::new(host, browsers).unwrap();
    let elsewhere = Tokens::new(host, browsers).unwrap();
    let keyed = machine(DedicatedServer {
        port,
        browsers: None,
        trouble: default(),
        key: tokens.key(),
        map: None,
    });
    let with = |ticket| Mode::Join {
        host,
        way: Way::Udp,
        ticket: Some(ticket),
        from: None,
    };
    // Asked for the way the desktop game does, without HTTPS.
    let website = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url = format!(
        "http://{}/browsers/token?udp",
        website.local_addr().unwrap()
    );
    tokens.clone().serve(website);
    let crate::website::Answer::Ticket(asked, None) = crate::website::ask(&url) else {
        panic!("no ticket from {url}");
    };
    assert_eq!(asked.address, host);
    let mut game = Match {
        machines: vec![
            keyed,
            player(with(asked), default()),
            player(join(host), default()),
            player(with(elsewhere.ticket(false).unwrap()), default()),
            player(with(tokens.ticket(false).unwrap()), default()),
        ],
    };
    game.run_until("those with tickets to join", |game| {
        game.count::<With<Player>>(0) == 2
            && [1, 4]
                .iter()
                .all(|&i| game.count::<With<LocalPlayer>>(i) == 1)
    });
    game.run(3.0);
    assert_eq!(game.count::<With<Player>>(0), 2);
    // Neither is told why, but whoever came without a ticket hears where to get one.
    let status = |game: &Match, machine: usize| {
        let status = game.machines[machine]
            .world()
            .resource::<ConnectionStatus>();
        status.0.clone()
    };
    game.run_until("the outsiders to give up", |game| {
        [2, 3]
            .iter()
            .all(|&i| status(game, i).starts_with("Can't join"))
    });
    assert!(status(&game, 2).contains("website"));
    assert!(!status(&game, 3).contains("website"));
    for outsider in [2, 3] {
        assert_eq!(
            game.count::<With<LocalPlayer>>(outsider),
            0,
            "machine {outsider}"
        );
        assert_eq!(
            game.count::<With<Player>>(outsider),
            0,
            "machine {outsider}"
        );
    }
}

/// What a room does (the server's `room.rs`): it starts on any map, and when it has to stop,
/// everyone hears why and leaves by themselves.
#[test]
fn a_room_starts_on_its_map_and_says_goodbye() {
    let port = free_port();
    let room = machine(DedicatedServer {
        port,
        browsers: None,
        trouble: default(),
        key: default(),
        map: Some("leviathan".into()),
    });
    let host = (Ipv4Addr::LOCALHOST, port).into();
    let mut game = Match {
        machines: vec![
            room,
            player(join(host), default()),
            player(join(host), default()),
        ],
    };
    game.run_until("both to join", |game| {
        (0..3).all(|i| game.count::<With<Player>>(i) == 2)
    });
    game.run(0.5);
    for machine in &mut game.machines {
        let world = machine.world_mut();
        assert_eq!(*world.resource::<Map>(), maps::built_in()[2].map);
        let ballot = world.query::<&Ballot>().single(world).unwrap();
        assert_eq!(&*ballot.title, "Leviathan");
    }

    let anyone = |game: &mut Match| {
        let world = game.machines[0].world_mut();
        world.run_system_cached(host::is_connected).unwrap()
    };
    assert!(anyone(&mut game));
    host::say_goodbye(game.machines[0].world_mut(), "Closing for tonight.");
    game.run_until("everyone to leave", |game| !anyone(game));
    game.run(0.2);
    for guest in 1..3 {
        let status = game.machines[guest].world().resource::<ConnectionStatus>();
        assert_eq!(status.0, "Closing for tonight.");
        assert_eq!(game.count::<With<LocalPlayer>>(guest), 0);
    }
}

/// The real server program with its doorman, and nine people who press "Play online".
/// `cargo build --bin orbifrag-server`, then `cargo test -p orbifrag -- --ignored nine_people`.
#[test]
#[ignore = "needs the server program"]
fn nine_people_fill_two_rooms() {
    use crate::website::{Answer, ask};
    use std::process::{Command, Stdio};

    /// Also when something goes wrong in here.
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    // For two rooms.
    let port = loop {
        let port = free_port();
        if free_port() == port + 2 {
            break port;
        }
    };
    let folder = std::env::temp_dir().join(format!("orbifrag-nine-{port}"));
    std::fs::create_dir_all(&folder).unwrap();
    let settings = "bots = 0\nrooms_min = 1\nrooms_max = 2";
    std::fs::write(folder.join("server.toml"), settings).unwrap();
    let program = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../target/debug/orbifrag-server"
    );
    let server = Command::new(program)
        .args(["browsers", "127.0.0.1", "--port", &port.to_string()])
        .current_dir(&folder)
        .stdin(Stdio::null())
        .stderr(std::fs::File::create(folder.join("log")).unwrap())
        .spawn()
        .unwrap();
    let mut server = Server(server);
    let site = format!("http://127.0.0.1:{}/browsers", port + 2);
    let list = || {
        let mut answer = ureq::get(&format!("{site}/rooms")).call().unwrap();
        answer.body_mut().read_to_string().unwrap()
    };
    let mut game = Match { machines: vec![] };
    let ticket = |query: &str| {
        for _ in 0..100 {
            match ask(&format!("{site}/token?udp{query}")) {
                Answer::Ticket(ticket, room) => return Ok((ticket, room.unwrap())),
                Answer::NoWebsite => std::thread::sleep(Duration::from_millis(20)),
                problem => return Err(problem),
            }
        }
        panic!("no answer from {site}");
    };
    let mut ports = Vec::new();
    // Asking before anyone has joined, so the doorman has to remember who's on the way.
    for _ in 0..9 {
        let (ticket, _) = ticket("").unwrap();
        ports.push(ticket.address.port());
        game.machines.push(player(
            Mode::Join {
                host: ticket.address,
                way: Way::Udp,
                ticket: Some(ticket),
                from: None,
            },
            default(),
        ));
    }
    assert_eq!(ports[..8], [port; 8]);
    assert_eq!(ports[8], port + 2);
    game.run_until("everyone to play", |game| {
        (0..9).all(|i| game.count::<With<LocalPlayer>>(i) == 1)
    });
    game.run_until("the list to know", |_| {
        let list = list();
        list.contains("\"people\": 8,") && list.contains("\"people\": 1,")
    });
    assert_eq!(game.count::<With<Player>>(0), 8);
    assert_eq!(game.count::<With<Player>>(8), 1);
    println!("{}", list());
    assert_eq!(ticket("&room=ceres"), Err(Answer::Full));
    let (second, room) = ticket("&room=vesta").unwrap();
    assert_eq!((second.address.port(), room.as_str()), (port + 2, "Vesta"));

    let stopped = Command::new("sh")
        .args(["-c", &format!("kill -INT {}", server.0.id())])
        .status();
    assert!(stopped.unwrap().success());
    game.run_until("everyone to hear it", |game| {
        (0..9).all(|i| {
            let status = game.machines[i].world().resource::<ConnectionStatus>();
            status.0.contains("restarting")
        })
    });
    assert!(server.0.wait().unwrap().success());
    std::fs::remove_dir_all(folder).unwrap();
}

/// Someone who closes the game and comes back is there twice for a few seconds.
#[test]
fn coming_back_alone_does_not_start_a_match() {
    let port = free_port();
    let host = (Ipv4Addr::LOCALHOST, port).into();
    let mut game = Match {
        machines: vec![server(port, None, Trouble::default())],
    };
    let phase = |game: &mut Match| {
        let world = game.machines[0].world_mut();
        *world.query::<&Phase>().single(world).unwrap()
    };
    let mut tuning = game.machines[0].world_mut().resource_mut::<Tuning>();
    tuning.lives = 20.0;
    game.step();
    game.machines.push(player(join(host), Trouble::default()));
    game.run_until("the first to join", |game| {
        game.count::<With<Player>>(1) == 1
    });
    game.run(2.0);
    assert_eq!(phase(&mut game), Phase::Waiting);

    // Without saying goodbye.
    game.machines.pop();
    game.machines.push(player(join(host), Trouble::default()));
    game.run_until("them to be there twice", |game| {
        game.count::<With<Player>>(0) == 2
    });
    game.run_until("the old one to be gone", |game| {
        assert_eq!(phase(game), Phase::Waiting);
        game.count::<With<Player>>(0) == 1
    });
    game.machines.push(player(join(host), Trouble::default()));
    game.run_until("the match to begin with two", |game| {
        matches!(phase(game), Phase::Countdown { .. })
    });
}

#[test]
fn joining_nobody_says_so() {
    let host = (Ipv4Addr::LOCALHOST, 9).into();
    let mut game = Match {
        machines: vec![player(join(host), Trouble::default())],
    };
    game.run_until("the guest to give up", |game| {
        let status = game.machines[0].world().resource::<ConnectionStatus>();
        status.0.starts_with("Can't join")
    });
}

/// Three players fight without a break on a bad connection. Takes 45 seconds, so it only
/// runs when asked: `cargo test --features dev long_fight -- --ignored --nocapture`
#[test]
#[ignore = "takes 45 seconds"]
fn a_long_fight_stays_fair_and_fast() {
    fight_for_long(64, 0.0);
}

#[test]
#[ignore = "takes 45 seconds"]
fn a_long_fight_with_flying_pellets_does_too() {
    fight_for_long(64, 120.0);
}

#[test]
#[ignore = "takes 45 seconds"]
fn a_long_fight_at_128_ticks_does_too() {
    fight_for_long(128, 120.0);
}

fn fight_for_long(tick_rate: u32, pellet_speed: f32) {
    const ROUNDS: usize = 150;
    let mut game = Match::at(tick_rate, false, 2, BAD_WIFI);
    let mut tuning = game.machines[0].world_mut().resource_mut::<Tuning>();
    tuning.shotgun_speed = pellet_speed;
    // They switch weapons every second and a half. If that took up most of the time and
    // cancelled every reload, everyone would soon stand there with nothing to shoot.
    tuning.weapon_switch = 0.2;
    tuning.rocket_reload = 0.5;
    tuning.shotgun_reload = 0.5;
    tuning.revolver_reload = 0.5;
    let names = ["Player 1", "Player 2", "Player 3"];
    let since = game.tick(0);
    let mut costs = Vec::new();
    let mut entities = Vec::new();
    for round in 0..ROUNDS {
        for me in 0..3 {
            let n = round + me;
            let target = names[(me + 1 + n / 7 % 2) % 3];
            let (from, to) = (
                game.whereabouts(me, names[me]),
                game.whereabouts(me, target),
            );
            game.aim(me, from, to);
            game.control(me, |controls| {
                controls.movement = [Vec2::Y, Vec2::ONE, Vec2::NEG_X, Vec2::NEG_Y][n % 4];
                controls.jump = n.is_multiple_of(3);
                controls.boots = !n.is_multiple_of(11);
                controls.pak = n % 6 == 1;
                controls.grapple = n % 7 > 3;
                controls.reload = n % 17 == 5;
                controls.weapon = Weapon::ALL[n / 5 % 3];
                controls.fire = true;
            });
        }
        let start = Instant::now();
        let mut busy = [Duration::ZERO; 3];
        while start.elapsed().as_secs_f32() < 0.3 {
            for (machine, busy) in game.machines.iter_mut().zip(&mut busy) {
                let start = Instant::now();
                machine.update();
                *busy += start.elapsed();
            }
            sleep(Duration::from_millis(2));
        }
        costs.push(busy.map(|busy| busy.as_secs_f32() / 0.3 * 100.0));
        entities.push([0, 1, 2].map(|i| game.machines[i].world().entities().len()));
    }
    for me in 0..3 {
        game.control(me, |controls| controls.fire = false);
    }
    game.run(2.0);

    let (own, others) = game.mistakes(since);
    let at = |sorted: &[f32], part: f32| sorted[((sorted.len() - 1) as f32 * part) as usize];
    for (who, off) in [("yourself", &own), ("others", &others)] {
        println!(
            "m off about {who}: {:.3} typically, {:.3} in the worst 10%, {:.3} in the worst 1%, \
             {:.3} at worst",
            at(off, 0.5),
            at(off, 0.9),
            at(off, 0.99),
            at(off, 1.0)
        );
    }
    for i in 0..3 {
        let average = |part: &[[f32; 3]]| part.iter().map(|c| c[i]).sum::<f32>() / 30.0;
        println!(
            "machine {i}: busy {:.1}% of the time at first, {:.1}% at the end, {} then {} \
             entities, replays and replayed ticks {:?}",
            average(&costs[..30]),
            average(&costs[ROUNDS - 30..]),
            entities[29][i],
            entities[ROUNDS - 1][i],
            game.replays(i)
        );
        let shown = game.shown(i);
        println!(
            "  shown: {} shots, {} explosions, {} hits, {} kills",
            shown.shots,
            shown.explosions.len(),
            shown.hurt.len(),
            shown.hurt.iter().filter(|(_, _, killed)| *killed).count()
        );
    }
    println!("late inputs: {:?}", game.late_inputs(since));
    for i in 1..3 {
        let (truth, shown) = (&game.shown(0).explosions, &game.shown(i).explosions);
        let place = |list: &[(String, u32, Vec3)], who: &str, when: u32| {
            list.iter()
                .find(|it| it.0 == who && it.1 == when)
                .map(|it| it.2)
        };
        for (who, when, at) in shown {
            match place(truth, who, *when) {
                None => println!("machine {i}: extra explosion of {who}, fired at {when}, {at}"),
                Some(real) if real.distance(*at) > 1.0 => {
                    println!(
                        "machine {i}: explosion of {who}, fired at {when}, {:.1} m off",
                        real.distance(*at)
                    );
                }
                Some(_) => {}
            }
        }
        for (who, when, _) in truth {
            if place(shown, who, *when).is_none() {
                println!("machine {i}: never saw the explosion of {who}, fired at {when}");
            }
        }
    }
    assert_eq!(game.shown(0).hurt, game.shown(1).hurt);
    assert_eq!(game.shown(0).hurt, game.shown(2).hurt);
    assert!(at(&own, 0.5) < 0.02 && at(&others, 0.5) < 0.1);
    for i in 1..3 {
        let (truth, shown) = (&game.shown(0).fired, &game.shown(i).fired);
        let missed = truth.iter().filter(|it| !shown.contains(it)).count();
        let extra = shown.iter().filter(|it| !truth.contains(it));
        // Until others hear that someone let go of the trigger, reloaded or switched
        // weapons, they can only guess that nothing changed. That's one or two bullets.
        let (guessed, wrong): (Vec<_>, Vec<_>) =
            extra.partition(|(who, tick, _)| game.just_changed_their_mind(who, *tick));
        println!(
            "machine {i}: {} shots guessed wrong, {wrong:?} for no reason, {missed} never seen",
            guessed.len()
        );
        assert!(wrong.len().max(missed) <= truth.len() / 50);
        // Each of the three switches every fifth round, and it can take two bullets to hear.
        assert!(guessed.len() <= ROUNDS / 5 * 3 * 2);
    }
    // Corrections should come from surprises, not from a check that's never satisfied.
    let replays = game.replays(1).0 as f32 / (ROUNDS as f32 * 0.3);
    assert!(replays < 20.0, "{replays} replays per second");
}

/// How far apart two machines were about anyone, over the last second and a half.
fn apart(game: &Match, a: usize, b: usize) -> f32 {
    let trace = |i: usize| &game.machines[i].world().resource::<Trace>().0;
    let newest = game.tick(a).min(game.tick(b)) - game.ticks(a) / 2;
    let mut worst: f32 = 0.0;
    for tick in newest - game.ticks(a)..newest {
        let (there, here) = (&trace(a)[&tick], &trace(b)[&tick]);
        assert_eq!(there.len(), here.len(), "on tick {tick}");
        for (name, place) in there {
            worst = worst.max(place.distance(here[name]));
        }
    }
    worst
}

/// Everything a menu allows, one after the other, in the same running game.
#[test]
fn one_game_can_play_many_matches() {
    let port = free_port();
    let address = (Ipv4Addr::LOCALHOST, port).into();
    let own_port = free_port();
    let mut game = Match {
        machines: vec![
            server(port, None, Trouble::default()),
            player(Mode::Menu, Trouble::default()),
            player(join(address), Trouble::default()),
        ],
    };
    // The server's settings differ, to see that they don't stay behind.
    let own = endless();
    let theirs = Tuning {
        run_speed: 12.0,
        tick_rate: 128.0,
        ..endless()
    };
    game.machines[0].insert_resource(theirs.clone());
    let go = |game: &mut Match, mode: Mode| {
        let mut switch = game.machines[1].world_mut().resource_mut::<Switch>();
        switch.to(mode);
        // It should be gone before the new one starts.
        game.run_until("the old match to end", |game| {
            let world = game.machines[1].world();
            !world.resource::<Switch>().is_waiting()
        });
    };
    let tuning = |game: &Match| game.machines[1].world().resource::<Tuning>().clone();
    let run_about = |game: &mut Match| {
        game.control(1, |controls| controls.movement = Vec2::Y);
        game.run(0.5);
        game.control(1, |controls| controls.movement = Vec2::X);
        game.run(1.6);
    };

    game.run(0.5);
    assert_eq!(game.count::<With<Player>>(1), 0, "in the menu");
    go(&mut game, Mode::Solo);
    game.run_until("the dummies", |game| game.count::<With<Player>>(1) == 7);

    for round in 0..3 {
        go(&mut game, join(address));
        game.run_until("both to be in", |game| {
            (0..3).all(|i| game.count::<With<Player>>(i) == 2)
        });
        game.run(1.0);
        assert_eq!(tuning(&game), theirs);
        assert_eq!((game.ticks(0), game.ticks(1)), (128, 128));
        assert_eq!(game.count::<With<LocalPlayer>>(1), 1);
        run_about(&mut game);
        let off = apart(&game, 0, 1);
        assert!(off < 0.05, "{off} m apart in round {round}");

        // Leaving frees the place at once, instead of after a few seconds of silence.
        go(&mut game, Mode::Menu);
        assert_eq!(game.count::<With<Player>>(1), 0, "after leaving");
        assert_eq!(tuning(&game), own);
        assert_eq!(game.ticks(1), 64);
        game.run(0.5);
        assert_eq!(game.count::<With<Player>>(0), 1, "still on the server");
    }

    // From a guest to a host, for the one who was at the server until now.
    go(&mut game, Mode::Host { port: own_port });
    let world = game.machines[2].world_mut();
    let own_address = (Ipv4Addr::LOCALHOST, own_port).into();
    world.resource_mut::<Switch>().to(join(own_address));
    game.run_until("the guest", |game| {
        (1..3).all(|i| game.count::<With<Player>>(i) == 2)
    });
    game.run(1.0);
    run_about(&mut game);
    let off = apart(&game, 1, 2);
    assert!(off < 0.05, "{off} m apart when hosting");
    assert_eq!((game.ticks(1), game.ticks(2)), (64, 64));
    assert_eq!(game.count::<With<Player>>(0), 0, "on the empty server");

    // The host leaves. The same port can be used again right away.
    go(&mut game, Mode::Menu);
    game.run(0.5);
    let status = game.machines[2].world().resource::<ConnectionStatus>();
    assert!(status.0.starts_with("Lost the connection"), "{status:?}");
    go(&mut game, Mode::Host { port: own_port });
    let world = game.machines[2].world_mut();
    world.resource_mut::<Switch>().to(join(own_address));
    game.run_until("the guest again", |game| {
        (1..3).all(|i| game.count::<With<Player>>(i) == 2)
    });
}

/// Two guests on a bad connection play a match against the host, and a rematch.
#[test]
fn a_whole_match_goes_the_same_for_everyone() {
    let mut game = Match::new(false, 2, BAD_WIFI);
    let phase = |game: &mut Match, i: usize| {
        let world = game.machines[i].world_mut();
        *world.query::<&Phase>().single(world).unwrap()
    };
    game.machines[0].insert_resource(Tuning {
        lives: 1.0,
        countdown: 1.0,
        results_delay: 1.5,
        respawn_delay: 0.2,
        ..endless()
    });
    for machine in 0..3 {
        game.control(machine, |controls| controls.movement = Vec2::Y);
    }
    let names = ["Player 1", "Player 2", "Player 3"];
    for round in 0..2 {
        game.run_until("the match to begin everywhere", |game| {
            (0..3).all(|i| matches!(phase(game, i), Phase::Playing { .. }))
        });
        let Phase::Playing { began_at, .. } = phase(&mut game, 0) else {
            unreachable!()
        };
        game.run(1.0);
        // Everyone moved to their starting place on that very tick, on every machine.
        for name in names {
            let at = |i: usize, tick: u32| {
                let trace = &game.machines[i].world().resource::<Trace>().0;
                trace[&tick][name]
            };
            let place = at(0, began_at);
            // Another one in the second round, as nobody votes.
            let map = game.machines[0].world().resource::<Map>();
            assert_eq!(*map == test_map(), round == 0);
            let nearest = (0..8).map(|n| map.start(n).distance(place));
            assert!(nearest.fold(f32::MAX, f32::min) < 0.3, "{name} at {place}");
            for i in 1..3 {
                let (before, then) = (at(i, began_at - 1), at(i, began_at));
                assert!(before.distance(at(0, began_at - 1)) < 0.1, "{name} on {i}");
                assert!(
                    then.distance(place) < 0.05,
                    "{name} on {i} in round {round}"
                );
            }
            for i in 0..3 {
                let score = game.get::<Score>(i, name).unwrap();
                assert_eq!((score.lives, score.kills), (1, 0), "{name} on {i}");
            }
        }
        // Two get lost in space, which leaves one.
        for name in ["Player 1", "Player 3"] {
            game.place(name, Vec3::Y * 5000.0, Vec3::ZERO);
            game.run(0.3);
        }
        game.run_until("the results everywhere", |game| {
            (0..3).all(|i| matches!(phase(game, i), Phase::Results { .. }))
        });
        game.run(0.3);
        for i in 0..3 {
            for (name, lives) in names.into_iter().zip([0, 1, 0]) {
                assert_eq!(game.get::<Score>(i, name).unwrap().lives, lives, "on {i}");
                let out = game.get::<Dead>(i, name).is_some();
                assert_eq!(out, lives == 0, "{name} on {i}");
            }
        }
    }
}

/// Everyone votes while the results show, on a bad connection, and one of them leaves. The map
/// that wins is one that only the host has.
#[test]
fn everyone_votes_for_the_next_map() {
    use lightyear::prelude::{Client, MessageSender};
    use orbifrag_core::{
        net::{Vote, VoteChannel},
        vote::Ballot,
    };

    let mut game = Match::new(false, 3, BAD_WIFI);
    let ballot = |game: &mut Match, i: usize| {
        let world = game.machines[i].world_mut();
        world.query::<&Ballot>().single(world).unwrap().clone()
    };
    let vote = |game: &mut Match, i: usize, map: u8| {
        let world = game.machines[i].world_mut();
        let mut senders = world.query_filtered::<&mut MessageSender<Vote>, With<Client>>();
        for mut sender in senders.iter_mut(world) {
            sender.send::<VoteChannel>(Vote { map });
        }
    };
    let votes = |ballot: &Ballot| -> Vec<u8> { ballot.choices.iter().map(|it| it.votes).collect() };
    // After all of the game's own that have room for four.
    let at_pit = (maps::built_in().iter())
        .filter(|it| it.places() >= 4)
        .count();
    let expected = |third: u8, pit: u8| {
        let mut votes = vec![0; at_pit + 1];
        (votes[2], votes[at_pit]) = (third, pit);
        votes
    };
    let own = test_map();
    let pit = maps::built_in().remove(1).map;
    let folder = std::env::temp_dir().join(format!("orbifrag-vote-{}", std::process::id()));
    std::fs::create_dir_all(folder.join(maps::FOLDER)).unwrap();
    let text = "title = \"The Pit\"\n".to_owned() + include_str!("../../maps/slingshot.toml");
    let text = text.replacen("title = \"Slingshot\"\n", "", 1);
    std::fs::write(folder.join(maps::FOLDER).join("pit.toml"), text).unwrap();
    std::fs::write(folder.join("map.toml"), orbifrag_core::map::FOR_TESTS).unwrap();
    let world = game.machines[0].world_mut();
    world.insert_resource(maps::Files::new(&folder, vec![]));
    world.run_system_cached(maps::follow_files).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    game.machines[0].insert_resource(Tuning {
        lives: 1.0,
        countdown: 1.5,
        results_delay: 3.0,
        ..endless()
    });
    game.run_until("the match to begin", |game| {
        let world = game.machines[0].world_mut();
        let phase = *world.query::<&Phase>().single(world).unwrap();
        // Too early to count.
        matches!(phase, Phase::Playing { .. })
    });
    vote(&mut game, 1, 3);
    game.run(0.3);
    let early = ballot(&mut game, 0);
    assert_eq!((&*early.title, early.choices), ("Arch", vec![]));
    for name in ["Player 1", "Player 2", "Player 3"] {
        game.place(name, Vec3::Y * 5000.0, Vec3::ZERO);
    }
    game.run_until("the vote everywhere", |game| {
        (0..4).all(|i| ballot(game, i).open)
    });
    let last = ballot(&mut game, 3).choices.pop().unwrap();
    assert_eq!((&*last.title, last.votes), ("The Pit", 0));
    vote(&mut game, 0, at_pit as u8);
    vote(&mut game, 1, 2);
    vote(&mut game, 2, 2);
    vote(&mut game, 3, 200);
    game.run_until("the votes", |game| {
        (0..4).all(|i| votes(&ballot(game, i)) == expected(2, 1))
    });
    // Someone changes their mind, and someone leaves.
    vote(&mut game, 1, at_pit as u8);
    let mut switch = game.machines[2].world_mut().resource_mut::<Switch>();
    switch.to(Mode::Menu);
    game.run_until("the change", |game| {
        [0, 1, 3]
            .iter()
            .all(|i| votes(&ballot(game, *i)) == expected(0, 2))
    });
    game.run_until("the new map everywhere", |game| {
        [0, 1, 3].iter().all(|i| {
            let ballot = ballot(game, *i);
            let map = game.machines[*i].world().resource::<Map>();
            !ballot.open && &*ballot.title == "The Pit" && *map == pit
        })
    });
    game.run_until("the next match", |game| {
        let world = game.machines[3].world_mut();
        let phase = *world.query::<&Phase>().single(world).unwrap();
        matches!(phase, Phase::Playing { .. })
    });
    game.run(0.3);
    // On screen too, without gliding there from the last map.
    let world = game.machines[0].world_mut();
    let names: Vec<String> = (world.query_filtered::<&Name, With<Player>>())
        .iter(world)
        .map(Name::to_string)
        .collect();
    assert_eq!(names.len(), 3);
    for name in &names {
        for i in [0, 1, 3] {
            let at = game.get::<Position>(i, name).unwrap().0;
            let near = (0..pit.starts.len()).map(|n| pit.start(n).distance(at));
            let off = near.fold(f32::MAX, f32::min);
            assert!(off < 0.5, "{name} is {off} m from a start on {i}");
        }
    }
    // Whoever hosted has their own map again after leaving.
    let mut switch = game.machines[0].world_mut().resource_mut::<Switch>();
    switch.to(Mode::Solo);
    game.run_until("their own map", |game| {
        *game.machines[0].world().resource::<Map>() == own
    });
}

fn ballot(game: &mut Match, machine: usize) -> Ballot {
    let world = game.machines[machine].world_mut();
    world.query::<&Ballot>().single(world).unwrap().clone()
}

/// Votes as someone does who types `/3`: by the title of the map.
fn vote_for(game: &mut Match, machine: usize, title: &str) {
    use lightyear::prelude::{Client, MessageSender};
    use orbifrag_core::net::{Vote, VoteChannel};

    let choices = ballot(game, machine).choices;
    let map = choices.iter().position(|it| &*it.title == title).unwrap() as u8;
    let world = game.machines[machine].world_mut();
    let mut senders = world.query_filtered::<&mut MessageSender<Vote>, With<Client>>();
    for mut sender in senders.iter_mut(world) {
        sender.send::<VoteChannel>(Vote { map });
    }
}

/// Two of three type `/rtv` during a match, on a bad connection, and everyone goes to the map
/// that wins at once.
#[test]
fn half_of_the_players_can_leave_a_map_during_a_match() {
    let mut game = Match::new(false, 2, BAD_WIFI);
    game.machines[0].insert_resource(Tuning {
        lives: 5.0,
        countdown: 0.5,
        ..endless()
    });
    let phase = |game: &mut Match, i: usize| {
        let world = game.machines[i].world_mut();
        *world.query::<&Phase>().single(world).unwrap()
    };
    game.run_until("the match to begin", |game| {
        (0..3).all(|i| matches!(phase(game, i), Phase::Playing { .. }))
    });
    let first = phase(&mut game, 0);
    let heard = |game: &Match, i: usize| -> Vec<String> {
        let heard = &game.machines[i].world().resource::<Heard>().0;
        heard.iter().map(|it| it.text.clone()).collect()
    };
    say(&mut game, 1, "/rtv");
    let name = game.own_name(1);
    let asks = format!("{name} wants another map: 1 of 2. Type /rtv if you do too.");
    game.run_until("everyone to hear it", |game| {
        (0..3).all(|i| heard(game, i) == [asks.as_str()])
    });
    // The same one again changes nothing, and only they hear so.
    say(&mut game, 1, "/rtv");
    game.run_until("the answer", |game| heard(game, 1).len() == 2);
    assert_eq!(heard(&game, 1)[1], "You did already. It takes 1 more.");
    assert!(!ballot(&mut game, 0).open);
    say(&mut game, 0, "/RTV");
    game.run_until("the vote everywhere", |game| {
        (0..3).all(|i| ballot(game, i).open)
    });
    for i in 0..3 {
        let ballot = ballot(&mut game, i);
        assert!(!ballot.takes_keys(), "the numbers are for weapons");
        assert!(ballot.choices.iter().any(|it| *it.title == *ballot.title));
        assert!(ballot.choices.iter().all(|it| it.players.is_none()));
    }
    assert_eq!(phase(&mut game, 1), first, "the match goes on");
    vote_for(&mut game, 0, "Shoal");
    vote_for(&mut game, 1, "Arch");
    vote_for(&mut game, 2, "Shoal");
    let shoal = maps::built_in().remove(3).map;
    game.run_until("a new match on the new map", |game| {
        (0..3).all(|i| {
            let on = *game.machines[i].world().resource::<Map>() == shoal;
            let phase = phase(game, i);
            on && phase != first && matches!(phase, Phase::Playing { .. })
        })
    });
    say(&mut game, 2, "/rtv");
    game.run_until("the answer", |game| {
        (heard(game, 2).last()).is_some_and(|it| it.starts_with("There was a vote just now."))
    });
    let said = [&heard(&game, 0)[..], &heard(&game, 2)[..]].concat();
    assert!(said.iter().all(|it| !it.starts_with('/')), "{said:?}");
    say(&mut game, 2, "/dance");
    game.run_until("the answer", |game| {
        (heard(game, 2).last()).is_some_and(|it| it.starts_with("There's no /dance."))
    });
}

/// The server keeps it at four. On a map for two, that's one bot for one person.
#[test]
fn bots_leave_a_duel_alone_and_come_back_after() {
    let mut game = Match::new(true, 1, default());
    game.machines[0].insert_resource(Tuning {
        bots: 4.0,
        ..endless()
    });
    game.run_until("the bots", |game| game.count::<With<Bot>>(0) == 3);
    say(&mut game, 1, "/rtv");
    game.run_until("the vote", |game| ballot(game, 1).open);
    let duel = ballot(&mut game, 1).choices.pop().unwrap();
    assert_eq!(duel.describe(), "Perigee 1v1");
    vote_for(&mut game, 1, "Perigee");
    game.run_until("a duel", |game| {
        &*ballot(game, 1).title == "Perigee" && game.count::<With<Player>>(1) == 2
    });
    game.run(0.5);
    assert_eq!(game.count::<With<Bot>>(0), 1);
    // Someone decides over people's heads, and nothing is left of what they voted.
    let mut players = game.machines[0].world_mut();
    let everyone: Vec<Entity> = (players.query_filtered::<Entity, With<Player>>())
        .iter(players)
        .collect();
    for player in &everyone {
        players.entity_mut(*player).insert(WantsVote);
    }
    admin::run(game.machines[0].world_mut(), "map arch");
    players = game.machines[0].world_mut();
    assert!(
        everyone
            .iter()
            .all(|it| players.get::<WantsVote>(*it).is_none())
    );
    game.run_until("the bots again", |game| game.count::<With<Bot>>(0) == 3);
}

/// Flying at someone with the hammer held out, once as the host, and once as someone who joined.
#[test]
fn a_hammer_hits_the_same_for_everyone_on_a_bad_connection() {
    const SPEED: f32 = 20.0;
    for attacker in 0..2 {
        let mut game = Match::new(false, 1, BAD_WIFI);
        let names = ["Player 1", "Player 2"];
        let (me, target) = (names[attacker], names[1 - attacker]);
        // High above everything, floating.
        let middle = test_map().middle;
        let there = middle + (test_map().start(0) - middle).normalize() * 200.0;
        for machine in 0..2 {
            game.control(machine, |controls| controls.boots = false);
        }
        game.control(attacker, |controls| controls.weapon = Weapon::Hammer);
        game.place(target, there, Vec3::ZERO);
        game.place(me, there - Vec3::X * 30.0, Vec3::ZERO);
        game.aim(attacker, Vec3::ZERO, Vec3::X);
        game.run(1.0);
        game.place(me, there - Vec3::X * 30.0, Vec3::X * SPEED);
        game.control(attacker, |controls| controls.fire = true);
        game.run(2.5);
        let shown = [game.shown(0).clone(), game.shown(1).clone()];
        let lost = FULL_HEALTH - game.get::<Health>(0, target).unwrap().0;
        // A guest's clock is ahead of the host's, so at the same moment for both.
        let tick = game.tick(0).min(game.tick(1));
        let places = [0, 1].map(|machine| {
            let trace = &game.machines[machine].world().resource::<Trace>().0;
            trace[&tick][target]
        });
        println!("{me} hits for {lost}, and {target} ends up at {places:?}");
        assert_eq!(shown[0].hurt.len(), 1);
        assert_eq!(shown[0].hurt, shown[1].hurt);
        assert!((lost - SPEED * Tuning::default().hammer_damage).abs() < 1.5);
        assert!(places[0].distance(there) > 10.0, "it knocks them away");
        assert!(places[0].distance(places[1]) < 1.5);
    }
}

#[test]
fn everyone_who_joins_hears_once_that_matches_are_recorded() {
    let folder = std::env::temp_dir().join(format!("orbifrag-told-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut game = Match::new(true, 0, default());
    let port = free_port();
    game.machines[0] = machine((
        DedicatedServer {
            port,
            browsers: None,
            trouble: default(),
            key: default(),
            map: None,
        },
        Recorder {
            folder: folder.clone(),
            without_people: false,
        },
    ));
    let address = (Ipv4Addr::LOCALHOST, port).into();
    // Neither of them has chosen a name.
    for number in 1..=2 {
        game.machines.push(player(join(address), default()));
        game.run_until("someone to join", |game| {
            game.count::<With<LocalPlayer>>(number) == 1
        });
        game.run(1.0);
    }
    let notices = |machine: &App| {
        let heard = machine.world().resource::<Heard>();
        heard.0.iter().filter(|it| it.text == NOTICE).count()
    };
    let notices: Vec<_> = game.machines[1..].iter().map(notices).collect();
    assert_eq!(notices, [1, 1]);
    game.machines.clear();
    orbifrag_core::recording::finish();
    let file = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap();
    let text = std::fs::read_to_string(file.path()).unwrap();
    assert!(text.contains(r#""name":"person 2","bot":false"#));
    assert!(!text.contains("Player "), "their names in the game");
    std::fs::remove_dir_all(folder).unwrap();
}
