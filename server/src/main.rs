//! Hosts a match for others to join, without a window or a player here.

use bevy::prelude::*;
use orbifrag_core::{
    command_line::{self, OPTIONS, Options},
    config,
    host::DedicatedServer,
    logging,
};

fn main() -> AppExit {
    let usage = format!("Usage: orbifrag-server [OPTIONS]\n\n{OPTIONS}");
    let Options { port, trouble, .. } = match command_line::read(&usage, only_options) {
        Ok(options) => options,
        Err(exit) => return exit,
    };
    App::new()
        .add_plugins((
            logging::log_plugin(),
            logging::plugin,
            DedicatedServer { port, trouble },
            config::plugin,
        ))
        .run()
}

fn only_options(options: Options) -> Result<Options, String> {
    if let Some(word) = options.words.first() {
        return Err(format!("don't know what to do with: {word}"));
    }
    command_line::check_port(options.port)?;
    Ok(options)
}
