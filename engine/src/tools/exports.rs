//! Export tool.

use super::*;
use crate::library::ItemState;

pub(super) fn specs() -> Vec<ToolSpec> {
    let ids = json!({ "type": "array", "items": { "type": "integer" }, "minItems": 1 });
    vec![
        ToolSpec {
            name: "export_plan",
            description: "Check saved Exports in a folder without opening RAWs. Pass export settings as for start_run. With verify, compare the file bytes too before choosing changes.",
            input_schema: json!({"type":"object","required":["photo_ids","export"],"properties":{
                "photo_ids":ids, "export":{"type":"object"},"verify":{"type":"boolean"},
                "selection":{"type":"string"}, "picks_of":{"type":"integer"}, "allow_rejected":{"type":"boolean"},
                "expected":{"type":"object","additionalProperties":{"type":"string"}}
            }}),
            read_only:true,
        },
        ToolSpec {
            name: "export_photos",
            description: "Export Photos into a folder on this Mac (created if missing), as Lightroom's Export does: JPEG, HEIC (macOS only) or TIFF rendered with each Photo's edits and Look, or the untouched original plus an XMP sidecar Lightroom reads. Names never contain spaces and nothing is overwritten (an existing name gets -2). JPEGs and HEICs keep capture metadata; location only with keep_location. Photos that fail are listed under failed; the rest still export.",
            input_schema: json!({ "type": "object", "required": ["photo_ids", "folder"], "properties": {
                "photo_ids": ids, "expected":{"type":"object","additionalProperties":{"type":"string"}},
                "selection":{"type":"string"}, "picks_of":{"type":"integer"},
                "allow_rejected":{"type":"boolean","description":"Only when deliberately exporting a person's Rejects."},
                "folder": { "type": "string", "description": "Export location: an absolute path, or starting with ~/" },
                "format": { "enum": ["jpeg", "heic", "tiff", "original"], "description": "Default jpeg; heic needs macOS" },
                "long_edge": { "type": "integer", "minimum": 64, "description": "Pixels (7680 for 8K); full size if omitted; never upscales" },
                "short_edge": { "type": "integer", "minimum": 64, "description": "Pixels on the short side instead (1080 for Instagram); never upscales" },
                "megapixels": { "type": "number", "exclusiveMinimum": 0, "description": "Size by megapixels instead; never upscales" },
                "min_long_edge": { "type": "integer", "minimum": 64, "description": "Every file is at least this many pixels on the long edge after cropping: smaller Photos are enlarged (enlarged in the reply)" },
                "sharpen": { "enum": ["low", "standard", "high"], "description": "Output sharpening for screen, as Lightroom's Export; off if omitted" },
                "max_mb": { "type": "number", "exclusiveMinimum": 0, "description": "JPEG: each file gets the best quality that keeps it under this many megabytes, as Lightroom's Limit File Size To. Default 15 when neither this nor quality is given" },
                "quality": { "type": "integer", "minimum": 50, "maximum": 100, "description": "JPEG and HEIC quality. Leave it out for the default: JPEG as good as fits in max_mb, HEIC 90" },
                "naming": { "enum": ["shoot", "sequence", "original"],
                    "description": "shoot (default): 2026-10-18_Boat-Trip_DSC08005; sequence: 2026-10-18_Boat-Trip_001; original: DSC08005" },
                "shoot_folder": { "type": "boolean", "description": "Put files in a folder named after their Shoot inside folder (default true)" },
                "sequence_start": { "type": "integer", "minimum": 1, "description": "Number of the first Photo, for sequence names (default 1)" },
                "sequence_total": { "type": "integer", "minimum": 1, "description": "Photos in the whole export, when it is split across calls (sets the digits)" },
                "color_space": { "enum": ["srgb", "display_p3"], "description": "srgb (default) or display_p3: wider colour for Apple screens, with the profile embedded; JPEG and HEIC only" },
                "watermark": { "type": "object", "required": ["text"], "description": "Text drawn on rendered files, as Lightroom's Watermark",
                    "properties": { "text": { "type": "string" },
                        "corner": { "enum": ["top_left", "top_right", "bottom_left", "bottom_right", "center"], "description": "Default bottom_right" },
                        "size": { "type": "number", "minimum": 0.5, "maximum": 20, "description": "Text height, percent of the short edge (default 3)" },
                        "opacity": { "type": "number", "minimum": 0, "maximum": 1, "description": "Default 0.6" } } },
                "learn": { "type": "boolean", "description": "false: don't queue learning from these edits after this call (for an export split across calls, all but the last)" },
                "keep_location": { "type": "boolean", "description": "Keep the original's GPS location in rendered files (default false: removed, as Lightroom's Remove Location Info)" },
                "record": { "type": "boolean", "description": "false keeps this export out of the usage log" },
                "run_id": { "type": "integer", "description": "The run from start_run: each file is recorded as it is written, and a Photo the run already finished comes back as exported (resumed) without writing it again" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "add_to_apple_photos",
            description: "Import exported files (JPEG, HEIC or TIFF from export_photos) into Apple Photos on this Mac, optionally into an album (made if missing). macOS only; the first time, macOS asks to let Argus control Photos.",
            input_schema: json!({ "type": "object", "required": ["paths"], "properties": {
                "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                "album": { "type": "string", "description": "Album name, e.g. the Shoot's" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "send_to_photos",
            description: "Send exported files (from export_photos) to the person's photo app in the background: apple_photos imports them into Apple Photos on this Mac, google_photos uploads them to Google Photos (needs the person to have connected it in Settings › Export). Either way they go into an album, by default named after the Shoot, made if missing. Returns the Queue job; progress shows in Work mode.",
            input_schema: json!({ "type": "object", "required": ["to", "paths"], "properties": {
                "to": { "enum": ["apple_photos", "google_photos"] },
                "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                "album": { "type": "string", "description": "Album name; the Shoot's name if omitted and shoot_id is given" },
                "shoot_id": { "type": "integer", "description": "The Shoot the files came from: names the album and labels the job" } } }),
            read_only: false,
        },
    ]
}

impl Tools {
    pub(super) fn call_exports(
        &self,
        name: &str,
        args: Value,
        lib: Library,
        _batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "export_plan" => plan(&lib, args),
            "export_photos" => {
                let a: ExportPhotos = parse(args)?;
                let run = a.run_id.map(|id| lib.run(id)).transpose()?;
                let frozen = run.as_ref().and_then(|r| r.args.get("frozen"));
                if let Some(run) = run.as_ref().filter(|_| frozen.is_some()) {
                    let ids = run.args["photo_ids"]
                        .as_array()
                        .ok_or_else(|| Error("Missing export selection".into()))?;
                    let mut settings = run.args["export"].clone();
                    let first = ids
                        .iter()
                        .position(|v| v.as_i64() == a.photo_ids.first().copied())
                        .ok_or_else(|| Error("Photo outside this Export".into()))?;
                    if ids.get(first..first + a.photo_ids.len())
                        != Some(json!(a.photo_ids).as_array().unwrap().as_slice())
                    {
                        return Err(Error("Use the reviewed order".into()));
                    }
                    settings["photo_ids"] = json!(a.photo_ids);
                    settings["sequence_start"] = json!(first + 1);
                    settings["sequence_total"] = json!(ids.len());
                    settings["run_id"] = json!(run.id);
                    return export_photos(&lib, parse(settings)?, frozen);
                }
                export_photos(&lib, a, None)
            }
            "add_to_apple_photos" => {
                let a: AddToApplePhotos = parse(args)?;
                let paths: Vec<std::path::PathBuf> =
                    a.paths.iter().map(|p| export::expand_home(p)).collect();
                if let Some(p) = paths.iter().find(|p| !p.is_file()) {
                    return Err(Error(format!("no file at {}", p.display())));
                }
                export::add_to_apple_photos(&paths, a.album.as_deref())?;
                one(json!({ "added": paths.len() }))
            }
            "send_to_photos" => {
                let a: SendToPhotos = parse(args)?;
                let paths: Vec<std::path::PathBuf> =
                    a.paths.iter().map(|p| export::expand_home(p)).collect();
                if let Some(p) = paths.iter().find(|p| !p.is_file()) {
                    return Err(Error(format!("no file at {}", p.display())));
                }
                if a.to == "google_photos"
                    && crate::google_photos::status(&crate::google_photos::Config::from_env())
                        ["connected"]
                        != json!(true)
                {
                    return Err(Error(
                        "Google Photos isn't connected: connect it in Settings › Export".into(),
                    ));
                }
                let album = match (a.album, a.shoot_id) {
                    (Some(album), _) => Some(album),
                    (None, Some(s)) => lib
                        .shoots()?
                        .into_iter()
                        .find(|x| x.id == s)
                        .map(|x| x.name),
                    (None, None) => None,
                };
                let mut args = json!({ "to": a.to, "paths": paths, "album": album });
                if let Some(s) = a.shoot_id {
                    args["shoot_id"] = json!(s);
                }
                let mut lib = lib;
                let (job_id, created) =
                    crate::jobs::enqueue(&mut lib, "send_photos", &args, None, None)?;
                one(json!({ "job_id": job_id, "created": created, "album": album }))
            }
            other => Err(unknown_tool(other)),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendToPhotos {
    to: String,
    paths: Vec<String>,
    album: Option<String>,
    shoot_id: Option<crate::library::ShootId>,
}

/// Resolve mutable Look values, file names and included metadata once. Originals
/// stay by reference so a restored or reconnected drive can still finish this Run.
pub(super) fn freeze(lib: &Library, args: &mut Value) -> Result<()> {
    let ids: Vec<PhotoId> = parse(args["photo_ids"].clone())?;
    let expected: Option<BTreeMap<PhotoId, String>> = parse(args["expected"].clone())?;
    let shoots: BTreeMap<_, _> = lib.shoots()?.into_iter().map(|s| (s.id, s.name)).collect();
    let sequence: Option<Vec<PhotoId>> = parse(args["sequence_ids"].clone())?;
    let positions = sequence.as_ref().map(|s| {
        s.iter()
            .enumerate()
            .map(|(i, id)| (*id, i + 1))
            .collect::<BTreeMap<_, _>>()
    });
    if let (Some(all), Some(pos)) = (&sequence, &positions) {
        if all.len() != pos.len() || ids.iter().any(|id| !pos.contains_key(id)) {
            return Err(Error("Invalid Export sequence".into()));
        }
    }
    // Validate only before approval, inside the same transaction as start_run.
    // A repeat Export can write a subset while preserving the reviewed order.
    let reviewed = sequence.as_deref().unwrap_or(&ids);
    if let Some(shoot) = parse::<Option<ShootId>>(args["picks_of"].clone())? {
        lib.check_picks(shoot, reviewed)?;
    }
    if let Some(reference) = parse::<Option<String>>(args["selection"].clone())? {
        let (selection, _) = super::library::reopen(lib, &lib.library_id()?, &reference)?;
        if selection != reviewed {
            return Err(Error(
                "Use the photo_ids and order from the reviewed selection".into(),
            ));
        }
    }
    lib.check_revisions(&ids, expected.as_ref())?;
    let allow_rejected = parse::<Option<bool>>(args["allow_rejected"].clone())?.unwrap_or(false);
    let mut items = json!({});
    for id in ids {
        let p = lib.find_photo(id)?;
        if !allow_rejected && p.verdict == Verdict::Reject && p.verdict_by == Some(Author::Person) {
            return Err(Error(format!("Photo {id} was rejected by the person. Review the selection again. Use allow_rejected only when asked to export Rejects.")));
        }
        let recipe = lib.with_look(&p, &lib.current_recipe(id)?)?;
        items[id.to_string()] = json!({
            "source":p.preview.file_name().and_then(|f|f.to_str()).and_then(|s|s.split('.').next()),
            "revision":lib.revision(id)?, "recipe":recipe.to_value(),
            "file_name":p.file_name,"captured_at":p.captured_at,"shoot":shoots[&p.shoot_id],
            "verdict":p.verdict,"stars":p.stars,"keywords":lib.kept_keywords(id)?,"caption":lib.kept_caption(id)?
        });
        if let (Some(all), Some(pos)) = (&sequence, &positions) {
            items[id.to_string()]["sequence"] = json!([pos[&id], all.len()]);
        }
    }
    args["frozen"] = items;
    Ok(())
}

fn export_photos(lib: &Library, a: ExportPhotos, frozen: Option<&Value>) -> Result<Vec<Part>> {
    let destination = a.destination();
    let settings = a.settings_hash();
    // The person is waiting on this: the Queue starts nothing new meanwhile, nor in the
    // moment before the UI's next call.
    let hold = crate::compute::hold_for_export(lib.root(), 10);
    let opts = export::Options {
        folder: export::expand_home(&a.folder),
        shoot_folder: a.shoot_folder.unwrap_or(true),
        format: a.format.unwrap_or_default(),
        size: a.size(),
        sharpen: a.sharpen,
        quality: a
            .quality
            .unwrap_or(if a.limit_mb().is_some() { 100 } else { 90 }),
        max_bytes: a.limit_mb().map(|mb| (mb * 1e6) as usize),
        naming: a.naming.unwrap_or_default(),
        sequence_start: a.sequence_start.unwrap_or(1).max(1),
        keep_location: a.keep_location.unwrap_or(false),
        primaries: match a.color_space.as_deref() {
            None | Some("srgb") => crate::pipeline::Primaries::Srgb,
            Some("display_p3") => crate::pipeline::Primaries::DisplayP3,
            Some(other) => return Err(Error(format!("unknown color_space {other}"))),
        },
        watermark: a.watermark.filter(|w| !w.text.trim().is_empty()),
    };
    // A direct export may intentionally write the same Photo twice. Snapshot
    // it once, then use the original sequence below to name each output.
    let mut saved;
    let frozen = match frozen {
        Some(values) => values,
        None => {
            let mut seen = std::collections::HashSet::new();
            let unique: Vec<_> = a
                .photo_ids
                .iter()
                .copied()
                .filter(|id| seen.insert(*id))
                .collect();
            saved = json!({"photo_ids":unique,"allow_rejected":a.allow_rejected,
                           "expected":a.expected, "selection":a.selection,"picks_of":a.picks_of});
            lib.snapshot(|lib| freeze(lib, &mut saved))?;
            &saved["frozen"]
        }
    };
    let photos: Vec<_> = a
        .photo_ids
        .iter()
        .map(|&id| {
            let mut photo = lib.find_photo(id)?;
            let info = &frozen[id.to_string()];
            if info.is_null() {
                return Err(Error(format!("Photo {id} outside this Export")));
            }
            photo.file_name = parse(info["file_name"].clone())?;
            photo.captured_at = parse(info["captured_at"].clone())?;
            photo.verdict = parse(info["verdict"].clone())?;
            photo.stars = parse(info["stars"].clone())?;
            let recipe = Recipe::from_value(&info["recipe"])?;
            Ok((photo, recipe, info))
        })
        .collect::<Result<_>>()?;
    let total = a
        .sequence_total
        .unwrap_or(opts.sequence_start + photos.len() - 1);
    let (mut exported, mut failed) = (Vec::new(), Vec::new());
    for (i, (photo, recipe, info)) in photos.iter().enumerate() {
        let item = export::Item {
            photo,
            recipe,
            verdict: photo.verdict,
            shoot_name: info["shoot"].as_str().unwrap_or_default(),
            masks: render::masks_for(lib, photo, recipe),
            keywords: parse(info["keywords"].clone())?,
            caption: parse(info["caption"].clone())?,
        };
        // Resuming a run: a Photo it finished stays as it is (written once, never `-2`).
        let before = match a.run_id {
            Some(run) => lib
                .run_item(run, photo.id)?
                .and_then(|(p, done)| p.map(|p| (p, done))),
            None => None,
        };
        // A name only intended may hold a file that was there before: never taken as done.
        if let (Some(run), Some((path, state))) = (a.run_id, &before) {
            let done = *state == ItemState::Done;
            let whole = *state == ItemState::Claimed
                && export::finished(path)
                && (opts.format != export::Format::Original
                    || export::finished(&path.with_extension("xmp")));
            if done || whole {
                if !done {
                    lib.finish_run_item(run, photo.id, path)?;
                }
                let (width, height) =
                    image::image_dimensions(path).unwrap_or((photo.width, photo.height));
                exported.push(export::Exported {
                    photo_id: photo.id,
                    path: path.clone(),
                    sidecar: (opts.format == export::Format::Original)
                        .then(|| path.with_extension("xmp")),
                    width,
                    height,
                    enlarged: false,
                    quality: None,
                    bytes: std::fs::metadata(path).map_or(0, |m| m.len()),
                    digest: None,
                    proof: None,
                    resumed: true,
                });
                continue;
            }
        }
        let claimed = |p: &Path| match a.run_id {
            Some(run) => lib.claim_run_item(run, photo.id, p),
            None => Ok(()),
        };
        let intent = |p: &Path| match a.run_id {
            Some(run) => lib.intend_run_item(run, photo.id, p),
            None => Ok(()),
        };
        let slot = export::Slot {
            reuse: before.as_ref().map(|(p, state)| match state {
                ItemState::Intent => export::Reuse::Intent(p),
                _ => export::Reuse::Claimed(p),
            }),
            intent: &intent,
            claimed: &claimed,
        };
        // A cloud original comes back from Google Drive first (ADR 0022); the Export's own
        // bar shows the Photo it is on meanwhile.
        if photo.original() == crate::library::Original::InDrive {
            let got = lib.download_originals(&[photo.id], None, &|_, _| {})?;
            if let Some(e) = got.failed.first() {
                failed.push(json!({ "photo_id": photo.id, "error": e }));
                continue;
            }
        }
        // One Photo failing (its drive offline, say) doesn't stop the rest, as in Lightroom.
        let (index, count) = parse::<Option<(usize, usize)>>(info["sequence"].clone())?
            .unwrap_or((opts.sequence_start + i, total));
        match export::export_to(&item, &opts, index, count, slot) {
            Ok(mut x) => {
                if let Some(jpeg) = x.proof.take() {
                    let path = lib.root().join(proof_path(photo, recipe));
                    if let Err(e) = write_edited(&path, &jpeg) {
                        eprintln!("Export preview of Photo {}: {e}", photo.id);
                    }
                }
                if a.record.unwrap_or(true) {
                    lib.log_usage(
                        photo.id,
                        "export",
                        json!({ "recipe": recipe.to_value(), "path": x.path, "format": opts.format,
                                "revision":info["revision"],"destination":destination,"digest":x.digest,"bytes":x.bytes,
                                "inputs":inputs(info,&settings),"position":[index,count],
                                "long_edge": opts.size.long_edge, "quality": x.quality,
                                "naming": opts.naming, "verdict": photo.verdict.as_str(),
                                "stars": photo.stars }),
                    );
                }
                if let Some(run) = a.run_id {
                    lib.finish_run_item(run, photo.id, &x.path)?;
                }
                exported.push(x)
            }
            // A full disk fails every Photo after it too: stop at the first.
            Err(e) if e.kind() == crate::ErrorKind::DiskFull => {
                failed.push(json!({ "photo_id": photo.id, "error": e.0, "disk_full": true }));
                break;
            }
            Err(e) => failed.push(json!({ "photo_id": photo.id, "error": e.to_string() })),
        }
    }
    drop(hold);
    // Every finished edit teaches the Library's own Edit head (best-effort, in the Queue),
    // once per export: the UI passes learn: false on all but its last call, or the lesson
    // re-ran between Photos and halved the export's speed (Greg, 2026-11-02).
    if !exported.is_empty() && a.record.unwrap_or(true) && a.learn.unwrap_or(true) {
        if let Ok(mut l) = Library::open(lib.root()) {
            let _ = jobs::enqueue(&mut l, "learn_edits", &json!({}), None, Some("learn_edits"));
        }
    }
    let smallest = exported.iter().map(|x| x.width.max(x.height)).min();
    one(json!({ "exported": exported, "failed": failed, "smallest_long_edge": smallest }))
}

/// What [`run_export`] did with an Export run's Photos.
#[derive(Debug, Default)]
pub struct RunOutcome {
    /// Photos written now.
    pub exported: usize,
    pub files: Vec<Value>,
    /// Photos an earlier go at the run had finished, kept as they were.
    pub already: usize,
    /// One `{ photo_id, error }` per Photo that failed; a full disk ends the run at the first.
    pub failed: Vec<Value>,
    /// The person stopped it part way.
    pub stopped: bool,
}

/// Export the Photos of the Export run `run` ([`crate::library::Run`]) one at a time, in
/// order, each through `export_photos` with the run's settings: the one loop for an Export's
/// Photos. A Photo the run finished before is kept as it is. It stops at a full disk (every
/// later Photo would fail the same way) or when `stop` says so. Once the loop ends with
/// anything newly written, it queues `learn_edits` once, as a whole Export does, whatever
/// the run's settings say per Photo.
pub fn run_export(
    tools: &Tools,
    run: &crate::library::Run,
    progress: &dyn Fn(usize, usize),
    stop: &dyn Fn() -> Result<bool>,
) -> Result<RunOutcome> {
    let ids: Vec<PhotoId> = serde_json::from_value(run.args["photo_ids"].clone())
        .map_err(|e| Error(format!("run {}: bad photo_ids ({e})", run.id)))?;
    let template = run.args["export"].clone();
    let total = ids.len();
    let mut out = RunOutcome::default();
    // Keep the two render lanes the window used, with a single owner for claims,
    // ordered results, cancellation and progress on both fresh and resumed Runs.
    let root = tools.library();
    let render = |i: usize| -> Result<Value> {
        let mut args = template.clone();
        args["photo_ids"] = json!([ids[i]]);
        args["sequence_start"] = json!(i + 1);
        args["sequence_total"] = json!(total);
        args["run_id"] = json!(run.id);
        args["learn"] = json!(false);
        let lib = Library::open(root)?;
        json_of(export_photos(&lib, parse(args)?, run.args.get("frozen"))?)
    };
    for i in (0..total).step_by(2) {
        progress(i, total);
        if stop()? {
            out.stopped = true;
            return Ok(out);
        }
        let pair = if i + 1 < total {
            let (a, b) = rayon::join(|| render(i), || render(i + 1));
            vec![a?, b?]
        } else {
            vec![render(i)?]
        };
        for one in pair {
            for x in one["exported"].as_array().into_iter().flatten() {
                if x["resumed"] == true {
                    out.already += 1;
                } else {
                    out.exported += 1;
                }
                out.files.push(x.clone());
            }
            out.failed
                .extend(one["failed"].as_array().into_iter().flatten().cloned());
        }
        if out.failed.iter().any(|f| f["disk_full"] == true) {
            break;
        }
    }
    progress(total, total);
    let record = template["record"].as_bool().unwrap_or(true);
    if out.exported > 0 && record {
        let mut lib = Library::open(tools.library())?;
        jobs::enqueue(
            &mut lib,
            "learn_edits",
            &json!({}),
            None,
            Some("learn_edits"),
        )?;
    }
    Ok(out)
}

fn json_of(parts: Vec<Part>) -> Result<Value> {
    parts
        .into_iter()
        .find_map(|p| match p {
            Part::Json(v) => Some(v),
            _ => None,
        })
        .ok_or_else(|| Error("no result".into()))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ExportPhotos {
    #[serde(default, skip_serializing)]
    allow_rejected: bool,
    #[serde(skip_serializing)]
    expected: Option<BTreeMap<PhotoId, String>>,
    #[serde(skip_serializing)]
    selection: Option<String>,
    #[serde(skip_serializing)]
    picks_of: Option<ShootId>,
    photo_ids: Vec<PhotoId>,
    folder: String,
    format: Option<export::Format>,
    long_edge: Option<usize>,
    short_edge: Option<usize>,
    megapixels: Option<f64>,
    // Left out when unset, so receipts from before it existed still match.
    #[serde(skip_serializing_if = "Option::is_none")]
    min_long_edge: Option<usize>,
    sharpen: Option<export::Sharpen>,
    quality: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_mb: Option<f64>,
    naming: Option<export::Naming>,
    shoot_folder: Option<bool>,
    sequence_start: Option<usize>,
    sequence_total: Option<usize>,
    keep_location: Option<bool>,
    /// False skips queueing learn_edits after this call (all but the last of a split export).
    learn: Option<bool>,
    color_space: Option<String>,
    watermark: Option<crate::watermark::Watermark>,
    /// False keeps this export out of the usage log (bench exports of the log itself).
    record: Option<bool>,
    /// A resumable run's id ([`crate::library::Run`]).
    run_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddToApplePhotos {
    paths: Vec<String>,
    album: Option<String>,
}

impl ExportPhotos {
    // The receipt is local to this destination, independently of the current
    // order or selection. Format and naming can coexist in one folder.
    pub(super) fn destination(&self) -> String {
        json!([
            export::expand_home(&self.folder),
            self.shoot_folder.unwrap_or(true),
            self.format.unwrap_or_default(),
            self.naming.unwrap_or_default()
        ])
        .to_string()
    }

    fn size(&self) -> export::Size {
        export::Size {
            long_edge: self.long_edge,
            short_edge: self.short_edge,
            megapixels: self.megapixels,
            min_long_edge: self.min_long_edge,
        }
    }

    /// Greg, 2027-01-01: "10-15mb while keeping quality and size as good as possible".
    fn limit_mb(&self) -> Option<f64> {
        const DEFAULT_MB: f64 = 15.;
        let jpeg = self.format.unwrap_or_default() == export::Format::Jpeg;
        let unset = self.quality.is_none().then_some(DEFAULT_MB);
        jpeg.then_some(self.max_mb.or(unset)).flatten()
    }

    fn settings_hash(&self) -> String {
        let mut settings = json!(self);
        if let Some(map) = settings.as_object_mut() {
            // A default that changes makes new files.
            if let Some(mb) = self.limit_mb() {
                map.insert("max_mb".into(), json!(mb));
            }
            for key in [
                "photo_ids",
                "run_id",
                "record",
                "learn",
                "sequence_start",
                "sequence_total",
            ] {
                map.remove(key);
            }
        }
        blake3::hash(settings.to_string().as_bytes())
            .to_hex()
            .to_string()
    }
}

fn inputs(info: &Value, settings: &str) -> String {
    let mut output = info.clone();
    if let Some(map) = output.as_object_mut() {
        map.remove("revision");
        map.remove("sequence");
    }
    let relevant = json!([
        export::RENDER_VERSION,
        crate::denoise::VERSION,
        settings,
        output
    ]);
    blake3::hash(relevant.to_string().as_bytes())
        .to_hex()
        .to_string()
}

/// An unverified or missing file never qualifies to be skipped. Only ever
/// open a regular file recorded under this destination. Never touch the RAW.
fn matches_output(receipt: &Value, folder: &Path) -> bool {
    let Some(name) = receipt["path"].as_str() else {
        return false;
    };
    let path = Path::new(name);
    if !path.starts_with(folder)
        || !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && Some(m.len()) == receipt["bytes"].as_u64())
    {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut h = blake3::Hasher::new();
    std::io::copy(&mut file, &mut h).is_ok() && receipt["digest"] == h.finalize().to_hex().as_str()
}

pub(super) fn plan(lib: &Library, mut args: Value) -> Result<Vec<Part>> {
    let verify = args["verify"].as_bool().unwrap_or(false);
    let mut opts = args["export"].clone();
    if !opts.is_object() {
        return Err(Error("Choose Export settings first".into()));
    }
    opts["photo_ids"] = args["photo_ids"].clone();
    let a: ExportPhotos = parse(opts)?;
    let size = a.size();
    let destination = a.destination();
    let settings = a.settings_hash();
    let folder = export::expand_home(&a.folder);
    // The Library and the destination may be on different volumes. Don't
    // fall back to the startup disk if an external volume is disconnected.
    let offline = folder.starts_with("/Volumes")
        && folder
            .ancestors()
            .find(|p| p.parent() == Some(Path::new("/Volumes")))
            .is_some_and(|p| !p.is_dir());
    let free = if offline {
        None
    } else {
        crate::library::free_bytes(&folder)
    };
    let mut changes = Vec::new();
    let mut receipts = Vec::new();
    let mut recorded = 0;
    let mut denoise = 0;
    let mut pending = Vec::new();
    // Drop the database read lock before streaming any previous outputs.
    lib.snapshot(|lib| freeze(lib, &mut args))?;
    let count = a.photo_ids.len();
    for (i, id) in a.photo_ids.into_iter().enumerate() {
        let info = &args["frozen"][id.to_string()];
        let photo = lib.find_photo(id)?;
        let recipe = Recipe::from_value(&info["recipe"])?;
        if a.format != Some(export::Format::Original)
            && crate::denoise::amount(&recipe) > 0.0
            && crate::denoise::base_file(&photo).is_some()
            && !crate::denoise::covers_export(&photo, export::edges(&photo, &recipe, size).1)
        {
            denoise += 1;
            pending.push(id);
        }
        if a.format != Some(export::Format::Original) {
            if let Some(r) = lib.export_receipt(id, &destination)? {
                recorded += 1;
                let same_name = a.naming != Some(export::Naming::Sequence)
                    || r["position"] == json!([i + 1, count]);
                if verify
                    && same_name
                    && r["inputs"] == inputs(info, &settings)
                    && matches_output(&r, &folder)
                {
                    receipts.push(json!({"photo_id":id,"path":r["path"],"bytes":r["bytes"],
                        "digest":r["digest"],"revision":r["revision"],"current_revision":info["revision"]}));
                    continue;
                }
            }
        }
        changes.push(id);
    }
    one(
        json!({"verified":verify,"receipts":receipts,"recorded":recorded,"changes":changes,
        "denoise":denoise,"needs_denoise":pending,"destination_free":free}),
    )
}
