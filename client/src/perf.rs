//! Reports how smooth the game is running, so stutter can be tracked down from a log.
//!
//! If that isn't enough, `cargo profile` records what every system does in every frame.

use std::{
    collections::VecDeque,
    mem::take,
    sync::{Arc, Mutex},
    time::Duration,
};

use bevy::{
    ecs::entity::Entities,
    input::mouse::AccumulatedMouseMotion,
    platform::time::Instant,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        renderer::{RenderGraph, RenderGraphSystems, render_system},
        view::window::prepare_windows,
    },
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

use crate::settings::LocalSettings;

const REPORT_EVERY: Duration = Duration::from_secs(5);
/// A 60 Hz screen has to show the same picture twice if a frame takes longer than this.
const SLOW_MS: f32 = 20.0;
/// With more slow frames than this, it looks like stutter.
const STUTTER: f32 = 0.01;
/// A frame that takes longer than this gets a line of its own.
const FREEZE_MS: f32 = 50.0;

pub fn plugin(app: &mut App) {
    let drawing = DrawingTimes::default();
    app.init_resource::<FrameTimes>()
        .insert_resource(drawing.clone())
        .add_systems(First, frame_started)
        .add_systems(Last, (report_freezes, frame_ended).chain());

    // Without a window, as in tests, there's nothing to draw.
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    let note = |change: fn(&mut Drawing, Instant)| {
        move |times: Res<DrawingTimes>| change(&mut times.0.lock().unwrap(), Instant::now())
    };
    render_app
        .insert_resource(drawing)
        .add_systems(
            Render,
            (
                note(|it, now| it.begun = Some(now)).in_set(RenderSystems::ExtractCommands),
                // Waits until the screen has given back a picture to draw into.
                note(|it, now| it.waiting_since = Some(now))
                    .in_set(RenderSystems::PrepareViews)
                    .before(prepare_windows),
                note(Drawing::got_a_picture)
                    .in_set(RenderSystems::PrepareViews)
                    .after(prepare_windows),
                note(Drawing::ended)
                    .in_set(RenderSystems::Render)
                    .after(render_system),
            ),
        )
        // All that's left to do after this is handing the picture over.
        .add_systems(
            RenderGraph,
            note(|it, now| it.waiting_since = Some(now)).in_set(RenderGraphSystems::Finish),
        );
}

/// Drawing happens at the same time as the next frame's game code, so it's shared.
#[derive(Resource, Default, Clone)]
pub struct DrawingTimes(Arc<Mutex<Drawing>>);

#[derive(Default)]
struct Drawing {
    begun: Option<Instant>,
    waiting_since: Option<Instant>,
    waited: Duration,
    waited_for_picture: Duration,
    /// Of the longest wait since the last look: for a picture to draw into, and handing it
    /// over.
    longest_waits: (Duration, Duration),
    /// Milliseconds spent drawing each frame, without the waiting.
    work: Vec<f32>,
    /// Milliseconds spent waiting for the screen, or whatever shows our window on it.
    screen: Vec<f32>,
}

impl Drawing {
    fn waited(&mut self, now: Instant) {
        if let Some(since) = self.waiting_since.take() {
            self.waited += now - since;
        }
    }

    fn got_a_picture(&mut self, now: Instant) {
        self.waited(now);
        self.waited_for_picture = self.waited;
    }

    fn ended(&mut self, now: Instant) {
        self.waited(now);
        let waited = take(&mut self.waited);
        let for_picture = take(&mut self.waited_for_picture);
        let (picture, handing_over) = self.longest_waits;
        if waited > picture + handing_over {
            self.longest_waits = (for_picture, waited.saturating_sub(for_picture));
        }
        if let Some(begun) = self.begun.take() {
            let work = (now - begun).saturating_sub(waited);
            self.work.push(work.as_secs_f32() * 1000.0);
            self.screen.push(waited.as_secs_f32() * 1000.0);
        }
    }
}

#[derive(Resource, Default)]
pub struct FrameTimes {
    started: Option<Instant>,
    /// Milliseconds from the start of one frame to the start of the next.
    total: Vec<f32>,
    /// Milliseconds of that spent running game code.
    game: Vec<f32>,
    /// How many frames there were, and how many of them were slow, for each [`Moving`].
    by_mouse: [(usize, usize); 3],
    since_report: Duration,
}

fn frame_started(mut frames: ResMut<FrameTimes>, time: Res<Time<Real>>) {
    frames.started = Some(Instant::now());
    if !time.delta().is_zero() {
        frames.total.push(time.delta_secs() * 1000.0);
        frames.since_report += time.delta();
    }
}

