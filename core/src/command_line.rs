//! What you can type after a program's name. This is the part that the game and the server
//! have in common. Desktop only.

use std::{
    fmt,
    net::{Ipv4Addr, UdpSocket},
    str::FromStr,
};

use bevy::app::AppExit;

use crate::net::{DEFAULT_PORT, Trouble};

pub const OPTIONS: &str = "\
Options:
  --port PORT          Port to host on (5888 unless you say otherwise)
  --ping MS            Pretend that messages take this much longer there and back
  --loss PERCENT       Pretend that this many messages get lost";

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    /// Everything that isn't an option.
    pub words: Vec<String>,
    pub port: u16,
    pub trouble: Trouble,
}

/// Reads this program's command line. If that's a reason to stop right away, says why and
/// returns how to exit.
pub fn read<T>(
    usage: &str,
    understand: impl FnOnce(Options) -> Result<T, String>,
) -> Result<T, AppExit> {
    crate::config::find_folder();
    let words: Vec<String> = std::env::args().skip(1).collect();
    if words.iter().any(|word| word == "--help" || word == "-h") {
        println!("{usage}");
        return Err(AppExit::Success);
    }
    parse(words.into_iter())
        .and_then(understand)
        .map_err(|problem| {
            eprintln!("{problem}\n\n{usage}");
            AppExit::error()
        })
}

pub fn parse(mut words: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        port: DEFAULT_PORT,
        ..Options::default()
    };
    while let Some(word) = words.next() {
        match word.as_str() {
            "--port" => options.port = number(&word, words.next())?,
            "--ping" => options.trouble.ping_ms = number(&word, words.next())?,
            "--loss" => {
                let percent: f32 = number(&word, words.next())?;
                if !(0.0..=100.0).contains(&percent) {
                    return Err("--loss is a percentage, from 0 to 100".into());
                }
                options.trouble.loss = percent / 100.0;
            }
            option if option.starts_with('-') => return Err(format!("unknown option {option}")),
            _ => options.words.push(word),
        }
    }
    Ok(options)
}

fn number<T: FromStr<Err: fmt::Display>>(option: &str, value: Option<String>) -> Result<T, String> {
    let value = value.ok_or_else(|| format!("{option} needs a number"))?;
    value
        .parse()
        .map_err(|error| format!("{option} {value}: {error}"))
}

/// Finds out whether hosting can work before starting anything.
pub fn check_port(port: u16) -> Result<(), String> {
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))
        .map(drop)
        .map_err(|error| {
            format!("Can't host on port {port}: {error}. Try another one with --port.")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_port_is_noticed() {
        let taken = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(check_port(port).is_err());
        drop(taken);
        assert_eq!(check_port(port), Ok(()));
    }

    #[test]
    fn options_can_be_anywhere_and_mistakes_are_noticed() {
        let read = |line: &str| parse(line.split_whitespace().map(String::from));
        let options = read("--port 7000 host --ping 60 --loss 3").unwrap();
        let trouble = Trouble {
            ping_ms: 60,
            loss: 0.03,
        };
        let words = vec!["host".into()];
        assert_eq!(
            options,
            Options {
                words,
                port: 7000,
                trouble
            }
        );
        assert_eq!(read("").unwrap().port, 5888);
        for mistake in ["--port", "--port x", "--prot 1", "--loss 101"] {
            assert!(read(mistake).is_err(), "{mistake}");
        }
    }
}
