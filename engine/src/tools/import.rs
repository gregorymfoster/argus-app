//! One Import as a whole: bring the files into a Shoot as a resumable [`crate::library::Run`],
//! then queue what follows (previews, the Analyzers' Facts, Auto, Backup places, the cull,
//! Suggestions and Keywords, Prepare). The `import_folder` tool, the Queue's `resume_run`
//! and `argus import` all call [`import_files`], so each gets the same Import. Before
//! 2026-11-08 this lived in the tool's match arm and `argus import` skipped the Run and
//! everything after the files.

use super::backup::{queue_backups, RunBackup};
use super::{auto_edit, AutoEdit};
use crate::cull;
use crate::jobs;
use crate::library::{
    is_on_card, Author, ImportOptions, ImportReport, ImportResume, Library, PauseNote, RunEnd,
    RunId, ShootId,
};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// What to import and what to queue after it: the `import_folder` tool's arguments. A Run
/// keeps them (without `resume_run`), so a resumed Import queues the same work.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRequest {
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoot_name: Option<String>,
    /// Add to this existing Shoot (Lightroom's "Add to").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoot_id: Option<ShootId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    #[serde(default)]
    pub raw_only: bool,
    /// Preserve Open Photos' literal selection across a resumed Run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub individual: bool,
    /// Default: true from a memory Card, false from a folder (ADR 0011).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<bool>,
    /// Queue an AI cull once the Photos are in.
    #[serde(default)]
    pub cull: bool,
    /// Queue edit Suggestions as the person Picks Photos (default: as `cull`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggest: Option<bool>,
    /// Queue the AI's captions and Keywords once the Photos are in (default: as `cull`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<bool>,
    /// Lightroom's Auto on every new Photo, as one batch of the person's (⌘Z undoes it).
    #[serde(default)]
    pub auto: bool,
    /// The model the queued cull and Suggestions use (default: ARGUS_PROVIDER, else Ollama).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Then Prepare the new Shoot ([`crate::prepare`]): its heavy work now, at Full, keeping
    /// the Mac awake (default: as `suggest`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepare: Option<bool>,
    /// The Queue's `resume_run`: carry on the run a quit or crash interrupted.
    #[serde(default, skip_serializing)]
    pub resume_run: Option<RunId>,
    /// `argus import`'s preview size; None uses the Library's Settings. Not a tool argument.
    #[serde(skip)]
    pub preview_long_edge: Option<usize>,
    /// `argus import`'s Photos decoded at once; None keeps the default. Not a tool argument.
    #[serde(skip)]
    pub max_in_flight: Option<usize>,
}

/// How an Import call ended.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum ImportOutcome {
    /// A resumed Import whose Card isn't connected: it carries on once it is.
    WaitingForCard {
        run_id: RunId,
        waiting: &'static str,
    },
    /// The files are in (or the Card went away part way, `card_gone`), and what follows
    /// is queued.
    Imported(ImportReport),
}

/// Imports `req.folder` as one Run and queues what follows. Ends the Run on every exit.
pub fn import_files(lib: &mut Library, req: ImportRequest) -> Result<ImportOutcome> {
    if let Some(s) = req.shoot_id {
        if !lib.shoots()?.iter().any(|x| x.id == s) {
            return Err(Error(format!("no Shoot with id {s}")));
        }
    }
    let folder = Path::new(&req.folder);
    let since = crate::library::time::now();
    // A resumable run, so a quit, crash or closed lid mid-Import finishes into the same
    // Shoot on the next start ([`crate::jobs::queue_orphaned_runs`]).
    let (run, resume) = match req.resume_run {
        Some(id) => (id, resume_point(lib, id)?),
        None => {
            let name = folder
                .file_name()
                .map_or_else(|| req.folder.clone(), |n| n.to_string_lossy().into_owned());
            let label = format!("Importing {}", req.shoot_name.as_deref().unwrap_or(&name));
            let tool = serde_json::to_value(&req).map_err(|e| Error(e.to_string()))?;
            (
                lib.start_run("import", &label, &json!({ "tool": tool }), 0)?,
                None,
            )
        }
    };
    if !folder.is_dir() && req.resume_run.is_some() {
        lib.pause_run(run, PauseNote::Card)?;
        return Ok(ImportOutcome::WaitingForCard {
            run_id: run,
            waiting: "card",
        });
    }
    // Ends the run and lets the Mac sleep on every exit, a panic included.
    let live = lib.drive_run(run)?;
    let mut options = ImportOptions {
        shoot_name: req.shoot_name.clone(),
        files: req
            .files
            .clone()
            .map(|f| f.into_iter().map(PathBuf::from).collect()),
        raw_only: req.raw_only,
        individual: req.individual,
        copy: req.copy.unwrap_or_else(|| is_on_card(folder)),
        preview_long_edge: req.preview_long_edge,
        run: Some(run),
        resume,
        into_shoot: req.shoot_id,
        ..Default::default()
    };
    if let Some(n) = req.max_in_flight {
        options.max_in_flight = n;
    }
    let report = match lib.import(folder, &options) {
        Ok(r) => r,
        Err(e) => {
            let _ = live.end(lib, RunEnd::Failed(e.0.clone()));
            return Err(e);
        }
    };
    if report.card_gone {
        // The card went away part way (ejected, or the lid closed on a reader that
        // unmounts): the rest comes in when it is back.
        live.end(lib, RunEnd::Paused(PauseNote::Card))?;
        return Ok(ImportOutcome::Imported(report));
    }
    live.end(lib, RunEnd::Done)?;
    if let Some(shoot) = report.shoot_id {
        queue_after_import(lib, &req, shoot, report.camera_previews, &since)?;
    }
    Ok(ImportOutcome::Imported(report))
}

