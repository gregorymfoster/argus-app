//! The background thread, one round of the queue at a time ([`Rounds::tick`]).

use super::*;
use crate::file_lock::FileLock;

/// How often the worker looks for Backup places due to run.
pub(super) const DUE_EVERY: Duration = Duration::from_secs(5 * 60);

/// Queue the backups that are due now ([`Library::backups_due`]).
pub fn queue_due_backups(lib: &mut Library) -> Result<usize> {
    let due = lib.backups_due()?;
    for (place, verify) in &due {
        let mut args =
            json!({ "place": place, "why": if *verify { "Monthly check" } else { "Scheduled" } });
        if *verify {
            args["verify"] = json!(true);
        }
        enqueue(lib, "backup", &args, Some(PRIORITY_KEYWORDS), None)?;
    }
    Ok(due.len())
}

// A distinct key lets the final After Import job cover frames committed
// after the first upload started, including a folder renamed on completion.
fn queue_import_copies(lib: &mut Library) -> Result<()> {
    for run in lib.unfinished_runs()? {
        if run.kind != "import" || !matches!(run.status, crate::library::RunStatus::Running) {
            continue;
        }
        let Some(shoot) = run.args["shoot_id"].as_i64() else {
            continue;
        };
        for place in lib.backup_places()? {
            if place.google_drive.is_none()
                || !place.available()
                || place.when != crate::library::BackupWhen::AfterImport
                || place.copies == crate::library::Copies::Edits
            {
                continue;
            }
            let key = format!("import-copy:{}:{}", place.id, run.id);
            if lib
                .jobs(None, Some("backup"), 100)?
                .iter()
                .any(|j| j.args["import_run"] == run.id && j.args["place"] == place.id)
            {
                continue;
            }
            enqueue(
                lib,
                "backup",
                &json!({"place":place.id,"shoot_id":shoot,"import_run":run.id,"why":"During Import"}),
                None,
                Some(&key),
            )?;
        }
    }
    Ok(())
}

/// Queue the daily pass that compresses the Library's own RAW originals, when there is a RAW
/// to compress: old RAWs get compressed without anyone asking (Greg, 2026-11-30), while files
/// left as they were (a camera's own lossless compression, under 3% to gain) aren't retried
/// every few minutes. Only macOS can.
pub fn queue_due_compression(lib: &mut Library) -> Result<bool> {
    if !cfg!(target_os = "macos")
        || lib.queued_within("compress_originals", 1.0)?
        || !lib.has_compressible(None)?
    {
        return Ok(false);
    }
    enqueue(lib, "compress_originals", &json!({}), None, None)?;
    Ok(true)
}

/// Queue a pass that moves Photos edited on the old rendering to today's (ADR 0023), when one
/// can move. At most hourly: a pass queues its own next one while there are more, so what
/// waits after it is a Photo that failed or one the person is on.
pub fn queue_due_conversion(lib: &mut Library) -> Result<bool> {
    if lib.queued_within("convert_edits", 1.0 / 24.0)? || lib.to_convert()?.is_empty() {
        return Ok(false);
    }
    enqueue(lib, "convert_edits", &json!({}), None, None)?;
    Ok(true)
}

/// Queue a `free_up_space` job for originals past the space limit on this Mac (ADR 0022),
/// unless one is already queued or running.
pub fn queue_due_cloud(lib: &mut Library) -> Result<usize> {
    lib.trim_working_cache()?;
    let mut ids = lib.originals_to_free()?;
    if ids.is_empty() {
        return Ok(0);
    }
    for status in [JobStatus::Queued, JobStatus::Running] {
        if !lib.jobs(Some(status), Some("free_up_space"), 1)?.is_empty() {
            return Ok(0);
        }
    }
    ids.truncate(crate::library::AUTO_BATCH);
    enqueue(
        lib,
        "free_up_space",
        &json!({ "photo_ids": ids, "auto": true }),
        None,
        None,
    )?;
    Ok(ids.len())
}

