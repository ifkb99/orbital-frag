//! Hosts a match for others to join, without a window or a player here.

use bevy::prelude::*;
use orbifrag_core::{
    browsers::Browsers,
    command_line::{self, OPTIONS, Options, check_port},
    config,
    host::DedicatedServer,
    logging,
};

const USAGE: &str = "\
Usage: orbifrag-server [browsers ADDRESS] [OPTIONS]

  browsers ADDRESS     Let browsers join too, on the next port. ADDRESS is the IP address
                       where they can reach this machine. The website needs the file that
                       this writes: browsers/server.json";

fn main() -> AppExit {
    let server = match command_line::read(&format!("{USAGE}\n\n{OPTIONS}"), server) {
        Ok(server) => server,
        Err(exit) => return exit,
    };
    App::new()
        .add_plugins((
            logging::log_plugin(),
            logging::plugin,
            server,
            config::plugin,
        ))
        .run()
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
    if let Some(browsers) = &browsers {
        check_port(browsers.port)?;
    }
    Ok(DedicatedServer {
        port,
        browsers,
        trouble,
    })
}
