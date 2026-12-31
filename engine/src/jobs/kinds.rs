//! What each job kind is: how it is queued ([`enqueue`]: label, dedupe key, priority)
//! and what running it does.

use super::*;

/// Queue a job of a known kind. `dedupe_key` defaults to one per kind and target, so
/// asking twice doesn't do the work twice. Returns (job id, newly queued).
pub fn enqueue(
    lib: &mut Library,
    kind: &str,
    args: &Value,
    priority: Option<i64>,
    dedupe_key: Option<&str>,
) -> Result<(JobId, bool)> {
    let Some(known) = Kind::parse(kind) else {
        return Err(Error(format!(
            "unknown job kind {kind:?}; use one of {}",
            KINDS.join(", ")
        )));
    };
    let args = if args.is_null() {
        json!({})
    } else {
        args.clone()
    };
    let id = |k: &str| args.get(k).and_then(Value::as_i64);
    let name = |p: Option<i64>| -> String {
        p.and_then(|p| lib.photo(p).ok().flatten())
            .map(|p| p.file_name)
            .unwrap_or_else(|| "a Photo".into())
    };
    // "AI cull · 2026-10-10_Boat-Tour": which Shoot, so the queue reads at a glance.
    let shoot = |what: &str| -> String {
        let named = id("shoot_id").and_then(|s| {
            lib.shoots()
                .ok()?
                .into_iter()
                .find(|x| x.id == s)
                .map(|x| x.name)
        });
        match named {
            Some(n) => format!("{what} · {n}"),
            None => what.to_string(),
        }
    };
    let (label, key, default_priority) = match kind {
        "suggest" => {
            let p = id("photo_id").ok_or_else(|| Error("suggest needs photo_id".into()))?;
            let matched = id("reference_id").is_some();
            (
                format!(
                    "{} for {}",
                    if matched { "Matching" } else { "Suggestions" },
                    name(Some(p))
                ),
                format!("suggest:{p}:{}", if matched { "match" } else { "fresh" }),
                if matched {
                    PRIORITY_MATCH
                } else {
                    PRIORITY_OTHER
                },
            )
        }
        "suggest_shoot" => (
            shoot("Suggestions"),
            format!("suggest_shoot:{}", id("shoot_id").unwrap_or(0)),
            PRIORITY_SHOOT,
        ),
        "match_hero" => {
            let p = id("photo_id").ok_or_else(|| Error("match_hero needs photo_id".into()))?;
            (
                format!("Apply {}'s look to the rest", name(Some(p))),
                format!("match_hero:{p}"),
                PRIORITY_SHOOT,
            )
        }
        "analyze" => (
            shoot("Analysing photos"),
            format!("analyze:{}", id("shoot_id").unwrap_or(0)),
            PRIORITY_ANALYZE,
        ),
        "learn_edits" => (
            "Learning from your edits".to_string(),
            "learn_edits".to_string(),
            PRIORITY_OTHER,
        ),
        "rank_presets" => (
            shoot("Ranking Presets"),
            format!("rank_presets:{}", id("shoot_id").unwrap_or(0)),
            PRIORITY_OTHER,
        ),
        "tag_photos" => (
            shoot("Keywords and captions"),
            format!(
                "tag_photos:{}:{}",
                id("shoot_id").unwrap_or(0),
                args.get("photo_ids")
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            ),
            PRIORITY_OTHER,
        ),
        "denoise" => {
            let p = id("photo_id").ok_or_else(|| Error("denoise needs photo_id".into()))?;
            (
                format!("Denoise {}", name(Some(p))),
                format!("denoise:{p}"),
                PRIORITY_OTHER,
            )
        }
        "denoise_full" => {
            let p = id("photo_id").ok_or_else(|| Error("denoise_full needs photo_id".into()))?;
            (
                format!("Denoise at full size {}", name(Some(p))),
                format!("denoise_full:{p}"),
                crate::denoise::PRIORITY_FULL_IDLE,
            )
        }
        "pre_edit_shoot" => (
            shoot("Shoot match"),
            format!(
                "pre_edit_shoot:{}{}",
                id("shoot_id").unwrap_or(0),
                if args.get("every").and_then(|v| v.as_bool()) == Some(true) {
                    ":every"
                } else {
                    ""
                }
            ),
            PRIORITY_MATCH,
        ),
        "download_model" => (
            if args.get("model").and_then(Value::as_str) == Some("deep") {
                "Downloading Deep mode selection".to_string()
            } else {
                "Downloading search by meaning".to_string()
            },
            match args.get("model").and_then(Value::as_str) {
                Some("deep") => "download_model:deep".to_string(),
                _ => "download_model".to_string(),
            },
            PRIORITY_MATCH,
        ),
        "send_photos" => {
            let to = args.get("to").and_then(Value::as_str).unwrap_or("");
            let app = match to {
                "apple_photos" => "Apple Photos",
                "google_photos" => "Google Photos",
                _ => {
                    return Err(Error(
                        "send_photos needs to: apple_photos or google_photos".into(),
                    ))
                }
            };
            let paths = args.get("paths").and_then(Value::as_array);
            let n = paths.map_or(0, |p| p.len());
            if n == 0 {
                return Err(Error("send_photos needs paths".into()));
            }
            let first = paths
                .and_then(|p| p.first())
                .and_then(Value::as_str)
                .unwrap_or("");
            (
                shoot(&format!("Sending {n} to {app}")),
                format!("send_photos:{to}:{n}:{first}"),
                PRIORITY_FOCUS,
            )
        }
        "resume_run" => {
            let run = id("run_id").ok_or_else(|| Error("resume_run needs run_id".into()))?;
            let label = lib
                .run(run)
                .map(|r| r.label)
                .unwrap_or_else(|_| "an Export".into());
            (
                format!("{label} · resumed"),
                format!("resume_run:{run}"),
                // The person started it: ahead of the AI work, and on battery too.
                PRIORITY_FOCUS,
            )
        }
        "backup" => {
            let place = args
                .get("place")
                .and_then(Value::as_str)
                .ok_or_else(|| Error("backup needs place".into()))?
                .to_string();
            let name = lib
                .backup_place(&place)
                .map(|p| p.name)
                .unwrap_or_else(|_| place.clone());
            let verify = args.get("verify").and_then(Value::as_bool) == Some(true);
            (
                shoot(&if verify {
                    format!("Checking the backup on {name}")
                } else {
                    format!("Backing up to {name}")
                }),
                format!(
                    "backup:{place}:{}:{verify}",
                    id("shoot_id").map_or("all".into(), |s| s.to_string())
                ),
                PRIORITY_OTHER,
            )
        }
        "free_up_space" | "download_originals" => {
            let photos = args
                .get("photo_ids")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_i64).collect::<Vec<_>>());
            let what = if kind == "free_up_space" {
                "Freeing space"
            } else {
                "Downloading originals"
            };
            let label = match &photos {
                Some(p) if p.len() == 1 => format!("{what} · {}", name(p.first().copied())),
                Some(p) => format!("{what} · {} Photos", p.len()),
                None => shoot(what),
            };
            let target = match &photos {
                Some(p) => p.iter().map(i64::to_string).collect::<Vec<_>>().join(","),
                None => id("shoot_id").map_or("all".into(), |s| s.to_string()),
            };
            (
                label,
                format!("{kind}:{target}"),
                if kind == "download_originals" {
                    PRIORITY_FOCUS
                } else {
                    PRIORITY_OTHER
                },
            )
        }
        "render_previews" => (
            shoot("Previews"),
            format!("render_previews:{}", id("shoot_id").unwrap_or(0)),
            PRIORITY_PREVIEWS,
        ),
        "compress_originals" => (
            shoot("Compressing RAWs"),
            format!(
                "compress_originals:{}",
                id("shoot_id").map_or("all".into(), |s| s.to_string())
            ),
            PRIORITY_OTHER,
        ),
        "convert_edits" => (
            "Moving your edits to the new color engine".to_string(),
            "convert_edits".to_string(),
            PRIORITY_SHOOT,
        ),
        _ => (
            shoot("AI cull"),
            format!(
                "{}:{}",
                if kind == "check_shoot" {
                    kind
                } else {
                    "cull_shoot"
                },
                id("shoot_id").unwrap_or(0)
            ),
            PRIORITY_SHOOT,
        ),
    };
    let kind = known.as_str();
    // An explicit request supersedes a pending automatic take, even when
    // the count or provider differs. The running job still deduplicates.
    if kind == "suggest" && args["on_pick"] != true && dedupe_key.is_none() {
        if let Some(j) = lib.active_job(&key)? {
            if j.status == JobStatus::Queued && j.args["on_pick"] == true {
                lib.cancel_job(j.id)?;
            }
        }
    }
    lib.enqueue_job(
        kind,
        &args,
        priority.unwrap_or(default_priority),
        &label,
        Some(dedupe_key.unwrap_or(&key)),
    )
}