/// What one round of the queue did ([`Rounds::tick`]).
#[derive(Debug)]
pub enum Tick {
    /// Ran a job, at this Compute level.
    Ran { job: Box<Job>, compute: Compute },
    /// Jobs are queued but the [`gate`] starts nothing now: why.
    Wait(&'static str),
    /// Jobs are queued but each is held now (battery, heat, the idle or overnight wait).
    Held,
    /// Nothing is queued.
    Empty,
}

/// How a round picks its job.
#[derive(Debug, Clone, Copy, Default)]
pub struct TickOptions {
    /// Run whatever is queued, past the gate and its holds (`argus work --drain`, benches).
    /// Due backups aren't queued then, so a bench never copies a Library anywhere.
    pub drain: bool,
    /// Run at this Compute level instead of the queue's.
    pub compute: Option<Compute>,
    /// Which jobs this worker takes. The side lane only runs its jobs: the main lane (or
    /// the one worker of `argus work`) keeps the queue's housekeeping.
    pub lane: Lane,
}

/// Advisory presence only. Never use this signal to claim a job. The OS drops
/// the shared lock on quit or crash. A probe holds the exclusive lock only for
/// the duration of try_lock, and never waits for another process.
fn presence_path(root: &std::path::Path) -> Option<PathBuf> {
    let key = blake3::hash(root.canonicalize().ok()?.as_os_str().as_encoded_bytes());
    Some(locks().join(format!("argus-worker-{key}.lock")))
}

/// The person's own temporary folder. A command in a shell with another TMPDIR must still see
/// the app's lock, so macOS is asked for it.
fn locks() -> &'static std::path::Path {
    static LOCKS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    LOCKS.get_or_init(|| {
        let asked = cfg!(target_os = "macos")
            .then(|| {
                std::process::Command::new("/usr/bin/getconf")
                    .arg("DARWIN_USER_TEMP_DIR")
                    .output()
            })
            .and_then(|out| String::from_utf8(out.ok()?.stdout).ok())
            .map(|said| PathBuf::from(said.trim()));
        asked
            .filter(|dir| dir.is_dir())
            .unwrap_or_else(std::env::temp_dir)
    })
}

pub fn worker_present(root: &std::path::Path) -> Option<bool> {
    let path = presence_path(root)?;
    if !path.exists() {
        return Some(false);
    }
    let alone = FileLock::try_take(&path).ok()?;
    Some(alone.is_none())
}

/// The background queue, one round at a time. The app's [`Worker`] and `argus work` both
/// go round by it, so a shell run keeps the app's housekeeping: the battery override ends
/// on the charger, Run now ends when the queue empties, due backups get queued, Prepare
/// settles, and the Mac stays awake while Prepare or Run it all has work.
#[derive(Default)]
pub struct Rounds {
    awake: power::Awake,
    last_due: Option<std::time::Instant>,
    presence: Option<(PathBuf, FileLock)>,
}

