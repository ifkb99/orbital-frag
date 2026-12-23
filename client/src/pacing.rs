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
//!
//! Two things keep the mouse quick, measured on 23 December 2026 with a 60 Hz screen that was
//! simulated:
//! - The wait comes after a frame has been handed over for drawing, and before the next one reads
//!   the mouse. At the end of the game's own work it would come between the two, as it once did.
//!   Then a cap of 60 made everything 11 ms later, also without vsync.
//! - With vsync, the cap is a little below what the screen can show. Any faster, and finished
//!   frames queue up for it: 60 ms from reading the mouse until it shows, against about 37. The
//!   price is one picture every few seconds that stays for twice as long.

use std::time::Duration;

use bevy::{
    platform::time::Instant,
    prelude::*,
    render::pipelined_rendering::RenderExtractApp,
    window::{Monitor, OnMonitor, PresentMode, PrimaryWindow},
};

use crate::settings::LocalSettings;

/// How much of the screen's refresh rate the game uses with vsync.
const BELOW: f32 = 0.997;

pub fn plugin(app: &mut App) {
    app.init_resource::<Cap>()
        .add_systems(Update, set_vsync.run_if(resource_changed::<LocalSettings>))
        .add_systems(Last, set_cap);
    let mut next = None;
    // Drawing happens on another thread, which gets the frame here.
    let Some(hand_over) = app.get_sub_app_mut(RenderExtractApp) else {
        app.add_systems(
            Last,
            (move |cap: Res<Cap>| wait(&mut next, *cap)).after(set_cap),
        );
        return;
    };
    let mut usual = hand_over.take_extract();
    hand_over.set_extract(move |game, own| {
        if let Some(usual) = &mut usual {
            usual(game, own);
        }
        wait(&mut next, *game.resource::<Cap>());
    });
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

/// At most this many frames a second.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
struct Cap(Option<f32>);

impl Cap {
    /// `screen` is how often it refreshes in a second, if it says so.
    fn of(settings: &LocalSettings, screen: Option<f32>) -> Self {
        let wanted = Some(settings.max_fps).filter(|it| *it > 0.0);
        let screen = (screen.filter(|it| settings.vsync && *it > 0.0)).map(|it| it * BELOW);
        Self(match (wanted, screen) {
            (Some(wanted), Some(screen)) => Some(wanted.min(screen)),
            (wanted, screen) => wanted.or(screen),
        })
    }
}

fn set_cap(
    settings: Res<LocalSettings>,
    window: Option<Single<&OnMonitor, With<PrimaryWindow>>>,
    monitors: Query<&Monitor>,
    mut cap: ResMut<Cap>,
) {
    let screen = (window.and_then(|it| monitors.get(it.0).ok()))
        .and_then(|it| it.refresh_rate_millihertz)
        .map(|it| it as f32 / 1000.0);
    let new = Cap::of(&settings, screen);
    if cap.set_if_neq(new) {
        let fps = new
            .0
            .map_or("no limit".into(), |it| format!("at most {it:.1}"));
        let screen = screen.map_or("unknown".into(), |it| format!("{it:.1} Hz"));
        info!("Frames a second: {fps}. The screen: {screen}");
    }
}

fn wait(next: &mut Option<Instant>, cap: Cap) {
    let Cap(Some(fps)) = cap else {
        *next = None;
        return;
    };
    let now = Instant::now();
    // Aim for an even rhythm, but never rush to catch up after a slow frame.
    let target = next.map_or(now, |next| next.max(now));
    std::thread::sleep(target - now);
    *next = Some(target + Duration::from_secs_f32(1.0 / fps));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vsync_stays_below_the_screen() {
        let cap = |vsync, max_fps, screen| {
            let settings = LocalSettings {
                vsync,
                max_fps,
                ..default()
            };
            Cap::of(&settings, screen).0
        };
        let below = |fps: Option<f32>, screen: f32| {
            let fps = fps.unwrap();
            assert!(fps < screen && fps > screen * 0.99, "{fps} of {screen}");
        };
        below(cap(true, 240.0, Some(60.0)), 60.0);
        below(cap(true, 0.0, Some(144.0)), 144.0);
        // A lower cap still counts, and so does the usual one when the screen says nothing.
        assert_eq!(cap(true, 30.0, Some(60.0)), Some(30.0));
        assert_eq!(cap(true, 240.0, None), Some(240.0));
        assert_eq!(cap(true, 0.0, None), None);
        // Without vsync the screen doesn't matter.
        assert_eq!(cap(false, 240.0, Some(60.0)), Some(240.0));
        assert_eq!(cap(false, 0.0, Some(60.0)), None);
    }
}
