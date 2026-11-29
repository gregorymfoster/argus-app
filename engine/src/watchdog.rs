//! A call that may never come back (Core ML inside Metal, seen 2026-10-21) run with a time
//! limit, so the caller can do the work another way instead of waiting forever.
//!
//! A call past its limit is "out". While any call is out, new ones are refused at once: a
//! hung runtime would only hang them too. When a late call does come back it was slow, not
//! hung, and calls are let through again. (Until 2026-11-28 one late call turned Core ML off
//! for the rest of the process: a busy Mac made one batch slow, and the app then denoised
//! on the CPU, about ten times slower, until it was quit.)

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Why [`Watchdog::run`] gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gone {
    /// This call ran past its limit. It goes on in its own thread.
    Late,
    /// An earlier call is still out, so this one was not started.
    StillOut,
    /// The call could not be started, or panicked.
    Failed(String),
}

pub struct Watchdog {
    /// Calls past their limit that have not come back.
    out: Mutex<usize>,
    back: Condvar,
}

impl Default for Watchdog {
    fn default() -> Self {
        Self::new()
    }
}

impl Watchdog {
    pub const fn new() -> Self {
        Self {
            out: Mutex::new(0),
            back: Condvar::new(),
        }
    }

    fn out(&self) -> MutexGuard<'_, usize> {
        self.out.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// True while no call is out.
    pub fn clear(&self) -> bool {
        *self.out() == 0
    }

    /// Run `call` in its own thread and wait up to `limit` for its answer. `came_back(after)`
    /// runs when a call that went past its limit finishes after all, `after` its whole time.
    pub fn run<T, F, L>(&'static self, limit: Duration, call: F, came_back: L) -> Result<T, Gone>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        L: FnOnce(Duration) + Send + 'static,
    {
        if !self.clear() {
            return Err(Gone::StillOut);
        }
        let (tx, rx) = mpsc::channel();
        let started = Instant::now();
        std::thread::Builder::new()
            .name("argus-watchdog".into())
            .spawn(move || {
                let answer = call();
                // Under the lock, so the answer is either sent in time or counted as back.
                let mut out = self.out();
                if tx.send(answer).is_err() {
                    *out = out.saturating_sub(1);
                    drop(out);
                    self.back.notify_all();
                    came_back(started.elapsed());
                }
            })
            .map_err(|e| Gone::Failed(e.to_string()))?;
        match rx.recv_timeout(limit) {
            Ok(answer) => Ok(answer),
            Err(RecvTimeoutError::Disconnected) => Err(Gone::Failed("the call panicked".into())),
            Err(RecvTimeoutError::Timeout) => {
                let mut out = self.out();
                // It may have answered while this side was giving up.
                match rx.try_recv() {
                    Ok(answer) => Ok(answer),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Err(Gone::Failed("the call panicked".into()))
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        *out += 1;
                        // Dropped under the lock: the late answer's send fails from here on.
                        drop(rx);
                        Err(Gone::Late)
                    }
                }
            }
        }
    }

    /// Wait up to `limit` for every late call to come back.
    #[cfg(test)]
    fn wait_clear(&self, limit: Duration) -> bool {
        let (out, _) = self
            .back
            .wait_timeout_while(self.out(), limit, |out| *out > 0)
            .unwrap_or_else(|e| e.into_inner());
        *out == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    fn dog() -> &'static Watchdog {
        Box::leak(Box::new(Watchdog::new()))
    }

    #[test]
    fn a_call_in_time_gives_its_answer() {
        let dog = dog();
        assert_eq!(dog.run(Duration::from_secs(30), || 7, |_| {}), Ok(7));
        assert!(dog.clear());
    }

    #[test]
    fn a_slow_call_is_refused_only_until_it_comes_back() {
        let dog = dog();
        let (release, held) = mpsc::channel::<()>();
        let said = Arc::new(AtomicBool::new(false));
        let say = said.clone();
        let late = dog.run(
            Duration::from_millis(20),
            move || {
                let _ = held.recv();
                1
            },
            move |_| say.store(true, Ordering::SeqCst),
        );
        assert_eq!(late, Err(Gone::Late));
        assert!(!dog.clear());

        // While it is out, nothing new is started.
        let ran = Arc::new(AtomicBool::new(false));
        let r = ran.clone();
        let refused = dog.run(
            Duration::from_secs(30),
            move || r.store(true, Ordering::SeqCst),
            |_| {},
        );
        assert_eq!(refused, Err(Gone::StillOut));
        assert!(!ran.load(Ordering::SeqCst));

        // It was slow, not hung: once it is back, calls go through again.
        release.send(()).unwrap();
        assert!(
            dog.wait_clear(Duration::from_secs(30)),
            "the late call came back"
        );
        assert_eq!(dog.run(Duration::from_secs(30), || 2, |_| {}), Ok(2));
        assert!(said.load(Ordering::SeqCst), "came_back ran");
    }

    #[test]
    fn a_call_that_never_comes_back_keeps_refusing() {
        let dog = dog();
        let (_never, held) = mpsc::channel::<()>();
        let hung = dog.run(
            Duration::from_millis(20),
            move || {
                let _ = held.recv();
            },
            |_| {},
        );
        assert_eq!(hung, Err(Gone::Late));
        assert!(!dog.wait_clear(Duration::from_millis(50)));
        assert_eq!(
            dog.run(Duration::from_secs(30), || 3, |_| {}),
            Err(Gone::StillOut)
        );
    }

    #[test]
    fn a_panicking_call_is_not_counted_as_out() {
        let dog = dog();
        let boom: Result<(), Gone> = dog.run(Duration::from_secs(30), || panic!("boom"), |_| {});
        assert!(matches!(boom, Err(Gone::Failed(_))));
        assert!(dog.clear());
        assert_eq!(dog.run(Duration::from_secs(30), || 4, |_| {}), Ok(4));
    }
}
