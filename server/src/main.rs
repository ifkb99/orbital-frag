//! Hosts a match for others to join, without a window or a player here. And sends it
//! commands.

mod console;

use std::net::{Ipv4Addr, TcpListener};

use bevy::prelude::*;
use orbifrag_core::{
    browsers::Browsers,
    command_line::{self, OPTIONS, Options, check_port},
    config,
    host::DedicatedServer,
    logging,
    tokens::{self, Key, Tokens},
};

const USAGE: &str = "\
Usage: orbifrag-server [browsers ADDRESS] [OPTIONS]
       orbifrag-server command COMMAND [--port PORT]
       orbifrag-server console [--port PORT]

  browsers ADDRESS     Let browsers join too, on the next port. ADDRESS is the IP address
                       where they can reach this machine. The website needs the file that
                       this writes, browsers/server.json, and passes on the tickets that
                       this hands out two ports on (TCP). Then only those can join.
  command COMMAND      Send a command to the server that runs from this folder, such as
                       status, kick NAME or bots 2. command help lists them all.
  console              Type commands for that server, one after the other";

/// What to do.
enum Run {
    Serve(DedicatedServer),
    Command { port: u16, line: String },
    Console { port: u16 },
}

fn main() -> AppExit {
    let run = match command_line::read(&format!("{USAGE}\n\n{OPTIONS}"), understand) {
        Ok(run) => run,
        Err(exit) => return exit,
    };
    let server = match run {
        Run::Serve(server) => server,
        Run::Command { port, line } => return console::send(port, &line),
        Run::Console { port } => return console::console(port),
    };
    let port = server.port;
    let mut app = App::new();
    app.add_plugins((
        logging::log_plugin(),
        logging::plugin,
        server,
        config::plugin,
        console::Console { port },
    ));
    #[cfg(feature = "profile")]
    app.add_plugins(orbifrag_core::profiler::plugin);
    app.run()
}

fn understand(options: Options) -> Result<Run, String> {
    match options.words.first().map(String::as_str) {
        Some("command") if options.words.len() > 1 => Ok(Run::Command {
            port: options.port,
            line: options.words[1..].join(" "),
        }),
        Some("command") => Err("command needs a command, such as: command status".into()),
        Some("console") if options.words.len() == 1 => Ok(Run::Console { port: options.port }),
        _ => server(options).map(Run::Serve),
    }
}

fn server(options: Options) -> Result<DedicatedServer, String> {
    let Options {
        words,
        port,
        trouble,
    } = options;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let browsers = match words[..] {
        [] => None,
        ["browsers", address] => {
            let address = address
                .parse()
                .map_err(|_| format!("{address} isn't an IP address, such as 192.168.1.20"))?;
            Some(Browsers::new(address, port))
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
    Ok(DedicatedServer {
        port,
        browsers,
        trouble,
        key,
    })
}
