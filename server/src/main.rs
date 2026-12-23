//! Hosts a match for others to join, without a window or a player here. And sends it
//! commands. With a website, it can have several rooms (`doorman.rs`).

mod console;
mod doorman;
mod room;
mod rooms;

use std::net::{Ipv4Addr, TcpListener};

use bevy::prelude::*;
use orbifrag_core::{
    browsers::Browsers,
    command_line::{self, OPTIONS, Options, check_port},
    config::{self, ServerOnly},
    host::DedicatedServer,
    logging,
    recording::{self, Recorder},
    tokens::{self, Key, Tokens},
    vote::MAPS,
};

use doorman::Doorman;

const USAGE: &str = "\
Usage: orbifrag-server [browsers ADDRESS] [OPTIONS]
       orbifrag-server command COMMAND [--port PORT]
       orbifrag-server console [--port PORT]

  browsers ADDRESS     Let browsers join too, on the next port. ADDRESS is the IP address
                       where they can reach this machine. The website needs the file that
                       this writes, browsers/server.json, and passes on the tickets that
                       this hands out two ports on (TCP). Then only those can join.
                       With rooms_max in server.toml, there can be several matches at once.
  command COMMAND      Send a command to the server that runs from this folder, such as
                       status, kick NAME or bots 2. command help lists them all.
  console              Type commands for that server, one after the other";

/// What to do.
enum Run {
    Serve(DedicatedServer),
    /// Several matches, each a program of its own.
    Rooms(Doorman),
    /// One of those, with its name. Only the doorman starts them.
    Room(String, DedicatedServer),
    Command {
        port: u16,
        line: String,
    },
    Console {
        port: u16,
    },
}

fn main() -> AppExit {
    let run = match command_line::read(&format!("{USAGE}\n\n{OPTIONS}"), understand) {
        Ok(run) => run,
        Err(exit) => return exit,
    };
    let (room, server) = match run {
        Run::Serve(server) => (None, server),
        Run::Rooms(doorman) => return doorman.run(),
        Run::Room(name, server) => {
            // Without explaining the command line, as that's not what's wrong.
            if let Err(problem) = check_port(server.port) {
                eprintln!("{name}: {problem}");
                return AppExit::error();
            }
            (Some(name), server)
        }
        Run::Command { port, line } => return console::send(port, &line),
        Run::Console { port } => return console::console(port),
    };
    let port = server.port;
    let mut app = App::new();
    let is_room = room.is_some();
    if let Some(name) = room {
        app.insert_resource(logging::Room(name));
    }
    app.add_plugins((
        logging::log_plugin(),
        logging::plugin,
        server,
        config::plugin,
        console::Console { port },
    ));
    if ServerOnly::load().record_matches > 0 {
        app.add_plugins(Recorder::default());
    }
    if is_room {
        app.add_plugins(room::plugin);
    }
    #[cfg(feature = "profile")]
    app.add_plugins(orbifrag_core::profiler::plugin);
    let exit = app.run();
    // The match and its recording end with the app, which `run` has taken apart.
    recording::finish();
    exit
}

fn understand(options: Options) -> Result<Run, String> {
    match options.words.first().map(String::as_str) {
        Some("command") if options.words.len() > 1 => Ok(Run::Command {
            port: options.port,
            line: options.words[1..].join(" "),
        }),
        Some("command") => Err("command needs a command, such as: command status".into()),
        Some("console") if options.words.len() == 1 => Ok(Run::Console { port: options.port }),
        Some("room") => one_room(options),
        _ => server(options),
    }
}

/// `room NAME ADDRESS MAP`, as in `doorman.rs`.
fn one_room(options: Options) -> Result<Run, String> {
    let words: Vec<&str> = options.words.iter().map(String::as_str).collect();
    let ["room", name, address, map] = words[..] else {
        return Err("only the doorman can open a room".into());
    };
    let address = read_address(address)?;
    let map = (MAPS.iter().position(|it| it.name == map))
        .ok_or_else(|| format!("there's no map called {map}"))?;
    let server = DedicatedServer {
        port: options.port,
        browsers: Some(Browsers {
            file: None,
            ..Browsers::new(address, options.port)
        }),
        trouble: options.trouble,
        key: room::read_key()?,
        map,
    };
    Ok(Run::Room(name.into(), server))
}

fn read_address(address: &str) -> Result<Ipv4Addr, String> {
    address
        .parse()
        .map_err(|_| format!("{address} isn't an IP address, such as 192.168.1.20"))
}

fn server(options: Options) -> Result<Run, String> {
    let Options {
        words,
        port,
        trouble,
    } = options;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let browsers = match words[..] {
        [] => None,
        ["browsers", address] => {
            let address = read_address(address)?;
            let ServerOnly {
                rooms: limits,
                record_matches,
            } = ServerOnly::load();
            let recorded = record_matches > 0;
            if limits.max > 1 {
                return Ok(Run::Rooms(Doorman {
                    port,
                    address,
                    trouble,
                    limits,
                    recorded,
                }));
            }
            Some(Browsers {
                recorded,
                ..Browsers::new(address, port)
            })
        }
        ["browsers"] => return Err("browsers needs this machine's IP address".into()),
        _ => return Err(format!("don't know what to do with: {}", words.join(" "))),
    };
    check_port(port)?;
    let mut key = Key::default();
    if let Some(browsers) = &browsers {
        check_port(browsers.port)?;
        // Players come through the website, which hands out tickets with keys only this run of
        // the server knows.
        let tokens = Tokens::new(
            (browsers.address, port).into(),
            (browsers.address, browsers.port).into(),
        )?;
        let at = port + tokens::PORT_AFTER_GAME;
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, at)).map_err(|error| {
            format!("Can't hand out tickets on port {at}: {error}. Try another --port.")
        })?;
        key = tokens.key();
        tokens.serve(listener);
    }
    Ok(Run::Serve(DedicatedServer {
        port,
        browsers,
        trouble,
        key,
        map: 0,
    }))
}
