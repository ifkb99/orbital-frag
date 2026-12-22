//! What you can type after the game's name to host or join a match. Desktop only.

use std::net::{SocketAddr, ToSocketAddrs};

use bevy::app::AppExit;
use orbifrag_core::command_line::{self, OPTIONS, Options, check_port};

use crate::{
    join::Way,
    play::{Mode, Play},
    website::look_up,
};

const MODES: &str = "\
Usage: orbifrag [MODE] [OPTIONS]

Modes:
  (none)               Choose in the menu
  practice             Play alone, with dummies to shoot at
  trial                Race against the clock, and the ghosts of bots
  host                 Play, and let others on your network join
  join ADDRESS[:PORT]  Join someone who hosts, such as: join 192.168.1.20
                       The public server: join orbifrag.nyaaa.fun

To let others join without playing yourself, use orbifrag-server.";

/// What to play, and whether to measure the game instead (`bench`, in builds with that
/// feature only).
pub fn read() -> Result<(Play, bool), AppExit> {
    command_line::read(&format!("{MODES}\n\n{OPTIONS}"), |options| {
        let trouble = options.trouble;
        let bench =
            cfg!(feature = "bench") && options.words.first().is_some_and(|it| it == "bench");
        let mode = mode(options)?;
        // A bench hosts on port 0, which means whichever is free.
        if let Mode::Host { port } = mode
            && !bench
        {
            check_port(port)?;
        }
        Ok((Play { mode, trouble }, bench))
    })
}

fn mode(Options { words, port, .. }: Options) -> Result<Mode, String> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words[..] {
        // Hosts on whatever port is free, so that it can't get in the way of anything.
        #[cfg(feature = "bench")]
        ["bench"] => Ok(Mode::Host { port: 0 }),
        #[cfg(feature = "bench")]
        ["bench", "join", address] => joining(address, port),
        [] => Ok(Mode::Menu),
        ["practice"] => Ok(Mode::Solo),
        ["trial"] => Ok(Mode::Trial),
        ["host"] => Ok(Mode::Host { port }),
        ["join", address] => joining(address, port),
        ["join"] => Err("join needs the address of the machine that hosts".into()),
        ["server"] => Err("the server is a program of its own: orbifrag-server".into()),
        _ => Err(format!("don't know what to do with: {}", words.join(" "))),
    }
}

/// Through the website, if it's the name of one that hands out tickets.
fn joining(address: &str, port: u16) -> Result<Mode, String> {
    let (host, ticket) = look_up(address, port)?;
    Ok(Mode::Join {
        host,
        way: Way::Udp,
        from: ticket.is_some().then(|| address.to_owned()),
        ticket,
    })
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
            command_line::parse(line.split_whitespace().map(String::from)).and_then(mode)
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
        for mistake in ["join", "hots", "server", "host --port"] {
            assert!(read(mistake).is_err(), "{mistake}");
        }
    }
}
