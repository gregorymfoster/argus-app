//! Library tools: Shoots, Photos, Import, storage and settings, originals and cards, previews,
//! Verdicts and star Ratings.

use super::*;

pub(super) fn specs() -> Vec<ToolSpec> {
    let id = json!({ "type": "integer" });
    let ids = json!({ "type": "array", "items": { "type": "integer" }, "minItems": 1 });
    let verdict = json!({ "type": "string", "enum": ["pick", "reject", "unflagged"] });
    vec![
        ToolSpec {
            name: "list_shoots",
            description: "List the Shoots in the Library (one per Import) with their Photo counts.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: true,
        },
        ToolSpec {
            name: "rename_shoot",
            description: "Rename a Shoot. The name is stored by the naming rules (date first, words joined by hyphens, no spaces: \"Boat tour\" becomes 2026-10-10_Boat-tour); the Shoot keeps its date unless the name starts with a new one. Its originals folder inside the Library is renamed to match.",
            input_schema: json!({ "type": "object", "required": ["shoot_id", "name"], "properties": {
                "shoot_id": id, "name": { "type": "string", "minLength": 1 } } }),
            read_only: false,
        },
        ToolSpec {
            name: "move_photos",
            description: "Move Photos to another Shoot, or to a new one (every Photo belongs to exactly one Shoot). Give shoot_id for an existing Shoot or new_shoot_name to make one (named by the naming rules and dated by its first Photo); for \"split this Shoot here\", move the Photos from that point on into a new Shoot. Copied originals move into the target's originals folder. A moved Photo leaves its Stack; a Shoot left empty is removed.",
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "properties": {
                "photo_ids": ids, "shoot_id": id,
                "new_shoot_name": { "type": "string", "minLength": 1 } } }),
            read_only: false,
        },
        ToolSpec {
            name: "merge_shoots",
            description: "Combine Shoots into one (Lightroom's Merge). Every Photo of shoot_ids joins shoot_id with its Verdict, stars, edits and their history, Keywords, Stack and Best Photos rank; their Looks come along (renamed with -2 on a clash, the Photos following). shoot_id keeps its name unless `name` is given (stored by the naming rules, as rename_shoot). Originals stay where they are on disk. The other Shoots are gone afterwards.",
            input_schema: json!({ "type": "object", "required": ["shoot_id", "shoot_ids"], "properties": {
                "shoot_id": id, "shoot_ids": ids,
                "name": { "type": "string", "minLength": 1 } } }),
            read_only: false,
        },
        ToolSpec {
            name: "list_photos",
            description: "List Photos in capture order with their Verdict (pick, reject, unflagged), who set it and why, their star Rating (0-5, 0 = unrated) and who set it, their Stack, and `best`: their rank in the Shoot's Best Photos. Narrow by Shoot, Verdict and/or least stars; limit and offset page through a long list (about 300 characters a Photo).",
            input_schema: json!({ "type": "object", "properties": {
                "shoot_id": id, "verdict": verdict,
                "min_stars": { "type": "integer", "minimum": 0, "maximum": 5 },
                "limit": { "type": "integer", "minimum": 1 }, "offset": { "type": "integer", "minimum": 0 } } }),
            read_only: true,
        },
        ToolSpec {
            name: "open_photos",
            description: "Open individual files or the photos directly inside folders for editing in place. Returns photo_ids including existing Photos, folder when shared, and failed files. Use import_folder for memory cards.",
            input_schema: json!({ "type": "object", "required": ["paths"], "properties": {
                "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1 } } }),
            read_only: false,
        },
        ToolSpec {
            name: "import_folder",
            description: "Import a folder on this Mac (recursively; RAW and JPEG) into the Library as one new Shoot, or only the `files` you name from it. Duplicates are skipped (`already_in` says which Shoots have them) and originals are never changed; from a memory card they are copied into the Library (see `copy`). Takes about a second per RAW. Photos appear in the Shoot as they land, so `photos` and `progress` can follow a running Import.",
            input_schema: json!({ "type": "object", "required": ["folder"], "properties": {
                "folder": { "type": "string", "description": "Absolute path" },
                "shoot_name": { "type": "string", "description": "Defaults to the folder's name" },
                "shoot_id": { "type": "integer", "description": "Add the Photos to this existing Shoot instead of making a new one (it keeps its name and originals folder)" },
                "files": { "type": "array", "items": { "type": "string" },
                    "description": "Absolute paths of the files to import, all inside folder (e.g. from scan_folder); default everything" },
                "raw_only": { "type": "boolean",
                    "description": "For RAW+JPEG frames, skip the camera's JPEG. By default it is kept with its RAW as one Photo" },
                "copy": { "type": "boolean",
                    "description": "Copy the originals into the Library's originals folder (verified) instead of reading them in place. Default: true from a memory card, false from a folder" },
                "cull": { "type": "boolean",
                    "description": "Queue an AI cull, Suggestions when you Pick, and suggested captions and Keywords for the new Shoot" },
                "suggest": { "type": "boolean", "description": "Queue Suggestions when you Pick a Photo. Defaults to cull." },
                "resume_run": { "type": "integer", "description": "Internal (the Queue's resume_run): finish an Import a quit or crash interrupted, into its Shoot" },
                "auto": { "type": "boolean",
                    "description": "Then run Auto (as auto_edit) on every new Photo, as one undoable batch" },
                "prepare": { "type": "boolean",
                    "description": "Then Prepare the new Shoot: its heavy AI work (analysis, culling and denoise for likely keepers) runs now at Full, ahead of other Shoots and past the idle holds, keeping the Mac awake; see prepare_status. Default: as cull" },
                "provider": { "type": "string", "description": "ollama, claude-code or claude-api; default ARGUS_PROVIDER, else ollama" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "estimate_import",
            description: "How much disk an Import would take, before running it: the originals' size, whether they'd be copied into the Library (by default yes from a memory card, no from a folder), the estimated previews, the total needed and the free space on the Library's disk. Reads file sizes only.",
            input_schema: json!({ "type": "object", "required": ["folder"], "properties": {
                "folder": { "type": "string", "description": "Absolute path" },
                "files": { "type": "array", "items": { "type": "string" },
                    "description": "Only these files (e.g. the new ones from scan_folder); default everything" },
                "copy": { "type": "boolean", "description": "Copy into the Library; default true for a memory card, false otherwise" },
                "raw_only": { "type": "boolean", "description": "As import_folder: leave out the camera JPEGs of RAW+JPEG frames" } } }),
            read_only: true,
        },
        ToolSpec {
            name: "library_storage",
            description: "Where the Library folder is and how much disk each part takes: originals copied into it, originals read from elsewhere, previews, cache, database and backups, plus how many originals are missing (moved or on a disconnected disk) and the free space on its disk.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: true,
        },
        ToolSpec {
            name: "compress_originals",
            description: "Keep the Library's RAW originals compressed on disk with macOS's own file compression, on the Queue (progress and ETA in list_jobs). Each file stays byte for byte the same ARW in every app; it is replaced only after the compressed copy reads back identical. Saves about 20% on uncompressed RAWs. Only originals copied into the Library; files read from elsewhere are never touched. shoot_id: just that Shoot. Mac only. Returns the queued job.",
            input_schema: json!({ "type": "object", "properties": { "shoot_id": { "type": "integer" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "learn_edit_head",
            description: "Learn this Library's own Edit head from every RAW the person has exported: the sliders they finished each with, on top of the head Argus ships. Auto uses it on RAWs. Returns how many edits it learned from and the sliders it now sets on them on average.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: false,
        },
        ToolSpec {
            name: "clear_cache",
            description: "Delete what the Library can rebuild (its cache folder and previews no Photo uses). Never touches originals, edits or the previews in use. Returns the bytes freed.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: false,
        },
        ToolSpec {
            name: "library_settings",
            description: "Read the Library's settings, or change them by passing values: preview_long_edge (512-4096 px, default 2048) and preview_quality (50-95, default 85) for the previews Import makes. Smaller previews save disk; run rebuild_previews to apply to existing Photos.",
            input_schema: json!({ "type": "object", "properties": {
                "preview_long_edge": { "type": "integer" },
                "preview_quality": { "type": "integer" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "rebuild_previews",
            description: "Re-make every Photo's preview at the current library_settings. Slow: about a second per RAW. Photos whose original is missing keep their old preview.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: false,
        },
        ToolSpec {
            name: "find_missing_originals",
            description: "List Photos whose original file can't be found where the Library expects it (moved, renamed folder, or a disk that isn't connected).",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: true,
        },
        ToolSpec {
            name: "relink_originals",
            description: "Look for missing originals under a folder (recursively), match them by name and size, confirm each by content hash, and point the Library at them. Nothing in the folder is changed.",
            input_schema: json!({ "type": "object", "required": ["folder"], "properties": {
                "folder": { "type": "string", "description": "Absolute path to search" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "find_cards",
            description: "List the memory cards mounted on this Mac (volumes with a camera DCIM folder), with their paths.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: true,
        },
        ToolSpec {
            name: "check_raw",
            description: "Decode a RAW (a file on a card or in a folder, or a Photo) and check that its sensor data is a photo all the way down. A failing memory card can hand back a file whose top is right and whose rest is another photo's data or noise; `damage` says where it starts (`from`, 0 at the top of the unrotated sensor, 1 at the bottom) and how much of it is gone (`share`), or is null when the file is whole. With `photo_id` the result is recorded, so damaged_photos lists it. Previews already run this check for every RAW they render. About a second per RAW.",
            input_schema: json!({ "type": "object", "properties": {
                "path": { "type": "string", "description": "Absolute path of a RAW file" },
                "photo_id": id } }),
            read_only: false,
        },
        ToolSpec {
            name: "damaged_photos",
            description: "Photos whose RAW data turns to noise or another photo partway down (found when their preview was rendered, or by check_raw): usually a sign the memory card they came from is failing. Each with `from` and `share` as check_raw gives them.",
            input_schema: json!({ "type": "object", "properties": { "shoot_id": id } }),
            read_only: true,
        },
        ToolSpec {
            name: "scan_folder",
            description: "List the photos in a folder or on a card without importing them: path, name, size, capture time, camera, and whether the Library already has each one (same name, size and capture time). A RAW+JPEG frame is one entry, the RAW, with its JPEG beside it, as Import makes it one Photo. `shoots` splits the new photos into proposed Shoots wherever the camera sat idle for an hour or more (a stray frame joins the nearer Shoot), each with a name and the indexes of its photos; import each with import_folder's `files` and `shoot_name`. A file whose first bytes aren't a photo's has `damaged` (why) and is left out of `new` and `shoots`; `damaged` counts them. Fast: reads only file headers.",
            input_schema: json!({ "type": "object", "required": ["folder"], "properties": {
                "folder": { "type": "string", "description": "Absolute path, e.g. a card from find_cards" } } }),
            read_only: true,
        },
        ToolSpec {
            name: "get_preview",
            description: "Look at one Photo: its details plus a JPEG preview (long edge 1024 by default, at most 1536).",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": {
                "photo_id": id,
                "long_edge": { "type": "integer", "minimum": 64, "maximum": MAX_PREVIEW_EDGE } } }),
            read_only: true,
        },
        ToolSpec {
            name:"review_selection",
            description:"Review ordered photo_ids, all Picks of a Shoot (picks_of), or a saved selection. numbers takes a subset by position. short saves a reusable local reference. compact omits revisions. Pass revisions as expected for edits and include selection on Export to check flags and membership.",
            input_schema:json!({"type":"object","properties":{"photo_ids":ids,"selection":{"type":"string"},"numbers":ids,"picks_of":id,"short":{"type":"boolean"},"compact":{"type":"boolean"}}}),
            read_only:true,
        },
        ToolSpec {
            name: "get_contact_sheet",
            description:"Up to 30 numbered Photos per page. Give exactly one of shoot_id, ordered photo_ids across Shoots, or a copied selection. Set edited to see saved edits. Check preview for fallback originals. With compact, each Photo is an array in fields order and common values are in shared.",
            input_schema:json!({"type":"object","properties":{"shoot_id":id,"photo_ids":ids,"selection":{"type":"string"},"compact":{"type":"boolean"},"edited":{"type":"boolean"},"page":{"type":"integer","minimum":1}}}),
            read_only: true,
        },
        ToolSpec {
            name: "cull_batch",
            description: "Set different AI Verdicts, reasons and star ratings together. Each Photo needs a verdict or stars. Keeps the person's choices and returns batch_id and revisions for undo_batch.",
            input_schema: json!({"type":"object","required":["decisions"],"properties":{
                "expected":{"type":"object","description":"Recipe revisions from review_selection"},
                "decisions":{"type":"array","minItems":1,"items":{"type":"object","required":["photo_id"],
                    "properties":{"photo_id":id,"verdict":verdict,"stars":{"type":"integer","minimum":0,"maximum":5},"reason":{"type":"string"}}}}
            }}),
            read_only:false,
        },
        ToolSpec {
            name: "set_verdict",
            description: "Set one Verdict on many Photos. By default it is recorded as the AI's suggestion with your reason, and Photos the person flagged themselves are left alone (reported as kept). Use as=person only when the person told you to flag those exact Photos.",
            input_schema: json!({ "type": "object", "required": ["photo_ids", "verdict"], "properties": {
                "photo_ids": ids, "verdict": verdict,
                "reason": { "type": "string", "description": "Short, for the person: why" },
                "as": { "type": "string", "enum": ["ai", "person"] } } }),
            read_only: false,
        },
        ToolSpec {
            name: "set_rating",
            description: "Set one star Rating (Lightroom stars: 0 = none, 1 = reject-worthy, 3 = solid keeper, 5 = the best of the Shoot) on many Photos. By default it is recorded as the AI's suggestion, and Photos the person rated themselves are left alone (reported as kept). Use as=person only when the person told you to rate those exact Photos.",
            input_schema: json!({ "type": "object", "required": ["photo_ids", "stars"], "properties": {
                "photo_ids": ids,
                "stars": { "type": "integer", "minimum": 0, "maximum": 5 },
                "as": { "type": "string", "enum": ["ai", "person"] } } }),
            read_only: false,
        },
    ]
}

impl Tools {
    pub(super) fn call_library(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "list_shoots" => one(lib.shoots()?),
            "rename_shoot" => {
                let a: RenameShoot = parse(args)?;
                one(lib.rename_shoot(a.shoot_id, &a.name)?)
            }
            "move_photos" => {
                let a: MovePhotos = parse(args)?;
                let to = match (a.shoot_id, a.new_shoot_name) {
                    (Some(s), None) => MoveTo::Shoot(s),
                    (None, Some(n)) => MoveTo::New(n),
                    _ => {
                        return Err(Error(
                            "move_photos takes shoot_id or new_shoot_name, not both".into(),
                        ))
                    }
                };
                // The moved Photos' previews, Facts and backup follow them ([`carried_jobs`]).
                let from: Vec<ShootId> = a
                    .photo_ids
                    .iter()
                    .filter_map(|&p| lib.photo(p).ok().flatten().map(|p| p.shoot_id))
                    .collect();
                let report = lib.move_photos(&a.photo_ids, to)?;
                let carry = carried_jobs(&lib, &from, report.shoot_id)?;
                requeue(&mut lib, carry, report.shoot_id)?;
                one(report)
            }
            "merge_shoots" => {
                let a: MergeShoots = parse(args)?;
                // Merging cancels the folded-in Shoots' queued work; what covers their
                // Photos goes on in the merged Shoot ([`carried_jobs`]).
                let carry = carried_jobs(&lib, &a.shoot_ids, a.shoot_id)?;
                let mut r = lib.merge_shoots(a.shoot_id, &a.shoot_ids)?;
                requeue(&mut lib, carry, a.shoot_id)?;
                if let Some(n) = a.name.filter(|n| !n.trim().is_empty()) {
                    r.name = lib.rename_shoot(a.shoot_id, &n)?.name;
                }
                one(r)
            }
            "list_photos" => {
                let a: ListPhotos = parse(args)?;
                let photos = lib.list_photos(&PhotoFilter {
                    shoot: a.shoot_id,
                    verdict: a.verdict,
                })?;
                let min = a.min_stars.unwrap_or(0);
                one(photos
                    .iter()
                    .filter(|p| p.stars >= min)
                    .skip(a.offset)
                    .take(a.limit.unwrap_or(usize::MAX))
                    .map(PhotoView::from)
                    .collect::<Vec<_>>())
            }
            "open_photos" => one(super::open::open_photos(&mut lib, parse(args)?)?),
            "import_folder" => {
                let req: super::import::ImportRequest = parse(args)?;
                one(super::import::import_files(&mut lib, req)?)
            }
            "estimate_import" => {
                let a: EstimateImport = parse(args)?;
                let folder = Path::new(&a.folder);
                let files: Option<Vec<PathBuf>> =
                    a.files.map(|f| f.into_iter().map(PathBuf::from).collect());
                let copy = a.copy.unwrap_or_else(|| is_on_card(folder));
                one(lib.estimate_import(folder, files.as_deref(), copy, a.raw_only)?)
            }
            "library_storage" => one(lib.storage()?),
            "compress_originals" => {
                if !cfg!(target_os = "macos") {
                    return Err(Error("Disk compression works only on a Mac".into()));
                }
                let mut job = json!({});
                if let Some(s) = args["shoot_id"].as_i64() {
                    job["shoot_id"] = json!(s);
                }
                let (job_id, created) =
                    crate::jobs::enqueue(&mut lib, "compress_originals", &job, None, None)?;
                one(json!({ "job_id": job_id, "queued": created }))
            }
            "learn_edit_head" => one(crate::edit_head::learn_library(&lib)?),
            "clear_cache" => one(lib.clear_cache()?),
            "library_settings" => {
                let a: SettingsArgs = parse(args)?;
                let mut s = lib.settings()?;
                if let Some(v) = a.preview_long_edge {
                    s.preview_long_edge = v;
                }
                if let Some(v) = a.preview_quality {
                    s.preview_quality = v;
                }
                if a.preview_long_edge.is_some() || a.preview_quality.is_some() {
                    lib.set_settings(&s)?;
                }
                one(s)
            }
            "rebuild_previews" => one(lib.rebuild_previews(4)?),
            "find_missing_originals" => one(lib.missing_originals()?),
            "relink_originals" => {
                let a: ScanFolder = parse(args)?;
                one(lib.relink(Path::new(&a.folder))?)
            }
            "find_cards" => one(crate::library::find_cards()),
            "check_raw" => {
                let damage = match (args["photo_id"].as_i64(), args["path"].as_str()) {
                    (Some(id), _) => lib.check_integrity(id)?,
                    (None, Some(path)) => crate::integrity::check(&crate::decode(Path::new(path))?),
                    _ => return Err(Error("check_raw: needs `path` or `photo_id`".into())),
                };
                one(json!({ "damage": damage }))
            }
            "damaged_photos" => one(lib.damaged_photos(args["shoot_id"].as_i64())?),
            "scan_folder" => {
                let a: ScanFolder = parse(args)?;
                one(lib.scan(Path::new(&a.folder))?)
            }
            "get_preview" => {
                let a: GetPreview = parse(args)?;
                let photo = lib.find_photo(a.photo_id)?;
                let edge = a.long_edge.unwrap_or(1024).clamp(64, MAX_PREVIEW_EDGE);
                let img = open_preview(&photo)?.thumbnail(edge, edge).to_rgb8();
                Ok(vec![
                    Part::Json(to_json(PhotoView::from(&photo))?),
                    Part::Jpeg(encode_preview_jpeg(&img)?),
                ])
            }
            "review_selection" => {
                let request: Review = parse(args)?;
                let key = lib.library_id()?;
                let (mut reply, body) = lib.snapshot(|lib| {
                    let (ids, scope) = match request.picks_of {
                        Some(shoot)
                            if request.photo_ids.is_none() && request.selection.is_none() =>
                        {
                            (lib.shoot_picks(shoot)?, Some(shoot))
                        }
                        Some(_) => {
                            return Err(Error(
                                "Choose one of picks_of, photo_ids or selection".into(),
                            ))
                        }
                        None => resolve(lib, &key, request.photo_ids, request.selection)?,
                    };
                    let scope = scope.filter(|_| request.numbers.is_none());
                    let ids = if let Some(numbers) = request.numbers {
                        numbers
                            .into_iter()
                            .map(|n| {
                                ids.get(n.wrapping_sub(1))
                                    .copied()
                                    .ok_or_else(|| Error(format!("No Photo number {n}")))
                            })
                            .collect::<Result<Vec<_>>>()?
                    } else {
                        ids
                    };
                    lib.check_revisions(&ids, None)?;
                    let revisions = lib.revisions(&ids)?;
                    let items = ids
                        .iter()
                        .map(|id| {
                            Ok(format!(
                                "{id}-{}-{}",
                                revisions[id],
                                flag_stamp(&lib.find_photo(*id)?)
                            ))
                        })
                        .collect::<Result<Vec<_>>>()?
                        .join(",");
                    let prefix = scope.map(|s| format!("p{s}:")).unwrap_or_default();
                    let mut reply = json!({ "photo_ids": ids });
                    if !request.compact {
                        reply["revisions"] = json!(revisions);
                    }
                    if let Some(shoot) = scope {
                        reply["picks_of"] = json!(shoot);
                    }
                    Ok((reply, format!("{prefix}{items}")))
                })?;
                // Memoize only when asked, after the read snapshot ends. A concurrent
                // change makes this selection stale when reopened, never silently newer.
                let token = if request.short {
                    let hash = selection_hash(&body);
                    lib.set_setting(&format!("review.{hash}"), &json!(body))?;
                    format!("s{hash}")
                } else {
                    body
                };
                reply["selection"] = json!(format!("argus:1:{key}:{token}"));
                one(reply)
            }
            "get_contact_sheet" => {
                let a: GetContactSheet = parse(args)?;
                let key = lib.library_id()?;
                lib.snapshot(|lib| contact_sheet(lib, &key, a))
            }
            "cull_batch" => {
                let request: CullBatch = parse(args)?;
                lib.atomic(|lib| cull_batch(lib, request, batch))
            }
            "set_verdict" => {
                let a: SetVerdict = parse(args)?;
                lib.atomic(|lib| set_verdict(lib, a, batch))
            }
            "set_rating" => {
                let a: SetRating = parse(args)?;
                lib.atomic(|lib| set_rating(lib, a, batch))
            }
            other => Err(unknown_tool(other)),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListPhotos {
    shoot_id: Option<ShootId>,
    verdict: Option<Verdict>,
    min_stars: Option<u8>,
    limit: Option<usize>,
    #[serde(default)]
    offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetRating {
    photo_ids: Vec<PhotoId>,
    stars: u8,
    #[serde(rename = "as")]
    author: Option<Author>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MovePhotos {
    photo_ids: Vec<PhotoId>,
    shoot_id: Option<ShootId>,
    new_shoot_name: Option<String>,
}

/// Queued job kinds that cover a Shoot's Photos and skip the ones they finished: when
/// Photos leave a Shoot (merged or moved), these are queued again for where they went.
const CARRIED: [&str; 5] = [
    "render_previews",
    "analyze",
    "tag_photos",
    "backup",
    "compress_originals",
];

/// Queued [`CARRIED`] work for any of `from` (other than `to`), oldest first. Taken before
/// Photos leave those Shoots: a merge cancels it, and a move would leave the moved Photos
/// out (2026-11-30 stress test: a fresh Import combined at once kept the camera's previews
/// and never got Facts).
fn carried_jobs(lib: &Library, from: &[ShootId], to: ShootId) -> Result<Vec<crate::library::Job>> {
    let mut jobs: Vec<_> = lib
        .jobs(Some(crate::library::JobStatus::Queued), None, 10_000)?
        .into_iter()
        .filter(|j| CARRIED.contains(&j.kind.as_str()))
        .filter(|j| {
            j.args["shoot_id"]
                .as_i64()
                .is_some_and(|s| s != to && from.contains(&s))
        })
        .collect();
    jobs.reverse();
    Ok(jobs)
}

/// Queue `jobs` again for Shoot `to` (once each: the queue dedupes per Shoot).
fn requeue(lib: &mut Library, jobs: Vec<crate::library::Job>, to: ShootId) -> Result<()> {
    for mut j in jobs {
        j.args["shoot_id"] = json!(to);
        crate::jobs::enqueue(lib, &j.kind, &j.args, Some(j.priority), None)?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct MergeShoots {
    shoot_id: ShootId,
    shoot_ids: Vec<ShootId>,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameShoot {
    shoot_id: ShootId,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EstimateImport {
    folder: String,
    files: Option<Vec<String>>,
    copy: Option<bool>,
    #[serde(default)]
    raw_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsArgs {
    preview_long_edge: Option<u32>,
    preview_quality: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScanFolder {
    folder: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GetPreview {
    photo_id: PhotoId,
    long_edge: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    #[serde(default)]
    short: bool,
    #[serde(default)]
    compact: bool,
    picks_of: Option<ShootId>,
    photo_ids: Option<Vec<PhotoId>>,
    selection: Option<String>,
    numbers: Option<Vec<usize>>,
}

// Keep Recipe revisions separate: changing a flag must invalidate the handoff, but
// must not spuriously mark an in-progress slider edit stale.
fn flag_stamp(p: &Photo) -> String {
    let flag = match p.verdict {
        Verdict::Pick => 'p',
        Verdict::Unflagged => 'u',
        Verdict::Reject => 'r',
    };
    let by = match p.verdict_by {
        Some(Author::Ai) => 'a',
        Some(Author::Person) => 'h',
        None => 'n',
    };
    format!("{flag}{by}")
}

fn resolve(
    lib: &Library,
    key: &str,
    ids: Option<Vec<PhotoId>>,
    selection: Option<String>,
) -> Result<(Vec<PhotoId>, Option<ShootId>)> {
    match (ids, selection) {
        (Some(ids), None) => {
            lib.check_revisions(&ids, None)?;
            Ok((ids, None))
        }
        (None, Some(reference)) => reopen(lib, key, &reference),
        _ => Err(Error(
            "Say which Photos, one way: photo_ids, a selection, or a Shoot (shoot_id for a contact sheet, picks_of for a review)"
                .into(),
        )),
    }
}

fn selection_hash(body: &str) -> String {
    blake3::hash(body.as_bytes()).to_hex()[..32].to_owned()
}

pub(super) fn reopen(
    lib: &Library,
    key: &str,
    reference: &str,
) -> Result<(Vec<PhotoId>, Option<ShootId>)> {
    let invalid = || Error("Invalid selection".into());
    let items = reference
        .trim()
        .strip_prefix(&format!("argus:1:{key}:"))
        .ok_or_else(|| Error("Invalid selection or different Library".into()))?;
    let stored;
    let items = if let Some(hash) = items.strip_prefix('s') {
        if hash.len() != 32 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        stored = lib.setting(&format!("review.{hash}"))?;
        stored
            .as_ref()
            .and_then(Value::as_str)
            .filter(|body| selection_hash(body) == hash)
            .ok_or_else(|| Error("Saved selection unavailable. Review the Photos again.".into()))?
    } else {
        items
    };
    let (scope, items) = match items.split_once(':') {
        Some((scope, items)) => {
            let id = scope
                .strip_prefix('p')
                .ok_or_else(invalid)?
                .parse::<ShootId>()
                .map_err(|_| invalid())?;
            (Some(id), items)
        }
        None => (None, items),
    };
    let mut expected = BTreeMap::new();
    let mut ids = Vec::new();
    let mut flags = Vec::new();
    for item in items.split(',') {
        let (id, revision) = item.split_once('-').ok_or_else(invalid)?;
        let id = id.parse::<PhotoId>().map_err(|_| invalid())?;
        // Older selections carried only a Recipe revision.
        let revision = if let Some((revision, flag)) = revision.split_once('-') {
            flags.push((id, flag));
            revision
        } else {
            revision
        };
        ids.push(id);
        expected.insert(id, revision.to_owned());
    }
    if let Some(shoot) = scope {
        lib.check_picks(shoot, &ids)?;
    }
    lib.check_revisions(&ids, Some(&expected))?;
    let mut changed = Vec::new();
    for (id, flag) in flags {
        if flag_stamp(&lib.find_photo(id)?) != flag {
            changed.push(id);
        }
    }
    if !changed.is_empty() {
        return Err(Error(format!(
            "Flags changed on Photos {changed:?}. Review the selection again."
        )));
    }
    Ok((ids, scope))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GetContactSheet {
    #[serde(default)]
    compact: bool,
    shoot_id: Option<ShootId>,
    photo_ids: Option<Vec<PhotoId>>,
    selection: Option<String>,
    #[serde(default)]
    edited: bool,
    page: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CullBatch {
    decisions: Vec<Decision>,
    expected: Option<BTreeMap<PhotoId, String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    photo_id: PhotoId,
    verdict: Option<Verdict>,
    stars: Option<u8>,
    reason: Option<String>,
}

fn cull_batch(lib: &mut Library, request: CullBatch, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let ids: Vec<_> = request.decisions.iter().map(|d| d.photo_id).collect();
    lib.check_revisions(&ids, request.expected.as_ref())?;
    let batch = batch_or(lib, batch, "Assistant cull")?;
    let mut kept_flags = Vec::new();
    let mut kept_stars = Vec::new();
    let mut changed = Vec::new();
    for d in request.decisions {
        let id = d.photo_id;
        if d.verdict.is_none() && (d.stars.is_none() || d.reason.is_some()) {
            return Err(Error(format!(
                "Photo {id} needs a Verdict or stars. Supply a reason only with a Verdict."
            )));
        }
        let mut wrote = false;
        if let Some(v) = d.verdict {
            let kept = lib.set_verdict(&[id], v, Author::Ai, d.reason.as_deref(), Some(batch))?;
            wrote |= kept.is_empty();
            kept_flags.extend(kept);
        }
        if let Some(stars) = d.stars {
            let kept = lib.set_rating(&[id], stars, Author::Ai, Some(batch))?;
            wrote |= kept.is_empty();
            kept_stars.extend(kept);
        }
        if wrote {
            changed.push(id);
        }
    }
    one(
        json!({"batch_id":batch,"changed":changed,"revisions":lib.revisions(&changed)?,
        "kept_person_verdicts":kept_flags,"kept_person_ratings":kept_stars}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetVerdict {
    photo_ids: Vec<PhotoId>,
    verdict: Verdict,
    reason: Option<String>,
    #[serde(rename = "as")]
    author: Option<Author>,
}

fn set_verdict(lib: &mut Library, a: SetVerdict, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let author = a.author.unwrap_or(Author::Ai);
    let batch = batch_or_begin(lib, &a.photo_ids, batch, author, "set_verdict")?;
    let kept = lib.set_verdict(
        &a.photo_ids,
        a.verdict,
        author,
        a.reason.as_deref(),
        Some(batch),
    )?;
    let changed = without(&a.photo_ids, &kept);
    one(
        json!({ "verdict": a.verdict, "batch_id":batch,"revisions":lib.revisions(&changed)?,
                "changed": changed, "kept_person_verdicts": kept }),
    )
}

/// `ids` less `kept`, in order.
fn without(ids: &[PhotoId], kept: &[PhotoId]) -> Vec<PhotoId> {
    ids.iter()
        .copied()
        .filter(|id| !kept.contains(id))
        .collect()
}

/// The batch to write into, beginning one only once every id is known, so a bad id
/// leaves no empty step in the undo history.
fn batch_or_begin(
    lib: &mut Library,
    ids: &[PhotoId],
    batch: Option<BatchId>,
    author: Author,
    label: &str,
) -> Result<BatchId> {
    let all = lib.list_photos(&PhotoFilter::default())?;
    if let Some(id) = ids.iter().find(|id| !all.iter().any(|p| p.id == **id)) {
        return Err(Error(format!("no Photo with id {id}")));
    }
    match batch {
        Some(b) => Ok(b),
        None => lib.begin_batch(author, label),
    }
}

fn set_rating(lib: &mut Library, a: SetRating, batch: Option<BatchId>) -> Result<Vec<Part>> {
    if a.stars > 5 {
        return Err(Error(format!("stars must be 0 to 5, not {}", a.stars)));
    }
    let author = a.author.unwrap_or(Author::Ai);
    let batch = batch_or_begin(lib, &a.photo_ids, batch, author, "set_rating")?;
    let kept = lib.set_rating(&a.photo_ids, a.stars, author, Some(batch))?;
    let changed = without(&a.photo_ids, &kept);
    one(
        json!({ "stars": a.stars, "batch_id":batch,"revisions":lib.revisions(&changed)?,
                "changed": changed, "kept_person_ratings": kept }),
    )
}

/// A lossless column header and shared values keep 30 thumbnail legends short.
/// Derive both from the normal rows so adding a field never changes only one format.
fn compact_rows(info: &mut Value, rows: &[Value]) {
    let mut shared = json!({});
    let mut fields = Vec::new();
    if let Some(first) = rows.first().and_then(Value::as_object) {
        for (key, value) in first {
            if rows.iter().all(|row| row[key] == *value) {
                shared[key] = value.clone();
            } else {
                fields.push(key);
            }
        }
    }
    info["fields"] = json!(fields);
    info["shared"] = shared;
    info["photos"] = Value::Array(
        rows.iter()
            .map(|row| Value::Array(fields.iter().map(|key| row[*key].clone()).collect()))
            .collect(),
    );
}

/// One page of a Shoot's Contact sheet: a grid JPEG with each cell numbered (1-based
/// position in capture order across the whole Shoot) and a legend for those numbers.
fn contact_sheet(lib: &Library, key: &str, a: GetContactSheet) -> Result<Vec<Part>> {
    let shoot = a.shoot_id;
    let page = a.page.unwrap_or(1);
    let photos = match shoot {
        Some(id) if a.photo_ids.is_none() && a.selection.is_none() => lib.shoot_photos(id)?,
        Some(_) => return Err(Error("Choose a Shoot or a selection".into())),
        None => resolve(lib, key, a.photo_ids, a.selection)?
            .0
            .into_iter()
            .map(|id| lib.find_photo(id))
            .collect::<Result<Vec<_>>>()?,
    };
    let pages = photos.len().div_ceil(SHEET_PER_PAGE).max(1);
    if page == 0 || page > pages {
        return Err(Error(format!("page {page} is out of range 1..={pages}")));
    }
    let first = (page - 1) * SHEET_PER_PAGE;
    let on_page: Vec<(usize, &Photo)> = photos
        .iter()
        .enumerate()
        .skip(first)
        .take(SHEET_PER_PAGE)
        .map(|(i, p)| (i + 1, p))
        .collect();

    let ids = on_page.iter().map(|(_, p)| p.id).collect::<Vec<_>>();
    let revisions = lib.revisions(&ids)?;
    let edited: Vec<_> = ids
        .iter()
        .filter(|id| a.edited && revisions[*id] != "0")
        .copied()
        .collect();
    let paths = if edited.is_empty() {
        BTreeMap::new()
    } else {
        super::preview_files(lib, &edited, 400, true)?
    };
    let root = lib.root();
    let thumbs = on_page
        .par_iter()
        .map(|(_, p)| {
            let img = paths
                .get(&p.id)
                .and_then(|path| path.as_ref())
                .and_then(|path| image::open(root.join(path)).ok());
            let status = if img.is_some()
                && paths[&p.id]
                    .as_deref()
                    .is_some_and(|p| p.contains("-draft-"))
            {
                "approximate edit from preview, original offline"
            } else if img.is_some() {
                "edited"
            } else if paths.contains_key(&p.id) {
                "edited unavailable, showing original"
            } else {
                "original"
            };
            let img = match img {
                Some(img) => img,
                None => open_preview(p)?,
            };
            Ok((
                img.thumbnail(SHEET_CELL - 8, SHEET_CELL - 8).to_rgb8(),
                status,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let legend: Vec<Value> = on_page.iter().zip(&thumbs).map(|((n,p),(_,preview))|{
        let rev = &revisions[&p.id];
        let version = rev.split('.').next().and_then(|n| n.parse::<i64>().ok()).unwrap_or(0);
        json!({"n":n,"photo_id":p.id,"file_name":p.file_name,"shoot_id":p.shoot_id,
            "version":version,"revision":rev,"preview":preview,"captured_at":p.captured_at,
            "verdict":p.verdict,"verdict_by":p.verdict_by,"stars":p.stars,"stack":p.stack,"stack_rank":p.stack_rank,"best":p.best})
    }).collect();
    let mut info = json!({ "shoot_id": shoot, "page": page, "pages": pages, "selection_count": photos.len(),
                       "photos_in_shoot": photos.len() });
    if a.compact {
        compact_rows(&mut info, &legend);
    } else {
        info["photos"] = Value::Array(legend);
    }
    if on_page.is_empty() {
        return Ok(vec![Part::Json(info)]);
    }

    let cols = SHEET_COLUMNS.min(on_page.len() as u32);
    let rows = (on_page.len() as u32).div_ceil(SHEET_COLUMNS);
    let mut sheet = image::RgbImage::from_pixel(
        cols * SHEET_CELL,
        rows * SHEET_CELL,
        image::Rgb([24, 24, 24]),
    );
    for (i, ((n, _), (t, _))) in on_page.iter().zip(&thumbs).enumerate() {
        let (cx, cy) = (
            (i as u32 % SHEET_COLUMNS) * SHEET_CELL,
            (i as u32 / SHEET_COLUMNS) * SHEET_CELL,
        );
        let (x, y) = (
            cx + (SHEET_CELL - t.width()) / 2,
            cy + (SHEET_CELL - t.height()) / 2,
        );
        image::imageops::replace(&mut sheet, t, x as i64, y as i64);
        draw_number(&mut sheet, cx + 4, cy + 4, *n);
    }
    Ok(vec![
        Part::Json(info),
        Part::Jpeg(encode_preview_jpeg(&sheet)?),
    ])
}
