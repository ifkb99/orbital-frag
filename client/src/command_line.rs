//! What you can type after the game's name to host or join a match. Desktop only.

use std::{
    ffi::OsString,
    net::{SocketAddr, ToSocketAddrs},
};

use bevy::app::AppExit;
use orbifrag_core::{
    command_line::{self, OPTIONS, Options, check_port},
    net::{DEFAULT_PORT, Trouble},
};

use crate::{
    join::Way,
    link::{Link, Place},
    play::{Mode, Play},
    website::{Found, look_up},
};

/// What the system starts the game with for a clicked link. Not in the list below, as `join` does
/// the same for people.
const OPEN: &str = "open";

const MODES: &str = "\
Usage: orbifrag [MODE] [OPTIONS]

Modes:
  (none)               Choose in the menu
  practice             Play alone, with dummies to shoot at
  trial                Race against the clock, and the ghosts of bots
  host                 Play, and let others on your network join
  join ADDRESS[:PORT]  Join someone who hosts, such as: join 192.168.1.20
                       The public server: join orbifrag.nyaaa.fun
                       A link: join \"https://orbifrag.nyaaa.fun/?room=vesta\"

To let others join without playing yourself, use orbifrag-server.";

/// How to start.
pub struct Start {
    pub play: Play,
    /// A website to ask where to go, once the menu can say how that went.
    pub find: Option<Place>,
    /// Someone clicked this on a website.
    pub clicked: Option<Link>,
    /// For machines that are joined directly.
    pub port: u16,
    /// Whether to measure the game instead, in builds with that feature only.
    pub bench: bool,
}

pub fn read() -> Result<Start, AppExit> {
    if let Some(link) = clicked(std::env::args_os().skip(1)) {
        orbifrag_core::config::find_folder();
        let Some(link) = Link::from_click(&link) else {
            eprintln!("That isn't a link to a game.");
            return Err(AppExit::error());
        };
        return Ok(Start {
            play: Play {
                mode: Mode::Menu,
                trouble: Trouble::default(),
            },
            find: None,
            clicked: Some(link),
            port: DEFAULT_PORT,
            bench: false,
        });
    }
    command_line::read(&format!("{MODES}\n\n{OPTIONS}"), |options| {
        let trouble = options.trouble;
        let bench =
            cfg!(feature = "bench") && options.words.first().is_some_and(|it| it == "bench");
        let port = options.port;
        let (mode, find) = mode(options)?;
        // A bench hosts on port 0, which means whichever is free.
        if let Mode::Host { port } = mode
            && !bench
        {
            check_port(port)?;
        }
        Ok(Start {
            play: Play { mode, trouble },
            find,
            clicked: None,
            port,
            bench,
        })
    })
}

/// The link, if the system started this for one (`register.rs`). Before anything else is read, and
/// whatever comes after it doesn't count: a strange link may end up as more than one word.
fn clicked(mut words: impl Iterator<Item = OsString>) -> Option<String> {
    (words.next()? == OPEN).then(|| {
        let link = words.next().unwrap_or_default();
        link.to_string_lossy().into_owned()
    })
}

/// What to do right away, and where to go from the menu.
fn mode(Options { words, port, .. }: Options) -> Result<(Mode, Option<Place>), String> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let mode = match words[..] {
        // Hosts on whatever port is free, so that it can't get in the way of anything.
        #[cfg(feature = "bench")]
        ["bench"] => Mode::Host { port: 0 },
        #[cfg(feature = "bench")]
        ["bench", "join", address] => join(&Place::read(address)?, port)?,
        [] => Mode::Menu,
        ["practice"] => Mode::Solo,
        ["trial"] => Mode::Trial,
        ["host"] => Mode::Host { port },
        ["join", address] => match Place::read(address)? {
            machine @ Place::Machine(_) => join(&machine, port)?,
            // Whoever clicked a link sees no terminal, and may have to update first.
            website => return Ok((Mode::Menu, Some(website))),
        },
        ["join"] => return Err("join needs the address of the machine that hosts".into()),
        ["server"] => return Err("the server is a program of its own: orbifrag-server".into()),
        _ => return Err(format!("don't know what to do with: {}", words.join(" "))),
    };
    Ok((mode, None))
}

fn join(place: &Place, port: u16) -> Result<Mode, String> {
    let found = look_up(place, port, false).map_err(|problem| problem.text())?;
    Ok(found.into())
}

impl From<Found> for Mode {
    fn from(Found { host, ticket, from }: Found) -> Self {
        Mode::Join {
            host,
            way: Way::Udp,
            ticket,
            from,
        }
    }
}

