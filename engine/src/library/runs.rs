//! Resumable runs: an Export or Import recorded as it goes, so closing the lid, a quit or a
//! crash part way never loses it (Greg, 2026-11-02). The next start finds the run its
//! process left behind ([`Library::orphaned_runs`]) and the Queue finishes it from the Photo
//! it reached (`resume_run`, [`crate::jobs`]).
//!
//! An Export records each name before it tries it ([`Library::intend_run_item`]), records
//! it again once claimed ([`Library::claim_run_item`]), and writes through a temporary file
//! renamed into place, so a resumed Export finds each file either whole under its name or
//! not there yet, and writes it once under the name an uninterrupted run gives it. The TLA+
//! model `formal/ExportRun.tla` checks this at every kill point (`export-resume` skill).

use super::{db_err, time, Library, PhotoId};
use crate::Result;
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub type RunId = i64;

/// One run, as the app's Work mode shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub id: RunId,
    /// `export` or `import`.
    pub kind: String,
    pub label: String,
    pub args: Value,
    pub status: RunStatus,
    /// Why it is paused: `quit` (Argus quit or crashed), `card` (its card is not connected).
    pub note: Option<String>,
    pub pid: Option<i64>,
    pub total: i64,
    /// Photos finished: an Export's, from its items; an Import's files read so far.
    pub done: i64,
    pub started_at: String,
    pub updated_at: String,
}

const COLS: &str = "id, kind, label, args, status, note, pid, total, started_at, updated_at,
    files_done + (SELECT COUNT(*) FROM run_items i WHERE i.run_id = runs.id AND i.done = 1)";

fn run(r: &Row) -> rusqlite::Result<Run> {
    let args: String = r.get(3)?;
    Ok(Run {
        id: r.get(0)?,
        kind: r.get(1)?,
        label: r.get(2)?,
        args: serde_json::from_str(&args).unwrap_or(Value::Null),
        status: RunStatus::parse(&r.get::<_, String>(4)?),
        note: r.get(5)?,
        pid: r.get(6)?,
        total: r.get(7)?,
        started_at: r.get(8)?,
        updated_at: r.get(9)?,
        done: r.get(10)?,
    })
}

/// Where a run is. Stored as its lowercase name in `runs.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    /// Driven by the process in `pid`.
    Running,
    /// Waiting: see the run's note ([`PauseNote`]).
    Paused,
    Done,
    /// Stopped by the person, or ended by an error (its note says which).
    Stopped,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Stopped => "stopped",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "running" => Self::Running,
            "paused" => Self::Paused,
            "done" => Self::Done,
            _ => Self::Stopped,
        }
    }
}

/// Why a run is paused, as its note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseNote {
    /// Argus quit or crashed; the Queue finishes it.
    Quit,
    /// Its card is not connected; it resumes once it is.
    Card,
}

impl PauseNote {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::Card => "card",
        }
    }
}

/// How a [`LiveRun`] ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnd {
    Done,
    /// The person stopped it: an Export's unfinished file is cleared, whole ones stay.
    Stopped,
    Paused(PauseNote),
    /// An error ended it; the message becomes the run's note.
    Failed(String),
}

/// The note a run gets when the code driving it returned early or panicked without
/// saying how it ended.
pub const INTERRUPTED: &str = "interrupted";

/// A run this process is driving: `running` in the Library, and the Mac held awake.
/// End it with [`LiveRun::end`]. Dropped without that (an early `?`, a panic), it still
/// lets the Mac sleep and records the run as stopped, note [`INTERRUPTED`], so no run is
/// left `running` under a live process and no hold outlives its work (2026-11-08).
#[must_use = "a LiveRun ends its run when dropped; call end() to say how"]
pub struct LiveRun {
    id: RunId,
    root: PathBuf,
    ended: bool,
}

impl LiveRun {
    pub fn id(&self) -> RunId {
        self.id
    }

    /// End the run and let the Mac sleep again.
    pub(crate) fn committed(mut self) {
        self.ended = true;
        crate::power::hold_awake(&awake_name(&self.root, self.id), false);
    }

    pub fn end(mut self, lib: &Library, end: RunEnd) -> Result<Run> {
        self.ended = true;
        crate::power::hold_awake(&awake_name(&self.root, self.id), false);
        lib.finish_run(self.id, end)
    }
}

impl Drop for LiveRun {
    fn drop(&mut self) {
        if self.ended {
            return;
        }
        crate::power::hold_awake(&awake_name(&self.root, self.id), false);
        if let Ok(lib) = Library::open(&self.root) {
            let _ = lib.set_run_status(self.id, RunStatus::Stopped, Some(INTERRUPTED));
        }
    }
}

