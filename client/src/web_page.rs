//! What the page around the game (web/index.html) has to say to it.

use crate::{join::Way, play::Mode};

fn element(id: &str) -> Option<web_sys::Element> {
    web_sys::window()?.document()?.get_element_by_id(id)
}

/// The page puts this on the canvas if the player chose to play online. It comes from the
/// file that the core's `browsers.rs` writes.
pub fn mode() -> Mode {
    let canvas = element("game");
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

/// Back to the page as it was before the game started.
pub fn reload() {
    if let Some(window) = web_sys::window()
        && window.location().reload().is_err()
    {
        bevy::log::error!("Can't reload the page");
    }
}

/// Pixels of the screen for each one of the page.
pub fn pixel_ratio() -> f32 {
    web_sys::window().map_or(1.0, |window| window.device_pixel_ratio() as f32)
}

/// Makes the canvas this much smaller, and stretches it to fill the page again.
pub fn set_sharpness(sharpness: f32) {
    let size = sharpness * 100.0;
    let stretch = 1.0 / sharpness;
    let style = format!("width: {size}%; height: {size}%; transform: scale({stretch})");
    if let Some(screen) = element("screen")
        && screen.set_attribute("style", &style).is_err()
    {
        bevy::log::error!("Can't change the sharpness");
    }
}
