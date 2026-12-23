//! How long a server's ticks take, for `status`, and a warning when it can't keep up. A tick
//! that takes longer than the time until the next one makes everyone's game stutter.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use bevy::{prelude::*, time::TimeSystems};

/// How far back it looks.
const LOOK_BACK: Duration = Duration::from_secs(60);
/// A single slow tick can be another program's fault. More than this part of them isn't.
const TOO_MANY: f32 = 0.01;

#[derive(Resource, Default)]
pub struct Pace {
    /// When each came, and how long it took, with everything around it, such as sending.
    ticks: VecDeque<(Instant, Duration)>,
    began: Option<Instant>,
    /// Since `began`.
    count: u32,
    warned: Option<Instant>,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Pace>()
        .add_systems(First, begin.before(TimeSystems))
        .add_systems(FixedFirst, count)
        .add_systems(Last, end);
}

fn begin(mut pace: ResMut<Pace>) {
    pace.began = Some(Instant::now());
    pace.count = 0;
}

fn count(mut pace: ResMut<Pace>) {
    pace.count += 1;
}

fn end(mut pace: ResMut<Pace>, time: Res<Time<Fixed>>) {
    let now = Instant::now();
    if let Some(began) = pace.began.take() {
        let count = pace.count;
        pace.add(now, now - began, count);
    }
    if pace.is_late(now, time.timestep()) {
        pace.warned = Some(now);
        warn!(
            "This computer can't keep up: {} ms. Fewer bots would help, or a lower bot_plans",
            pace.describe(time.timestep())
        );
    }
}

impl Pace {
    fn add(&mut self, now: Instant, took: Duration, count: u32) {
        // Nothing to do in between, which is most of the time.
        for _ in 0..count {
            self.ticks.push_back((now, took / count));
        }
        while (self.ticks.front()).is_some_and(|(at, _)| now.duration_since(*at) > LOOK_BACK) {
            self.ticks.pop_front();
        }
    }

    /// At most once in a while, and not about its first moments, when everything is loaded.
    fn is_late(&self, now: Instant, length: Duration) -> bool {
        let recently = |at: Instant| now.duration_since(at) < LOOK_BACK;
        let enough = LOOK_BACK.as_secs_f32() / length.as_secs_f32() / 2.0;
        if self.warned.is_some_and(recently) || (self.ticks.len() as f32) < enough {
            return false;
        }
        let late = self.ticks.iter().filter(|(_, took)| *took > length).count();
        late as f32 > self.ticks.len() as f32 * TOO_MANY
    }

    /// "0.6 ms on average, 2.0 in the slowest 1%, 4.1 at most, in the last minute. The limit is 15.6".
    pub fn describe(&self, length: Duration) -> String {
        let ms = |it: Duration| it.as_secs_f32() * 1000.0;
        let mut sorted: Vec<Duration> = self.ticks.iter().map(|(_, took)| *took).collect();
        sorted.sort_unstable();
        let Some(most) = sorted.last() else {
            return "none yet".into();
        };
        // The quickest of the slowest 1%.
        let slow = sorted[sorted.len() * 99 / 100];
        let sum: Duration = self.ticks.iter().map(|(_, took)| *took).sum();
        format!(
            "{:.1} ms on average, {:.1} in the slowest 1%, {:.1} at most, in the last minute. The \
             limit is {:.1}",
            ms(sum / self.ticks.len() as u32),
            ms(slow),
            ms(*most),
            ms(length)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTH: Duration = Duration::from_millis(16);

    /// Ticks for some seconds, every so many of them slow.
    fn ticks(pace: &mut Pace, from: Instant, seconds: u32, slow_every: u32) -> Instant {
        let mut now = from;
        for tick in 1..=seconds * 60 {
            now += Duration::from_secs(1) / 60;
            let slow = tick % slow_every == 0;
            pace.add(now, Duration::from_millis(if slow { 20 } else { 2 }), 1);
            // Frames without a tick don't count.
            pace.add(now, Duration::from_millis(1), 0);
        }
        now
    }

    #[test]
    fn it_only_remembers_the_last_minute() {
        let mut pace = Pace::default();
        assert_eq!(pace.describe(LENGTH), "none yet");
        let now = ticks(&mut pace, Instant::now(), 10, 2);
        let text = pace.describe(LENGTH);
        assert!(
            text.starts_with("11.0 ms on average, 20.0 in the slowest 1%, 20.0 at most"),
            "{text}"
        );
        ticks(&mut pace, now, 70, u32::MAX);
        let text = pace.describe(LENGTH);
        assert!(
            text.starts_with("2.0 ms on average, 2.0 in the slowest 1%, 2.0 at most"),
            "{text}"
        );
        assert!(pace.ticks.len() < 3700);
    }

    #[test]
    fn it_warns_about_many_slow_ticks_but_not_all_the_time() {
        let mut pace = Pace::default();
        let now = ticks(&mut pace, Instant::now(), 10, 2);
        assert!(!pace.is_late(now, LENGTH), "it has only just started");
        let now = ticks(&mut pace, now, 40, 50);
        assert!(pace.is_late(now, LENGTH));
        pace.warned = Some(now);
        let now = ticks(&mut pace, now, 30, 50);
        assert!(!pace.is_late(now, LENGTH), "it just said so");
        let now = ticks(&mut pace, now, 40, 50);
        assert!(pace.is_late(now, LENGTH));
        // One in 200 isn't worth a word.
        let now = ticks(&mut pace, now, 70, 200);
        assert!(!pace.is_late(now, LENGTH));
    }
}
