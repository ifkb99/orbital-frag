//! Commands for whoever runs a server: `status`, `kick NAME`, `restart`, `map`, `say TEXT`,
//! and any setting by name, such as `bots 2`. Whoever can type them is trusted: they come
//! from the server's own terminal or machine (`orbifrag-server command ...`), never from the
//! network.

use bevy::prelude::*;
use lightyear::{
    connection::host::HostClient,
    link::Link,
    prelude::{server::NetcodeServer, *},
};

use crate::{
    bots::Bot,
    combat::Referee,
    host::{MOST_PLAYERS, clean_line},
    map::Map,
    maps::{self, Atlas, Files},
    net::{Chat, ChatChannel, Farewell},
    pace::Pace,
    player::Player,
    rules::{Absent, Phase, Practice, Restart, Score},
    simulation::CurrentTick,
    tuning::Tuning,
    vote::{Ballot, Voted, WantsVote},
};

pub const HELP: &str = "\
Commands:
  status        the match and who is in it, with their ping, and how long ticks take
  kick NAME     removes someone from the match. They can join again.
  restart       starts a new match, without results for this one
  map           which maps there are
  map NAME      a new match on that map, such as: map slingshot
  map file      reads the map files again. It also does that whenever they're saved.
  say TEXT      tells everyone, in the chat
  settings      every setting and its value
  NAME          a setting's value and what it does, such as: bots
  NAME VALUE    changes a setting until the server restarts, such as: bots 2
  help          this";

/// Settings that only count when the server starts.
const ONLY_AT_START: [&str; 1] = ["tick_rate"];

/// Does what the line says, and says how it went. Every command and answer goes to the log.
pub fn run(world: &mut World, line: &str) -> String {
    let line = line.trim();
    if line.is_empty() {
        return String::new();
    }
    info!("Command: {line}");
    let answer = answer(world, line);
    for answer in answer.lines() {
        info!("> {answer}");
    }
    answer
}

fn answer(world: &mut World, line: &str) -> String {
    if !world.contains_resource::<Referee>() {
        return "There's no match here to run.".into();
    }
    let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    match (word.to_lowercase().as_str(), rest) {
        ("help" | "?", _) => HELP.into(),
        ("status", "") => status(world),
        ("kick", "") => "Kick whom? status lists who's there.".into(),
        ("kick", name) => kick(world, name),
        ("restart", "") => restart(world),
        ("map", "") => list_maps(world),
        ("map", "file") => maps::reload(world),
        ("map", name) => go_to(world, name),
        ("say", "") => "Say what?".into(),
        ("say", text) => say(world, text),
        ("settings", "") => settings(world),
        (name, value) => setting(world, name, value),
    }
}