/// Says what the mouse was doing right before a freeze. What it did during one only arrives
/// afterwards.
fn report_freezes(
    time: Res<Time<Real>>,
    motion: Res<AccumulatedMouseMotion>,
    drawing: Res<DrawingTimes>,
    window: Option<Single<(&Window, &CursorOptions), With<PrimaryWindow>>>,
    mut recent: Local<VecDeque<(Duration, Vec2)>>,
    mut frames: ResMut<FrameTimes>,
) {
    /// How far back to look, in seconds.
    const BEFORE: f32 = 0.25;

    let Some(window) = window else { return };
    let (window, cursor) = *window;
    let began = time.elapsed().saturating_sub(time.delta());
    while (recent.front()).is_some_and(|(at, _)| (began.saturating_sub(*at)).as_secs_f32() > BEFORE)
    {
        recent.pop_front();
    }
    let moved: Vec2 = recent.iter().map(|(_, by)| by.abs()).sum();
    recent.push_back((time.elapsed(), motion.delta));

    let (picture, handing_over) = take(&mut drawing.0.lock().unwrap().longest_waits);
    let ms = time.delta_secs() * 1000.0;
    let kind = Moving::of(moved);
    let (count, slow) = &mut frames.by_mouse[kind as usize];
    *count += 1;
    *slow += usize::from(ms > SLOW_MS);
    if ms < FREEZE_MS {
        return;
    }
    warn!(
        "Freeze: {ms:.0} ms, {:.0} of it waiting for a picture to draw into and {:.0} handing it \
         over. Mouse before it: {kind:?}, {:.0} sideways and {:.0} up or down in {BEFORE} s. \
         Pointer at {:?} in a window of {}x{}, captured: {}, focused: {}",
        picture.as_secs_f32() * 1000.0,
        handing_over.as_secs_f32() * 1000.0,
        moved.x,
        moved.y,
        window
            .physical_cursor_position()
            .map(|at| at.as_ivec2().to_array()),
        window.physical_width(),
        window.physical_height(),
        cursor.grab_mode != CursorGrabMode::None,
        window.focused,
    );
}

/// What the mouse mostly did.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Moving {
    Still,
    Sideways,
    UpOrDown,
}

impl Moving {
    fn of(moved: Vec2) -> Self {
        /// In counts of the mouse. Less is just a hand resting on it.
        const LEAST: f32 = 20.0;

        if moved.max_element() < LEAST {
            Self::Still
        } else if moved.x >= moved.y {
            Self::Sideways
        } else {
            Self::UpOrDown
        }
    }
}

pub fn frame_ended(
    mut frames: ResMut<FrameTimes>,
    drawing: Res<DrawingTimes>,
    entities: &Entities,
    settings: Option<Res<LocalSettings>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
) {
    if let Some(started) = frames.started {
        frames.game.push(started.elapsed().as_secs_f32() * 1000.0);
    }
    if frames.since_report < REPORT_EVERY {
        return;
    }
    let total = Spread::of(&mut frames.total);
    let game = Spread::of(&mut frames.game);
    let (work, screen) = {
        let mut drawing = drawing.0.lock().unwrap();
        (
            Spread::of(&mut take(&mut drawing.work)),
            Spread::of(&mut take(&mut drawing.screen)),
        )
    };
    let count = frames.total.len();
    let slow = frames.total.iter().filter(|&&ms| ms > SLOW_MS).count();
    let [still, sideways, up_or_down] =
        (frames.by_mouse).map(|(count, slow)| format!("{slow} of {count}"));
    let shown = window.map_or_else(default, |window| {
        format!(
            "{}x{}, {:?}, {:?}, at most {} fps",
            window.physical_width(),
            window.physical_height(),
            window.mode,
            window.present_mode,
            settings.map_or(0.0, |settings| settings.max_fps),
        )
    });
    let report = format!(
        "{:.0} fps, {slow} of {count} frames over {SLOW_MS} ms. \
         Frame ms: {total}. Game code ms: {game}. Drawing ms: {work}. Waiting for the screen \
         ms: {screen}. Slow with the mouse still: {still}, sideways: {sideways}, up or down: \
         {up_or_down}. {} entities. {shown}",
        count as f32 / frames.since_report.as_secs_f32(),
        // Keeps growing if something is never cleaned up.
        entities.count_spawned(),
    );
    if slow as f32 > count as f32 * STUTTER {
        warn!("Stutter: {report}");
    } else {
        info!("{report}");
    }
    *frames = default();
}

/// What most values look like, and how bad the worst ones are.
struct Spread {
    typical: f32,
    /// 1 in 100 is worse than this.
    p99: f32,
    worst: f32,
}

impl Spread {
    fn of(values: &mut [f32]) -> Self {
        values.sort_by(f32::total_cmp);
        let at = |part: f32| {
            let last = values.len().saturating_sub(1);
            values
                .get((last as f32 * part).round() as usize)
                .copied()
                .unwrap_or_default()
        };
        Self {
            typical: at(0.5),
            p99: at(0.99),
            worst: at(1.0),
        }
    }
}

impl std::fmt::Display for Spread {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "typical {:.1}, p99 {:.1}, worst {:.1}",
            self.typical, self.p99, self.worst
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_wait_is_still_known_after_a_short_one() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut drawing = Drawing::default();
        for (begun, long) in [(0, 400), (1000, 1)] {
            drawing.begun = Some(at(begun));
            drawing.waiting_since = Some(at(begun));
            drawing.got_a_picture(at(begun + 5));
            drawing.waiting_since = Some(at(begun + 10));
            drawing.ended(at(begun + 10 + long));
        }
        let ms = Duration::from_millis;
        assert_eq!(drawing.longest_waits, (ms(5), ms(400)));
    }

    #[test]
    fn a_resting_hand_is_not_turning() {
        assert_eq!(Moving::of(Vec2::new(5.0, 3.0)), Moving::Still);
        assert_eq!(Moving::of(Vec2::new(200.0, 90.0)), Moving::Sideways);
        assert_eq!(Moving::of(Vec2::new(10.0, 90.0)), Moving::UpOrDown);
    }

    #[test]
    fn one_long_frame_shows_up_as_the_worst_but_not_as_typical() {
        let mut frames = vec![16.0; 299];
        frames.insert(100, 90.0);
        let spread = Spread::of(&mut frames);
        assert_eq!(
            (spread.typical, spread.p99, spread.worst),
            (16.0, 16.0, 90.0)
        );
    }
}
