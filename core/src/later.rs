//! Work that isn't needed right away, done on another thread in the meantime.
//!
//! Whoever asks for the result always gets it, at the moment they ask: if the other thread is
//! still at it they wait, and if it never began, as when it's busy with something else or there
//! is none, they do the work themselves. So what comes out never depends on how fast or busy a
//! computer is, only how long it takes does.

use std::sync::{Arc, Mutex};

/// Something that's being worked out.
pub struct Later<T>(Arc<Mutex<State<T>>>);

enum State<T> {
    Waiting(Box<dyn FnOnce() -> T + Send>),
    Done(T),
    /// While it's being worked out, which nobody else sees, or after it was taken.
    Gone,
}

impl<T: Send + 'static> Later<T> {
    pub fn new(work: impl FnOnce() -> T + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(State::Waiting(Box::new(work))));
        // Browsers have only one thread. There it waits until someone asks.
        #[cfg(not(target_family = "wasm"))]
        if let Some(threads) = bevy::tasks::AsyncComputeTaskPool::try_get() {
            let state = state.clone();
            threads
                .spawn(async move {
                    // If someone else has it, they're already doing it themselves.
                    if let Ok(mut state) = state.try_lock() {
                        state.work();
                    }
                })
                .detach();
        }
        Self(state)
    }

    pub fn take(self) -> T {
        let mut state = self.0.lock().expect("the work failed");
        state.work();
        match std::mem::replace(&mut *state, State::Gone) {
            State::Done(result) => result,
            _ => unreachable!("only taken once"),
        }
    }
}

impl<T> State<T> {
    fn work(&mut self) {
        match std::mem::replace(self, Self::Gone) {
            Self::Waiting(work) => *self = Self::Done(work()),
            done => *self = done,
        }
    }
}

impl<T> std::fmt::Debug for Later<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Later")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_worked_out_once_with_and_without_other_threads() {
        for with_threads in [false, true] {
            if with_threads {
                bevy::tasks::AsyncComputeTaskPool::get_or_init(Default::default);
            }
            let count = Arc::new(Mutex::new(0));
            let all: Vec<_> = (0..200)
                .map(|i| {
                    let count = count.clone();
                    Later::new(move || {
                        *count.lock().unwrap() += 1;
                        i * 2
                    })
                })
                .collect();
            for (i, it) in all.into_iter().enumerate() {
                assert_eq!(it.take(), i * 2);
            }
            assert_eq!(*count.lock().unwrap(), 200);
        }
    }
}