/// Where a resumed Import carries on: its Shoot (if it still exists) and copy folder.
fn resume_point(lib: &Library, run: RunId) -> Result<Option<ImportResume>> {
    let r = lib.run(run)?;
    let shoot = r.args.get("shoot_id").and_then(Value::as_i64);
    Ok(shoot
        .filter(|s| lib.shoots().is_ok_and(|all| all.iter().any(|x| x.id == *s)))
        .map(|shoot_id| ImportResume {
            shoot_id,
            copy_dir: r
                .args
                .get("copy_dir")
                .and_then(Value::as_str)
                .map(|d| lib.resolve(d)),
        }))
}

/// The work after the files are in, queued here rather than by the caller, so the app can
/// leave the dialog (and reload into the new Shoot) while it runs.
fn queue_after_import(
    lib: &mut Library,
    req: &ImportRequest,
    shoot: ShootId,
    camera_previews: usize,
    since: &str,
) -> Result<()> {
    // RAWs come in showing the camera's preview; Argus's own render follows on the
    // background Queue at the Compute level.
    if camera_previews > 0 {
        jobs::enqueue(
            lib,
            "render_previews",
            &json!({ "shoot_id": shoot }),
            None,
            None,
        )?;
    }
    // The specialist models' Facts, after the previews they're read from.
    crate::analyzers::enqueue(lib, Some(shoot), None)?;
    // Auto first, so the cull and Suggestions see the toned Photos. A failed Auto leaves
    // the Import as it is.
    if req.auto {
        let auto = lib
            .begin_batch(Author::Person, "Auto on import")
            .and_then(|b| {
                let a = AutoEdit {
                    expected: None,
                    photo_ids: None,
                    shoot_id: Some(shoot),
                    compute: None,
                    fixes: None,
                };
                auto_edit(lib, a, Some(b))
            });
        if let Err(e) = auto {
            eprintln!("argus import: Auto failed: {e}");
        }
    }
    // The new Shoot goes to every Backup place set to back up after Import.
    let after: Vec<String> = lib
        .backup_places()?
        .into_iter()
        .filter(|p| p.when == crate::library::BackupWhen::AfterImport && p.available())
        .map(|p| p.id)
        .collect();
    let name = lib
        .shoots()?
        .into_iter()
        .find(|s| s.id == shoot)
        .map(|s| s.name);
    for id in after {
        queue_backups(
            lib,
            &RunBackup {
                id: Some(id),
                shoot_id: Some(shoot),
                why: Some(match &name {
                    Some(n) => format!("Import · {n}"),
                    None => "Import".into(),
                }),
                ..Default::default()
            },
        )?;
    }
    // RAWs Import copied into the Library are kept compressed on disk, byte for byte the
    // same (ADR 0021). Only macOS can; a Shoot read where it is has nothing to compress.
    if cfg!(target_os = "macos") && lib.has_compressible(Some(shoot))? {
        jobs::enqueue(
            lib,
            "compress_originals",
            &json!({ "shoot_id": shoot }),
            None,
            None,
        )?;
    }
    let suggest = req.suggest.unwrap_or(req.cull);
    // Register the preference before the first flag can arrive, including
    // when the queue is paused. Never opt in a Shoot with Suggestions off.
    lib.set_setting(
        &format!("suggest_on_pick:{shoot}"),
        &json!({"enabled":suggest,"provider":req.provider}),
    )?;
    let kinds = [
        // The rules' cull runs at once; a model's waits like other model work.
        (
            match cull::check(None) {
                cull::Check::Rules => "check_shoot",
                cull::Check::Model => "cull_shoot",
            },
            req.cull,
        ),
        ("tag_photos", req.tag.unwrap_or(req.cull)),
    ];
    let mut args = json!({ "shoot_id": shoot });
    if let Some(p) = &req.provider {
        args["provider"] = json!(p);
    }
    for (kind, _) in kinds.iter().filter(|(_, on)| *on) {
        let priority = (*kind == "tag_photos").then_some(jobs::PRIORITY_KEYWORDS);
        jobs::enqueue(lib, kind, &args, priority, None)?;
    }
    if req.prepare.unwrap_or(suggest) {
        crate::prepare::start_pass(lib, shoot, since, true)?;
    }
    Ok(())
}
