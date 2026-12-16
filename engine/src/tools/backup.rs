//! Backup tools: Backup places (copies of the Library on another disk, or in the Google
//! Drive or iCloud Drive folder) and running them. See `library::places` and ADR 0017.

use super::*;
use crate::library::{find_places, Copies, Place};

pub(super) fn specs() -> Vec<ToolSpec> {
    let copies = json!({ "type": "string", "enum": ["edits", "originals", "everything"],
        "description": "edits: the database only; originals (default): originals and the database; everything: previews too" });
    let when =
        json!({ "type": "string", "enum": ["after_import", "daily", "on_connect", "manual"] });
    vec![
        ToolSpec {
            name: "backup_places",
            description: "The Library's Backup places (copies of the Library on an external disk, a network disk, or in the Google Drive or iCloud Drive folder) with their status: connected, free space, what they copy and when, Photos in the copy and waiting, last backup, last check, history. Also how many Photos have at least two copies elsewhere.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: true,
        },
        ToolSpec {
            name: "find_backup_places",
            description: "Folders on this Mac that would make good Backup places: the Google Drive, Dropbox and OneDrive app folders, iCloud Drive, and connected disks. Each with its free space and whether it's already in use.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: true,
        },
        ToolSpec {
            name: "estimate_backup",
            description: "How big a first backup of the Library to a folder, or to a signed-in Google account's Drive, would be, whether it fits, and roughly how long writing or uploading it takes. Reads sizes only (and Drive's quota).",
            input_schema: json!({ "type": "object", "properties": {
                "folder": { "type": "string", "description": "Absolute path" },
                "google_drive_account": { "type": "string", "description": "A signed-in Google account's email, in place of folder" },
                "copies": copies.clone(),
                "include_elsewhere": { "type": "boolean" } } }),
            read_only: true,
        },
        ToolSpec {
            name: "add_backup_place",
            description: "Add a Backup place: Argus keeps a copy of the Library in <folder>/Argus-Backup/, or with google_drive_account in that account's Google Drive, uploaded and checked by Argus (sign in first in Settings › Backup). Pass run: true to start the first backup on the Queue.",
            input_schema: json!({ "type": "object", "properties": {
                "folder": { "type": "string", "description": "Absolute path to an existing folder; leave out for Google Drive" },
                "google_drive_account": { "type": "string", "description": "A signed-in Google account's email (google_drive_status lists them)" },
                "name": { "type": "string" },
                "copies": copies.clone(),
                "include_elsewhere": { "type": "boolean", "description": "Also copy originals the Library reads where they are" },
                "when": when.clone(),
                "keep_snapshots": { "type": "integer", "minimum": 0 },
                "verify_monthly": { "type": "boolean" },
                "run": { "type": "boolean" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "update_backup_place",
            description: "Change a Backup place's name, what it copies, when it runs, how many database copies it keeps, or its monthly check.",
            input_schema: json!({ "type": "object", "required": ["id"], "properties": {
                "id": { "type": "string" },
                "name": { "type": "string" },
                "copies": copies,
                "include_elsewhere": { "type": "boolean" },
                "when": when,
                "keep_snapshots": { "type": "integer", "minimum": 0 },
                "verify_monthly": { "type": "boolean" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "remove_backup_place",
            description: "Stop backing up to a place. Its copy stays where it is; Argus never deletes a backup.",
            input_schema: json!({ "type": "object", "required": ["id"], "properties": { "id": { "type": "string" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "free_up_space",
            description: "Free disk on this Mac: remove originals whose copy in a Google Drive Backup place checks out against Drive right now (same size and MD5, not in the bin). Their Photos keep previews, Verdicts and Recipes; the original downloads back when Edit, Export or Denoise needs it. Only originals copied into the Library; nothing in Drive is touched. photo_ids or shoot_id (default every Photo). On the Queue; returns the job.",
            input_schema: json!({ "type": "object", "properties": {
                "photo_ids": { "type": "array", "items": { "type": "integer" } },
                "shoot_id": { "type": "integer" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "download_originals",
            description: "Bring cloud originals (kept only in Google Drive) back to this Mac, each checked against the Photo's own hash before it takes its place. photo_ids or shoot_id (default every cloud original). On the Queue ahead of other work, progress in MB; returns the job.",
            input_schema: json!({ "type": "object", "properties": {
                "photo_ids": { "type": "array", "items": { "type": "integer" } },
                "shoot_id": { "type": "integer" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "set_keep_originals",
            description: "Choose which originals stay on this Mac once a Google Drive place holds them: keep \"all\" (default), \"limit\" with limit_bytes (the most recently used originals up to that size stay; the rest live only in Drive, freed in the background), \"working\" (include previews and caches in the limit), or \"previews\" (every original Drive holds leaves). Queues the first free at once.",
            input_schema: json!({ "type": "object", "required": ["keep"], "properties": {
                "keep": { "type": "string", "enum": ["all", "limit", "working", "previews"] },
                "limit_bytes": { "type": "integer", "minimum": 0 } } }),
            read_only: false,
        },
        ToolSpec {
            name: "touch_original",
            description: "Note that the person is using this Photo's original now (opened it in Edit), so the space limit on originals keeps it on this Mac.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": { "photo_id": { "type": "integer" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "cloud_originals",
            description: "Originals kept only in Google Drive: how many, the disk they freed, their Photo ids, how many more could be freed now (on this Mac and checked in a Drive place), the keep setting (set_keep_originals) and how many it would free next.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: true,
        },
        ToolSpec {
            name: "run_backup",
            description: "Back the Library up now, on the Queue (progress and ETA in list_jobs). id: one place (default every connected place that copies). shoot_id: only that Shoot's originals plus the database (Finish Shoot). verify: re-read every file in the copy and check it instead. Returns the queued jobs.",
            input_schema: json!({ "type": "object", "properties": {
                "id": { "type": "string" },
                "shoot_id": { "type": "integer" },
                "verify": { "type": "boolean" },
                "why": { "type": "string", "description": "Shown in the place's history, e.g. \"Finish Shoot\"" },
                "priority": { "type": "integer" } } }),
            read_only: false,
        },
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddPlace {
    #[serde(default)]
    folder: String,
    google_drive_account: Option<String>,
    name: Option<String>,
    copies: Option<Copies>,
    include_elsewhere: Option<bool>,
    when: Option<crate::library::BackupWhen>,
    keep_snapshots: Option<usize>,
    verify_monthly: Option<bool>,
    run: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdatePlace {
    id: String,
    name: Option<String>,
    copies: Option<Copies>,
    include_elsewhere: Option<bool>,
    when: Option<crate::library::BackupWhen>,
    keep_snapshots: Option<usize>,
    verify_monthly: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EstimateBackup {
    folder: Option<String>,
    google_drive_account: Option<String>,
    copies: Option<Copies>,
    include_elsewhere: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunBackup {
    pub id: Option<String>,
    pub shoot_id: Option<ShootId>,
    pub verify: Option<bool>,
    pub why: Option<String>,
    pub priority: Option<i64>,
}

/// Places with a backup job queued or running now.
fn running(lib: &Library) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for status in [
        crate::library::JobStatus::Running,
        crate::library::JobStatus::Queued,
    ] {
        for j in lib.jobs(Some(status), Some("backup"), 100)? {
            if let Some(id) = j.args.get("place").and_then(Value::as_str) {
                out.push(id.to_string());
            }
        }
    }
    Ok(out)
}

/// Queue backups: one place, or every connected one (Edits-only places skip a Shoot's run
/// only if nothing changed; the database always goes). Returns the job ids.
pub(crate) fn queue_backups(lib: &mut Library, a: &RunBackup) -> Result<Vec<Value>> {
    let places: Vec<Place> = match &a.id {
        Some(id) => vec![lib.backup_place(id)?],
        None => lib
            .backup_places()?
            .into_iter()
            .filter(Place::available)
            .collect(),
    };
    let mut out = Vec::new();
    for p in places {
        let mut args = json!({ "place": p.id });
        if let Some(s) = a.shoot_id {
            args["shoot_id"] = json!(s);
        }
        if a.verify == Some(true) {
            args["verify"] = json!(true);
        }
        if let Some(w) = &a.why {
            args["why"] = json!(w);
        }
        let (job_id, created) = jobs::enqueue(lib, "backup", &args, a.priority, None)?;
        out.push(json!({ "place": p.id, "job_id": job_id, "created": created }));
    }
    Ok(out)
}

impl Tools {
    pub(super) fn call_backup(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        _batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "backup_places" => {
                let places = lib.backup_status(&running(&lib)?)?;
                one(json!({
                    "places": places,
                    "photos": lib.photo_count()?,
                    "two_copies": lib.photos_backed_up(2)?,
                    "one_copy": lib.photos_backed_up(1)?,
                    "cloud": lib.cloud_summary()?,
                }))
            }
            "find_backup_places" => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_default();
                let volumes = std::env::var_os("ARGUS_VOLUMES")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/Volumes"));
                let used: Vec<PathBuf> =
                    lib.backup_places()?.into_iter().map(|p| p.folder).collect();
                one(find_places(&home, &volumes, &used))
            }
            "estimate_backup" => {
                let a: EstimateBackup = parse(args)?;
                let copies = a.copies.unwrap_or_default();
                let elsewhere = a.include_elsewhere.unwrap_or(false);
                one(match (a.google_drive_account, a.folder) {
                    (Some(account), _) => lib.estimate_drive_backup(&account, copies, elsewhere)?,
                    (None, Some(folder)) => {
                        lib.estimate_backup(Path::new(&folder), copies, elsewhere)?
                    }
                    (None, None) => {
                        return Err(Error(
                            "estimate_backup: give a folder or a google_drive_account".into(),
                        ))
                    }
                })
            }
            "add_backup_place" => {
                let a: AddPlace = parse(args)?;
                let place = lib.add_backup_place(Place {
                    id: String::new(),
                    name: a.name.unwrap_or_default(),
                    folder: PathBuf::from(a.folder),
                    copies: a.copies.unwrap_or_default(),
                    include_elsewhere: a.include_elsewhere.unwrap_or(false),
                    when: a.when.unwrap_or_default(),
                    keep_snapshots: a.keep_snapshots.unwrap_or(30),
                    verify_monthly: a.verify_monthly.unwrap_or(true),
                    copy_name: String::new(),
                    google_drive: a
                        .google_drive_account
                        .map(|account| crate::library::DriveAccount { account }),
                })?;
                let jobs = if a.run == Some(true) {
                    queue_backups(
                        &mut lib,
                        &RunBackup {
                            id: Some(place.id.clone()),
                            why: Some("First backup".into()),
                            ..Default::default()
                        },
                    )?
                } else {
                    Vec::new()
                };
                one(json!({ "place": place, "jobs": jobs }))
            }
            "update_backup_place" => {
                let a: UpdatePlace = parse(args)?;
                let mut p = lib.backup_place(&a.id)?;
                if let Some(v) = a.name {
                    p.name = v;
                }
                if let Some(v) = a.copies {
                    p.copies = v;
                }
                if let Some(v) = a.include_elsewhere {
                    p.include_elsewhere = v;
                }
                if let Some(v) = a.when {
                    p.when = v;
                }
                if let Some(v) = a.keep_snapshots {
                    p.keep_snapshots = v;
                }
                if let Some(v) = a.verify_monthly {
                    p.verify_monthly = v;
                }
                one(lib.update_backup_place(&p)?)
            }
            "remove_backup_place" => {
                let a: Id = parse(args)?;
                one(lib.remove_backup_place(&a.id)?)
            }
            "run_backup" => {
                let a: RunBackup = parse(args)?;
                one(queue_backups(&mut lib, &a)?)
            }
            "free_up_space" | "download_originals" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct A {
                    photo_ids: Option<Vec<i64>>,
                    shoot_id: Option<ShootId>,
                }
                let a: A = parse(args)?;
                let mut job = json!({});
                match (a.photo_ids, a.shoot_id) {
                    (Some(p), _) => job["photo_ids"] = json!(p),
                    (None, Some(s)) => job["shoot_id"] = json!(s),
                    (None, None) => {}
                }
                let (job_id, created) = jobs::enqueue(&mut lib, name, &job, None, None)?;
                one(json!({ "job_id": job_id, "queued": created }))
            }
            "cloud_originals" => {
                let ids: Vec<i64> = lib.cloud_photos()?.into_iter().collect();
                let mut summary = serde_json::to_value(lib.cloud_summary()?)
                    .map_err(|e| Error(format!("cloud_originals: {e}")))?;
                summary["photo_ids"] = json!(ids);
                summary["keep"] = to_json(lib.keep_originals()?)?;
                summary["to_free"] = json!(lib.originals_to_free()?.len());
                one(summary)
            }
            "set_keep_originals" => {
                let k: crate::library::KeepOriginals = parse(args)?;
                lib.set_keep_originals(k)?;
                // Start at once rather than at the next few-minute look.
                let queued = jobs::queue_due_cloud(&mut lib)?;
                one(json!({ "keep": k, "queued": queued }))
            }
            "touch_original" => {
                let id = args["photo_id"]
                    .as_i64()
                    .ok_or_else(|| Error("touch_original needs photo_id".into()))?;
                lib.touch_original(id)?;
                one(json!({ "photo_id": id }))
            }
            other => Err(unknown_tool(other)),
        }
    }
}
