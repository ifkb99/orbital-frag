//! Paces frames ourselves, instead of leaving it to vsync.
//!
//! With plain vsync (`PresentMode::Fifo`, Bevy's default), any hiccup outside the game
//! makes frames queue up and arrive in bursts. A program recording the screen on X11 was
//! enough to cause gaps of 60 to 90 ms, while still averaging 60 fps. `Mailbox` always
//! shows the newest finished frame without tearing, which shortened those gaps, and the
//! cap here stops it from using the whole GPU.
//!
//! Vsync is still there as a setting, off at first. Not every system has `Mailbox`: NVIDIA on
//! X11 may not, and without it the picture tears. Vsync also draws no frames that nobody sees.
//! The cap still counts, if it's lower.

use std::time::Duration;

use bevy::{
    platform::time::Instant,
    prelude::*,
    window::{PresentMode, PrimaryWindow},
};

use crate::{perf, settings::LocalSettings};

pub fn plugin(app: &mut App) {
    // At the very end of the frame, so the next one starts with fresh input.
    app.add_systems(Last, wait_for_next_frame.after(perf::frame_ended))
        .add_systems(Update, set_vsync.run_if(resource_changed::<LocalSettings>));
}

/// Where a system doesn't have `Mailbox`, Bevy takes the next best.
pub fn present_mode(settings: &LocalSettings) -> PresentMode {
    if settings.vsync {
        PresentMode::Fifo
    } else {
        PresentMode::Mailbox
    }
}

fn set_vsync(settings: Res<LocalSettings>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    let wanted = present_mode(&settings);
    // Any change to the window makes Bevy look at all of it.
    if window.present_mode != wanted {
        window.present_mode = wanted;
    }
}

fn wait_for_next_frame(mut next: Local<Option<Instant>>, settings: Res<LocalSettings>) {
    if settings.max_fps <= 0.0 {
        return;
    }
    let frame = Duration::from_secs_f32(1.0 / settings.max_fps);
    let now = Instant::now();
    // Aim for an even rhythm, but never rush to catch up after a slow frame.
    let target = next.map_or(now, |next| next.max(now));
    std::thread::sleep(target - now);
    *next = Some(target + frame);
}