/// What this game was started with, but not a link that someone clicked: that has been answered.
pub fn again(started_with: impl Iterator<Item = OsString>) -> Vec<OsString> {
    let words: Vec<_> = started_with.collect();
    match words.first() {
        Some(first) if first == OPEN => Vec::new(),
        _ => words,
    }
}

/// What this game was started with, but to join this link instead of whatever it was. For
/// starting it again after an update.
pub fn joining(started_with: impl Iterator<Item = String>, link: &str) -> Vec<String> {
    let mut kept = Vec::new();
    let mut words = started_with;
    while let Some(word) = words.next() {
        // Every option has a value, and everything else says what to play.
        if word.starts_with("--") {
            kept.extend([word].into_iter().chain(words.next()));
        }
    }
    kept.extend(["join".into(), link.into()]);
    kept
}

pub fn find(address: &str, port: u16) -> Result<SocketAddr, String> {
    let found = address
        .to_socket_addrs()
        .or_else(|_| (address, port).to_socket_addrs())
        .map_err(|error| format!("can't find {address}: {error}"))?;
    let found: Vec<_> = found.collect();
    // The host only listens on IPv4.
    let usable = found.iter().find(|address| address.is_ipv4());
    usable
        .copied()
        .ok_or_else(|| format!("{address} has no IPv4 address"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_makes_sense() {
        let read = |line: &str| {
            let (mode, find) =
                command_line::parse(line.split_whitespace().map(String::from)).and_then(mode)?;
            assert_eq!(find, None);
            Ok::<_, String>(mode)
        };
        assert_eq!(read(""), Ok(Mode::Menu));
        assert_eq!(read("practice"), Ok(Mode::Solo));
        assert_eq!(read("trial"), Ok(Mode::Trial));
        assert_eq!(read("host"), Ok(Mode::Host { port: 5888 }));
        assert_eq!(read("host --port 7000"), Ok(Mode::Host { port: 7000 }));
        for (line, host) in [
            ("join 10.0.0.2", "10.0.0.2:5888"),
            ("join 10.0.0.2:7000", "10.0.0.2:7000"),
            ("--port 7000 join 10.0.0.2", "10.0.0.2:7000"),
        ] {
            let host = host.parse().unwrap();
            assert_eq!(
                read(line),
                Ok(Mode::Join {
                    host,
                    way: Way::Udp,
                    ticket: None,
                    from: None,
                })
            );
        }
        for mistake in ["join", "hots", "server", "host --port", "join ftp://x/"] {
            assert!(read(mistake).is_err(), "{mistake}");
        }
    }

    /// Without asking the website first: only the menu can say how that went.
    #[test]
    fn links_open_the_menu() {
        let link = "https://orbifrag.nyaaa.fun/?room=vesta";
        for line in [link, "orbifrag.nyaaa.fun"] {
            let words = ["join", line].map(String::from);
            let (now, find) = command_line::parse(words.into_iter())
                .and_then(mode)
                .unwrap();
            assert_eq!(now, Mode::Menu);
            assert_eq!(find, Some(Place::read(line).unwrap()));
        }
    }

    #[test]
    fn a_clicked_link_is_all_that_counts() {
        let words = |line: &[&str]| line.iter().map(OsString::from).collect::<Vec<_>>();
        let link = "orbifrag://example.com/";
        for line in [&["open", link][..], &["open", link, "host", "--port", "1"]] {
            assert_eq!(clicked(words(line).into_iter()).as_deref(), Some(link));
            assert!(again(words(line).into_iter()).is_empty());
        }
        for line in [&["join", "open"][..], &["--ping", "60"], &[]] {
            assert_eq!(clicked(words(line).into_iter()), None);
            assert_eq!(again(words(line).into_iter()), words(line));
        }
        // To nothing.
        assert_eq!(clicked(words(&["open"]).into_iter()).as_deref(), Some(""));
    }

    #[test]
    fn after_an_update_the_game_goes_where_it_should() {
        let link = "https://example.com/?room=vesta";
        for (before, after) in [
            ("", ""),
            ("join old.example.com", ""),
            (
                "--ping 60 join old.example.com --port 7000",
                "--ping 60 --port 7000 ",
            ),
            ("practice --loss 3", "--loss 3 "),
            ("open orbifrag://example.com/", ""),
        ] {
            let started_with = before.split_whitespace().map(String::from);
            let again = joining(started_with, link);
            assert_eq!(again.join(" "), format!("{after}join {link}"));
            assert!(
                command_line::parse(again.into_iter())
                    .and_then(mode)
                    .is_ok()
            );
        }
    }
}
