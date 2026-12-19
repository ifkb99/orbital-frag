//! Reports how smooth the game is running, so stutter can be tracked down from a log.

use std::time::Duration;

use bevy::{ecs::entity::Entities, platform::time::Instant, prelude::*};

const REPORT_EVERY: Duration = Duration::from_secs(5);
/// A 60 Hz screen has to show the same picture twice if a frame takes longer than this.
const SLOW_MS: f32 = 20.0;
/// With more slow frames than this, it looks like stutter.
const STUTTER: f32 = 0.01;

pub fn plugin(app: &mut App) {
    app.init_resource::<FrameTimes>()
        .add_systems(First, frame_started)
        .add_systems(Last, frame_ended);
}

#[derive(Resource, Default)]
pub struct FrameTimes {
    started: Option<Instant>,
    /// Milliseconds from the start of one frame to the start of the next.
    total: Vec<f32>,
    /// Milliseconds of that spent running game code. The rest is rendering, and
    /// waiting for the GPU and the screen.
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

pub fn frame_ended(mut frames: ResMut<FrameTimes>, entities: &Entities) {
    if let Some(started) = frames.started {
        frames.game.push(started.elapsed().as_secs_f32() * 1000.0);
    }
    if frames.since_report < REPORT_EVERY {
        return;
    }
    let total = Spread::of(&mut frames.total);
    let game = Spread::of(&mut frames.game);
    let count = frames.total.len();
    let slow = frames.total.iter().filter(|&&ms| ms > SLOW_MS).count();
    let report = format!(
        "{:.0} fps, {slow} of {count} frames over {SLOW_MS} ms. \
         Frame ms: {total}. Game code ms: {game}. {} entities",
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
