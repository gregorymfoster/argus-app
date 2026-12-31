//! Finishing what a quit, a crash or a closed lid interrupted (Greg, 2026-11-02): a run
//! ([`crate::library::Run`]) whose process is gone goes on the Queue as `resume_run`, ahead
//! of the AI work, and carries on from the Photo it reached.

use super::*;
use crate::file_lock::FileLock;
use crate::library::{PauseNote, RunEnd, RunStatus};

/// Queue a `resume_run` for every run whose process is gone, and for every Import paused
/// for its card once the card is back. Returns how many were queued.
pub fn queue_orphaned_runs(lib: &mut Library) -> Result<usize> {
    let mut n = 0;
    for r in lib.orphaned_runs()? {
        lib.pause_run(r.id, PauseNote::Quit)?;
        n += enqueue(lib, "resume_run", &json!({ "run_id": r.id }), None, None)?.1 as usize;
    }
    for r in lib.unfinished_runs()? {
        let folder = r.args["tool"]["folder"].as_str().map(PathBuf::from);
        if r.note.as_deref() == Some(PauseNote::Card.as_str()) && folder.is_some_and(|f| f.is_dir())
        {
            n += enqueue(lib, "resume_run", &json!({ "run_id": r.id }), None, None)?.1 as usize;
        }
    }
    Ok(n)
}

/// The `resume_run` job: an Export's remaining Photos, or the rest of an Import.
pub(super) fn resume_run(tools: &Tools, job: &Job) -> Result<Value> {
    #[derive(Deserialize)]
    struct A {
        run_id: crate::library::RunId,
    }
    let a: A = kinds::args(job)?;
    let lib = Library::open(tools.library())?;
    let run = lib.run(a.run_id)?;
    if !matches!(run.status, RunStatus::Running | RunStatus::Paused) {
        return Ok(json!({ "run_id": run.id, "skipped": run.status }));
    }
    match run.kind.as_str() {
        "export" => drive_export(tools, Some(job), &lib, &run),
        "import" => {
            let args = run.args.get("tool").cloned().unwrap_or_else(|| json!({}));
            let mut req: crate::tools::ImportRequest = serde_json::from_value(args)
                .map_err(|e| Error(format!("run {}: bad Import arguments ({e})", run.id)))?;
            req.resume_run = Some(run.id);
            let mut lib = lib;
            let out = crate::tools::import_files(&mut lib, req)?;
            serde_json::to_value(out).map_err(|e| Error(e.to_string()))
        }
        other => Err(Error(format!("run {} has unknown kind {other}", run.id))),
    }
}

pub(crate) fn drive_export(
    tools: &Tools,
    job: Option<&Job>,
    lib: &Library,
    run: &crate::library::Run,
) -> Result<Value> {
    // The OS releases ownership on crash, even when multiple clients share a Library.
    let lock_path = std::env::temp_dir().join(format!(
        "argus-export-{}-{}.lock",
        lib.library_id()?,
        run.id
    ));
    let _lock = FileLock::try_take(&lock_path)
        .map_err(|e| Error(format!("{}: {e}", lock_path.display())))?
        .ok_or_else(|| {
            Error("This Export is already running. Use action status to see how far it is.".into())
        })?;
    let status = lib.run(run.id)?.status;
    if !matches!(status, RunStatus::Running | RunStatus::Paused) {
        return Ok(json!({"skipped":status}));
    }
    // Ends the run and lets the Mac sleep on every exit, an error part way included.
    let live = lib.drive_run(run.id)?;
    // A Queue job shows its own progress; an AI app's Export has only this.
    let task = job
        .is_none()
        .then(|| crate::progress::Task::start("export", "Exporting", 0));
    let out = crate::tools::run_export(
        tools,
        run,
        &|done, total| {
            if let Some(job) = job {
                let _ = lib.job_progress(job.id, done as i64, total as i64);
            }
            if let Some(task) = &task {
                task.set(done, total);
            }
        },
        // Stopped from the Background work panel: what's whole stays, the rest is cleared.
        &|| {
            Ok(match job {
                Some(job) => lib.job(job.id)?.status == JobStatus::Cancelled,
                None => lib.setting(&format!("export-stop-{}", run.id))? == Some(json!(true)),
            })
        },
    )?;
    let stopped = out.stopped || out.failed.iter().any(|f| f["disk_full"] == true);
    let mut writer = Library::open(tools.library())?;
    let mut sent = Vec::new();
    let paths: Vec<_> = out
        .files
        .iter()
        .filter_map(|x| x["path"].as_str())
        .collect();
    // The receipt and the Run ending commit together. Keep LiveRun outside
    // the transaction so its drop handler never competes with our own writer.
    writer.atomic(|lib| {
        if !stopped && !paths.is_empty() {
            for to in run.args["send"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let args = json!({
                    "to": to, "paths": paths, "album": run.args["album"], "export_run": run.id
                });
                let key = format!("export:{}:{to}", run.id);
                let (id, _) = enqueue(lib, "send_photos", &args, None, Some(&key))?;
                sent.push(json!({ "to": to, "job_id": id }));
            }
        }
        let end = if stopped {
            RunEnd::Stopped
        } else {
            RunEnd::Done
        };
        lib.finish_run(run.id, end)?;
        Ok(())
    })?;
    let smallest = (out.files.iter())
        .filter_map(|f| Some(f["width"].as_u64()?.max(f["height"].as_u64()?)))
        .min();
    live.committed();
    let _ = std::fs::remove_file(lock_path);
    Ok(
        json!({"run_id":run.id,"stopped":stopped,"files":out.files,"exported":out.exported,"already":out.already,"failed":out.failed,"smallest_long_edge":smallest,"sending":sent}),
    )
}
