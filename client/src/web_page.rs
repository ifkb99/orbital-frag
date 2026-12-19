//! What the page around the game (web/index.html) has to say to it.

use crate::{join::Way, play::Mode};

/// The page puts this on the canvas if the player chose to play online. It comes from the
/// file that the core's `browsers.rs` writes.
pub fn mode() -> Mode {
    let canvas = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("game"));
    let read = |name| {
        canvas
            .as_ref()
            .and_then(|canvas| canvas.get_attribute(name))
    };
    match (read("data-address"), read("data-fingerprint")) {
        (Some(address), Some(fingerprint)) => Mode::Join {
            host: address.parse().expect("an IP address and a port"),
            way: Way::WebTransport { fingerprint },
        },
        _ => Mode::Solo,
    }
}
