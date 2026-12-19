//! What you can type after the game's name to host or join a match. Desktop only.

use std::{
    fmt,
    net::{Ipv4Addr, SocketAddr, ToSocketAddrs},
    str::FromStr,
};

use crate::net::{DEFAULT_PORT, Mode, Trouble};

/// Finds out whether this can work before opening a window for it.
pub fn check(mode: Mode) -> Result<(), String> {
    let (Mode::Host { port } | Mode::Server { port }) = mode else {
        return Ok(());
    };
    std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))
        .map(drop)
        .map_err(|error| {
            format!("Can't host on port {port}: {error}. Try another one with --port.")
        })
}

pub const USAGE: &str = "\
Usage: orbital-frag [MODE] [OPTIONS]

Modes:
  (none)               Play alone, with dummies to shoot at
  host                 Play, and let others on your network join
  join ADDRESS[:PORT]  Join someone who hosts, such as: join 192.168.1.20
  server               Let others join, without a window or a player here

Options:
  --port PORT          Port to host on (5888 unless you say otherwise)
  --ping MS            Pretend that messages take this much longer there and back
  --loss PERCENT       Pretend that this many messages get lost";

/// Reads what came after the program's name.
pub fn parse(words: impl Iterator<Item = String>) -> Result<(Mode, Trouble), String> {
    let mut port = DEFAULT_PORT;
    let mut trouble = Trouble::default();
    let mut plain = Vec::new();
    let mut words = words;
    while let Some(word) = words.next() {
        match word.as_str() {
            "--port" => port = number(&word, words.next())?,
            "--ping" => trouble.ping_ms = number(&word, words.next())?,
            "--loss" => {
                let percent: f32 = number(&word, words.next())?;
                if !(0.0..=100.0).contains(&percent) {
                    return Err("--loss is a percentage, from 0 to 100".into());
                }
                trouble.loss = percent / 100.0;
            }
            option if option.starts_with('-') => return Err(format!("unknown option {option}")),
            _ => plain.push(word),
        }
    }
    let plain: Vec<&str> = plain.iter().map(String::as_str).collect();
    let mode = match plain[..] {
        [] => Mode::Solo,
        ["host"] => Mode::Host { port },
        ["server"] => Mode::Server { port },
        ["join", address] => Mode::Join {
            host: find(address, port)?,
        },
        ["join"] => return Err("join needs the address of the machine that hosts".into()),
        _ => return Err(format!("don't know what to do with: {}", plain.join(" "))),
    };
    Ok((mode, trouble))
}

fn number<T: FromStr<Err: fmt::Display>>(option: &str, value: Option<String>) -> Result<T, String> {
    let value = value.ok_or_else(|| format!("{option} needs a number"))?;
    value
        .parse()
        .map_err(|error| format!("{option} {value}: {error}"))
}

fn find(address: &str, port: u16) -> Result<SocketAddr, String> {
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
    use std::net::UdpSocket;

    use super::*;

    #[test]
    fn a_taken_port_is_noticed() {
        let taken = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(check(Mode::Host { port }).is_err());
        drop(taken);
        assert_eq!(check(Mode::Host { port }), Ok(()));
    }

    #[test]
    fn the_command_line_makes_sense() {
        let read = |line: &str| parse(line.split_whitespace().map(String::from));
        let mode = |line| read(line).unwrap().0;
        assert_eq!(mode(""), Mode::Solo);
        assert_eq!(mode("host"), Mode::Host { port: 5888 });
        assert_eq!(mode("server --port 7000"), Mode::Server { port: 7000 });
        for (line, host) in [
            ("join 10.0.0.2", "10.0.0.2:5888"),
            ("join 10.0.0.2:7000", "10.0.0.2:7000"),
            ("--port 7000 join 10.0.0.2", "10.0.0.2:7000"),
        ] {
            let host = host.parse().unwrap();
            assert_eq!(mode(line), Mode::Join { host });
        }
        let trouble = Trouble {
            ping_ms: 60,
            loss: 0.03,
        };
        assert_eq!(read("host --ping 60 --loss 3").unwrap().1, trouble);
        for mistake in [
            "join",
            "hots",
            "host --port",
            "host --port x",
            "host --prot 1",
        ] {
            assert!(read(mistake).is_err(), "{mistake}");
        }
    }
}
