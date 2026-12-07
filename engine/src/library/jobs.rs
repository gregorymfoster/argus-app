//! The background queue's storage. What each kind of job does lives in [`crate::jobs`].

use super::{db_err, time, Library};
use crate::{Error, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type JobId = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::Done => "done",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }
}

impl std::str::FromStr for JobStatus {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        serde_json::from_value(Value::String(s.into()))
            .map_err(|_| Error(format!("unknown job status {s:?}")))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub id: JobId,
    pub kind: String,
    pub args: Value,
    pub priority: i64,
    pub label: String,
    pub status: JobStatus,
    pub done: i64,
    pub total: i64,
    pub result: Option<Value>,
    pub error: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    /// Queued again part way, and why: `asleep` (it failed across the Mac's sleep) or
    /// `quit` (Argus quit or crashed while it ran). Cleared when it runs again.
    pub interrupted: Option<String>,
}

/// How the queue stands, for the app's progress line.
#[derive(Debug, Clone, Serialize)]
pub struct QueueSummary {
    pub running: Option<Job>,
    pub queued: i64,
    pub failed: i64,
    pub done_today: i64,
    /// Rough seconds left: queued jobs times the recent average of each kind.
    pub eta_s: Option<f64>,
    /// Changes whenever a job is added, starts, ends, is cancelled, retried or queued again,
    /// so the UI asks for job lists only then (not on a timer). Progress within a job and
    /// priority changes leave it alone.
    pub jobs_rev: String,
}

/// The Shoot a job works on, in SQL: its `shoot_id` argument, or its Photo's Shoot.
const JOB_SHOOT: &str = "COALESCE(json_extract(args, '$.shoot_id'), (SELECT shoot_id FROM photos WHERE photos.id = json_extract(args, '$.photo_id')))";

/// How the queue picks its next job ([`Library::claim_with`]).
pub struct Claim<'a> {
    /// Only jobs of at least this priority (the open Photo's, on battery).
    pub min_priority: i64,
    /// Kinds passed over, unless at least `held_below` priority.
    pub held: &'a [&'a str],
    pub held_below: i64,
    /// Shoots whose jobs go first and skip `held`, save the kinds listed with them.
    pub first: Option<(&'a [super::ShootId], &'a [&'a str])>,
    /// Kinds that can't run at all now, whatever their priority or Shoot: local model work
    /// while the model is missing. A job that names another Provider still runs.
    pub blocked: &'a [&'a str],
    /// The worker's lane: only these kinds (`Some((kinds, true))`), or every kind but these
    /// (`Some((kinds, false))`). None takes any kind.
    pub lane: Option<(&'a [&'a str], bool)>,
}

/// One kind of a Shoot's jobs ([`Library::shoot_jobs`]).
#[derive(Debug, Clone, Serialize)]
pub struct ShootJobs {
    pub kind: String,
    pub queued: i64,
    pub running: i64,
    pub done: i64,
    pub failed: i64,
    /// Seconds the done ones took.
    pub seconds: f64,
    pub first_created: String,
    pub last_finished: Option<String>,
}

const COLS: &str = "id, kind, args, priority, label, status, done, total, result, error, created_at, started_at, finished_at, interrupted";

fn job(r: &Row) -> rusqlite::Result<Job> {
    let json = |s: Option<String>| s.and_then(|s| serde_json::from_str(&s).ok());
    let status: String = r.get(5)?;
    Ok(Job {
        id: r.get(0)?,
        kind: r.get(1)?,
        args: json(r.get(2)?).unwrap_or(Value::Null),
        priority: r.get(3)?,
        label: r.get(4)?,
        status: status.parse().unwrap_or(JobStatus::Failed),
        done: r.get(6)?,
        total: r.get(7)?,
        result: json(r.get(8)?),
        error: r.get(9)?,
        created_at: r.get(10)?,
        started_at: r.get(11)?,
        finished_at: r.get(12)?,
        interrupted: r.get(13)?,
    })
}