impl Rounds {
    pub fn tick(&mut self, tools: &Tools, opts: TickOptions) -> Result<Tick> {
        if matches!(opts.lane, Lane::Side | Lane::Transfer) {
            return self.tick_side(tools, opts);
        }
        let mut lib = Library::open(tools.library())?;
        if self.presence.as_ref().map(|(root, _)| root.as_path()) != Some(lib.root()) {
            self.presence = presence_path(lib.root()).and_then(|path| {
                let present = FileLock::try_share(&path).ok()??;
                Some((lib.root().to_owned(), present))
            });
        }
        let mut cfg = config(&lib).unwrap_or_default();
        if cfg.battery_override && !power::on_battery() {
            // Plugged in again: the next unplug waits for the charger as usual.
            cfg.battery_override = false;
            let _ = set_config(&lib, &cfg);
        }
        // Backup places due on their own (daily, on connect, the monthly check), looked at
        // every few minutes.
        if !opts.drain
            && self
                .last_due
                .is_none_or(|t: std::time::Instant| t.elapsed() >= DUE_EVERY)
        {
            self.last_due = Some(std::time::Instant::now());
            if let Err(e) = queue_due_backups(&mut lib) {
                crate::logs::note(&format!("argus backups: {e}"));
            }
            // Old RAWs get compressed on disk in the background, a pass a day (ADR 0021).
            if let Err(e) = queue_due_compression(&mut lib) {
                crate::logs::note(&format!("argus compress: {e}"));
            }
            // Photos edited on the old rendering move to today's (ADR 0023).
            if let Err(e) = queue_due_conversion(&mut lib) {
                crate::logs::note(&format!("argus convert: {e}"));
            }
            // Originals past the space limit move to Google Drive only (ADR 0022).
            if let Err(e) = queue_due_cloud(&mut lib) {
                crate::logs::note(&format!("argus cloud originals: {e}"));
            }
            // A job another Argus process left running when it died (`argus work` killed
            // while the app goes on): queued again, not stuck as running.
            if let Err(e) = lib.requeue_stale_jobs() {
                crate::logs::note(&format!("argus requeue: {e}"));
            }
            // A run another Argus process left part way (`argus serve` killed mid-export),
            // or an Import paused for its card that is back.
            if let Err(e) = queue_orphaned_runs(&mut lib) {
                crate::logs::note(&format!("argus resume: {e}"));
            }
        }
        // Nothing queued (the usual idle state): no power, heat or model checks.
        if !lib.has_queued_jobs().unwrap_or(true) {
            self.awake.set(false);
            if cfg.preparing {
                let _ = crate::prepare::settle(&lib);
            }
            // "Run now" lasts until the queue is empty.
            // (Saved from `cfg` as updated above, so it can't bring a cleared override back.)
            if cfg.go_ahead && lib.queue_summary().is_ok_and(|q| q.running.is_none()) {
                cfg.go_ahead = false;
                let _ = set_config(&lib, &cfg);
            }
            return Ok(Tick::Empty);
        }
        let (compute, min_priority, held, first) = if opts.drain {
            (effective_compute(&cfg), i64::MIN, &[][..], Vec::new())
        } else {
            match gate(&lib, &cfg) {
                Gate::Run {
                    compute,
                    min_priority,
                    held,
                    first,
                } => (compute, min_priority, held, first),
                Gate::Wait(why) => {
                    self.awake.set(false);
                    return Ok(Tick::Wait(why));
                }
            }
        };
        let compute = opts.compute.unwrap_or(compute);
        // Local model work waits while its model is missing (`--drain` runs it regardless).
        let blocked = if opts.drain {
            Vec::new()
        } else {
            model_blocked(tools, &lib).0
        };
        self.awake.set(crate::prepare::wants_awake(&cfg, true));
        // Never hold the Library open across a job (docs/agents/concurrency.md).
        drop(lib);
        let ran = run_next_unblocked(
            tools,
            compute,
            min_priority,
            held,
            &first,
            &blocked,
            opts.lane,
        );
        if matches!(ran, Ok(None)) {
            // Everything left is held or waits for a model: don't keep the Mac awake for it.
            self.awake.set(false);
        }
        if cfg.preparing {
            if let Ok(lib) = Library::open(tools.library()) {
                if let Err(e) = crate::prepare::settle(&lib) {
                    crate::logs::note(&format!("argus prepare: {e}"));
                }
            }
        }
        Ok(match ran? {
            Some(job) => Tick::Ran {
                job: Box::new(job),
                compute,
            },
            None => Tick::Held,
        })
    }
}

impl Rounds {
    /// A round of the side lane: the same gate and holds as the main lane, its own kinds
    /// only, and none of the housekeeping (the main lane does that once).
    fn tick_side(&mut self, tools: &Tools, opts: TickOptions) -> Result<Tick> {
        let mut lib = Library::open(tools.library())?;
        if opts.lane == Lane::Transfer
            && !opts.drain
            && self
                .last_due
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(15))
        {
            self.last_due = Some(std::time::Instant::now());
            queue_import_copies(&mut lib)?;
        }
        if !lib.has_queued_jobs().unwrap_or(true) {
            self.awake.set(false);
            return Ok(Tick::Empty);
        }
        let cfg = config(&lib).unwrap_or_default();
        let (compute, min_priority, held, first) = if opts.drain {
            (effective_compute(&cfg), i64::MIN, &[][..], Vec::new())
        } else {
            match gate(&lib, &cfg) {
                Gate::Run {
                    compute,
                    min_priority,
                    held,
                    first,
                } => (compute, min_priority, held, first),
                Gate::Wait(why) => {
                    self.awake.set(false);
                    return Ok(Tick::Wait(why));
                }
            }
        };
        let compute = opts.compute.unwrap_or(compute);
        self.awake.set(crate::prepare::wants_awake(&cfg, true));
        drop(lib);
        let ran = run_next_unblocked(tools, compute, min_priority, held, &first, &[], opts.lane);
        if matches!(ran, Ok(None)) {
            self.awake.set(false);
        }
        if cfg.preparing {
            if let Ok(lib) = Library::open(tools.library()) {
                if let Err(e) = crate::prepare::settle(&lib) {
                    crate::logs::note(&format!("argus prepare: {e}"));
                }
            }
        }
        Ok(match ran? {
            Some(job) => Tick::Ran {
                job: Box::new(job),
                compute,
            },
            None => Tick::Held,
        })
    }
}

