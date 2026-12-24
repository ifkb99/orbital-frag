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
//! With vsync, the cap is a little below what the screen can show. Any faster, and finished frames
//! queue up for it: 60 ms from reading the mouse until it shows, against about 37, measured on 23
//! December 2026 with a 60 Hz screen that was simulated. The price is one picture every few
//! seconds that stays for twice as long.
//!
//! Each frame waits twice, in [`Pace`]:
//! - Right before it's handed over for drawing, so that frames come at an even pace. Without this
//!   one, a frame came sooner or later by as much as the game had to do for it, which is a lot when
//!   it hosts bots. That's how it was for a few hours on 23 December: 2 to 5 of 100 frames took
//!   over 20 ms, where none did before.
//! - Before it reads the mouse, for as long as leaves the game enough time for its work. The less
//!   there is to do, the later it can look at the mouse, and the sooner that shows.
//!
//! While playing, neither wait is all sleep. Many processors slow down as soon as they rest, and
//! need several ms to get going again: at a cap of 60, an i9-14900K with the usual settings of
//! Ubuntu took 1.9 ms for some work without rests, and 8 ms with them. Hosting seven bots, the
//! game's slowest 1 in 100 frames took 19 ms instead of about 10. So [`rest`] stays awake for most
//! of it, for about a quarter more of one core.

use std::{collections::VecDeque, time::Duration};

use bevy::{
    platform::time::Instant,
    prelude::*,
    render::pipelined_rendering::RenderExtractApp,
    window::{Monitor, OnMonitor, PresentMode, PrimaryWindow},
};

use orbifrag_core::player::LocalPlayer;

use crate::settings::LocalSettings;

/// How much of the screen's refresh rate the game uses with vsync.
const BELOW: f32 = 0.997;