pub(super) fn execute(tools: &Tools, job: &Job, compute: Compute) -> Result<Value> {
    match job.kind.as_str() {
        "suggest" => {
            let mut a: SuggestArgs = if job.args["on_pick"] == true {
                let mut payload = job.args.clone();
                payload.as_object_mut().unwrap().remove("on_pick");
                let a: SuggestArgs =
                    serde_json::from_value(payload).map_err(|e| Error(e.to_string()))?;
                let lib = Library::open(tools.library())?;
                if lib.find_photo(a.photo_id)?.verdict != Verdict::Pick
                    || has_fresh(&lib, a.photo_id)?
                {
                    return Ok(json!({"photo_id":a.photo_id,"suggestion_ids":[]}));
                }
                a
            } else {
                args(job)?
            };
            if a.count.is_none() && a.reference_id.is_none() {
                a.count = Some(config(&Library::open(tools.library())?)?.takes as usize);
            }
            a.provider = Some(suggest::provider(a.provider.as_deref()));
            let mut chat = tools.chat(a.provider.as_deref(), Some(compute), suggest::schema())?;
            chat.cap_output(suggest::MAX_REPLY_TOKENS);
            let ids = suggest::suggest_photo(
                tools,
                chat.as_ref(),
                &a,
                Some(job.id),
                suggest::rounds(compute),
            )?;
            Ok(json!({ "photo_id": a.photo_id, "suggestion_ids": ids }))
        }
        "suggest_shoot" => suggest_shoot(tools, job),
        "resume_run" => super::resume::resume_run(tools, job),
        "match_hero" => match_hero(tools, job),
        "pre_edit_shoot" => {
            #[derive(Deserialize)]
            struct A {
                shoot_id: ShootId,
                #[serde(default)]
                every: bool,
            }
            let a: A = args(job)?;
            let mut lib = Library::open(tools.library())?;
            let progress = Library::open(tools.library())?;
            let id = job.id;
            let every = a.every || crate::pre_edit::locked(&lib, a.shoot_id)?;
            let report =
                crate::pre_edit::run(&mut lib, a.shoot_id, every, Some(id), &|done, total| {
                    let _ = progress.job_progress(id, done as i64, total as i64);
                })?;
            serde_json::to_value(report).map_err(|e| Error(format!("pre-edit: {e}")))
        }
        "cull_shoot" | "check_shoot" => {
            #[derive(Deserialize)]
            struct A {
                shoot_id: Option<ShootId>,
                provider: Option<String>,
                compute: Option<Compute>,
                check: Option<crate::cull::Check>,
            }
            let a: A = args(job)?;
            let mut lib = Library::open(tools.library())?;
            let shoot = match a.shoot_id {
                Some(s) => s,
                None => newest_shoot(&lib)?,
            };
            let check = match job.kind.as_str() {
                "check_shoot" => Some(crate::cull::Check::Rules),
                _ => a.check,
            };
            let provider = crate::cull::cull_provider(check, a.provider.as_deref(), |name| {
                tools.provider(name, Some(a.compute.unwrap_or(compute)))
            })?;
            let progress = std::sync::Mutex::new(Library::open(tools.library())?);
            let id = job.id;
            // In the Shoot's Photos, read and answered, so the bar and its ETA move
            // inside a long request.
            let report = crate::cull::cull_shoot_with(
                &mut lib,
                shoot,
                provider.as_ref(),
                crate::cull::max_per_request(),
                &|p| {
                    crate::progress::label_here(&p.stage());
                    crate::progress::waiting_here(p.waiting.as_deref());
                    if let Ok(l) = progress.lock() {
                        let (done, total) = p.bar();
                        let _ = l.job_progress(id, done as i64, total as i64);
                    }
                },
            )?;
            serde_json::to_value(report).map_err(|e| Error(format!("cull: {e}")))
        }
        "send_photos" => send_photos(tools, job),
        "backup" => {
            #[derive(Deserialize)]
            struct A {
                place: String,
                #[serde(rename = "import_run")]
                _import_run: Option<i64>,
                shoot_id: Option<ShootId>,
                #[serde(default)]
                verify: bool,
                why: Option<String>,
            }
            let a: A = args(job)?;
            let lib = Library::open(tools.library())?;
            let progress = Library::open(tools.library())?;
            let id = job.id;
            const MB: u64 = 1 << 20;
            let why = a.why.clone().unwrap_or_else(|| {
                if a.verify {
                    "Monthly check".into()
                } else if a.shoot_id.is_some() {
                    "After Import".into()
                } else {
                    "Backup".into()
                }
            });
            let report = lib.run_backup(
                &a.place,
                a.shoot_id,
                a.verify,
                &why,
                Some(BACKUP_SLICE),
                &|done, total| {
                    let _ = progress.job_progress(
                        id,
                        done.div_ceil(MB) as i64,
                        total.div_ceil(MB) as i64,
                    );
                },
            )?;
            if !report.done {
                // The rest goes back on the Queue, behind whatever is waiting.
                let mut lib = lib;
                let mut next = job.args.clone();
                next["why"] = json!(why);
                enqueue(
                    &mut lib,
                    "backup",
                    &next,
                    Some(job.priority),
                    Some(&format!("backup-rest:{}", job.id)),
                )?;
            }
            serde_json::to_value(report).map_err(|e| Error(format!("backup: {e}")))
        }
        "free_up_space" | "download_originals" => {
            #[derive(Deserialize)]
            struct A {
                photo_ids: Option<Vec<PhotoId>>,
                shoot_id: Option<ShootId>,
            }
            let a: A = args(job)?;
            let lib = Library::open(tools.library())?;
            let progress = Library::open(tools.library())?;
            let ids = match a.photo_ids {
                Some(p) => p,
                None => lib.photo_ids_in(a.shoot_id)?,
            };
            let id = job.id;
            const MB: u64 = 1 << 20;
            if let Some(focus) = job.args["near"].as_i64() {
                if ids.len() != 1 || !lib.room_for_pick(focus, ids[0])? {
                    return Ok(json!({"moved":0,"done":true}));
                }
            }
            let free = job.kind == "free_up_space";
            let report = if free {
                lib.free_originals(
                    &ids,
                    Some(BACKUP_SLICE),
                    &|done, total| {
                        let _ = progress.job_progress(id, done as i64, total as i64);
                    },
                    job.args["auto"] == true,
                )?
            } else {
                lib.download_originals(&ids, Some(BACKUP_SLICE), &|done, total| {
                    let _ = progress.job_progress(
                        id,
                        done.div_ceil(MB) as i64,
                        total.div_ceil(MB) as i64,
                    );
                })?
            };
            if report.moved == 0 && !report.failed.is_empty() {
                return Err(Error(format!(
                    "{} failed for {} Photo{}; each original is where it was. First: {}",
                    if free { "Freeing space" } else { "Downloading" },
                    report.failed.len(),
                    if report.failed.len() == 1 { "" } else { "s" },
                    report.failed[0]
                )));
            }
            if !report.done {
                let mut lib = lib;
                enqueue(
                    &mut lib,
                    &job.kind,
                    &job.args,
                    Some(job.priority),
                    Some(&format!("{}-rest:{}", job.kind, job.id)),
                )?;
            }
            serde_json::to_value(report).map_err(|e| Error(format!("{}: {e}", job.kind)))
        }
        "compress_originals" => {
            #[derive(Deserialize)]
            struct A {
                shoot_id: Option<ShootId>,
            }
            let a: A = args(job)?;
            let lib = Library::open(tools.library())?;
            let progress = Library::open(tools.library())?;
            let id = job.id;
            const MB: u64 = 1 << 20;
            let report =
                lib.compress_originals(a.shoot_id, compute, Some(BACKUP_SLICE), &|done, total| {
                    let _ = progress.job_progress(
                        id,
                        done.div_ceil(MB) as i64,
                        total.div_ceil(MB) as i64,
                    );
                })?;
            // Every file failing is the job failing, so it shows in Work mode.
            if report.compressed == 0 && !report.failed.is_empty() {
                return Err(Error(format!(
                    "Compressing RAWs failed for {} file{}; each is unchanged. First: {}",
                    report.failed.len(),
                    if report.failed.len() == 1 { "" } else { "s" },
                    report.failed[0]
                )));
            }
            if !report.done {
                let mut lib = lib;
                enqueue(
                    &mut lib,
                    "compress_originals",
                    &job.args,
                    Some(job.priority),
                    Some(&format!("compress-rest:{}", job.id)),
                )?;
            }
            serde_json::to_value(report).map_err(|e| Error(format!("compress: {e}")))
        }
        "convert_edits" => {
            #[derive(Deserialize)]
            struct A {
                /// Photos the passes before this one moved.
                #[serde(default)]
                done: usize,
            }
            let a: A = args(job)?;
            let mut lib = Library::open(tools.library())?;
            let progress = std::sync::Mutex::new(Library::open(tools.library())?);
            let id = job.id;
            let pool = compute.cpu_plan(crate::compute::cores()).pool()?;
            let report = pool.install(|| {
                crate::convert::run(&mut lib, CONVERT_SLICE, &|done, total| {
                    if let Ok(l) = progress.lock() {
                        let _ = l.job_progress(id, (a.done + done) as i64, (a.done + total) as i64);
                    }
                })
            })?;
            if report.converted == 0 && !report.failed.is_empty() {
                return Err(Error(format!(
                    "{} left on the old color engine; each is unchanged. First: {}",
                    report.failed.len(),
                    report.failed[0]
                )));
            }
            if !report.done {
                enqueue(
                    &mut lib,
                    "convert_edits",
                    &json!({ "done": a.done + report.converted }),
                    Some(job.priority),
                    Some(&format!("convert-rest:{}", job.id)),
                )?;
            }
            serde_json::to_value(report).map_err(|e| Error(format!("convert: {e}")))
        }
        "render_previews" => {
            #[derive(Deserialize)]
            struct A {
                shoot_id: Option<ShootId>,
            }
            let a: A = args(job)?;
            let lib = Library::open(tools.library())?;
            let progress = std::sync::Mutex::new(Library::open(tools.library())?);
            let id = job.id;
            let report = lib.render_previews(a.shoot_id, compute, &|done, total| {
                if let Ok(l) = progress.lock() {
                    let _ = l.job_progress(id, done as i64, total as i64);
                }
            })?;
            serde_json::to_value(report).map_err(|e| Error(format!("previews: {e}")))
        }
        "analyze" => {
            #[derive(Deserialize)]
            struct A {
                shoot_id: Option<ShootId>,
                photo_ids: Option<Vec<PhotoId>>,
            }
            let a: A = args(job)?;
            let lib = Library::open(tools.library())?;
            let photos: Vec<_> = lib
                .list_photos(&crate::library::PhotoFilter {
                    shoot: a.shoot_id,
                    verdict: None,
                })?
                .into_iter()
                .filter(|p| a.photo_ids.as_ref().is_none_or(|ids| ids.contains(&p.id)))
                .collect();
            let progress = Library::open(tools.library())?;
            let id = job.id;
            let ids = crate::analyzers::background_ids(compute);
            crate::analyzers::facts_with(&lib, &photos, &ids, Some(compute), &|done, total| {
                let _ = progress.job_progress(id, done as i64, total as i64);
            })?;
            // Stack the bursts now, so the grid shows them before any cull. A Shoot that
            // already has Stacks (a cull's, or the person's) keeps them.
            let mut lib = lib;
            let mut stacked = 0;
            let shoots: std::collections::BTreeSet<_> = photos.iter().map(|p| p.shoot_id).collect();
            for shoot in shoots {
                let all = lib.list_photos(&crate::library::PhotoFilter {
                    shoot: Some(shoot),
                    verdict: None,
                })?;
                if all.iter().all(|p| p.stack.is_none()) {
                    stacked += crate::bursts::stack_shoot(&mut lib, shoot, false)?.len();
                }
            }
            Ok(json!({ "photos": photos.len(), "analyzers": ids, "stacks": stacked }))
        }
        "learn_edits" => {
            let lib = Library::open(tools.library())?;
            let l = crate::edit_head::learn_library(&lib)?;
            serde_json::to_value(l).map_err(|e| Error(format!("learn_edits: {e}")))
        }
        "rank_presets" => {
            #[derive(Deserialize)]
            struct A {
                shoot_id: ShootId,
                provider: Option<String>,
            }
            let a: A = args(job)?;
            let lib = Library::open(tools.library())?;
            let progress = Library::open(tools.library())?;
            let id = job.id;
            let r = crate::preset_rank::rank(
                &lib,
                a.shoot_id,
                a.provider.as_deref(),
                compute,
                &|done, total| {
                    let _ = progress.job_progress(id, done as i64, total as i64);
                },
            )?;
            Ok(
                json!({ "top": r.ranked.iter().take(6).map(|x| &x.id).collect::<Vec<_>>(), "photos": r.photos }),
            )
        }
        "download_model" => {
            let progress = Library::open(tools.library())?;
            let id = job.id;
            const MB: u64 = 1 << 20;
            let report = |done: u64, total: u64| {
                let _ =
                    progress.job_progress(id, done.div_ceil(MB) as i64, total.div_ceil(MB) as i64);
            };
            if job.args.get("model").and_then(Value::as_str) == Some("deep") {
                crate::masks::sam::download(&report)?;
                // Report what is on disk, and fail loudly if the download left any out.
                let s = crate::masks::sam::status();
                if !s.installed {
                    return Err(Error(format!(
                        "Deep mode's download finished with {} of {} MB on disk.",
                        s.have_bytes / 1_000_000,
                        s.bytes / 1_000_000
                    )));
                }
                return Ok(json!({ "installed": true }));
            }
            crate::meaning::download(&report)?;
            // Every Photo needs its vector before search can find it by meaning.
            let mut lib = Library::open(tools.library())?;
            crate::analyzers::enqueue(&mut lib, None, None)?;
            Ok(json!({ "installed": crate::meaning::available(), "folder": crate::meaning::dir() }))
        }
        "tag_photos" => {
            #[derive(Deserialize)]
            struct A {
                shoot_id: Option<ShootId>,
                photo_ids: Option<Vec<PhotoId>>,
                provider: Option<String>,
                #[serde(default)]
                redo: bool,
            }
            let a: A = args(job)?;
            let photos = crate::tagging::photos(
                &Library::open(tools.library())?,
                a.shoot_id,
                a.photo_ids.as_deref(),
                a.redo,
            )?;
            let mut chat = tools.chat(
                a.provider.as_deref(),
                Some(compute),
                crate::tagging::schema(),
            )?;
            chat.cap_output(crate::tagging::MAX_REPLY_TOKENS);
            let progress = Library::open(tools.library())?;
            let id = job.id;
            let n =
                crate::tagging::tag(tools.library(), chat.as_ref(), &photos, &|done, total| {
                    let _ = progress.job_progress(id, done as i64, total as i64);
                })?;
            Ok(json!({ "tagged": n, "photos": photos.len() }))
        }
        "denoise" | "denoise_full" => {
            use crate::denoise::Size;
            #[derive(Deserialize)]
            struct A {
                photo_id: PhotoId,
                /// Which base a `denoise` job makes ([`Size::name`]); the full one without it.
                #[serde(default)]
                size: Option<String>,
                /// The half-size base: how jobs queued before 2026-12-15 asked for it.
                #[serde(default)]
                half: bool,
                #[serde(default)]
                precompute: bool,
                /// Prepare's: for a likely keeper, Pick or not yet.
                #[serde(default)]
                keeper: bool,
            }
            let a: A = args(job)?;
            let lib = Library::open(tools.library())?;
            let photo = lib
                .photo(a.photo_id)?
                .ok_or_else(|| Error(format!("no Photo {}", a.photo_id)))?;
            let recipe = lib
                .read_recipe(a.photo_id)?
                .map(|v| Recipe::from_value(&v.recipe))
                .transpose()?
                .unwrap_or_default();
            let size = match a.size.as_deref() {
                _ if job.kind != "denoise" => Size::Full,
                Some(name) => Size::parse(name)
                    .ok_or_else(|| Error(format!("denoise: unknown size {name:?}")))?,
                None if a.half => Size::Half,
                None => Size::Full,
            };
            // A bigger base serves wherever a smaller one would.
            let made_already = match size {
                Size::View => crate::denoise::ready(&photo),
                Size::Half => crate::denoise::half_file(&photo)
                    .filter(|f| f.is_file())
                    .or_else(|| crate::denoise::full_ready(&photo)),
                Size::Full => crate::denoise::full_ready(&photo),
            };
            if made_already.is_some() {
                return Ok(json!({ "photo_id": a.photo_id, "skipped": "already made" }));
            }
            // A Pick's precompute: only for a frame noisy enough to want Denoise, still a Pick.
            // Otherwise: undone or turned off since it was queued, nothing to do.
            // Prefetch never recalls a RAW. An explicit open can promote a
            // pending Prepare job even after its Photo stopped being a Pick.
            let ahead = a.precompute && job.priority < crate::denoise::PRIORITY_FULL_OPEN;
            let requested = !ahead && crate::denoise::amount(&recipe) > 0.0;
            if !requested && photo.original() == crate::library::Original::InDrive {
                return Ok(json!({"photo_id":a.photo_id,"skipped":"original in Drive"}));
            }
            if a.precompute
                && !requested
                && !crate::denoise::wants_precompute(&lib, &photo, &recipe, a.keeper)?
            {
                return Ok(
                    json!({ "photo_id": a.photo_id, "skipped": "clean frame or no longer a Pick" }),
                );
            }
            // A likely keeper that isn't a Pick gets only its view-size base made ahead: that
            // covers the Edit view at Fit, and the full one (~78 s, ~300 MB) is made when
            // the person opens it at 1:1 or exports it (2026-11-29). Picks keep both.
            if ahead
                && a.keeper
                && size == Size::Full
                && photo.verdict != crate::library::Verdict::Pick
            {
                return Ok(
                    json!({ "photo_id": a.photo_id, "skipped": "full size waits for 1:1 or export" }),
                );
            }
            if ahead && !crate::denoise::make_room(tools.library(), size, job.priority)? {
                return Ok(json!({ "photo_id": a.photo_id, "skipped": "denoise cache full" }));
            }
            if !a.precompute && !requested {
                return Ok(json!({ "photo_id": a.photo_id, "skipped": "Denoise is off" }));
            }
            let focused = crate::denoise::focused(&lib)?
                .and_then(|f| lib.photo(f).ok().flatten())
                .and_then(|p| crate::denoise::ready(&p));
            let started = std::time::Instant::now();
            let id = job.id;
            let progress = std::sync::Mutex::new(lib);
            let task = crate::progress::here();
            // Made ahead with nobody waiting: on Core ML or not at all. Minutes of every core
            // on the CPU are for a base someone asked for.
            let or = if ahead {
                crate::denoise::IfCoreMlFails::GiveUp
            } else {
                crate::denoise::IfCoreMlFails::UseCpu
            };
            let computed = compute.cpu_pool()?.install(|| {
                crate::denoise::compute_or(&photo, size, or, &|done, total| {
                    if let Ok(l) = progress.lock() {
                        let _ = l.job_progress(id, done as i64, total as i64);
                    }
                    // Between rows of tiles, step aside while the language model is asked
                    // for something: the two share the GPU, and a Suggestion for the open
                    // Photo shouldn't crawl behind a Denoise in the other lane.
                    if done < total {
                        yield_to_the_model(&task);
                    }
                })
            })?;
            let made = match computed {
                Ok((_, made)) => made,
                // It is made when the Photo is opened, or by the next Prepare.
                Err(gave_up) => {
                    return Ok(json!({
                        "photo_id": a.photo_id,
                        "skipped": "Core ML is busy",
                        "error": gave_up.0,
                    }));
                }
            };
            // Stay under the cache cap: the new base and the open Photo's stay.
            let keep: Vec<_> = crate::denoise::file_of(&photo, size)
                .into_iter()
                .chain(focused)
                .collect();
            let dropped = crate::denoise::evict(tools.library(), crate::denoise::CACHE_CAP, &keep)?;
            if size != Size::Full {
                // Made ahead, the full-size base follows as the last thing an idle Mac does
                // (only a Pick's is made). Asked for by the person, the view-size base covers
                // the Edit view; bigger ones wait for a zoom or an export
                // (crate::denoise::queue_full_for_view).
                if ahead && photo.verdict == crate::library::Verdict::Pick {
                    let mut lib = Library::open(tools.library())?;
                    crate::denoise::queue_full(
                        &mut lib,
                        a.photo_id,
                        crate::denoise::PRIORITY_FULL_IDLE,
                        true,
                        a.keeper,
                    )?;
                }
            } else if let Some(half) = crate::denoise::half_file(&photo) {
                // The full base covers every zoom: the half one has done its job. The view
                // one stays, 9 MB that the Edit view at Fit keeps rendering from. (An export
                // that makes a full base for itself drops it after, so it leaves the half.)
                let _ = std::fs::remove_file(half);
            }
            Ok(
                json!({ "photo_id": a.photo_id, "seconds": started.elapsed().as_secs(), "evicted": dropped, "made": made }),
            )
        }
        other => Err(Error(format!("unknown job kind {other:?}"))),
    }
}