/// The background threads working through the queue until dropped: the main lane and the
/// side lane ([`Lane`]), each one job at a time.
pub struct Worker {
    stop: Arc<AtomicBool>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl Worker {
    /// Work on whichever Library `current` names (it can change, as when the person opens
    /// another one), with tools made by `make` so tests and the app can swap Providers.
    pub fn start(
        current: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
        make: impl Fn(PathBuf) -> Tools + Send + Sync + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (current, make) = (Arc::new(current), Arc::new(make));
        let handles = [
            (Lane::Main, "argus-queue"),
            (Lane::Side, "argus-queue-side"),
            (Lane::Transfer, "argus-transfers"),
        ]
        .into_iter()
        .map(|(lane, name)| {
            let (flag, current, make) = (stop.clone(), current.clone(), make.clone());
            std::thread::Builder::new()
                .name(name.into())
                .spawn(move || work(lane, &flag, &*current, &*make))
                .expect("spawn queue worker")
        })
        .collect();
        Worker { stop, handles }
    }

    /// Stop after the current job.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for h in self.handles.drain(..) {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for h in &self.handles {
            h.thread().unpark();
        }
    }
}

/// One lane's thread: rounds of the queue on whichever Library `current` names, until
/// `flag` is set.
fn work(
    lane: Lane,
    flag: &AtomicBool,
    current: &dyn Fn() -> Option<PathBuf>,
    make: &dyn Fn(PathBuf) -> Tools,
) {
    // Parked between rounds; `stop` unparks it, so an idle queue wakes once per round
    // instead of five times a second.
    let sleep = |d: Duration| {
        let end = std::time::Instant::now() + d;
        while !flag.load(Ordering::Relaxed) {
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            std::thread::park_timeout(left);
        }
    };
    let mut open: Option<(PathBuf, Tools)> = None;
    let mut rounds = Rounds::default();
    while !flag.load(Ordering::Relaxed) {
        let Some(library) = current() else {
            rounds.presence = None;
            open = None;
            sleep(Duration::from_secs(2));
            continue;
        };
        if open.as_ref().map(|(p, _)| p) != Some(&library) {
            // A job a quit left running starts again. (Only jobs whose process is gone, so
            // one lane never takes back what the other is running.)
            if lane == Lane::Main {
                if let Ok(mut lib) = Library::open(&library) {
                    let _ = lib.requeue_stale_jobs();
                    // An Export or Import it left part way finishes now.
                    if let Err(e) = queue_orphaned_runs(&mut lib) {
                        crate::logs::note(&format!("argus resume: {e}"));
                    }
                }
            }
            open = Some((library.clone(), make(library.clone())));
        }
        let tools = &open.as_ref().expect("set above").1;
        let opts = TickOptions {
            lane,
            ..Default::default()
        };
        match rounds.tick(tools, opts) {
            Ok(Tick::Ran { compute, .. }) => sleep(rest(compute)),
            Ok(Tick::Wait(_) | Tick::Held | Tick::Empty) => sleep(Duration::from_secs(2)),
            Err(e) => {
                crate::logs::note(&format!("argus queue: {e}"));
                sleep(Duration::from_secs(10));
            }
        }
    }
}