impl Library {
    /// One Photo by id, or None.
    pub fn photo(&self, id: super::PhotoId) -> Result<Option<super::Photo>> {
        Ok(self
            .query_photos(&super::PhotoFilter::default(), Some(id))?
            .into_iter()
            .next())
    }

    /// A Shoot's Photos in capture order, or an error if the Library has no such Shoot.
    pub fn shoot_photos(&self, shoot: super::ShootId) -> Result<Vec<super::Photo>> {
        if !self.shoots()?.iter().any(|s| s.id == shoot) {
            return Err(Error(format!("no Shoot with id {shoot}")));
        }
        self.list_photos(&super::PhotoFilter {
            shoot: Some(shoot),
            verdict: None,
        })
    }

    /// One Photo by id, or an error naming the id.
    pub fn find_photo(&self, id: super::PhotoId) -> Result<super::Photo> {
        self.photo(id)?
            .ok_or_else(|| crate::Error(format!("no Photo with id {id}")))
    }

    /// A raw value from the Library's settings table.
    pub fn setting(&self, key: &str) -> Result<Option<Value>> {
        let v: Option<String> = self
            .db
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db_err)?;
        Ok(v.and_then(|v| serde_json::from_str(&v).ok()))
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<()> {
        self.db
            .execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                params![key, value.to_string()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Queue a job. With a `dedupe_key` already queued or running, returns that job instead.
    /// The check and the insert are one statement, so two threads or processes queueing the
    /// same work at once make one job (formal/Queue.tla).
    pub fn enqueue_job(
        &mut self,
        kind: &str,
        args: &Value,
        priority: i64,
        label: &str,
        dedupe_key: Option<&str>,
    ) -> Result<(JobId, bool)> {
        loop {
            let n = self
                .db
                .execute(
                    "INSERT INTO jobs (kind, args, priority, dedupe_key, label, status, created_at)
                     SELECT ?1, ?2, ?3, ?4, ?5, 'queued', ?6
                     WHERE ?4 IS NULL OR NOT EXISTS (SELECT 1 FROM jobs
                       WHERE dedupe_key = ?4 AND status IN ('queued', 'running'))",
                    params![
                        kind,
                        args.to_string(),
                        priority,
                        dedupe_key,
                        label,
                        time::now()
                    ],
                )
                .map_err(db_err)?;
            if n == 1 {
                return Ok((self.db.last_insert_rowid(), true));
            }
            let existing: Option<JobId> = self
                .db
                .query_row(
                    "SELECT id FROM jobs WHERE dedupe_key = ?1 AND status IN ('queued', 'running')",
                    [dedupe_key],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_err)?;
            // None: that job finished in between, so queue this one after all.
            if let Some(id) = existing {
                return Ok((id, false));
            }
        }
    }

    /// Raise a queued job's priority to at least `priority`. Returns whether one was raised.
    pub fn raise_job(&mut self, dedupe_key: &str, priority: i64) -> Result<bool> {
        let n = self
            .db
            .execute(
                "UPDATE jobs SET priority = ?2 WHERE dedupe_key = ?1 AND status = 'queued' AND priority < ?2",
                params![dedupe_key, priority],
            )
            .map_err(db_err)?;
        Ok(n > 0)
    }

    /// Take the next job (highest priority, then oldest) and mark it running.
    pub fn claim_job(&mut self) -> Result<Option<Job>> {
        self.claim_job_at_least(i64::MIN)
    }

    /// [`Self::claim_job`], but only a job of at least `min_priority` (on battery, only
    /// the work the person is waiting on runs).
    pub fn claim_job_at_least(&mut self, min_priority: i64) -> Result<Option<Job>> {
        self.claim_job_holding(min_priority, &[], i64::MAX)
    }

    /// [`Self::claim_job_at_least`], also passing over jobs of the `held` kinds below
    /// `held_below` priority (model work waiting for the Mac to be idle).
    pub fn claim_job_holding(
        &mut self,
        min_priority: i64,
        held: &[&str],
        held_below: i64,
    ) -> Result<Option<Job>> {
        self.claim_with(&Claim {
            min_priority,
            held,
            held_below,
            first: None,
            blocked: &[],
            lane: None,
        })
    }

    /// Claim the next job as `c` says: the open Photo's first, then the `first` Shoot's
    /// (Prepare), then by priority.
    pub fn claim_with(&mut self, c: &Claim) -> Result<Option<Job>> {
        let list = |kinds: &[&str]| {
            kinds
                .iter()
                .map(|k| format!("'{}'", k.replace('\'', "")))
                .collect::<Vec<_>>()
                .join(",")
        };
        let (first, first_held) = c.first.map_or((String::new(), String::new()), |(s, k)| {
            (
                s.iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
                list(k),
            )
        });
        // SQLite takes an empty `IN ()`: then nothing is held. The first Shoot's jobs skip
        // the holds, save its own `first_held` kinds.
        let hold = format!(
            " AND (priority >= ?2 OR kind NOT IN ({}) OR ({JOB_SHOOT} IN ({first}) AND kind NOT IN ({first_held})))",
            list(c.held)
        ) + &format!(
            " AND (kind NOT IN ({}) OR IFNULL(json_extract(args, '$.provider'), 'ollama') != 'ollama')",
            list(c.blocked)
        ) + &c.lane.map_or(String::new(), |(kinds, only)| {
            format!(
                " AND kind {} ({})",
                if only { "IN" } else { "NOT IN" },
                list(kinds)
            )
        });
        let tx = self.db.transaction().map_err(db_err)?;
        let next: Option<Job> = tx
            .query_row(
                &format!("SELECT {COLS} FROM jobs WHERE status = 'queued' AND priority >= ?1{hold} ORDER BY priority >= ?2 DESC, IFNULL({JOB_SHOOT} IN ({first}), 0) DESC, priority DESC, id LIMIT 1"),
                params![c.min_priority, c.held_below],
                job,
            )
            .optional()
            .map_err(db_err)?;
        let Some(mut j) = next else { return Ok(None) };
        let now = time::now();
        // Another process may have taken it between the read and the write.
        let took = tx
            .execute(
                "UPDATE jobs SET status = 'running', started_at = ?2, interrupted = NULL, pid = ?3 WHERE id = ?1 AND status = 'queued'",
                params![j.id, now, std::process::id() as i64],
            )
            .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        if took == 0 {
            return Ok(None);
        }
        j.status = JobStatus::Running;
        j.started_at = Some(now);
        j.interrupted = None;
        Ok(Some(j))
    }

    /// A Shoot's jobs created since `since` (an RFC 3339 time), by kind: how many are
    /// queued, running, done or failed, and the seconds the finished ones took.
    pub fn shoot_jobs(&self, shoot: super::ShootId, since: &str) -> Result<Vec<ShootJobs>> {
        let mut stmt = self
            .db
            .prepare(&format!(
                "SELECT kind,
                    SUM(status = 'queued'), SUM(status = 'running'), SUM(status = 'done'),
                    SUM(status = 'failed'),
                    SUM(CASE WHEN status = 'done' THEN (julianday(finished_at) - julianday(started_at)) * 86400 ELSE 0 END),
                    MIN(created_at), MAX(finished_at)
                 FROM jobs WHERE {JOB_SHOOT} = ?1 AND created_at >= ?2 AND status != 'cancelled'
                 GROUP BY kind"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![shoot, since], |r| {
                Ok(ShootJobs {
                    kind: r.get(0)?,
                    queued: r.get(1)?,
                    running: r.get(2)?,
                    done: r.get(3)?,
                    failed: r.get(4)?,
                    seconds: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                    first_created: r.get(6)?,
                    last_finished: r.get(7)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(db_err)
    }

    /// Queued jobs that are not the open Photo's, by kind: what "Run it all" would run.
    pub fn queued_by_kind(&self, below: i64) -> Result<Vec<(String, i64)>> {
        let mut stmt = self
            .db
            .prepare("SELECT kind, COUNT(*) FROM jobs WHERE status = 'queued' AND priority < ?1 GROUP BY kind")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([below], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(db_err)
    }

    pub fn job_progress(&self, id: JobId, done: i64, total: i64) -> Result<()> {
        self.db
            .execute(
                "UPDATE jobs SET done = ?2, total = ?3 WHERE id = ?1",
                params![id, done, total],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Finish a running job with its result or error. A job cancelled while it ran stays cancelled.
    pub fn finish_job(&self, id: JobId, outcome: std::result::Result<&Value, &str>) -> Result<()> {
        let (status, result, error) = match outcome {
            Ok(v) => ("done", Some(v.to_string()), None),
            Err(e) => ("failed", None, Some(e.to_string())),
        };
        self.db
            .execute(
                "UPDATE jobs SET status = ?2, result = ?3, error = ?4, finished_at = ?5
                 WHERE id = ?1 AND status = 'running'",
                params![id, status, result, error, time::now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Cancel a queued or running job (a running one stops at its next checkpoint).
    pub fn cancel_job(&self, id: JobId) -> Result<bool> {
        let n = self
            .db
            .execute(
                "UPDATE jobs SET status = 'cancelled', finished_at = ?2 WHERE id = ?1 AND status IN ('queued', 'running')",
                params![id, time::now()],
            )
            .map_err(db_err)?;
        Ok(n > 0)
    }

    /// Put queued jobs in this order (first runs first), like dragging them in the Background
    /// work panel. They get strictly falling priorities from the highest they had, so they
    /// keep their place against other work; jobs not listed, or not queued, are left alone.
    /// Work for the open Photo (priority `PRIORITY_FOCUS` and up) always stays first and runs
    /// at Full, so it never moves and nothing is dragged into its band. Returns how many moved.
    pub fn reorder_jobs(&mut self, order: &[JobId]) -> Result<usize> {
        use crate::jobs::PRIORITY_FOCUS;
        let tx = self.db.transaction().map_err(db_err)?;
        let mut movable = Vec::new();
        for id in order {
            let p: Option<i64> = tx
                .query_row(
                    "SELECT priority FROM jobs WHERE id = ?1 AND status = 'queued' AND priority < ?2",
                    params![id, PRIORITY_FOCUS],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_err)?;
            if let Some(p) = p {
                movable.push((*id, p));
            }
        }
        let Some(top) = movable.iter().map(|(_, p)| *p).max() else {
            return Ok(0);
        };
        let mut n = 0;
        for (i, (id, _)) in movable.iter().enumerate() {
            n += tx
                .execute(
                    "UPDATE jobs SET priority = ?2 WHERE id = ?1",
                    params![id, top - i as i64],
                )
                .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(n)
    }

    /// Queue failed jobs again (a model that was missing is back). Only the newest of each
    /// dedupe key runs again, and none whose key is already queued or running; the rest are
    /// cancelled so the failed count clears. Returns how many were queued.
    pub fn retry_failed_jobs(&self) -> Result<usize> {
        let n = self
            .db
            .execute(
                "UPDATE jobs SET status = 'queued', error = NULL, result = NULL, done = 0,
                        started_at = NULL, finished_at = NULL
                 WHERE status = 'failed' AND (dedupe_key IS NULL OR (
                   id = (SELECT MAX(id) FROM jobs f WHERE f.status = 'failed' AND f.dedupe_key = jobs.dedupe_key)
                   AND NOT EXISTS (SELECT 1 FROM jobs o WHERE o.dedupe_key = jobs.dedupe_key
                                   AND o.status IN ('queued', 'running'))))",
                [],
            )
            .map_err(db_err)?;
        self.db
            .execute(
                "UPDATE jobs SET status = 'cancelled' WHERE status = 'failed'",
                [],
            )
            .map_err(db_err)?;
        Ok(n)
    }

    pub fn job(&self, id: JobId) -> Result<Job> {
        self.db
            .query_row(&format!("SELECT {COLS} FROM jobs WHERE id = ?1"), [id], job)
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| Error(format!("no job with id {id}")))
    }

    /// Jobs, newest first, optionally of one status and kind.
    pub fn jobs(
        &self,
        status: Option<JobStatus>,
        kind: Option<&str>,
        limit: i64,
    ) -> Result<Vec<Job>> {
        let mut stmt = self
            .db
            .prepare(&format!(
                "SELECT {COLS} FROM jobs WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR kind = ?2)
                 ORDER BY id DESC LIMIT ?3"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![status.map(|s| s.as_str()), kind, limit], job)
            .map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(db_err)
    }

    /// Put jobs a quit or crash left running back in the queue: those whose process is
    /// gone. A job another live Argus process runs (the app beside `argus work`) stays its,
    /// or both would run it (formal/Queue.tla). Safe to call any time. Returns how many.
    pub fn requeue_stale_jobs(&self) -> Result<usize> {
        let mut q = self
            .db
            .prepare("SELECT id, pid FROM jobs WHERE status = 'running'")
            .map_err(db_err)?;
        let running: Vec<(JobId, Option<i64>)> = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db_err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(db_err)?;
        let mut n = 0;
        for (id, pid) in running {
            if pid.is_some_and(super::process_alive) {
                continue;
            }
            // Still the same claim: not taken again since the read.
            n += self
                .db
                .execute(
                    "UPDATE jobs SET status = 'queued', started_at = NULL, interrupted = 'quit'
                     WHERE id = ?1 AND status = 'running' AND pid IS ?2",
                    params![id, pid],
                )
                .map_err(db_err)?;
        }
        Ok(n)
    }

    /// Put a running job back in the queue, keeping how far it got, with why it stopped
    /// (`asleep`): it runs again from where its own work left off.
    pub fn interrupt_job(&self, id: JobId, why: &str) -> Result<()> {
        self.db
            .execute(
                "UPDATE jobs SET status = 'queued', started_at = NULL, interrupted = ?2 WHERE id = ?1 AND status = 'running'",
                params![id, why],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Average seconds a job of `kind` took, over the last 20 that finished.
    pub fn average_job_seconds(&self, kind: &str) -> Result<Option<f64>> {
        self.db
            .query_row(
                "SELECT AVG(julianday(finished_at) - julianday(started_at)) * 86400 FROM
                 (SELECT finished_at, started_at FROM jobs WHERE kind = ?1 AND status = 'done'
                  ORDER BY id DESC LIMIT 20)",
                [kind],
                |r| r.get(0),
            )
            .map_err(db_err)
    }

    /// Seconds since a job started, if it has.
    pub fn job_elapsed_seconds(&self, id: JobId) -> Result<Option<f64>> {
        self.db
            .query_row(
                "SELECT (julianday('now') - julianday(started_at)) * 86400 FROM jobs WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)
            .map(Option::flatten)
    }

    /// The queued or running job with this dedupe key, if any.
    pub fn active_job(&self, dedupe_key: &str) -> Result<Option<Job>> {
        self.db
            .query_row(
                &format!("SELECT {COLS} FROM jobs WHERE dedupe_key = ?1 AND status IN ('queued', 'running') ORDER BY id DESC LIMIT 1"),
                [dedupe_key],
                job,
            )
            .optional()
            .map_err(db_err)
    }

    /// The jobs that run before queued job `id`: every running job, then queued ones of
    /// higher priority (or equal and older), in the order they'll run.
    pub fn jobs_ahead(&self, id: JobId) -> Result<Vec<Job>> {
        let mut stmt = self
            .db
            .prepare(&format!(
                "SELECT {COLS} FROM jobs, (SELECT priority AS p FROM jobs WHERE id = ?1) me
                 WHERE status = 'running' OR (status = 'queued' AND id != ?1
                   AND (priority > me.p OR (priority = me.p AND id < ?1)))
                 ORDER BY status = 'queued', priority DESC, id"
            ))
            .map_err(db_err)?;
        let rows = stmt.query_map([id], job).map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(db_err)
    }

    /// Whether any job waits to run: the worker's cheap check on each idle round.
    pub fn has_queued_jobs(&self) -> Result<bool> {
        self.db
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM jobs WHERE status = 'queued')",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)
    }

    pub fn queue_summary(&self) -> Result<QueueSummary> {
        let count =
            |sql: &str| -> Result<i64> { self.db.query_row(sql, [], |r| r.get(0)).map_err(db_err) };
        let running = self
            .db
            .query_row(
                &format!(
                    "SELECT {COLS} FROM jobs WHERE status = 'running' ORDER BY started_at LIMIT 1"
                ),
                [],
                job,
            )
            .optional()
            .map_err(db_err)?;
        let today = &time::now()[..10];
        let done_today: i64 = self
            .db
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE status = 'done' AND finished_at >= ?1",
                [today],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        // Average seconds per kind over the last 20 finished jobs of that kind.
        let mut stmt = self
            .db
            .prepare("SELECT kind, COUNT(*) FROM jobs WHERE status = 'queued' GROUP BY kind")
            .map_err(db_err)?;
        let queued_kinds: Vec<(String, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db_err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(db_err)?;
        let mut eta = Some(0.0);
        for (kind, n) in &queued_kinds {
            let avg = self.average_job_seconds(kind)?;
            eta = match (eta, avg) {
                (Some(e), Some(a)) => Some(e + a * *n as f64),
                _ => None,
            };
        }
        Ok(QueueSummary {
            running,
            queued: count("SELECT COUNT(*) FROM jobs WHERE status = 'queued'")?,
            failed: count("SELECT COUNT(*) FROM jobs WHERE status = 'failed'")?,
            done_today,
            eta_s: eta.map(|e| e.round()),
            jobs_rev: self.jobs_rev()?,
        })
    }

    /// See [`QueueSummary::jobs_rev`]. Every status change moves a count or stamps a time.
    fn jobs_rev(&self) -> Result<String> {
        self.db
            .query_row(
                "SELECT COUNT(*), COALESCE(MAX(id), 0),
                        COALESCE(SUM(status = 'queued'), 0), COALESCE(SUM(status = 'running'), 0),
                        COALESCE(SUM(status = 'failed'), 0),
                        COALESCE(MAX(started_at), ''), COALESCE(MAX(finished_at), '')
                 FROM jobs",
                [],
                |r| {
                    Ok(format!(
                        "{}.{}.{}.{}.{}.{}.{}",
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?
                    ))
                },
            )
            .map_err(db_err)
    }
}

#[cfg(test)]
mod rev_tests {
    use super::*;
    use serde_json::json;

    /// The UI loads job lists only when `jobs_rev` moves, so every change a list shows must
    /// move it, and a quiet queue must not.
    #[test]
    fn jobs_rev_moves_on_every_status_change_and_only_then() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lib = Library::open(tmp.path()).unwrap();
        let rev = |lib: &Library| lib.queue_summary().unwrap().jobs_rev;
        // Each step against the one before: a retry can bring the queue back to an earlier
        // state exactly (same rows, same fields), and then the same rev is right.
        let mut last = rev(&lib);
        let mut moved = |lib: &Library, what: &str| {
            let r = rev(lib);
            assert_ne!(r, last, "{what} left jobs_rev unchanged");
            last = r;
        };
        let (a, _) = lib
            .enqueue_job("suggest", &json!({}), 0, "A", None)
            .unwrap();
        moved(&lib, "queueing");
        let (b, _) = lib
            .enqueue_job("suggest", &json!({}), 0, "B", None)
            .unwrap();
        moved(&lib, "queueing a second");
        assert_eq!(lib.claim_job().unwrap().unwrap().id, a);
        moved(&lib, "starting");
        let quiet = rev(&lib);
        lib.job_progress(a, 1, 2).unwrap();
        assert_eq!(rev(&lib), quiet, "progress within a job moved jobs_rev");
        lib.finish_job(a, Err("boom")).unwrap();
        moved(&lib, "failing");
        lib.retry_failed_jobs().unwrap();
        moved(&lib, "retrying");
        lib.cancel_job(b).unwrap();
        moved(&lib, "cancelling");
    }
}