pub fn plugin(app: &mut App) {
    app.init_resource::<Cap>()
        .init_resource::<Awake>()
        .add_systems(Update, set_vsync.run_if(resource_changed::<LocalSettings>))
        .add_systems(Last, (set_cap, stay_awake));
    let mut pace = Pace::default();
    // Drawing happens on another thread, which gets the frame here.
    let Some(hand_over) = app.get_sub_app_mut(RenderExtractApp) else {
        app.add_systems(
            Last,
            (move |cap: Res<Cap>, awake: Res<Awake>| pace.wait_to_hand_over(*cap, *awake))
                .after(set_cap)
                .after(stay_awake),
        );
        return;
    };
    let mut usual = hand_over.take_extract();
    hand_over.set_extract(move |game, own| {
        let (cap, awake) = (*game.resource::<Cap>(), *game.resource::<Awake>());
        pace.wait_to_hand_over(cap, awake);
        if let Some(usual) = &mut usual {
            usual(game, own);
        }
        pace.wait_to_begin(cap, awake);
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

/// Whether the processor should stay quick while a frame waits.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
struct Awake(bool);

/// Only while someone plays: a menu, or a game in the background, can take its time.
fn stay_awake(
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    playing: Query<(), With<LocalPlayer>>,
    mut awake: ResMut<Awake>,
    mut cores: Local<Option<usize>>,
) {
    /// With fewer, drawing and the sound need them all.
    const CORES: usize = 4;

    let cores = *cores
        .get_or_insert_with(|| std::thread::available_parallelism().map_or(1, |it| it.into()));
    let focused = window.is_some_and(|it| it.focused);
    // A bench measures what it's like to play, also in a window that nobody clicked on.
    #[cfg(feature = "bench")]
    let focused = focused || crate::bench::RUNNING.load(std::sync::atomic::Ordering::Relaxed);
    awake.set_if_neq(Awake(cores >= CORES && !playing.is_empty() && focused));
}

fn rest(until: Instant, Awake(awake): Awake) {
    /// Short enough that no processor slows down, as measured with frames of 8 and 17 ms.
    const NAP: Duration = Duration::from_micros(100);
    const BETWEEN: Duration = Duration::from_micros(300);

    let left = || until.saturating_duration_since(Instant::now());
    if !awake {
        std::thread::sleep(left());
        return;
    }
    while !left().is_zero() {
        // A nap can take longer than it should.
        if left() > NAP + BETWEEN {
            std::thread::sleep(NAP);
        }
        let nap_at = Instant::now() + BETWEEN;
        while Instant::now() < nap_at.min(until) {
            std::hint::spin_loop();
        }
    }
}

/// When frames begin, and when they're handed over for drawing.
#[derive(Debug, Default)]
struct Pace {
    /// When the next one should be handed over.
    next: Option<Instant>,
    /// When the game began to work on it.
    began: Option<Instant>,
    /// How long that took for each of the last few frames.
    work: VecDeque<Duration>,
}

impl Pace {
    fn wait_to_hand_over(&mut self, cap: Cap, awake: Awake) {
        rest(self.hand_over_at(Instant::now(), cap), awake);
    }

    fn wait_to_begin(&mut self, cap: Cap, awake: Awake) {
        rest(self.begin_at(Instant::now(), cap), awake);
        self.began = Some(Instant::now());
    }

    /// The game is done with its work. Never before `now`.
    fn hand_over_at(&mut self, now: Instant, Cap(cap): Cap) -> Instant {
        /// How many frames to remember: about a second of them.
        const FRAMES: usize = 100;

        if let Some(began) = self.began.take() {
            self.work.push_back(now - began);
            if self.work.len() > FRAMES {
                self.work.pop_front();
            }
        }
        let Some(fps) = cap else {
            self.next = None;
            return now;
        };
        // Aim for an even rhythm, but never rush to catch up after a slow frame.
        let at = self.next.map_or(now, |next| next.max(now));
        self.next = Some(at + Duration::from_secs_f32(1.0 / fps));
        at
    }

    /// As late as still leaves enough time for the work. Never before `now`.
    fn begin_at(&self, now: Instant, Cap(cap): Cap) -> Instant {
        /// On top of what it usually takes, as waiting can take a little too long.
        const SPARE: Duration = Duration::from_millis(1);

        let latest = (self.next.filter(|_| cap.is_some()))
            .zip(self.usual_work())
            .and_then(|(next, work)| next.checked_sub(work + SPARE));
        latest.map_or(now, |it| it.max(now))
    }

    /// Enough for nearly every frame, or nothing if it's too early to say.
    fn usual_work(&self) -> Option<Duration> {
        /// Something outside the game can take this many frames as long as it likes.
        const EXCEPT: usize = 2;
        const LEAST: usize = 30;

        let mut work: Vec<Duration> = self.work.iter().copied().collect();
        work.sort_unstable();
        (work.len() >= LEAST).then(|| work[work.len() - 1 - EXCEPT])
    }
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
    /// Begins and hand-overs of frames that take the game this many ms, in ms. All but the first
    /// 200, while it gets to know them.
    fn frames(fps: f32, work: impl Fn(usize) -> u64) -> Vec<(f32, f32)> {
        let start = Instant::now();
        let ms = |at: Instant| (at - start).as_secs_f32() * 1000.0;
        let (mut pace, mut now, cap) = (Pace::default(), start, Cap(Some(fps)));
        let frames = (0..1000).map(|i| {
            now = pace.begin_at(now, cap);
            let begun = now;
            pace.began = Some(begun);
            now = pace.hand_over_at(now + Duration::from_millis(work(i)), cap);
            (ms(begun), ms(now))
        });
        frames.skip(200).collect()
    }

    #[test]
    fn frames_come_evenly_however_the_work_varies() {
        // What hosting seven bots is like: every other frame has a tick, and some have plans.
        let work = |i: usize| if i.is_multiple_of(2) { 3 } else { 7 };
        for pair in frames(120.0, work).windows(2) {
            let took = pair[1].1 - pair[0].1;
            assert!((took - 1000.0 / 120.0).abs() < 0.01, "{took}");
        }
    }

    #[test]
    fn little_work_begins_late_and_much_work_early() {
        let mouse_to_drawing = |work: u64| {
            let frames = frames(60.0, |_| work);
            frames.iter().map(|(begun, done)| done - begun).sum::<f32>() / frames.len() as f32
        };
        assert!((mouse_to_drawing(3) - 4.0).abs() < 0.1);
        assert!((mouse_to_drawing(10) - 11.0).abs() < 0.1);
        // No time to wait at all, and nothing to catch up on either.
        assert!((mouse_to_drawing(25) - 25.0).abs() < 0.1);
    }

    #[test]
    fn a_rare_hiccup_makes_nobody_wait() {
        let frames = frames(60.0, |i| if i.is_multiple_of(90) { 40 } else { 3 });
        let quick = (frames.iter()).filter(|(begun, done)| done - begun < 4.1);
        assert!(quick.count() > frames.len() * 95 / 100);
    }
}
