//! What the page around the game (web/index.html) has to say to it.

use bevy::prelude::*;
use orbifrag_core::net::{PROTOCOL, Ticket};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::{join::Way, play::Mode};

pub fn plugin(app: &mut App) {
    app.add_systems(PostUpdate, (rest_while_hidden, show_link))
        .add_systems(Last, leave_the_loading_screen.run_if(run_once_shown));
}

/// The page shows the logo until the game has drawn something to see instead. The first
/// frames take long, while the browser readies the shaders.
const FRAMES_BEFORE_SHOWING: u32 = 3;

fn run_once_shown(mut frames: Local<u32>) -> bool {
    *frames += 1;
    *frames == FRAMES_BEFORE_SHOWING
}

fn leave_the_loading_screen() {
    if let Some(status) = element("status") {
        status.remove();
    }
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
    async fn ask_for_server(which: &str, room: &str) -> Result<(), wasm_bindgen::JsValue>;

    /// The list as the server sends it, or nothing.
    #[wasm_bindgen(js_name = listRooms, catch)]
    async fn ask_for_rooms() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;

    /// Copies the browser's address, which is the link while playing.
    #[wasm_bindgen(js_name = copyLink)]
    pub fn copy_link();

    /// Makes the browser's address a link to the room that the ticket was for, or to none.
    #[wasm_bindgen(js_name = showLink)]
    fn show_link_to_room(playing: bool);
}

/// While playing in a room, the address on top is the link to it. Leaving it takes that away, so
/// that loading the page again doesn't lead back.
fn show_link(mode: Res<Mode>, mut shown: Local<bool>) {
    let playing = matches!(*mode, Mode::Join { .. });
    // Also when it's another room. Nothing at the start, when whoever has a link may practice
    // alone first.
    if mode.is_changed() && (playing || *shown) {
        show_link_to_room(playing);
        *shown = playing;
    }
}

#[wasm_bindgen]
extern "C" {
    /// The commit that the website's files were built from.
    #[wasm_bindgen(js_name = newestVersion, catch)]
    async fn ask_for_version() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
}

/// Which room to play in.
pub enum Which {
    /// The one in the browser's address if there is one, for whoever practiced first.
    Any,
    /// The one that the last ticket was for. If it has closed, any will do.
    Same,
    This(String),
}

/// The room that the last ticket was for, if the server has several.
pub fn room() -> Option<String> {
    on_canvas("data-room").filter(|it| !it.is_empty())
}

/// The list of rooms, if the server has one.
pub async fn rooms() -> Option<String> {
    ask_for_rooms().await.ok()?.as_string()
}

/// What the website has now, if it says.
pub async fn newest_version() -> Option<String> {
    ask_for_version().await.ok()?.as_string()
}

fn on_canvas(name: &str) -> Option<String> {
    element("game")?.get_attribute(name)
}

/// How to get to the server, if the page already looked for it. With a ticket for one
/// connection, which is why the page looks again before every try.
fn server() -> Option<Mode> {
    Some(Mode::Join {
        host: on_canvas("data-address")?.parse().ok()?,
        way: Way::WebTransport {
            fingerprint: on_canvas("data-fingerprint")?,
        },
        ticket: Some(Ticket::from_text(&on_canvas("data-ticket")?)?),
    })
}

/// The name typed on the page, if the page asked.
pub fn name() -> Option<String> {
    on_canvas("data-name")
}

/// What the player chose on the page.
pub fn mode() -> Mode {
    if on_canvas("data-trial").is_some() {
        return Mode::Trial;
    }
    server().unwrap_or(Mode::Solo)
}

/// Looks for the server again, because it may have a new certificate by now. If it was
/// updated, only a new page can join it, so this one goes away.
pub async fn find_server(which: Which) -> Result<Mode, String> {
    let (which, room) = match &which {
        Which::Any => ("any", ""),
        Which::Same => ("same", ""),
        Which::This(room) => ("this", room.as_str()),
    };
    ask_for_server(which, room)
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

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

pub fn is_fullscreen() -> bool {
    document().is_some_and(|document| document.fullscreen_element().is_some())
}

/// The whole page, so that the canvas fills the screen. Browsers only allow it soon after a
/// click or a key, which a menu button is. The page keeps Esc for the game while it's
/// fullscreen, where the browser can.
pub fn set_fullscreen(full: bool) {
    let Some(document) = document() else {
        return;
    };
    if !full {
        document.exit_fullscreen();
    } else if let Some(page) = document.document_element()
        && page.request_fullscreen().is_err()
    {
        bevy::log::warn!("The browser won't go fullscreen");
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
