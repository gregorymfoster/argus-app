//! Calls that take longer than an AI app waits. Claude's app gives up on a call after four
//! minutes and ChatGPT after five, while a big Export runs for an hour. So a call that isn't
//! done in time answers "still working", carries on, and asking for the same thing again
//! waits for its answer instead of starting the work a second time.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::task::{spawn_blocking, JoinError, JoinHandle};

/// An answer nobody came back for is dropped after this long: by then the same call means new
/// work.
const KEPT: Duration = Duration::from_secs(10 * 60);

/// The calls still running, by what was asked.
pub struct Slow<T> {
    running: Mutex<HashMap<String, Left<T>>>,
    kept: Duration,
}

struct Left<T> {
    since: Instant,
    work: JoinHandle<T>,
}

impl<T> Default for Slow<T> {
    fn default() -> Self {
        Slow {
            running: Mutex::default(),
            kept: KEPT,
        }
    }
}

impl<T: Send + 'static> Slow<T> {
    /// Whether work goes on here, or its answer waits, for a call that will be made again.
    pub fn owes(&self) -> bool {
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        running
            .values()
            .any(|l| !l.work.is_finished() || l.since.elapsed() < self.kept)
    }

    /// The answer to `asked`, or None when it isn't there within `patience`. The work goes on
    /// then, and asking again picks it up.
    pub async fn run(
        &self,
        asked: String,
        patience: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<Result<T, JoinError>> {
        let earlier = {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            running.retain(|_, l| !l.work.is_finished() || l.since.elapsed() < self.kept);
            running.remove(&asked).map(|l| l.work)
        };
        let mut work = earlier.unwrap_or_else(|| spawn_blocking(work));
        match tokio::time::timeout(patience, &mut work).await {
            Ok(answer) => Some(answer),
            Err(_) => {
                let left = Left {
                    since: Instant::now(),
                    work,
                };
                let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
                running.insert(asked, left);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc};

    const LONG: Duration = Duration::from_secs(60);

    #[tokio::test(flavor = "multi_thread")]
    async fn a_slow_call_runs_once_and_the_same_call_again_gets_its_answer() {
        let slow = Slow::default();
        let started = Arc::new(AtomicUsize::new(0));
        let (finish, wait) = mpsc::channel::<()>();
        let work = |wait: Option<mpsc::Receiver<()>>| {
            let started = started.clone();
            move || {
                let n = started.fetch_add(1, Ordering::SeqCst);
                if let Some(wait) = wait {
                    wait.recv().unwrap();
                }
                n
            }
        };
        let ask = |patience, wait| slow.run("export 7".into(), patience, work(wait));
        assert!(ask(Duration::ZERO, Some(wait)).await.is_none(), "working");
        let other = slow.run("export 8".into(), LONG, || 80).await;
        assert_eq!(other.unwrap().unwrap(), 80, "other calls aren't held up");
        assert!(ask(Duration::ZERO, None).await.is_none(), "still working");
        finish.send(()).unwrap();
        assert_eq!(ask(LONG, None).await.unwrap().unwrap(), 0, "the first run");
        assert_eq!(ask(LONG, None).await.unwrap().unwrap(), 1, "a new one");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_answer_nobody_came_back_for_is_dropped() {
        let slow = Slow {
            kept: Duration::ZERO,
            ..Slow::default()
        };
        let (finish, wait) = mpsc::channel::<()>();
        let first = slow.run("auto".into(), Duration::ZERO, move || {
            wait.recv().unwrap();
            "old"
        });
        assert!(first.await.is_none());
        finish.send(()).unwrap();
        while !slow.running.lock().unwrap()["auto"].work.is_finished() {
            tokio::task::yield_now().await;
        }
        let second = slow.run("auto".into(), LONG, || "new").await;
        assert_eq!(second.unwrap().unwrap(), "new");
    }
}
