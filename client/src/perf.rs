//! Reports how smooth the game is running, so stutter can be tracked down from a log.
//!
//! If that isn't enough, `cargo profile` records what every system does in every frame.

use std::{
    mem::take,
    sync::{Arc, Mutex},
    time::Duration,
};

use bevy::{
    ecs::entity::Entities,
    platform::time::Instant,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        renderer::{RenderGraph, RenderGraphSystems, render_system},
        view::window::prepare_windows,
    },
};

const REPORT_EVERY: Duration = Duration::from_secs(5);
/// A 60 Hz screen has to show the same picture twice if a frame takes longer than this.
const SLOW_MS: f32 = 20.0;
/// With more slow frames than this, it looks like stutter.
const STUTTER: f32 = 0.01;

pub fn plugin(app: &mut App) {
    let drawing = DrawingTimes::default();
    app.init_resource::<FrameTimes>()
        .insert_resource(drawing.clone())
        .add_systems(First, frame_started)
        .add_systems(Last, frame_ended);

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
                note(Drawing::waited)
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

    fn ended(&mut self, now: Instant) {
        self.waited(now);
        let waited = take(&mut self.waited);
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
    since_report: Duration,
}

fn frame_started(mut frames: ResMut<FrameTimes>, time: Res<Time<Real>>) {
    frames.started = Some(Instant::now());
    if !time.delta().is_zero() {
        frames.total.push(time.delta_secs() * 1000.0);
        frames.since_report += time.delta();
    }
}

pub fn frame_ended(
    mut frames: ResMut<FrameTimes>,
    drawing: Res<DrawingTimes>,
    entities: &Entities,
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
    let report = format!(
        "{:.0} fps, {slow} of {count} frames over {SLOW_MS} ms. \
         Frame ms: {total}. Game code ms: {game}. Drawing ms: {work}. Waiting for the screen \
         ms: {screen}. {} entities",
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
