//! One player's own preferences. Never sent over the network, and kept for the next time.

use std::ops::RangeInclusive;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::look::Upright;

/// The public server's website, and the address to join it by: the desktop game gets a ticket
/// there (`website.rs`).
pub const PUBLIC: &str = "orbifrag.nyaaa.fun";

/// The public server's address from before it wanted tickets. Saved settings with it mean
/// [`PUBLIC`].
const OLD_PUBLIC: &str = "72.62.114.183";

#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalSettings {
    /// Degrees turned per 100 pixels of mouse movement.
    pub mouse_sensitivity: f32,
    /// Degrees rolled per second while holding a roll key.
    pub roll_speed: f32,
    /// From top to bottom, in degrees.
    pub field_of_view: f32,
    /// Frame rate cap. 0 means no cap. Browsers ignore it and follow the screen.
    pub max_fps: f32,
    /// Shows one frame each time the screen refreshes, as `pacing.rs` explains. Browsers ignore
    /// it, because they always do.
    pub vsync: bool,
    pub fullscreen: bool,
    /// Whether the three after it count (`comfort.rs`).
    pub comfort: bool,
    /// How the view gets upright once the boots are on.
    pub turn_upright: Upright,
    /// Lines at the sides that never move.
    pub visor: bool,
    /// How dark the edges get in a fast turn, from 0 to 1.
    pub dark_edges: f32,
    /// In pixels. Browsers ignore it, because the page decides.
    pub resolution: Option<(u32, u32)>,
    /// How finely browsers draw, where 1 is every pixel of the screen.
    pub sharpness: f32,
    /// From 0, silent, to 1.
    pub volume: f32,
    /// Of the music, from 0 to 1, under the volume of everything.
    pub music: f32,
    /// Whether a ghost flies along in the time trial, and is heard.
    pub ghost: bool,
    /// Whether links on websites open this game (`register.rs`). Browsers ignore it.
    pub links: bool,
    /// Where to join, as last typed.
    pub address: String,
    /// What others see. Without one, the host picks one.
    pub name: String,
    /// Which keys do what. Last, because TOML wants tables after everything else.
    pub keys: crate::keys::Bindings,
}

pub const SENSITIVITIES: RangeInclusive<f32> = 0.5..=40.0;
pub const ROLL_SPEEDS: RangeInclusive<f32> = 20.0..=360.0;
pub const FIELDS_OF_VIEW: RangeInclusive<f32> = 50.0..=110.0;
pub const FRAME_RATES: RangeInclusive<f32> = 0.0..=500.0;
pub const VOLUMES: RangeInclusive<f32> = 0.0..=1.0;
pub const SHARPNESSES: RangeInclusive<f32> = 0.25..=1.0;
pub const DARKNESSES: RangeInclusive<f32> = 0.0..=1.0;
const SMALLEST_FRAME_RATE: f32 = 30.0;

impl Default for LocalSettings {
    fn default() -> Self {
        Self {
            mouse_sensitivity: 8.6,
            roll_speed: 86.0,
            field_of_view: 75.0,
            max_fps: 240.0,
            vsync: false,
            fullscreen: false,
            comfort: true,
            turn_upright: Upright::Quickly,
            visor: true,
            dark_edges: 0.3,
            resolution: None,
            sharpness: 1.0,
            volume: 0.7,
            music: 0.6,
            ghost: true,
            links: true,
            address: PUBLIC.into(),
            name: String::new(),
            keys: default(),
        }
    }
}

impl LocalSettings {
    pub fn upright(&self) -> Upright {
        if self.comfort {
            self.turn_upright
        } else {
            Upright::Quickly
        }
    }

    /// Anything can be in a file that was edited by hand.
    fn sane(mut self) -> Self {
        let normal = Self::default();
        for (value, range, normal) in [
            (
                &mut self.mouse_sensitivity,
                SENSITIVITIES,
                normal.mouse_sensitivity,
            ),
            (&mut self.roll_speed, ROLL_SPEEDS, normal.roll_speed),
            (
                &mut self.field_of_view,
                FIELDS_OF_VIEW,
                normal.field_of_view,
            ),
            (&mut self.max_fps, FRAME_RATES, normal.max_fps),
            (&mut self.sharpness, SHARPNESSES, normal.sharpness),
            (&mut self.volume, VOLUMES, normal.volume),
            (&mut self.music, VOLUMES, normal.music),
            (&mut self.dark_edges, DARKNESSES, normal.dark_edges),
        ] {
            *value = if value.is_finite() {
                value.clamp(*range.start(), *range.end())
            } else {
                normal
            };
        }
        // Nobody could get back out of the settings at 1 frame per second.
        if self.max_fps > 0.0 {
            self.max_fps = self.max_fps.max(SMALLEST_FRAME_RATE);
        }
        if let Some((width, height)) = self.resolution
            && (width < 640 || height < 360 || width > 16384 || height > 16384)
        {
            self.resolution = None;
        }
        // The public server's address, which only lets in who comes through its website now.
        if self.address.trim() == OLD_PUBLIC {
            self.address = PUBLIC.into();
        }
        self
    }

