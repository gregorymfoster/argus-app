//! Auto, white balance, version history and undo, Looks and Paste: edits across Photos.

use super::*;

pub(super) fn specs() -> Vec<ToolSpec> {
    let id = json!({ "type": "integer" });
    let ids = json!({ "type": "array", "items": { "type": "integer" }, "minItems": 1 });
    vec![
        ToolSpec {
            name: "auto_edit",
            description: "Lightroom's Auto on one or many Photos (photo_ids, or every Photo of shoot_id), as one undoable batch: sets Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Temp, Tint and Vibrance from the Photo's own light, deterministically and in well under a second per Photo (no model). Everything else in the Recipe (Look, HSL, Masks, crop) is kept. A good first step before finer edits.",
            input_schema: json!({ "type": "object", "properties": {
                "photo_ids": ids, "shoot_id": id,
                "compute": { "type": "string", "enum": ["gentle", "balanced", "full"] } } }),
            read_only: false,
        },
        ToolSpec {
            name: "white_balance",
            description: WHITE_BALANCE_DOC,
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "properties": {
                "photo_ids": ids,
                "preset": { "type": "string", "enum": ["as_shot", "auto", "daylight", "cloudy", "shade", "tungsten", "fluorescent", "flash"] },
                "at": { "type": "object", "required": ["x", "y"], "description": "Eyedropper: a point that should be neutral grey, x and y 0..1 of the frame as render_photo shows it",
                    "properties": { "x": { "type": "number" }, "y": { "type": "number" } } },
                "dry_run": { "type": "boolean", "description": "Work out temp and tint without saving them" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "list_versions",
            description: "A Photo's Recipe history, oldest first: every saved Version with who made it (person or ai), its batch and label, and the Recipe.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": { "photo_id": id } }),
            read_only: true,
        },
        ToolSpec {
            name: "undo_batch",
            description: "Undo one batch of changes (a cull, a Look change, applied Suggestions): every Recipe, Verdict, Rating and Look it touched goes back to how it was before. Without batch_id, undoes the newest AI batch. photo_ids: only those Photos' changes go back (Looks stay). The undo is itself a new batch.",
            input_schema: json!({ "type": "object", "properties": { "batch_id": id, "expected":{"type":"object","description":"Recipe revisions returned by the batch. Supply with batch_id for guarded Undo."}, "photo_ids": ids } }),
            read_only: false,
        },
        ToolSpec {
            name: "list_looks",
            description: "List a Shoot's Looks (shared styles applied under each Photo's own sliders), each with its id, name and sliders.",
            input_schema: json!({ "type": "object", "required": ["shoot_id"], "properties": { "shoot_id": id } }),
            read_only: true,
        },
        ToolSpec {
            name: "set_look",
            description: SET_LOOK_DOC,
            input_schema: json!({ "type": "object", "required": ["shoot_id"], "properties": {
                "shoot_id": id,
                "look_id": { "type": "string", "description": "An existing Look to tune; omit to create one (or tune the Shoot's only Look)" },
                "name": { "type": "string", "description": "For a new Look, e.g. \"Warm film\"" },
                "set": { "type": "object", "additionalProperties": { "type": ["number", "array"] },
                    "description": "Setting path -> value, as in edit_recipe (no correction.*)" },
                "relative": { "type": "boolean", "description": "Add to the Look's current values (default false)" },
                "photo_ids": { "type": "array", "items": { "type": "integer" },
                    "description": "Photos to put under this Look; a new Look defaults to the Shoot's Picks" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "remove_look",
            description: "Take a Look off every Photo under it, leaving each Photo's own sliders. The Look itself is kept, so undo puts the Photos back under it.",
            input_schema: json!({ "type": "object", "required": ["shoot_id", "look_id"], "properties": {
                "shoot_id": id, "look_id": { "type": "string" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "sync_to_look",
            description: "Lightroom's Sync: fold one Photo's own sliders into its Shoot's Look so every Photo under that Look gets them, and clear them on that Photo. Creates a Look for the Shoot's Picks if there is none. keep_out: Photos to leave as they look now (taken off the Look, their look folded into their own sliders). dry_run: only say which Photos the Look would reach.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": {
                "photo_id": id, "keep_out": ids, "dry_run": { "type": "boolean" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "apply_shoot_look",
            description: "Apply one Photo's edit (the hero, as saved) to other Photos of its Shoot, each matched to its own light and scene (the Shoot match; no model call), as one undoable batch. Photos edited by hand and the hero itself are skipped, and every Photo keeps its own crop and spots. See shoot_look_preview for how each will look first. Returns the batch, the Photos changed and the ones skipped with why.",
            input_schema: json!({ "type": "object", "required": ["photo_id", "photo_ids"], "properties": {
                "expected":{"type":"object"}, "photo_id": { "type": "integer", "description": "The hero: the hand-edited RAW whose look to spread" },
                "photo_ids": ids } }),
            read_only: false,
        },
        ToolSpec {
            name: "propose_framing",
            description: "Crop & straighten: what the AI would straighten and crop on each Photo, changing nothing. A straighten (0.7 to 3.5 degrees) only where the scene has a horizon over water or architecture to level by; with crop: true, also a punch-in at the Photo's own shape where the people sit loose in the frame, holding everyone whole (off by default: a tighter crop is the person's call). Photos already cropped or straightened are left alone. Returns each Photo's crop (as edit_recipe's crop: angle, x, y, w, h) and reasons, or why it was kept.",
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "properties": { "photo_ids": ids,
                "crop": { "type": "boolean", "description": "Also propose punch-ins (default false: straighten only)" } } }),
            read_only: true,
        },
        ToolSpec {
            name: "apply_framing",
            description: "Write propose_framing's crop and straighten on Photos, as one undoable batch, changing nothing else. Photos already cropped, and ones with nothing to propose, are skipped with why.",
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "properties": { "photo_ids": ids,
                "crop": { "type": "boolean", "description": "Also apply punch-ins (default false: straighten only)" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "rotate_photos",
            description: "Lightroom's Rotate Left / Right (⌘[ ⌘]): turn Photos a quarter at a time, as one undoable batch. by: quarter turns, positive clockwise (1 = Rotate Right, -1 = Rotate Left, 2 = upside down). Each Photo's crop and straighten turn with it; nothing else changes. Non-destructive: it is crop.turns in the Recipe, so export and every preview follow it.",
            input_schema: json!({ "type": "object", "required": ["photo_ids", "by"], "properties": { "photo_ids": ids,
                "by": { "type": "integer", "description": "Quarter turns, positive clockwise" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "paste_settings",
            description: "Lightroom's Copy and Paste settings, and Sync settings: put groups of one Photo's settings on other Photos as one undoable batch, leaving their other settings as they are. A slider the source never moved is reset in a pasted group. Groups: wb, light, color, effects, detail, optics, calibration, retouch, masks, spots, crop; by default all but masks, spots and crop. When the source is under a different Look than a target, the target gets the settings as they render (Look included) and leaves its Look.",
            input_schema: json!({ "type": "object", "required": ["from", "photo_ids"], "properties": {
                "from": { "type": "integer", "description": "The Photo to copy from" },
                "photo_ids": ids,
                "groups": { "type": "array", "items": { "enum": ["wb", "light", "color", "effects", "detail", "optics", "calibration", "retouch", "masks", "spots", "crop"] } } } }),
            read_only: false,
        },
    ]
}

impl Tools {
    pub(super) fn call_looks(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "auto_edit" => auto_edit(&mut lib, parse(args)?, batch),
            "white_balance" => white_balance(&mut lib, parse(args)?, batch),
            "list_versions" => {
                let a: PhotoArg = parse(args)?;
                lib.find_photo(a.photo_id)?;
                one(lib.versions(a.photo_id)?)
            }
            "undo_batch" => {
                let a: UndoBatch = parse(args)?;
                let id = match a.batch_id {
                    Some(b) => b,
                    None => {
                        lib.last_batch(Some(Author::Ai))?
                            .ok_or_else(|| Error("there is no AI change to undo".into()))?
                            .0
                    }
                };
                lib.atomic(|lib| {
                    if let Some(expected) = &a.expected {
                        if a.batch_id.is_none() {
                            return Err(Error("Guarded Undo requires batch_id".into()));
                        }
                        if lib.batch_author(id)? != Author::Ai {
                            return Err(Error("An assistant can only undo its own edits.".into()));
                        }
                        if a.photo_ids.is_none() {
                            lib.check_batch_looks(id, expected)?;
                        }
                        let (mut touched, _) = lib.batch_photos(id)?;
                        if let Some(only) = &a.photo_ids {
                            touched.retain(|p| only.contains(p));
                        }
                        let now = lib.revisions(&touched)?;
                        let (same, newer): (Vec<_>, Vec<_>) =
                            touched.iter().partition(|p| now.get(p) == expected.get(p));
                        if !newer.is_empty() {
                            return Err(Error(newer_than_the_batch(&newer, &same)));
                        }
                        lib.check_batch_flags(id, a.photo_ids.as_deref())?;
                        for p in touched {
                            if lib.read_recipe(p)?.and_then(|v| v.batch_id) != Some(id) {
                                return Err(Error(format!("Photo {p} changed after this batch")));
                            }
                        }
                    }
                    let author = if a.expected.is_some() {
                        Author::Ai
                    } else {
                        Author::Person
                    };
                    match &a.photo_ids {
                        Some(only) => one(lib.undo_batch_for(id, author, only)?),
                        None => one(lib.undo_batch(id, author)?),
                    }
                })
            }
            "list_looks" => {
                let a: ShootArg = parse(args)?;
                lib.shoot_photos(a.shoot_id)?;
                one(lib.looks(a.shoot_id)?)
            }
            "set_look" => {
                let a: SetLook = parse(args)?;
                lib.atomic(|lib| set_look(lib, a, batch))
            }
            "remove_look" => {
                let a: RemoveLook = parse(args)?;
                lib.atomic(|lib| {
                    let under = lib.photos_under_look(a.shoot_id, &a.look_id)?;
                    agent::reviewed(lib, &a.expected, &under, |lib| {
                        let batch = batch_or(lib, batch, "Remove Look")?;
                        for &id in &under {
                            let mut r = lib.current_recipe(id)?;
                            r.look = None;
                            lib.write_recipe(id, &r.to_value(), Author::Ai, Some(batch))?;
                        }
                        one(json!({ "batch_id": batch, "removed_from": under }))
                    })
                })
            }
            "sync_to_look" => {
                let a: SyncToLook = parse(args)?;
                lib.atomic(|lib| sync_to_look(lib, a, batch))
            }
            "apply_shoot_look" => {
                let a: ApplyShootLook = parse(args)?;
                let hero = lib.find_photo(a.photo_id)?;
                let batch = batch_or(&mut lib, batch, "Apply look to Shoot")?;
                one(crate::shoot_look::apply(
                    &mut lib,
                    &hero,
                    &a.photo_ids,
                    batch,
                    a.expected.as_ref(),
                )?)
            }
            "propose_framing" => {
                let a: Framing = parse(args)?;
                one(crate::framing::propose(&lib, &a.photo_ids, a.crop, None)?)
            }
            "apply_framing" => {
                let a: Framing = parse(args)?;
                let mut items = Vec::new();
                let mut kept = Vec::new();
                for f in crate::framing::propose(&lib, &a.photo_ids, a.crop, None)? {
                    match f.crop {
                        Some(c) => items.push((f.photo_id, c)),
                        None => kept.push(crate::shoot_look::Skipped {
                            photo_id: f.photo_id,
                            why: f.kept.or(f.error).unwrap_or_default(),
                        }),
                    }
                }
                agent::reviewed(&mut lib, &a.expected, &a.photo_ids, |lib| {
                    let batch = batch_or(lib, batch, "Crop & straighten")?;
                    let mut done = crate::framing::apply(lib, &items, batch)?;
                    done.skipped.extend(kept);
                    one(done)
                })
            }
            "rotate_photos" => {
                let a: Rotate = parse(args)?;
                let label = if a.by.rem_euclid(4) == 3 {
                    "Rotate left"
                } else {
                    "Rotate right"
                };
                agent::reviewed(&mut lib, &a.expected, &a.photo_ids, |lib| {
                    let batch = batch_or(lib, batch, label)?;
                    one(crate::framing::rotate(lib, &a.photo_ids, a.by, batch)?)
                })
            }
            "paste_settings" => paste_settings(&mut lib, parse(args)?, batch),
            other => Err(unknown_tool(other)),
        }
    }
}

const SET_LOOK_DOC: &str = "Create or tune one of a Shoot's Looks: a shared style (colour grade, contrast, mood) \
under each Photo's own sliders, so a set reads as one shoot. Tuning a Look changes every Photo under it at once. \
Sliders as in edit_recipe; for consistency across frames shot in different light, pair it with per-Photo \
correction.exposure and correction.wbK through edit_recipe. One undoable batch.";

const WHITE_BALANCE_DOC: &str = "Lightroom's white balance menu and eyedropper on one or many Photos, \
as one undoable batch: sets temp and tint (relative to as shot). preset as_shot (the camera's), auto (from the Photo's own light), \
or a Kelvin preset for RAW Photos: daylight 5500 K, cloudy 6500 K, shade 7500 K, tungsten 2850 K, fluorescent 3800 K, flash 5500 K. \
Or `at` {x, y}: the eyedropper, making that spot neutral grey (pick something that should be white or grey, not a highlight). \
Returns each Photo's temp and tint.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WhiteBalance {
    expected: agent::Expected,
    photo_ids: Vec<PhotoId>,
    preset: Option<String>,
    at: Option<At>,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize)]
struct At {
    x: f64,
    y: f64,
}

/// White balance ([`crate::white_balance`]): global temp and tint for a preset or an
/// eyedropper point, net of the Photo's Correction, so the Photo ends up there.
fn white_balance(lib: &mut Library, a: WhiteBalance, batch: Option<BatchId>) -> Result<Vec<Part>> {
    use crate::white_balance as wb;
    if a.photo_ids.is_empty() {
        return Err(Error("pass photo_ids".into()));
    }
    let mut next = Vec::new();
    for &id in &a.photo_ids {
        let photo = lib.find_photo(id)?;
        let own = lib.current_recipe(id)?;
        // The Correction's own white balance shift, in Temp steps.
        let corr = own.correction.wb_k / 25.0;
        let with = |temp: f64, tint: f64| {
            let mut r = own.clone();
            r.global.temp = temp;
            r.global.tint = tint;
            r
        };
        // How this Photo's sliders move it: read from the file, so only when it's asked for.
        let balance = || -> Result<wb::Balance> {
            Ok(if !crate::develop::Process::of(&own.global).is_new() {
                wb::Balance::Flat
            } else if photo.kind == "raw" {
                wb::Balance::of_raw(&crate::decode(&photo.original_file()?)?)
            } else {
                wb::Balance::of_picture()
            })
        };
        let render = |temp: f64, tint: f64| -> Result<crate::RgbImage> {
            let r = lib.with_look(&photo, &with(temp, tint))?;
            render::render_in(lib, &photo, &r, Some(crate::auto::MEASURE_EDGE))
        };
        let (temp, tint) = match (&a.at, a.preset.as_deref()) {
            (Some(p), None) => {
                let at = (own.global.temp, own.global.tint);
                wb::neutral_at(p.x, p.y, at, &balance()?, render)?
            }
            (None, Some("as_shot")) => (-corr, 0.0),
            (None, Some("auto")) => {
                let (t, n) = crate::auto::white_balance(&render(-corr, 0.0)?, &balance()?)
                    .ok_or_else(|| Error(format!("Photo {id} has nothing to balance on")))?;
                (t - corr, n)
            }
            (None, Some(name)) => {
                if photo.kind != "raw" {
                    return Err(Error(format!(
                        "Photo {id} is a JPEG: Kelvin presets need a RAW; use as_shot, auto or the eyedropper"
                    )));
                }
                if let Some((t, n)) = balance()?.preset(name) {
                    next.push((id, with(t - corr, n)));
                    continue;
                }
                let raw = crate::decode(&photo.original_file()?)?;
                let k = wb::as_shot_kelvin(raw.wb, raw.xyz_to_cam).ok_or_else(|| {
                    Error(format!(
                        "can't read the camera's white balance for Photo {id}"
                    ))
                })?;
                let (t, n) = wb::preset(name, k)?;
                (t - corr, n)
            }
            _ => return Err(Error("pass either preset or at".into())),
        };
        next.push((
            id,
            with(temp.clamp(-100.0, 100.0), tint.clamp(-100.0, 100.0)),
        ));
    }
    let out: BTreeMap<PhotoId, Value> = next
        .iter()
        .map(|(id, r)| (*id, json!({ "temp": r.global.temp, "tint": r.global.tint })))
        .collect();
    if a.dry_run {
        return one(json!({ "photos": out }));
    }
    agent::reviewed(lib, &a.expected, &a.photo_ids, |lib| {
        let batch = batch_or(lib, batch, "White balance")?;
        for (id, r) in next {
            lib.write_recipe(id, &r.to_value(), Author::Ai, Some(batch))?;
        }
        one(json!({ "batch_id": batch, "photos": out }))
    })
}

/// Put Photos under a Look by saving a Recipe Version that names it.
fn assign_look(lib: &mut Library, ids: &[PhotoId], look: &str, batch: BatchId) -> Result<()> {
    for &id in ids {
        let mut r = lib.current_recipe(id)?;
        if r.look.as_deref() != Some(look) {
            r.look = Some(look.to_string());
            lib.write_recipe(id, &r.to_value(), Author::Ai, Some(batch))?;
        }
    }
    Ok(())
}

fn set_look(lib: &mut Library, a: SetLook, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let photos = lib.shoot_photos(a.shoot_id)?;
    let looks = lib.looks(a.shoot_id)?;
    let existing = match &a.look_id {
        Some(id) => Some(looks.iter().find(|l| &l.id == id).cloned().ok_or_else(|| {
            Error(format!(
                "Shoot {} has no Look {id:?}; omit look_id to create one",
                a.shoot_id
            ))
        })?),
        None if a.name.is_none() && looks.len() == 1 => looks.first().cloned(),
        None => None,
    };
    let created = existing.is_none();
    let mut look = existing.unwrap_or_else(|| {
        let name = a.name.clone().unwrap_or_else(|| "Shoot Look".into());
        let mut id = crate::naming::id_slug(&name, "look");
        while looks.iter().any(|l| l.id == id) {
            id = format!("{id}-2");
        }
        Look {
            id,
            name,
            adjust: Default::default(),
        }
    });
    if let (false, Some(name)) = (created, &a.name) {
        look.name = name.clone();
    }
    let mut tmp = Recipe {
        global: look.adjust.clone(),
        ..Recipe::default()
    };
    for (path, v) in &a.set {
        if path.starts_with("correction.") {
            return Err(Error(format!(
                "{path}: Corrections are per Photo; set them with edit_recipe"
            )));
        }
        tmp.set_value(path, v, a.relative)?;
    }
    look.adjust = tmp.global;
    let targets = match a.photo_ids {
        Some(ids) => {
            for id in &ids {
                if !photos.iter().any(|p| p.id == *id) {
                    return Err(Error(format!("Photo {id} is not in Shoot {}", a.shoot_id)));
                }
            }
            ids
        }
        None if created => lib.picks_or_all(a.shoot_id)?,
        None => Vec::new(),
    };
    let mut affected = targets.clone();
    if a.expected.is_some() {
        affected.extend(lib.photos_under_look(a.shoot_id, &look.id)?);
        affected.sort_unstable();
        affected.dedup();
    }
    agent::reviewed(lib, &a.expected, &affected, |lib| {
        let batch = batch_or(lib, batch, &format!("Look: {}", look.name))?;
        lib.save_look(a.shoot_id, &look, Some(batch))?;
        assign_look(lib, &targets, &look.id, batch)?;
        let under = lib.photos_under_look(a.shoot_id, &look.id)?;
        one(
            json!({ "batch_id": batch, "look": look, "created": created, "applied_to": targets, "photos_under_look": under }),
        )
    })
}

fn sync_to_look(lib: &mut Library, a: SyncToLook, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let s = lib.sync_to_look_plan(a.photo_id)?;
    if a.dry_run {
        return one(json!({ "look": s.look, "created": s.created, "photos_under_look": s.under }));
    }
    let affected = s.under.clone();
    let author = if a.expected.is_some() {
        Author::Ai
    } else {
        Author::Person
    };
    agent::reviewed(lib, &a.expected, &affected, |lib| {
        let (photo, look) = (s.photo, s.look);
        let mut r = lib.current_recipe(photo.id)?;
        let batch = batch_or(lib, batch, &format!("Sync to {}", look.name))?;
        // Left out: they keep how they look now, their old Look folded into their own sliders.
        for &id in a.keep_out.iter().filter(|&&id| id != photo.id) {
            let own = lib.current_recipe(id)?;
            if own.look.as_deref() == Some(look.id.as_str()) {
                let mut flat = lib.with_look(&lib.find_photo(id)?, &own)?;
                flat.look = None;
                flat.global = flat.global.clamped();
                lib.write_recipe(id, &flat.to_value(), author, Some(batch))?;
            }
        }
        lib.save_look(photo.shoot_id, &look, Some(batch))?;
        r.global = Default::default();
        r.look = Some(look.id.clone());
        lib.write_recipe(photo.id, &r.to_value(), author, Some(batch))?;
        if s.created {
            let others: Vec<PhotoId> = s
                .under
                .into_iter()
                .filter(|&id| id != photo.id && !a.keep_out.contains(&id))
                .collect();
            assign_look(lib, &others, &look.id, batch)?;
        }
        let under = lib.photos_under_look(photo.shoot_id, &look.id)?;
        one(
            json!({ "batch_id": batch, "look": look, "created": s.created, "photos_under_look": under }),
        )
    })
}

/// Copy and paste settings ([`crate::paste`]). Under the same Look (or none) the source's
/// own sliders are pasted and the target keeps its Look; otherwise both are taken as they
/// render, so the target looks like the source and stops following its old Look.
fn paste_settings(
    lib: &mut Library,
    a: PasteSettings,
    batch: Option<BatchId>,
) -> Result<Vec<Part>> {
    let groups = crate::paste::groups(a.groups.as_deref())?;
    let next = crate::paste::pasted(lib, a.from, &a.photo_ids, &groups)?;
    let src = lib.find_photo(a.from)?;
    let mut ids = a.photo_ids.clone();
    if !ids.contains(&a.from) {
        ids.push(a.from);
    }
    agent::reviewed(lib, &a.expected, &ids, |lib| {
        let batch = batch_or(
            lib,
            batch,
            &format!("Paste settings from {}", src.file_name),
        )?;
        let author = lib.batch_author(batch)?;
        let mut versions = BTreeMap::new();
        for (id, r) in next {
            versions.insert(
                id,
                lib.write_recipe(id, &r.to_value(), author, Some(batch))?,
            );
        }
        one(json!({ "batch_id": batch, "versions": versions, "groups": groups }))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UndoBatch {
    expected: Option<BTreeMap<PhotoId, String>>,
    batch_id: Option<BatchId>,
    /// Only these Photos' changes go back (Looks stay).
    photo_ids: Option<Vec<PhotoId>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetLook {
    expected: agent::Expected,
    shoot_id: ShootId,
    look_id: Option<String>,
    name: Option<String>,
    #[serde(default)]
    set: BTreeMap<String, Value>,
    #[serde(default)]
    relative: bool,
    photo_ids: Option<Vec<PhotoId>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncToLook {
    expected: agent::Expected,
    photo_id: PhotoId,
    #[serde(default)]
    keep_out: Vec<PhotoId>,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PasteSettings {
    expected: agent::Expected,
    from: PhotoId,
    photo_ids: Vec<PhotoId>,
    groups: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveLook {
    expected: agent::Expected,
    shoot_id: ShootId,
    look_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rotate {
    expected: agent::Expected,
    photo_ids: Vec<PhotoId>,
    by: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Framing {
    expected: agent::Expected,
    photo_ids: Vec<PhotoId>,
    #[serde(default)]
    crop: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyShootLook {
    expected: Option<BTreeMap<PhotoId, String>>,
    photo_id: PhotoId,
    photo_ids: Vec<PhotoId>,
}

/// Why Undo stopped, and how to take back the Photos it still can.
fn newer_than_the_batch(newer: &[PhotoId], same: &[PhotoId]) -> String {
    let rest = match same.is_empty() {
        true => String::new(),
        false => format!(" To take back the others, pass photo_ids {same:?}."),
    };
    format!("Nothing was undone: Photos {newer:?} were edited or taken back since, or their revisions weren't passed.{rest} Ask the person before undoing newer work.")
}