fn status(world: &mut World) -> String {
    let tick = *world.resource::<CurrentTick>();
    let mut phases = world.query::<(&Phase, Has<Practice>)>();
    let scored = matches!(
        phases.iter(world).next(),
        Some((Phase::Playing { .. } | Phase::Results { .. }, false))
    );
    let phase = match phases.iter(world).next() {
        Some((_, true)) => "practice".to_owned(),
        Some((Phase::Endless, _)) => "endless, with no lives or clock".into(),
        Some((Phase::Waiting, _)) => "waiting for players".into(),
        Some((Phase::Countdown { ends_at }, _)) => {
            format!("starts in {:.0} s", tick.seconds_until(*ends_at).ceil())
        }
        Some((Phase::Playing { ends_at, .. }, _)) => match tick.seconds_until(*ends_at) {
            left if left > 1e6 => "playing, with no time limit".into(),
            left => format!("playing, {} left", minutes(left)),
        },
        Some((Phase::Results { .. }, _)) => "over, showing the results".into(),
        None => "not started".into(),
    };
    let mut players = world.query_filtered::<(
        &Name,
        Option<&Score>,
        Has<Bot>,
        Has<Absent>,
        Option<&ControlledBy>,
    ), With<Player>>();
    let mut links = world.query::<(Option<&Link>, Has<HostClient>)>();
    let mut rows: Vec<(String, String)> = Vec::new();
    for (name, score, bot, absent, controlled) in players.iter(world) {
        let score = score.copied().unwrap_or_default();
        let link = controlled.and_then(|it| links.get(world, it.owner).ok());
        let how = match link {
            _ if bot => "bot".to_owned(),
            Some((_, true)) => "plays at this machine".into(),
            Some((Some(link), _)) => format!("{} ms", link.stats.rtt.as_millis()),
            _ => "?".into(),
        };
        let away = if absent { ", not heard from" } else { "" };
        let line = if scored {
            format!(
                "{:>5} points {:>3} kills {:>2} lives  {how}{away}",
                score.points, score.kills, score.lives
            )
        } else {
            format!("{how}{away}")
        };
        rows.push((name.to_string(), line));
    }
    rows.sort();
    let width = rows.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    let map = &world.resource::<Atlas>().playing().label.title;
    let mut text = format!(
        "Match: {phase}\nMap: {map}\nPlayers: {} of {MOST_PLAYERS}",
        rows.len()
    );
    // Only a server has it.
    let ticks = (world.get_resource::<Pace>())
        .map(|it| it.describe(world.resource::<Time<Fixed>>().timestep()));
    for (name, row) in rows {
        text.push_str(&format!("\n  {name:<width$}  {row}"));
    }
    if let Some(ticks) = ticks {
        text.push_str(&format!("\nTicks: {ticks}"));
    }
    text
}

