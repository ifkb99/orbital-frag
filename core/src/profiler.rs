//! Adds up how long every system and schedule takes, and logs the ones that take longest.
//! Only in builds with the `profile` feature, such as `cargo profile`: release builds have no
//! spans to measure.
//!
//! The times include what runs inside: a schedule includes its systems. Drawing happens on
//! its own thread at the same time as the next frame's game code, so the two don't add up to
//! a frame.

use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use bevy::{
    log::{
        BoxedLayer,
        tracing::{
            Subscriber,
            field::{Field, Visit},
            span,
        },
        tracing_subscriber::{Layer, layer::Context, registry::LookupSpan},
    },
    platform::time::Instant,
    prelude::*,
    utils::prelude::ShortName,
};

/// How often the table is logged.
const REPORT_EVERY: Duration = Duration::from_secs(10);
/// Rows in it.
const ROWS: usize = 45;

/// Every kind of span seen so far, by its name and what it's about.
static TOTALS: LazyLock<Mutex<HashMap<String, Arc<Total>>>> = LazyLock::new(default);

#[derive(Default)]
struct Total {
    nanos: AtomicU64,
    runs: AtomicU64,
    /// Of the longest run.
    most: AtomicU64,
}

thread_local! {
    static FIELDLESS: std::cell::RefCell<HashMap<usize, Arc<Total>>> = default();
}

fn total_of(key: String) -> Arc<Total> {
    TOTALS.lock().unwrap().entry(key).or_default().clone()
}

/// What a span adds to, and since when it runs.
struct Timed {
    total: Arc<Total>,
    entered: Option<Instant>,
}

pub fn layer() -> BoxedLayer {
    Box::new(Timer)
}

struct Timer;

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Timer {
    fn on_new_span(&self, attributes: &span::Attributes, id: &span::Id, context: Context<S>) {
        let total = if attributes.fields().is_empty() {
            // Spans of our own, which can be in loops: quicker than a lock and a new name.
            let callsite = attributes.metadata() as *const _ as usize;
            FIELDLESS.with_borrow_mut(|known| {
                (known.entry(callsite))
                    .or_insert_with(|| total_of(attributes.metadata().name().to_owned()))
                    .clone()
            })
        } else {
            let mut about = About(None);
            attributes.record(&mut about);
            let name = attributes.metadata().name();
            total_of(match about.0 {
                Some(about) => format!("{name} {about}"),
                None => name.to_owned(),
            })
        };
        if let Some(span) = context.span(id) {
            span.extensions_mut().insert(Timed {
                total,
                entered: None,
            });
        }
    }

    fn on_enter(&self, id: &span::Id, context: Context<S>) {
        if let Some(span) = context.span(id)
            && let Some(timed) = span.extensions_mut().get_mut::<Timed>()
        {
            timed.entered = Some(Instant::now());
        }
    }

    fn on_exit(&self, id: &span::Id, context: Context<S>) {
        if let Some(span) = context.span(id)
            && let Some(timed) = span.extensions_mut().get_mut::<Timed>()
            && let Some(entered) = timed.entered.take()
        {
            let nanos = entered.elapsed().as_nanos() as u64;
            timed.total.nanos.fetch_add(nanos, Relaxed);
            timed.total.runs.fetch_add(1, Relaxed);
            timed.total.most.fetch_max(nanos, Relaxed);
        }
    }
}

/// The first field of a span, which says which system, schedule or plugin it is.
struct About(Option<String>);

impl Visit for About {
    fn record_str(&mut self, _: &Field, value: &str) {
        if self.0.is_none() {
            self.0 = Some(short(value));
        }
    }

    fn record_debug(&mut self, _: &Field, value: &dyn std::fmt::Debug) {
        if self.0.is_none() {
            self.0 = Some(format!("{value:?}"));
        }
    }
}

/// Like `planner::think`: enough to find it, short enough to read.
fn short(name: &str) -> String {
    let (path, generics) = name.split_at(name.find('<').unwrap_or(name.len()));
    let mut parts = path.rsplit("::");
    let last = parts.next().unwrap_or_default();
    let module = parts
        .next()
        .map_or_else(String::new, |it| format!("{it}::"));
    format!("{module}{last}{}", ShortName(generics))
}

/// Logs the table every [`REPORT_EVERY`], with what each frame cost on average.
pub fn plugin(app: &mut App) {
    app.init_resource::<Since>().add_systems(Last, report);
}

#[derive(Resource)]
struct Since {
    at: Instant,
    frames: u64,
}

impl Default for Since {
    fn default() -> Self {
        Self {
            at: Instant::now(),
            frames: 0,
        }
    }
}

fn report(mut since: ResMut<Since>) {
    since.frames += 1;
    if since.at.elapsed() < REPORT_EVERY {
        return;
    }
    info!("{}", table(since.frames, since.at.elapsed()));
    *since = default();
}

/// The spans that took longest since the last table, and starts counting again.
pub fn table(frames: u64, over: Duration) -> String {
    let mut rows: Vec<(String, u64, u64, u64)> = (TOTALS.lock().unwrap().iter())
        .map(|(key, total)| {
            let nanos = total.nanos.swap(0, Relaxed);
            let runs = total.runs.swap(0, Relaxed);
            let most = total.most.swap(0, Relaxed);
            (key.clone(), nanos, runs, most)
        })
        .filter(|(_, _, runs, _)| *runs > 0)
        .collect();
    rows.sort_by_key(|(_, nanos, ..)| std::cmp::Reverse(*nanos));
    let frames = frames.max(1) as f64;
    let mut text = format!(
        "Time spent over {} frames, {:.0} a second. Per frame: ms and runs. µs per run, and of the longest.",
        frames,
        frames / over.as_secs_f64(),
    );
    for (key, nanos, runs, most) in rows.iter().take(ROWS) {
        text += &format!(
            "\n{:8.3} {:6.1} {:8.1} {:8.0}  {key}",
            *nanos as f64 / 1e6 / frames,
            *runs as f64 / frames,
            *nanos as f64 / 1e3 / *runs as f64,
            *most as f64 / 1e3,
        );
    }
    text
}