/// The keep-awake hold a run takes ([`crate::power::hold_awake`]). Named by its Library
/// too: run ids restart in each Library, and one Library's run ending must not let the Mac
/// sleep under another's (2026-11-08).
pub fn awake_name(root: &Path, id: RunId) -> String {
    format!("run:{}:{id}", root.display())
}

/// How far a run's Photo got (`run_items.done`: 2, 0, 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemState {
    /// The name was about to be claimed: it may be missing, empty and this run's, or
    /// another file that was already there.
    Intent,
    /// The name is this run's; its file may be empty, half written or whole.
    Claimed,
    /// The file is whole.
    Done,
}

impl ItemState {
    fn of(done: i64) -> Self {
        match done {
            1 => Self::Done,
            2 => Self::Intent,
            _ => Self::Claimed,
        }
    }
}

/// Whether process `pid` is still alive on this Mac.
pub fn alive(pid: i64) -> bool {
    if pid == std::process::id() as i64 {
        return true;
    }
    if pid <= 0 || pid > i32::MAX as i64 {
        return false;
    }
    // Signal 0 checks without sending anything; EPERM means it lives under another user.
    let r = unsafe { libc::kill(pid as i32, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

impl Library {
    /// Record a new run, driven by this process.
    pub fn start_run(&self, kind: &str, label: &str, args: &Value, total: i64) -> Result<RunId> {
        let now = time::now();
        self.db
            .execute(
                "INSERT INTO runs (kind, label, args, status, pid, total, started_at, updated_at)
                 VALUES (?1, ?2, ?3, 'running', ?4, ?5, ?6, ?6)",
                params![
                    kind,
                    label,
                    args.to_string(),
                    std::process::id() as i64,
                    total,
                    now
                ],
            )
            .map_err(db_err)?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn run(&self, id: RunId) -> Result<Run> {
        self.db
            .query_row(&format!("SELECT {COLS} FROM runs WHERE id = ?1"), [id], run)
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| crate::Error(format!("no run {id}")))
    }

    /// Runs not finished (running or paused), oldest first.
    pub fn unfinished_runs(&self) -> Result<Vec<Run>> {
        let mut q = self
            .db
            .prepare(&format!(
                "SELECT {COLS} FROM runs WHERE status IN ('running', 'paused') ORDER BY id"
            ))
            .map_err(db_err)?;
        let rows = q.query_map([], run).map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(db_err)
    }

    /// The settings of the newest Export and when it began: folder, format, size. None
    /// before the first one.
    pub(crate) fn last_export(&self) -> Result<Option<serde_json::Value>> {
        let found: Option<(String, String)> = self
            .db
            .query_row(
                "SELECT started_at, json_extract(args, '$.export') FROM runs
                 WHERE kind = 'export' AND json_extract(args, '$.export') IS NOT NULL
                 ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?;
        Ok(found.and_then(|(at, settings)| {
            let settings: serde_json::Value = serde_json::from_str(&settings).ok()?;
            Some(serde_json::json!({ "at": at, "settings": settings }))
        }))
    }

    /// Runs left `running` by a process that is gone: Argus quit or crashed mid-way.
    pub fn orphaned_runs(&self) -> Result<Vec<Run>> {
        Ok(self
            .unfinished_runs()?
            .into_iter()
            .filter(|r| r.status == RunStatus::Running && !r.pid.is_some_and(alive))
            .collect())
    }

    /// Set a run's status (`running` takes it for this process), with why when paused.
    /// To drive a run, use [`Library::drive_run`], which also ends it on every exit.
    pub fn set_run_status(&self, id: RunId, status: RunStatus, note: Option<&str>) -> Result<()> {
        self.db
            .execute(
                "UPDATE runs SET status = ?2, note = ?3, updated_at = ?4,
                    pid = CASE WHEN ?2 = 'running' THEN ?5 ELSE pid END WHERE id = ?1",
                params![
                    id,
                    status.as_str(),
                    note,
                    time::now(),
                    std::process::id() as i64
                ],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Pause a run that isn't being driven (Argus quit, or its card is gone).
    pub fn pause_run(&self, id: RunId, why: PauseNote) -> Result<()> {
        self.set_run_status(id, RunStatus::Paused, Some(why.as_str()))
    }

    /// Drive a run from this process: it is `running` and holds the Mac awake until the
    /// returned [`LiveRun`] ends, however the work ends.
    pub fn drive_run(&self, id: RunId) -> Result<LiveRun> {
        self.set_run_status(id, RunStatus::Running, None)?;
        crate::power::hold_awake(&awake_name(self.root(), id), true);
        Ok(LiveRun {
            id,
            root: self.root().to_path_buf(),
            ended: false,
        })
    }

    /// How far an Import is: `done` of its `total` files read.
    pub(super) fn set_run_files(&self, id: RunId, done: usize, total: usize) -> Result<()> {
        self.db
            .execute(
                "UPDATE runs SET files_done = ?2, total = ?3 WHERE id = ?1",
                params![id, done as i64, total as i64],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Replace what resumes a run (an Import's Shoot, once it has one).
    pub fn set_run_args(&self, id: RunId, args: &Value) -> Result<()> {
        self.db
            .execute(
                "UPDATE runs SET args = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, args.to_string(), time::now()],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// A Photo of a run: the file it claimed (or is about to), and how far it got.
    pub fn run_item(
        &self,
        id: RunId,
        photo: PhotoId,
    ) -> Result<Option<(Option<PathBuf>, ItemState)>> {
        self.db
            .query_row(
                "SELECT path, done FROM run_items WHERE run_id = ?1 AND photo_id = ?2",
                params![id, photo],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.map(PathBuf::from),
                        ItemState::of(r.get(1)?),
                    ))
                },
            )
            .optional()
            .map_err(db_err)
    }

    /// Every Photo of a run: (Photo, file, done).
    pub fn run_items(&self, id: RunId) -> Result<Vec<(PhotoId, Option<PathBuf>, bool)>> {
        let mut q = self
            .db
            .prepare("SELECT photo_id, path, done FROM run_items WHERE run_id = ?1 ORDER BY rowid")
            .map_err(db_err)?;
        let rows = q
            .query_map([id], |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, Option<String>>(1)?.map(PathBuf::from),
                    r.get::<_, i64>(2)? == 1,
                ))
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(db_err)
    }

    /// Record the name a run's Photo is about to try, before `create_new` claims it, so a
    /// kill in between leaves no empty file the run doesn't know about.
    pub fn intend_run_item(&self, id: RunId, photo: PhotoId, path: &std::path::Path) -> Result<()> {
        self.db
            .execute(
                "INSERT INTO run_items (run_id, photo_id, path, done) VALUES (?1, ?2, ?3, 2)
                 ON CONFLICT (run_id, photo_id) DO UPDATE SET path = excluded.path, done = 2",
                params![id, photo, path.to_string_lossy()],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Record the file a run's Photo is about to be written to, before writing it.
    pub fn claim_run_item(&self, id: RunId, photo: PhotoId, path: &std::path::Path) -> Result<()> {
        self.db
            .execute(
                "INSERT INTO run_items (run_id, photo_id, path, done) VALUES (?1, ?2, ?3, 0)
                 ON CONFLICT (run_id, photo_id) DO UPDATE SET path = excluded.path, done = 0",
                params![id, photo, path.to_string_lossy()],
            )
            .map_err(db_err)?;
        self.touch_run(id)
    }

    /// A run's Photo is written, whole, at `path`.
    pub fn finish_run_item(&self, id: RunId, photo: PhotoId, path: &std::path::Path) -> Result<()> {
        self.db
            .execute(
                "INSERT INTO run_items (run_id, photo_id, path, done) VALUES (?1, ?2, ?3, 1)
                 ON CONFLICT (run_id, photo_id) DO UPDATE SET path = excluded.path, done = 1",
                params![id, photo, path.to_string_lossy()],
            )
            .map_err(db_err)?;
        self.touch_run(id)
    }

    /// Record how a run ended, without touching the keep-awake hold (see [`LiveRun::end`]).
    /// A stopped Export clears what it had claimed but not finished (an empty name, a
    /// temporary file); its whole files stay.
    pub(crate) fn finish_run(&self, id: RunId, end: RunEnd) -> Result<Run> {
        match end {
            RunEnd::Done => self.end_run(id, false),
            RunEnd::Stopped => self.end_run(id, true),
            RunEnd::Paused(why) => {
                self.pause_run(id, why)?;
                self.run(id)
            }
            RunEnd::Failed(e) => {
                self.set_run_status(id, RunStatus::Stopped, Some(&e))?;
                self.run(id)
            }
        }
    }

    /// Mark a run done or stopped. A stopped Export clears what it had claimed but not
    /// finished (an empty name, a temporary file); its whole files stay.
    pub fn end_run(&self, id: RunId, stopped: bool) -> Result<Run> {
        if stopped {
            for (_, path, done) in self.run_items(id)? {
                if let (Some(p), false) = (path, done) {
                    crate::export::clear_unfinished(&p);
                    crate::export::clear_unfinished(&p.with_extension("xmp"));
                }
            }
        }
        self.set_run_status(
            id,
            if stopped {
                RunStatus::Stopped
            } else {
                RunStatus::Done
            },
            None,
        )?;
        self.run(id)
    }

    fn touch_run(&self, id: RunId) -> Result<()> {
        self.db
            .execute(
                "UPDATE runs SET updated_at = ?2 WHERE id = ?1",
                params![id, time::now()],
            )
            .map(|_| ())
            .map_err(db_err)
    }
}
