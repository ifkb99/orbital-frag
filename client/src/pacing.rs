//! Paces frames ourselves, instead of leaving it to vsync.
//!
//! With plain vsync (`PresentMode::Fifo`, Bevy's default), any hiccup outside the game
//! makes frames queue up and arrive in bursts. A program recording the screen on X11 was
//! enough to cause gaps of 60 to 90 ms, while still averaging 60 fps. `Mailbox` always
//! shows the newest finished frame without tearing, which shortened those gaps, and the
//! cap here stops it from using the whole GPU.

use std::time::Duration;

use bevy::{platform::time::Instant, prelude::*};

use crate::{perf, settings::LocalSettings};

pub fn plugin(app: &mut App) {
    // At the very end of the frame, so the next one starts with fresh input.
    app.add_systems(Last, wait_for_next_frame.after(perf::frame_ended));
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
