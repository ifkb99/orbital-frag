//! What the page around the game (web/index.html) has to say to it.

use crate::net::{Address, Mode};

/// The page puts the server's address on the canvas if the player chose to play online.
pub fn mode() -> Mode {
    let host = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("game"))
        .and_then(|canvas| canvas.get_attribute("data-server"));
    match host {
        Some(host) => Mode::Join {
            host: Address::Web(host),
        },
        None => Mode::Solo,
    }
}