    /// The ones from last time, if there are any.
    pub fn load() -> Self {
        let Some(text) = storage::read("settings") else {
            return Self::default();
        };
        match toml::from_str::<Self>(&text) {
            Ok(settings) => settings.sane(),
            // Too early to log anything.
            Err(error) => {
                eprintln!("Can't use the saved settings: {error}");
                Self::default()
            }
        }
    }

    fn save(&self) {
        #[cfg(target_family = "wasm")]
        storage::write_name(&self.name);
        let result = toml::to_string(self)
            .map_err(|error| error.to_string())
            .and_then(|text| storage::write("settings", &text));
        if let Err(error) = result {
            warn!("Can't save your settings: {error}");
        }
    }
}

/// Keeps changes for the next time. [`LocalSettings`] has to be there already.
pub fn plugin(app: &mut App) {
    app.add_systems(Last, keep);
}

fn keep(
    settings: Res<LocalSettings>,
    mut exits: MessageReader<AppExit>,
    time: Res<Time<Real>>,
    mut unsaved_for: Local<Option<f32>>,
) {
    /// Seconds without further changes, so that dragging a slider saves once.
    const CALM: f32 = 0.5;

    if settings.is_changed() && !settings.is_added() {
        *unsaved_for = Some(0.0);
    }
    let Some(waited) = &mut *unsaved_for else {
        return;
    };
    *waited += time.delta_secs();
    if *waited > CALM || exits.read().next().is_some() {
        settings.save();
        *unsaved_for = None;
    }
}

/// What this machine keeps for the next time, each under a name of its own.
#[cfg(not(target_family = "wasm"))]
pub mod storage {
    use std::{fs, path::PathBuf};

    /// In the place this system has for it, so it doesn't matter where the game is started.
    pub fn folder() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("orbifrag"))
    }

    fn file(name: &str) -> Option<PathBuf> {
        Some(folder()?.join(format!("{name}.toml")))
    }

    pub fn read(name: &str) -> Option<String> {
        fs::read_to_string(file(name)?).ok()
    }

    pub fn write(name: &str, text: &str) -> Result<(), String> {
        let file = file(name).ok_or("this system has no place for settings")?;
        let folder = file.parent().expect("it's in a folder");
        fs::create_dir_all(folder)
            .and_then(|()| fs::write(&file, text))
            .map_err(|error| format!("{}: {error}", file.display()))
    }
}

#[cfg(target_family = "wasm")]
pub mod storage {
    fn key(name: &str) -> String {
        format!("orbifrag-{name}")
    }

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    pub fn read(name: &str) -> Option<String> {
        storage()?.get_item(&key(name)).ok()?
    }

    pub fn write(name: &str, text: &str) -> Result<(), String> {
        let storage = storage().ok_or("this browser doesn't allow it")?;
        storage
            .set_item(&key(name), text)
            .map_err(|_| "this browser has no room for them".into())
    }

    /// For the page around the game, which asks for it before the game starts.
    pub fn write_name(name: &str) {
        if let Some(storage) = storage() {
            let _ = storage.set_item("orbifrag-name", name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_the_same() {
        let settings = LocalSettings {
            mouse_sensitivity: 3.25,
            fullscreen: true,
            vsync: true,
            comfort: false,
            turn_upright: Upright::AtOnce,
            resolution: Some((2560, 1440)),
            address: "192.168.1.20:7000".into(),
            name: "Ana \"the rocket\"".into(),
            ..default()
        };
        for settings in [settings, LocalSettings::default()] {
            let text = toml::to_string(&settings).unwrap();
            assert_eq!(toml::from_str::<LocalSettings>(&text).unwrap(), settings);
            assert_eq!(settings.clone().sane(), settings);
        }
    }

    #[test]
    fn old_and_broken_files_still_give_a_playable_game() {
        // From a version that didn't have the rest yet, and one that had more.
        let text = "field_of_view = 90.0\nsmell = 0.5";
        let read = toml::from_str::<LocalSettings>(text).unwrap();
        assert_eq!(read.field_of_view, 90.0);
        assert_eq!(read.max_fps, 240.0);

        let text = "mouse_sensitivity = nan\nfield_of_view = 4000.0\nmax_fps = 1.0\n\
                    volume = 3.0\n\
                    resolution = [3, 4]";
        let read = toml::from_str::<LocalSettings>(text).unwrap().sane();
        let expected = LocalSettings {
            field_of_view: 110.0,
            max_fps: 30.0,
            volume: 1.0,
            ..default()
        };
        assert_eq!(read, expected);

        // Saved before the public server wanted tickets from its website.
        let read = toml::from_str::<LocalSettings>("address = \"72.62.114.183\"").unwrap();
        assert_eq!(read.sane().address, PUBLIC);
    }
}