fn minutes(seconds: f64) -> String {
    let seconds = seconds.ceil() as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The players with this name, ignoring case.
fn find(world: &mut World, name: &str) -> Option<(Entity, String, bool, Option<Entity>)> {
    let mut players =
        world.query_filtered::<(Entity, &Name, Has<Bot>, Option<&ControlledBy>), With<Player>>();
    (players.iter(world))
        .find(|(_, it, ..)| it.as_str().eq_ignore_ascii_case(name))
        .map(|(player, name, bot, controlled)| {
            (player, name.to_string(), bot, controlled.map(|it| it.owner))
        })
}

fn kick(world: &mut World, name: &str) -> String {
    let Some((player, name, bot, machine)) = find(world, name) else {
        return format!("Nobody is called {name}. status lists who's there.");
    };
    if bot {
        return format!("{name} is a bot. For fewer bots, change bots, such as: bots 1");
    }
    let Some(machine) = machine.filter(|it| !world.entity(*it).contains::<HostClient>()) else {
        return format!("{name} plays at this machine, so they can't be kicked.");
    };
    let remote = world.get::<RemoteId>(machine).map(|it| it.0);
    let farewell = Farewell {
        reason: "The server removed you from the match.".into(),
    };
    let left = Chat {
        from: None,
        text: format!("{name} was removed from the match."),
    };
    let sent = world.run_system_cached_with(
        |In((remote, farewell, left)): In<(Option<PeerId>, Farewell, Chat)>,
         server: Single<&Endpoint, With<NetcodeServer>>,
         mut sender: ServerMultiMessageSender| {
            if let Some(remote) = remote {
                let them = NetworkTarget::Single(remote);
                sender.send::<_, ChatChannel>(&farewell, *server, &them)?;
                let others = NetworkTarget::AllExceptSingle(remote);
                sender.send::<_, ChatChannel>(&left, *server, &others)?;
            }
            Ok::<_, BevyError>(())
        },
        (remote, farewell, left.clone()),
    );
    if let Err(error) = sent.map_err(BevyError::from).and_then(|it| it) {
        warn!("Can't tell {name} that they're kicked: {error}");
    }
    world.write_message(left);
    // Their game leaves when it hears. Without a player, one that doesn't can only watch.
    world.despawn(player);
    format!("Kicked {name}. They can join again; there's no ban yet.")
}

fn restart(world: &mut World) -> String {
    let mut phases = world.query::<(Entity, &Phase, Has<Practice>)>();
    let Some((shared, phase, practice)) = phases.iter(world).next() else {
        return "There's no match yet.".into();
    };
    match phase {
        _ if practice => "This is practice, which has no matches.".into(),
        Phase::Endless => "There are no lives, so there are no matches. Set lives first.".into(),
        Phase::Waiting => "No match is on: it's waiting for players.".into(),
        _ => {
            world.entity_mut(shared).insert(Restart);
            "Starting a new match. Scores are reset, and the countdown begins once there are \
             enough players."
                .into()
        }
    }
}

fn list_maps(world: &mut World) -> String {
    let atlas = world.resource::<Atlas>();
    let on = &atlas.playing().label.name;
    let mut lines = vec!["Maps:".to_owned()];
    for (map, in_vote) in atlas.maps() {
        let mut line = format!("  {}", map.label.name);
        if let Some(author) = &map.author {
            line += &format!(", by {author}");
        }
        if let Some(players) = map.players {
            line += &format!(", for {players} players");
        }
        if map.label.name == *on {
            line += " (on now)";
        }
        if !in_vote {
            line += " (not in the vote)";
        }
        lines.push(line);
    }
    lines.push("map NAME goes to one.".into());
    // Only in tests, there are no files.
    if let Some(files) = world.get_resource::<Files>() {
        lines.extend(files.problems());
    }
    lines.join("\n")
}

/// The match starts again there, without waiting for a vote.
fn go_to(world: &mut World, name: &str) -> String {
    let place = maps::name(name).and_then(|it| world.resource::<Atlas>().position(&it));
    let Some(to) = place else {
        return format!("There's no map called {name}. map lists them.");
    };
    world.resource_scope(|world, mut atlas: Mut<Atlas>| {
        atlas.switch(to, &mut world.resource_mut::<Map>());
    });
    // Or else the votes so far would still decide.
    let mut ballots = world.query::<&mut Ballot>();
    for mut ballot in ballots.iter_mut(world) {
        ballot.open = false;
        ballot.closes_at = None;
    }
    // Nor would the next vote be over before it began.
    let mut voters = world.query_filtered::<Entity, Or<(With<Voted>, With<WantsVote>)>>();
    let voters: Vec<Entity> = voters.iter(world).collect();
    for voter in voters {
        world.entity_mut(voter).remove::<(Voted, WantsVote)>();
    }
    let restarted = restart(world);
    let title = &world.resource::<Atlas>().playing().label.title;
    format!("On to {title}. {restarted}")
}

fn say(world: &mut World, text: &str) -> String {
    let Some(text) = clean_line(text) else {
        return "Nothing left to say once it's cleaned up.".into();
    };
    let chat = Chat {
        from: None,
        text: format!("[server] {text}"),
    };
    let sent = world.run_system_cached_with(
        |In(chat): In<Chat>,
         server: Single<&Endpoint, With<NetcodeServer>>,
         mut sender: ServerMultiMessageSender| {
            sender.send::<_, ChatChannel>(&chat, *server, &NetworkTarget::All)
        },
        chat.clone(),
    );
    world.write_message(chat);
    match sent {
        Ok(Ok(())) => format!("Said: {text}"),
        Ok(Err(error)) => format!("Can't say it: {error}"),
        Err(error) => format!("Can't say it: {error}"),
    }
}

fn settings(world: &mut World) -> String {
    let mut tuning = world.resource::<Tuning>().clone();
    let settings = tuning.settings();
    let width = settings.iter().map(|it| it.name.len()).max().unwrap_or(0);
    let mut text = String::new();
    let mut section = "";
    for setting in settings {
        if setting.section != section {
            section = setting.section;
            text.push_str(&format!("{section}:\n"));
        }
        text.push_str(&format!("  {:<width$}  {}\n", setting.name, setting.value));
    }
    text.push_str("Type a name to see what it does, or a name and a value to change it.");
    text
}

fn setting(world: &mut World, name: &str, value: &str) -> String {
    let mut tuning = world.resource::<Tuning>().clone();
    let mut settings = tuning.settings();
    let Some(setting) = settings.iter_mut().find(|it| it.name == name) else {
        return format!("There's no command or setting called {name}. help lists them.");
    };
    let was = *setting.value;
    if value.is_empty() {
        return format!(
            "{name} is {was}. From {} to {} in the menu's slider.\n{}",
            setting.range.start(),
            setting.range.end(),
            setting.help
        );
    }
    if ONLY_AT_START.contains(&name) {
        return format!(
            "{name} only counts when the server starts. Put it in settings/server.toml and \
             restart the server."
        );
    }
    let number = match value.parse::<f32>() {
        Ok(number) if number.is_finite() && number >= 0.0 => number,
        _ => return format!("{name} must be a number from 0 up, not {value}."),
    };
    let beyond = if setting.range.contains(&number) {
        String::new()
    } else {
        format!(
            " That's beyond the menu's slider, which goes from {} to {}.",
            setting.range.start(),
            setting.range.end()
        )
    };
    *setting.value = number;
    drop(settings);
    world.resource_mut::<Tuning>().set_if_neq(tuning);
    format!(
        "{name} was {was}, now {number}, until the server restarts. To keep it, put it in \
         settings/server.toml. Some, such as lives and match_minutes, count from the next \
         match.{beyond}"
    )
}

#[cfg(test)]
mod tests {
    use avian3d::prelude::Position;
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::{
        host::{self, Host},
        simulation::TickRate,
        windowless,
    };

    /// A server with a match and bots, and nobody to talk to.
    fn server(bots: usize) -> App {
        let tuning = Tuning {
            bots: 0.0,
            ..default()
        };
        let mut app = App::new();
        app.add_plugins((windowless::plugin, host::plugin, crate::game))
            .insert_resource(tuning)
            .insert_resource(Map::default())
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                TickRate::default().tick_length(),
            ));
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        host::open(
            world,
            Host {
                port: None,
                guests: MOST_PLAYERS,
                trouble: default(),
                key: default(),
            },
        );
        let shared = world
            .query_filtered::<Entity, With<Phase>>()
            .single(world)
            .unwrap();
        world
            .entity_mut(shared)
            .remove::<Practice>()
            .insert(Phase::Waiting);
        app.update();
        for _ in 0..bots {
            app.world_mut().run_system_cached(host::add_bot).unwrap();
        }
        for _ in 0..10 {
            app.update();
        }
        app
    }

    fn bots(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut bots = world.query_filtered::<&Name, With<Bot>>();
        let mut names: Vec<String> = bots.iter(world).map(Name::to_string).collect();
        names.sort();
        names
    }

    #[test]
    fn no_setting_is_called_like_a_command() {
        let commands = [
            "help", "status", "kick", "restart", "map", "say", "settings",
        ];
        for setting in Tuning::default().settings() {
            assert!(!commands.contains(&setting.name), "{}", setting.name);
        }
    }

    #[test]
    fn settings_change_until_the_server_restarts() {
        let mut app = server(2);
        let world = app.world_mut();
        let answer = run(world, "bot_level 3");
        assert!(answer.starts_with("bot_level was 2, now 3"), "{answer}");
        assert_eq!(world.resource::<Tuning>().bot_level, 3.0);

        assert!(run(world, "bot_level").starts_with("bot_level is 3."));
        assert!(run(world, "bot_level 7").contains("beyond the menu's slider"));
        for wrong in ["bot_level -1", "bot_level many", "bot_level NaN"] {
            assert!(
                run(world, wrong).contains("must be a number from 0 up"),
                "{wrong}"
            );
        }
        assert_eq!(world.resource::<Tuning>().bot_level, 7.0);
        assert!(run(world, "tick_rate 128").contains("only counts when the server starts"));
        assert_eq!(world.resource::<Tuning>().tick_rate, 64.0);
        assert!(run(world, "bananas 2").starts_with("There's no command or setting called"));
        assert!(run(world, "settings").contains("  bot_level"));
    }

    #[test]
    fn status_says_who_is_there() {
        let mut app = server(2);
        let names = bots(&mut app);
        let answer = run(app.world_mut(), "status");
        assert!(
            answer.starts_with("Match: starts in 5 s\nMap: Arch\nPlayers: 2 of 8"),
            "{answer}"
        );
        for name in names {
            assert!(answer.contains(&format!("  {name}")), "{answer}");
        }
        assert_eq!(answer.matches("  bot").count(), 2, "{answer}");
    }

    #[test]
    fn bots_are_not_kicked_and_strangers_are_not_found() {
        let mut app = server(2);
        let bot = bots(&mut app).remove(0);
        let world = app.world_mut();
        let answer = run(world, &format!("kick {}", bot.to_uppercase()));
        assert!(answer.contains("is a bot"), "{answer}");
        assert!(run(world, "kick Nobody").starts_with("Nobody is called Nobody"));
        assert_eq!(bots(&mut app).len(), 2);
    }

    #[test]
    fn a_match_restarts_only_while_there_is_one() {
        let mut app = server(1);
        let world = app.world_mut();
        assert!(run(world, "restart").contains("waiting for players"));
        // Two are enough for a match.
        world.run_system_cached(host::add_bot).unwrap();
        for _ in 0..(TickRate::default().per_second() as usize * 12) {
            app.update();
        }
        let world = app.world_mut();
        assert!(matches!(
            *world.query::<&Phase>().single(world).unwrap(),
            Phase::Playing { .. }
        ));
        let status = run(world, "status");
        assert!(status.contains("Match: playing, 9:"), "{status}");
        assert_eq!(status.matches(" lives  bot").count(), 2, "{status}");
        assert!(run(world, "restart").starts_with("Starting a new match"));
        app.update();
        let world = app.world_mut();
        assert_eq!(
            *world.query::<&Phase>().single(world).unwrap(),
            Phase::Waiting
        );
        let scores: Vec<Score> = world.query::<&Score>().iter(world).copied().collect();
        assert_eq!(scores, [Score::default(); 2]);
    }

    #[test]
    fn an_admin_can_pick_the_map() {
        let mut app = server(2);
        let world = app.world_mut();
        assert!(run(world, "map").contains("  arch (on now)\n  slingshot\n"));
        assert!(run(world, "map bananas").starts_with("There's no map called bananas"));
        let answer = run(world, "map Two Worlds");
        assert!(answer.starts_with("On to Two Worlds. Starting a new match"));
        for _ in 0..5 {
            app.update();
        }
        let world = app.world_mut();
        let map = world.resource::<Map>().clone();
        assert_eq!(map, maps::built_in()[4].map);
        assert!(run(world, "status").contains("Map: Two Worlds"));
        // Everyone is there, and nobody where someone else is.
        let mut places: Vec<Vec3> = (world.query_filtered::<&Position, With<Player>>())
            .iter(world)
            .map(|it| it.0)
            .collect();
        assert_eq!(places.len(), 2);
        assert!(places[0].distance(places[1]) > 10.0);
        for place in places.drain(..) {
            let nearest = (0..map.starts.len()).map(|it| map.start(it).distance(place));
            assert!(nearest.fold(f32::MAX, f32::min) < 1.0);
        }
    }

    #[test]
    fn what_the_server_says_reaches_the_chat() {
        let mut app = server(2);
        let world = app.world_mut();
        assert_eq!(run(world, "say hello\nall"), "Said: hello all");
        let chat = world.resource::<Messages<Chat>>();
        let said: Vec<String> = (chat.get_cursor().read(chat))
            .map(|it| it.text.clone())
            .collect();
        assert_eq!(said, ["[server] hello all"]);
        assert_eq!(
            run(world, "say \u{202e}"),
            "Nothing left to say once it's cleaned up."
        );
        assert_eq!(run(world, ""), "");
        assert!(run(world, "HELP").starts_with("Commands:"));
    }
}
