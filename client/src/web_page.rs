//! What the page around the game (web/index.html) has to say to it.

use bevy::prelude::*;
use orbifrag_core::net::PROTOCOL;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::{join::Way, play::Mode};

pub fn plugin(app: &mut App) {
    app.add_systems(PostUpdate, rest_while_hidden);
}

/// The page keeps the game going for a while when its tab is hidden. Pictures that nobody
/// sees would pile up, and freeze the game for as long when the player comes back.
fn rest_while_hidden(mut cameras: Query<&mut Camera>) {
    let hidden = web_sys::window()
        .and_then(|window| window.document())
        .is_some_and(|document| document.hidden());
    for mut camera in &mut cameras {
        if camera.is_active == hidden {
            camera.is_active = !hidden;
        }
    }
}

fn element(id: &str) -> Option<web_sys::Element> {
    web_sys::window()?.document()?.get_element_by_id(id)
}

#[wasm_bindgen]
extern "C" {
    /// Reads the file that the core's `browsers.rs` writes, and puts what it says on the
    /// canvas. Fails with a text for the player.
    #[wasm_bindgen(js_name = findServer, catch)]
    async fn ask_for_server() -> Result<(), wasm_bindgen::JsValue>;
}

#[wasm_bindgen]
extern "C" {
    /// The commit that the website's files were built from.
    #[wasm_bindgen(js_name = newestVersion, catch)]
    async fn ask_for_version() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
}

/// What the website has now, if it says.
pub async fn newest_version() -> Option<String> {
    ask_for_version().await.ok()?.as_string()
}

fn on_canvas(name: &str) -> Option<String> {
    element("game")?.get_attribute(name)
}

/// How to get to the server, if the page already looked for it.
fn server() -> Option<Mode> {
    Some(Mode::Join {
        host: on_canvas("data-address")?.parse().ok()?,
        way: Way::WebTransport {
            fingerprint: on_canvas("data-fingerprint")?,
        },
    })
}

/// The name typed on the page, if the page asked.
pub fn name() -> Option<String> {
    on_canvas("data-name")
}

/// What the player chose on the page.
pub fn mode() -> Mode {
    server().unwrap_or(Mode::Solo)
}

/// Looks for the server again, because it may have a new certificate by now. If it was
/// updated, only a new page can join it, so this one goes away.
pub async fn find_server() -> Result<Mode, String> {
    ask_for_server()
        .await
        .map_err(|problem| problem.as_string().unwrap_or_default())?;
    if on_canvas("data-protocol") != Some(format!("{PROTOCOL:x}"))
        && let Some(window) = web_sys::window()
        && window.location().reload().is_ok()
    {
        return Err("The game was updated. Loading the new version...".into());
    }
    server().ok_or("The server's address makes no sense.".into())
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