/// Wait while the local language model is in use ([`crate::model_lock::wanted`]), saying so
/// on the job's task.
fn yield_to_the_model(task: &crate::progress::Here) {
    let mut said = false;
    while let Some(who) = crate::model_lock::wanted() {
        if !said {
            task.waiting(Some(&who));
            said = true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if said {
        task.waiting(None);
    }
}

pub(super) fn args<T: serde::de::DeserializeOwned>(job: &Job) -> Result<T> {
    serde_json::from_value(job.args.clone())
        .map_err(|e| Error(format!("{} job {}: bad args ({e})", job.kind, job.id)))
}

/// Send exported files to Apple Photos or Google Photos, [`SEND_SLICE`] at a time.
fn send_photos(tools: &Tools, job: &Job) -> Result<Value> {
    let mut lib = Library::open(tools.library())?;
    let send_lib = Library::open(tools.library())?;
    let album = job.args["album"].as_str();
    deliver(&mut lib, job, |paths| match job.args["to"].as_str() {
        Some("apple_photos") => {
            crate::export::add_to_apple_photos(paths, album)?;
            Ok(Default::default())
        }
        Some("google_photos") => {
            let config = crate::google_photos::Config::from_env();
            let (result, _) =
                crate::google_photos::send(&config, &send_lib, paths, album, None, &|_, _| {})?;
            Ok(result)
        }
        _ => Err(Error("Unknown Photos destination".into())),
    })
}

/// An interrupted external call is ambiguous. A confirmed chunk is never
/// repeated, even if the process dies just before the job is marked done.
fn deliver(
    lib: &mut Library,
    job: &Job,
    mut send: impl FnMut(&[PathBuf]) -> Result<crate::google_photos::Sent>,
) -> Result<Value> {
    let mut args = job.args.clone();
    let mut paths: Vec<PathBuf> =
        serde_json::from_value(args.get("remaining").unwrap_or(&args["paths"]).clone())
            .map_err(|e| Error(e.to_string()))?;
    let total = args["paths"].as_array().map_or(0, Vec::len);
    let uncertain = || {
        Error(format!("Check the destination before retrying. In Work, mark the files that arrived for delivery {}.", job.id))
    };
    if args["uncertain"].is_array() {
        return Err(uncertain());
    }
    let until = std::time::Instant::now() + SEND_SLICE;
    while !paths.is_empty() {
        let n = paths.len().min(20);
        let chunk = &paths[..n];
        args["remaining"] = json!(paths);
        args["uncertain"] = json!(chunk);
        lib.delivery_checkpoint(job.id, &args)?;
        let receipt = send(chunk).map_err(|e| Error(format!("{e}. {}", uncertain())))?;
        args["album_id"] = json!(receipt.album_id);
        let errors = receipt.failed;
        // Google explicitly names rejected files. Duplicate names make a partial
        // receipt ambiguous, so ask before offering an automatic retry.
        let refused = |p: &PathBuf| {
            errors.iter().any(|(name, _)| {
                p == std::path::Path::new(name) || p.file_name() == Some(std::ffi::OsStr::new(name))
            })
        };
        if chunk.iter().filter(|p| refused(p)).count() != errors.len() {
            return Err(uncertain());
        }
        let mut remaining = chunk
            .iter()
            .filter(|p| refused(p))
            .cloned()
            .collect::<Vec<_>>();
        remaining.extend_from_slice(&paths[n..]);
        paths = remaining;
        args["remaining"] = json!(paths);
        args["uncertain"] = Value::Null;
        lib.delivery_checkpoint(job.id, &args)?;
        lib.job_progress(job.id, (total - paths.len()) as i64, total as i64)?;
        if let Some((name, why)) = errors.first() {
            return Err(Error(format!(
                "{name}: {why}. Retry to send the remaining files."
            )));
        }
        if !paths.is_empty() && std::time::Instant::now() >= until {
            let mut next = args.clone();
            next["paths"] = json!(paths);
            args["remaining"] = json!([]);
            args["continued"] = json!(paths.len());
            lib.atomic(|lib| {
                enqueue(
                    lib,
                    "send_photos",
                    &next,
                    Some(job.priority),
                    Some(&format!("send-rest:{}", job.id)),
                )?;
                lib.delivery_checkpoint(job.id, &args)
            })?;
            break;
        }
    }
    Ok(
        json!({"sent":total.saturating_sub(args["continued"].as_u64().unwrap_or(0) as usize),"album":args["album"],"album_id":args["album_id"],"failed":[]}),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn delivery_recovers_after_the_destination_accepted_part_of_a_chunk() {
        use super::*;
        let tmp = tempfile::tempdir().unwrap();
        let mut lib = Library::open(tmp.path()).unwrap();
        let paths = (0..23).map(|i| format!("{i}.jpg")).collect::<Vec<_>>();
        let (id, _) = enqueue(
            &mut lib,
            "send_photos",
            &json!({"to":"apple_photos","paths":paths}),
            None,
            None,
        )
        .unwrap();
        let job = lib.claim_job().unwrap().unwrap();
        let mut delivered = Vec::new();
        let result = deliver(&mut lib, &job, |files| {
            if files.len() == 20 {
                delivered.extend_from_slice(files);
                Ok(Default::default())
            } else {
                delivered.push(files[0].clone());
                Err(Error("Lost response".into()))
            }
        });
        assert!(result.is_err());
        lib.finish_job(id, Err("quit")).unwrap();
        lib.retry_failed_jobs().unwrap();
        let retry = lib.claim_job().unwrap().unwrap();
        assert!(deliver(&mut lib, &retry, |_| panic!("ambiguous chunk sent twice")).is_err());
        lib.finish_job(id, Err("uncertain")).unwrap();
        // An old client must not reconfirm a different chunk, even when
        // reporting that none of its files arrived.
        assert!(lib.reconcile_delivery(id, &["19.jpg".into()], &[]).is_err());
        lib.reconcile_delivery(id, &paths[20..], &["20.jpg".into()])
            .unwrap();
        let retry = lib.claim_job().unwrap().unwrap();
        let report = deliver(&mut lib, &retry, |files| {
            delivered.extend_from_slice(files);
            Ok(Default::default())
        })
        .unwrap();
        assert_eq!(report["sent"], 23);
        assert_eq!(
            delivered,
            paths.iter().map(PathBuf::from).collect::<Vec<_>>()
        );
        let final_job = lib.job(id).unwrap();
        assert!(deliver(&mut lib, &final_job, |_| panic!(
            "confirmed files sent twice"
        ))
        .is_ok());
    }

    /// Denoise steps aside while the language model is asked for something, says so on its
    /// task, and goes on when the model is free.
    #[test]
    fn denoise_waits_while_the_language_model_is_asked() {
        let task = crate::progress::Task::start("test-denoise-yield", "Denoise", 0);
        let entered = task.enter();
        let here = crate::progress::here();
        drop(entered);
        let waiting = || {
            crate::progress::snapshot()
                .iter()
                .any(|t| t.label == "Denoise" && t.waiting.is_some())
        };
        let turn = crate::model_lock::take(&|_| {});
        assert!(crate::model_lock::wanted().is_some());
        let stepped_aside = std::thread::spawn(move || super::yield_to_the_model(&here));
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(300);
        while !waiting() {
            assert!(std::time::Instant::now() < limit, "never said it waits");
            std::thread::yield_now();
        }
        assert!(
            !stepped_aside.is_finished(),
            "it went on with the model in use"
        );
        drop(turn);
        stepped_aside.join().unwrap();
        assert!(!waiting(), "working again");
    }
}
