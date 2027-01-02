//! Drafts and what an assistant sees of them: try edits, compare them on one board, look
//! closely at what one did, then save it or hand it to the person.

use super::masks::{put_local, put_spot, weights, LocalChange, SpotChange};
use super::*;
use crate::board::{self, Cell};
use crate::edit_check::{self, FaceBox, Finding, Kind, Layer, Pair};
use crate::geometry::{to_original, to_visible};
use crate::library::{DraftStart, Plan};
use crate::RgbImage;

pub(super) fn specs() -> Vec<ToolSpec> {
    let id = json!({ "type": "integer" });
    let ids = json!({ "type": "array", "items": { "type": "integer" }, "minItems": 1 });
    let name =
        json!({ "type": "string", "description": "Short and about the idea: Natural, Editorial" });
    let face = json!({ "type": "integer", "minimum": 0, "description": "Close up on this analyze_photo face" });
    let region = json!({ "type": "object", "required": ["x", "y"], "additionalProperties": false,
        "description": "Close up centred at x, y of the visible image (0..1), size as a share of its long edge (default 0.2)",
        "properties": { "x": { "type": "number", "minimum": 0, "maximum": 1 }, "y": { "type": "number", "minimum": 0, "maximum": 1 },
            "size": { "type": "number", "minimum": 0.02, "maximum": 1 } } });
    vec![
        ToolSpec {
            name: "save_draft",
            description: SAVE_DRAFT_DOC,
            input_schema: json!({ "type": "object", "required": ["drafts"], "additionalProperties": false, "properties": {
                "drafts": { "type": "array", "minItems": 1, "items": { "type": "object", "required": ["photo_ids", "name"], "additionalProperties": false, "properties": {
                    "photo_ids": ids, "name": name,
                    "from": { "type": "string", "description": "saved, original, auto (Auto on the saved edit) or another Draft. Default: this Draft, else saved" },
                    "preset": { "type": "string", "description": "A Preset put on first (list_presets)" },
                    "set": { "type": "object", "description": "edit_recipe settings (see find_tools), plus local.<id>.<setting> and spots.<id>.<field>" },
                    "relative": { "type": "boolean", "description": "Add numbers in set to the current values" },
                    "local": { "type": "array", "description": "Local adjustments to add, or change by id", "items": { "type": "object", "properties": {
                        "id": { "type": "string" }, "name": { "type": "string" },
                        "mask": { "type": "object", "description": "As in add_mask (see find_tools)" },
                        "adjust": { "type": "object", "description": "Settings inside the Mask" },
                        "relative": { "type": "boolean" }, "amount": { "type": "number" },
                        "opacity": { "type": "number" }, "blend": { "type": "string" }, "hidden": { "type": "boolean" }, "group": { "type": "string" } } } },
                    "spots": { "type": "array", "description": "Spots to add, or change by id: a circle (x, y, r) or a stroke (dots), mode heal, clone or remove", "items": { "type": "object" } },
                    "remove": { "type": "array", "items": { "type": "string" }, "description": "Ids of local adjustments and Spots to take out" },
                    "recipe": { "type": "object", "description": "A whole Recipe instead of from" },
                    "note": { "type": "string", "description": "Shown to the person: the idea, then up to three short lines" },
                    "plan": plan_schema(),
                    "plans": { "type": "object", "description": "A plan per Photo, as plan, keyed by photo id: heroes get their own, the rest take plan" } } } } } }),
            read_only: false,
        },
        ToolSpec {
            name: "list_drafts",
            description: "Drafts on these Photos or in a Shoot: name, what each started from, its local adjustments, whether inspect_edit has looked at it as it is now, and whether the saved edit changed since. full adds each Recipe.",
            input_schema: json!({ "type": "object", "properties": { "photo_ids": ids, "shoot_id": id, "full": { "type": "boolean" } } }),
            read_only: true,
        },
        ToolSpec {
            name: "drop_drafts",
            description: "Forget one named Draft, or every Draft, on these Photos. Saved edits stay.",
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "properties": { "photo_ids": ids, "name": name } }),
            read_only: false,
        },
        ToolSpec {
            name: "render_proofs",
            description: "Compare edits side by side on one labelled image: a row per Photo, a column per edit. edits are Draft names, original, saved or \"version 3\". Choose face or region for a close up at the same place in every cell. Returns light measurements per cell and not_shown, the Photos to ask for next.",
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "additionalProperties": false, "properties": {
                "photo_ids": ids,
                "edits": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 6, "description": "Default: original and the first Photo's Drafts" },
                "face": face, "region": region } }),
            read_only: true,
        },
        ToolSpec {
            name: "inspect_edit",
            description: INSPECT_DOC,
            input_schema: json!({ "type": "object", "additionalProperties": false, "properties": {
                "photo_id": id,
                "photo_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1, "description": "A quicker look at many: each frame and its largest new Spot or worst place. Call again with the ones in left, then by photo_id where it found something" },
                "edit": { "type": "string", "description": "A Draft, saved (default) or \"version 3\"" },
                "against": { "type": "string", "description": "original (default), saved, or another Draft" } } }),
            read_only: true,
        },
        ToolSpec {
            name: "commit_drafts",
            description: "Finish with Drafts. By default they become Suggestions to review in Argus, several on a Photo side by side. With apply true (they asked you to edit), one per Photo is saved, in one undoable batch. Nothing is saved if the person edited a Photo since its Draft was made. not_inspected lists Drafts inspect_edit hasn't seen.",
            input_schema: json!({ "type": "object", "required": ["drafts"], "additionalProperties": false, "properties": {
                "drafts": { "type": "array", "minItems": 1, "items": { "type": "object", "required": ["photo_ids", "name"], "additionalProperties": false,
                    "properties": { "photo_ids": ids, "name": { "type": "string" } } } },
                "apply": { "type": "boolean", "default": false } } }),
            read_only: false,
        },
    ]
}

const SAVE_DRAFT_DOC: &str = "Keep a named edit beside a Photo, its saved edit unchanged: sliders, Masks and Spots, many Photos in one call. \
The same name again refines it. \
e.g. {\"drafts\": [{\"photo_ids\": [7, 9], \"name\": \"Lamp\", \"set\": {\"exposure\": -0.4}, \"plan\": {\"leads\": \"her face\", \"light_from\": \"lamp, left\", \"quiet\": [\"white wall\"], \"feel\": \"close\"}}]}.";

const INSPECT_DOC: &str = "See what an edit did to a Photo: a board (before and after, faces at 100%, each new Spot, each suspicious place), \
findings (cut_out: someone lit apart from the room, Mask seams, halos, smoothed skin, lifted noise, new clipping; each with its panel and local_id), and light, color and detail_kept (0..1) per face and local adjustment. \
Findings are places to look, not verdicts. None can still mean a wrong Mask, so read the board.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveDrafts {
    drafts: Vec<DraftEdit>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftEdit {
    photo_ids: Vec<PhotoId>,
    name: String,
    from: Option<String>,
    preset: Option<String>,
    #[serde(default)]
    set: BTreeMap<String, Value>,
    #[serde(default)]
    relative: bool,
    #[serde(default)]
    local: Vec<LocalChange>,
    #[serde(default)]
    spots: Vec<SpotChange>,
    #[serde(default)]
    remove: Vec<String>,
    recipe: Option<Value>,
    note: Option<String>,
    plan: Option<Plan>,
    #[serde(default)]
    plans: BTreeMap<String, Plan>,
}

impl DraftEdit {
    /// The plan for one of its Photos: its own, else the shared one.
    fn plan_for(&self, id: PhotoId) -> Option<&Plan> {
        self.plans.get(&id.to_string()).or(self.plan.as_ref())
    }
}

fn plan_schema() -> Value {
    json!({ "type": "object", "required": ["leads", "light_from", "quiet", "feel"], "additionalProperties": false,
        "description": "Decided before any slider, from the Photo and read_light",
        "properties": {
            "leads": { "type": "string", "description": "What the eye lands on first" },
            "light_from": { "type": "string" },
            "quiet": { "type": "array", "items": { "type": "string" }, "description": "What must go quiet; \"nothing\" is an answer" },
            "feel": { "type": "string" },
            "middle": { "type": "number", "description": "Frame's middle lightness to aim for, L* 5-80" },
            "reference": { "type": "string" } } })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListDrafts {
    photo_ids: Option<Vec<PhotoId>>,
    shoot_id: Option<ShootId>,
    #[serde(default)]
    full: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DropDrafts {
    photo_ids: Vec<PhotoId>,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    photo_ids: Vec<PhotoId>,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitDrafts {
    drafts: Vec<Named>,
    #[serde(default)]
    apply: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proofs {
    photo_ids: Vec<PhotoId>,
    edits: Option<Vec<String>>,
    face: Option<usize>,
    region: Option<CloseUp>,
}

/// A square of the visible image: its centre, 0..1, and side as a share of the long edge.
#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct CloseUp {
    x: f64,
    y: f64,
    #[serde(default = "close_up")]
    size: f64,
}

fn close_up() -> f64 {
    0.2
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectEdit {
    photo_id: Option<PhotoId>,
    photo_ids: Option<Vec<PhotoId>>,
    edit: Option<String>,
    against: Option<String>,
}

impl Tools {
    pub(super) fn call_drafts(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "save_draft" => self.save_drafts(&mut lib, parse(args)?),
            "list_drafts" => {
                let a: ListDrafts = parse(args)?;
                let mut list = match (&a.photo_ids, a.shoot_id) {
                    (Some(ids), _) => ids
                        .iter()
                        .map(|&id| lib.drafts(Some(id), None))
                        .collect::<Result<Vec<_>>>()?
                        .concat(),
                    (None, Some(s)) => lib.drafts(None, Some(s))?,
                    (None, None) => return Err(Error("pass photo_ids or shoot_id".into())),
                };
                list.sort_by_key(|d| d.photo_id);
                let out = list
                    .iter()
                    .map(|d| {
                        let mut v = to_json(d)?;
                        v["local"] = locals(&d.recipe);
                        v["spots"] = json!(d.recipe.spots.len());
                        v["saved_edit_changed"] = json!(lib.draft_is_stale(d)?);
                        if a.full {
                            v["recipe"] = d.recipe.to_value();
                        }
                        Ok(v)
                    })
                    .collect::<Result<Vec<_>>>()?;
                one(json!({ "drafts": out }))
            }
            "drop_drafts" => {
                let a: DropDrafts = parse(args)?;
                one(json!({ "dropped": lib.drop_drafts(&a.photo_ids, a.name.as_deref())? }))
            }
            "render_proofs" => render_proofs(&lib, parse(args)?),
            "inspect_edit" => {
                let a: InspectEdit = parse(args)?;
                let name = a.edit.as_deref().unwrap_or("saved").trim();
                let other = a.against.as_deref().unwrap_or("original").trim();
                let ids: Vec<PhotoId> = a
                    .photo_id
                    .into_iter()
                    .chain(a.photo_ids.clone().into_iter().flatten())
                    .collect();
                let parts = match (a.photo_id, a.photo_ids) {
                    (Some(id), None) => inspect_edit(&lib, id, name, other),
                    (None, Some(ids)) => inspect_many(&lib, &ids, name, other),
                    _ => Err(Error("pass photo_id, or photo_ids for many".into())),
                }?;
                Ok(saved_hint(&lib, &ids, a.edit.as_deref(), parts))
            }
            "commit_drafts" => {
                let a: CommitDrafts = parse(args)?;
                let list: Vec<(PhotoId, String)> = a
                    .drafts
                    .into_iter()
                    .flat_map(|d| d.photo_ids.into_iter().map(move |id| (id, d.name.clone())))
                    .collect();
                let ids: Vec<PhotoId> = list.iter().map(|(id, _)| *id).collect();
                let (mut out, drafts) = if a.apply {
                    let (batch, drafts) = lib.commit_drafts(&list, batch)?;
                    (
                        json!({ "applied": true, "batch_id": batch, "revisions": lib.revisions(&ids)? }),
                        drafts,
                    )
                } else {
                    let (suggestions, drafts) = lib.stage_drafts(&list)?;
                    (
                        json!({ "applied": false, "suggestion_ids": suggestions }),
                        drafts,
                    )
                };
                out["photo_ids"] = json!(ids);
                out["not_inspected"] = json!(drafts
                    .iter()
                    .filter(|d| !d.inspected)
                    .map(|d| d.photo_id)
                    .collect::<Vec<_>>());
                one(out)
            }
            other => Err(unknown_tool(other)),
        }
    }

    fn save_drafts(&self, lib: &mut Library, a: SaveDrafts) -> Result<Vec<Part>> {
        // Work out every Draft first: picking a Spot's source or measuring Auto is slow.
        let yours = crate::presets::yours(lib)?;
        let mut ready = Vec::new();
        for d in &a.drafts {
            if let Some(k) = d
                .plans
                .keys()
                .find(|k| !d.photo_ids.iter().any(|id| id.to_string() == **k))
            {
                return Err(Error(format!(
                    "plans has {k:?}, which isn't one of this Draft's photo_ids"
                )));
            }
            settings::read_heads(lib, &d.photo_ids, &d.set);
            for &id in &d.photo_ids {
                ready.push((id, d, self.work_out(lib, id, d, &yours)));
            }
        }
        // One that can't be made stops only itself.
        let mut failed = Failed::default();
        let mut made: Vec<(Value, Vec<PhotoId>)> = Vec::new();
        lib.atomic(|lib| {
            for (id, d, draft) in ready {
                let saved = draft.and_then(|(start, r, note)| {
                    lib.save_draft(id, &d.name, &r, &start, &note, d.plan_for(id))?;
                    Ok(json!({ "name": d.name.trim(), "local": locals(&r), "spots": r.spots.len() }))
                });
                match saved {
                    Err(e) => failed.add(id, Some(d.name.trim()), e),
                    Ok(row) => match made.iter_mut().find(|(like, _)| *like == row) {
                        Some((_, ids)) => ids.push(id),
                        None => made.push((row, vec![id])),
                    },
                }
            }
            Ok(())
        })?;
        failed.check(made.is_empty())?;
        let drafts: Vec<Value> = made
            .into_iter()
            .map(|(mut row, ids)| {
                row["photo_ids"] = json!(ids);
                row
            })
            .collect();
        one(json!({ "drafts": drafts, "failed": failed.rows() }))
    }

    /// One Photo's Draft as `d` asks for it: where it starts, the edit and its note.
    fn work_out(
        &self,
        lib: &Library,
        id: PhotoId,
        d: &DraftEdit,
        yours: &[crate::presets::Preset],
    ) -> Result<(DraftStart, Recipe, String)> {
        let photo = lib.find_photo(id)?;
        let was = lib.draft(id, &d.name).ok();
        let note = d.note.clone();
        let note = note
            .or_else(|| was.as_ref().map(|w| w.note.clone()))
            .unwrap_or_default();
        // "auto" measures the Photo; "Auto" is the Draft by that name, if it has one.
        let from = d.from.as_deref().map(str::trim);
        let measure = from.is_some_and(|f| f == "auto" || f == "Auto" && lib.draft(id, f).is_err());
        let start = match (from, was) {
            (Some(_), _) if measure => lib.draft_start(id, "auto")?,
            (Some(f), _) => lib.draft_start(id, f)?,
            (None, Some(w)) => w.start(),
            (None, None) => lib.draft_start(id, "saved")?,
        };
        let mut r = match &d.recipe {
            Some(v) => Recipe::from_value(v)?,
            None if measure => self.auto_recipe(id, &start.recipe)?,
            None => start.recipe.clone(),
        };
        if let Some(p) = &d.preset {
            let preset = crate::presets::find_in(lib, p)?;
            r = crate::presets::apply_among(&r, &preset, 1.0, yours)?;
        }
        for path in d.remove.iter() {
            let had = r.local.len() + r.spots.len();
            r.local.retain(|l| &l.id != path);
            r.spots.retain(|s| &s.id != path);
            if r.local.len() + r.spots.len() == had {
                return Err(Error(format!("nothing called {path:?} to remove")));
            }
        }
        for c in &d.local {
            put_local(lib, &photo, &mut r, c)?;
        }
        for c in &d.spots {
            put_spot(lib, &photo, &mut r, c)?;
        }
        settings::put(lib, &photo, &mut r, &d.set, d.relative)?;
        r.global = r.global.clamped();
        Ok((start, r, note))
    }
}

/// The Photos of one call that couldn't be done, and why, each reason once. The rest go ahead.
#[derive(Default)]
struct Failed(Vec<(Option<String>, Error, Vec<PhotoId>)>);

impl Failed {
    fn add(&mut self, id: PhotoId, name: Option<&str>, e: Error) {
        let same = |f: &&mut (Option<String>, Error, Vec<PhotoId>)| {
            f.0.as_deref() == name && f.1.to_string() == e.to_string()
        };
        match self.0.iter_mut().find(same) {
            Some((_, _, ids)) => ids.push(id),
            None => self.0.push((name.map(str::to_string), e, vec![id])),
        }
    }

    /// When nothing at all could be done, the call fails with the first reason.
    fn check(&mut self, nothing_done: bool) -> Result<()> {
        if !nothing_done || self.0.is_empty() {
            return Ok(());
        }
        let all: usize = self.0.iter().map(|f| f.2.len()).sum();
        let (_, e, ids) = self.0.remove(0);
        let photo = format!("Photo {}", ids[0]);
        Err(match all {
            1 if e.0.contains(&photo) => e,
            1 => Error(format!("{photo}: {e}")),
            n => Error(format!("{photo} (and {} more): {e}", n - 1)),
        })
    }

    fn rows(&self) -> Value {
        let row = |(name, e, ids): &(Option<String>, Error, Vec<PhotoId>)| {
            let mut row = json!({ "photo_ids": ids, "error": e.to_string() });
            if let Some(n) = name {
                row["name"] = json!(n);
            }
            row
        };
        self.0.iter().map(row).collect()
    }
}

/// A Recipe's local adjustments as `id: name`, enough to address them by.
/// Said when edit was left out and a Photo has Drafts: the fresh AI of the blind test,
/// 2027-01-02, inspected the saved edit for its first Draft and took the silence for a pass.
pub(super) fn saved_hint(
    lib: &Library,
    ids: &[PhotoId],
    edit: Option<&str>,
    mut parts: Vec<Part>,
) -> Vec<Part> {
    if edit.is_some() {
        return parts;
    }
    let mut names: Vec<String> = ids
        .iter()
        .filter_map(|&id| lib.drafts(Some(id), None).ok())
        .flatten()
        .map(|d| d.name)
        .collect();
    names.sort();
    names.dedup();
    if let (false, Some(Part::Json(Value::Object(v)))) = (names.is_empty(), parts.first_mut()) {
        v.insert(
            "hint".into(),
            json!(format!(
                "This measured the saved edit. To check a Draft, pass edit, one of {names:?}"
            )),
        );
    }
    parts
}

fn locals(r: &Recipe) -> Value {
    r.local
        .iter()
        .map(|l| (l.id.clone(), json!(l.name)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// The Recipe an edit's name stands for, its Look folded in.
pub(super) fn edit_named(lib: &Library, photo: &Photo, name: &str) -> Result<Recipe> {
    let own = match name.trim() {
        "version 0" => lib.draft_start(photo.id, "original")?.recipe,
        v if v
            .strip_prefix("version ")
            .is_some_and(|n| n.parse::<i64>().is_ok()) =>
        {
            lib.saved_recipe(photo.id, v[8..].parse().expect("checked"))?
        }
        a if a.eq_ignore_ascii_case("auto") => {
            let unsaved =
                |_| Error("save Auto as a Draft first: save_draft with from \"auto\"".into());
            lib.draft(photo.id, a).map_err(unsaved)?.recipe
        }
        other => lib.draft_start(photo.id, other)?.recipe,
    };
    lib.with_look(photo, &own)
}

/// The faces of a Photo on its visible image, left to right as `analyze_photo` numbers them.
/// Ones the crop leaves out are missing.
pub(super) fn faces_on(lib: &Library, photo: &Photo, r: &Recipe) -> Result<Vec<FaceBox>> {
    use crate::analyzers::{faces, facts};
    let matrix = to_original(photo.width, photo.height, &r.crop);
    let boxes = faces::read(&facts(lib, photo, &["faces"])?["faces"]);
    Ok(boxes
        .iter()
        .enumerate()
        .filter_map(|(index, f)| {
            let (x, y, w, h) = (f.x as f64, f.y as f64, f.w as f64, f.h as f64);
            let corners =
                [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|p| to_visible(matrix, p));
            let min = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min);
            let max = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MIN, f64::max);
            let (x0, x1, y0, y1) = (min(|p| p.0), max(|p| p.0), min(|p| p.1), max(|p| p.1));
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            ((0.0..1.0).contains(&cx) && (0.0..1.0).contains(&cy)).then_some(FaceBox {
                index,
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
            })
        })
        .collect())
}

/// A close up of face `index`, with some room around it.
fn face_view(lib: &Library, photo: &Photo, r: &Recipe, index: usize) -> Result<CloseUp> {
    let faces = faces_on(lib, photo, r)?;
    let f = faces.iter().find(|f| f.index == index).ok_or_else(|| {
        let have: Vec<usize> = faces.iter().map(|f| f.index).collect();
        Error(format!("no face {index} here; it shows {have:?}"))
    })?;
    let k = aspect(photo, r);
    let (w, h) = (f.w * k.min(1.0), f.h / k.max(1.0));
    Ok(CloseUp {
        x: f.x + f.w / 2.0,
        y: f.y + f.h / 2.0,
        size: (w.max(h) * 1.7).clamp(0.02, 1.0),
    })
}

/// The square of `img` a close up shows, at the image's own pixels.
fn cut(img: &RgbImage, c: CloseUp) -> RgbImage {
    let long = img.width.max(img.height) as f64;
    let side = ((c.size * long).round() as usize).clamp(8, usize::MAX);
    let (w, h) = (side.min(img.width), side.min(img.height));
    let at = |center: f64, frame: usize, len: usize| {
        ((center * frame as f64).round() as usize)
            .saturating_sub(len / 2)
            .min(frame - len)
    };
    let (x, y) = (at(c.x, img.width, w), at(c.y, img.height, h));
    let mut data = Vec::with_capacity(w * h * 3);
    for row in img.data.chunks_exact(img.width * 3).skip(y).take(h) {
        data.extend_from_slice(&row[x * 3..(x + w) * 3]);
    }
    RgbImage {
        width: w,
        height: h,
        data,
    }
}

/// A Photo's visible shape under a Recipe, width over height.
fn aspect(photo: &Photo, r: &Recipe) -> f64 {
    let (w, h) = (photo.width.max(1) as f64, photo.height.max(1) as f64);
    let c = r.crop.clamped();
    let (w, h) = if c.turns % 2 == 1 { (h, w) } else { (w, h) };
    (w * c.w / (h * c.h)).clamp(0.1, 10.0)
}

fn render_proofs(lib: &Library, a: Proofs) -> Result<Vec<Part>> {
    if a.face.is_some() && a.region.is_some() {
        return Err(Error("choose face or region".into()));
    }
    let first = *a
        .photo_ids
        .first()
        .ok_or_else(|| Error("pass photo_ids".into()))?;
    let edits = match a.edits {
        Some(e) => e,
        None => {
            let drafts = lib.drafts(Some(first), None)?;
            let names: Vec<String> = drafts.into_iter().map(|d| d.name).take(5).collect();
            let rest = if names.is_empty() {
                vec!["saved".into()]
            } else {
                names
            };
            std::iter::once("original".to_string())
                .chain(rest)
                .collect()
        }
    };
    let views = |lib: &Library, id: PhotoId| -> Result<(Photo, Views)> {
        let photo = lib.find_photo(id)?;
        let cells = edits
            .iter()
            .map(|e| Ok((edit_named(lib, &photo, e)?, a.region)))
            .collect::<Result<Vec<_>>>()?;
        Ok((photo, cells))
    };
    let mut failed = Failed::default();
    // Read every edit in one snapshot, so the board shows one moment of the Library.
    let mut rows: Vec<(Photo, Views)> = lib.snapshot(|lib| {
        let mut rows = Vec::new();
        for &id in &a.photo_ids {
            match views(lib, id) {
                Ok(row) => rows.push(row),
                Err(e) => failed.add(id, None, e),
            }
        }
        Ok(rows)
    })?;
    if let Some(index) = a.face {
        rows.retain_mut(|(photo, cells)| {
            let found = cells.iter_mut().try_for_each(|(r, view)| {
                *view = Some(face_view(lib, photo, r, index)?);
                Ok(())
            });
            found.map_err(|e| failed.add(photo.id, None, e)).is_ok()
        });
    }
    failed.check(rows.is_empty())?;
    let shape = |photo: &Photo, (r, view): &(Recipe, Option<CloseUp>)| match view {
        Some(_) => 1.0,
        None => aspect(photo, r),
    };
    let shapes: Vec<f64> = rows
        .iter()
        .flat_map(|(p, cells)| cells.iter().map(move |c| shape(p, c)))
        .collect();
    let mean = shapes.iter().sum::<f64>() / shapes.len() as f64;
    let across = (rows.len() > 1 && edits.len() > 1).then_some(edits.len());
    let fits = match across {
        Some(n) => board::rows_that_fit(n, mean),
        None if rows.len() > 1 => {
            let mut n = rows.len();
            while n > 1 && board::arrange(n, mean, None).edge(mean) < board::MIN_CELL {
                n -= 1;
            }
            n
        }
        None => 1,
    };
    let not_shown: Vec<PhotoId> = rows.iter().skip(fits).map(|(p, _)| p.id).collect();
    rows.truncate(fits);
    let grid = board::arrange(rows.len() * edits.len(), mean, across);
    let jobs: Vec<Job> = rows
        .iter()
        .map(|(photo, cells)| Job {
            photo: photo.clone(),
            views: cells
                .iter()
                .map(|c| {
                    let edge = grid.edge(shape(photo, c));
                    (c.0.clone(), render::masks_for(lib, photo, &c.0), c.1, edge)
                })
                .collect(),
        })
        .collect();
    let mut cells = Vec::new();
    let mut light = Vec::new();
    let mut pending = std::collections::BTreeSet::new();
    for (job, done) in jobs.iter().zip(run(&jobs)) {
        let done = match done {
            Ok(done) => done,
            Err(e) => {
                failed.add(job.photo.id, None, e);
                continue;
            }
        };
        for (edit, done) in edits.iter().zip(done) {
            let (image, denoise) = done;
            if denoise == "pending" {
                pending.insert(job.photo.id);
            }
            let l = crate::signals::light(&image);
            let r = |v: f32| (v as f64 * 10.0).round() / 10.0;
            light.push(json!([
                job.photo.id,
                edit,
                r(l.mean),
                r(l.p1),
                r(l.p99),
                r(l.clipped_pct),
                r(l.crushed_pct),
                (l.warm as f64 * 100.0).round() / 100.0,
                (l.magenta as f64 * 100.0).round() / 100.0,
                denoise
            ]));
            cells.push(Cell {
                label: format!("{}  {edit}", job.photo.id),
                image,
            });
        }
    }
    failed.check(cells.is_empty())?;
    crate::denoise::queue_looked_at(lib, pending)?;
    let mut board_rows: Vec<Vec<Cell>> = Vec::new();
    for c in cells {
        match board_rows.last_mut() {
            Some(r) if r.len() < grid.across => r.push(c),
            _ => board_rows.push(vec![c]),
        }
    }
    let img = board::compose(&board_rows)?;
    Ok(vec![
        Part::Json(json!({
            "fields": ["photo_id", "edit", "luma_mean", "luma_p1", "luma_p99", "clipped_pct", "crushed_pct", "warm", "magenta", "denoise"],
            "cells": light, "not_shown": not_shown, "failed": failed.rows(), "width": img.width, "height": img.height,
        })),
        Part::Jpeg(board::encode(img)?),
    ])
}

/// One Photo's edits and where to look, before their size on the board is known.
type Views = Vec<(Recipe, Option<CloseUp>)>;

/// One Photo's cells: each edit with its Analysis, close up and long edge.
struct Job {
    photo: Photo,
    views: Vec<View>,
}
type View = (
    Recipe,
    Option<std::sync::Arc<crate::masks::Analysis>>,
    Option<CloseUp>,
    usize,
);
type Shown = (RgbImage, &'static str);

/// Render every job, two Photos at a time (each RAW holds a big mosaic while it decodes)
/// and one Photo's edits in turn, so they share its decode.
fn run(jobs: &[Job]) -> Vec<Result<Vec<Shown>>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, Result<Vec<Shown>>)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..2.min(jobs.len()))
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(job) = jobs.get(i) else { break };
                        out.push((i, job.views.iter().map(|v| show(&job.photo, v)).collect()));
                    }
                    out
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("proof worker"))
            .collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

fn show(photo: &Photo, (r, analysis, close, edge): &View) -> Result<Shown> {
    let want = match close {
        Some(c) => (*edge as f64 / c.size).ceil() as usize,
        None => *edge,
    };
    let develop = export::edges(photo, r, export::Size::long_edge(want)).1;
    let (img, denoise) = render::inspected_with(photo, r, develop, analysis.clone())?;
    let img = match close {
        Some(c) => cut(&img, *c),
        None => img,
    };
    Ok((board::shrink(&img, *edge), denoise))
}

/// Side of a 1:1 crop on the inspection board.
const DETAIL: usize = 500;
/// Close ups on the inspection board, faces and findings together.
const PANELS: usize = 4;
/// New Spots shown besides: what a removal left behind is only seen by looking.
const SPOTS: usize = 2;

/// One edit measured against another at full size, and the close ups worth showing.
struct Inspected {
    before: RgbImage,
    after: RgbImage,
    /// Both frames, [`edit_check::EDGE`] on the long edge.
    small: (RgbImage, RgbImage),
    /// Where to look, each with its label, never empty; the first `faces` are faces at 100%.
    panels: Vec<(CloseUp, String)>,
    faces: usize,
    info: Value,
}

impl CloseUp {
    /// Whether a place on `img` is well inside this view of it.
    fn shows(&self, img: &RgbImage, x: f64, y: f64) -> bool {
        let long = img.width.max(img.height) as f64;
        let away = |a: f64, b: f64, side: usize| (a - b).abs() * side as f64 / long;
        away(self.x, x, img.width).max(away(self.y, y, img.height)) < self.size * 0.35
    }
}

/// The Spots `after` has and `before` hasn't, largest first, each in the middle of a view
/// twice its size, 1:1 at the closest. Ones the crop leaves out are missing.
fn new_spots(
    photo: &Photo,
    after: &Recipe,
    before: &Recipe,
    img: &RgbImage,
) -> Vec<(CloseUp, String)> {
    let matrix = to_original(photo.width, photo.height, &after.crop);
    let (w, h) = (photo.width.max(1) as f64, photo.height.max(1) as f64);
    let long = img.width.max(img.height) as f64;
    let mut spots: Vec<(f64, CloseUp, String)> = after
        .spots
        .iter()
        .filter(|s| s.opacity > 0.0 && !before.spots.contains(s))
        .filter_map(|s| {
            let circle = [crate::masks::Dot {
                x: s.x,
                y: s.y,
                r: s.r,
            }];
            let dots = if s.dots.is_empty() {
                &circle[..]
            } else {
                &s.dots
            };
            let edge = |at: fn(&crate::masks::Dot) -> f64, side: f64| {
                let ends = |sign: f64| {
                    dots.iter()
                        .map(move |d| at(d) * side + sign * d.r * w.max(h))
                };
                (
                    ends(-1.0).fold(f64::MAX, f64::min),
                    ends(1.0).fold(f64::MIN, f64::max),
                )
            };
            let ((x0, x1), (y0, y1)) = (edge(|d| d.x, w), edge(|d| d.y, h));
            let (x, y) = to_visible(matrix, ((x0 + x1) / 2.0 / w, (y0 + y1) / 2.0 / h));
            let across = (x1 - x0).max(y1 - y0);
            let size = (2.0 * across).max(DETAIL as f64) / long;
            ((0.0..1.0).contains(&x) && (0.0..1.0).contains(&y)).then(|| {
                (
                    across,
                    CloseUp {
                        x,
                        y,
                        size: size.min(1.0),
                    },
                    s.id.clone(),
                )
            })
        })
        .collect();
    spots.sort_by(|a, b| b.0.total_cmp(&a.0));
    spots.into_iter().map(|(_, view, id)| (view, id)).collect()
}

fn native(img: &RgbImage, x: f64, y: f64) -> CloseUp {
    CloseUp {
        x,
        y,
        size: DETAIL as f64 / img.width.max(img.height) as f64,
    }
}

/// Photos looked at in one call: a frame and a close up each, four cells across at 1:1.
const MANY: usize = 8;
/// All of them fit even when each takes 15 s, on a Mac busy with Denoise; Claude's app gives
/// a call 240 s. One at a time: a look holds two full-size renders, which already use every
/// core (two at once was 13% faster for twice the memory, 2027-01-01).
const MANY_TIME: std::time::Duration = std::time::Duration::from_secs(150);

const DENOISE_PENDING: &str = "Denoise is still running, so the close ups show the noise it will take out. Don't raise Denoise for it: look again once it finishes.";

fn inspect_many(lib: &Library, ids: &[PhotoId], name: &str, other: &str) -> Result<Vec<Part>> {
    let start = std::time::Instant::now();
    let (mut rows, mut failed, mut cells) = (Vec::new(), Failed::default(), Vec::new());
    let mut looked = 0;
    for &id in ids.iter().take(MANY) {
        let each = start.elapsed() / looked.max(1);
        if looked > 0 && start.elapsed() + each > MANY_TIME {
            break;
        }
        looked += 1;
        let seen = match inspect(lib, id, name, other) {
            Ok(seen) => seen,
            Err(e) => {
                failed.add(id, None, e);
                continue;
            }
        };
        let (view, what) = seen.panels.get(seen.faces).unwrap_or(&seen.panels[0]);
        cells.push(Cell {
            label: format!("{id}  {name}"),
            image: board::shrink(&seen.small.1, DETAIL),
        });
        cells.push(Cell {
            label: format!("{id}  {what}"),
            image: board::shrink(&cut(&seen.after, *view), DETAIL),
        });
        let mut findings = seen.info["findings"].clone();
        for f in findings.as_array_mut().into_iter().flatten() {
            // Panels number a single Photo's board, not this one.
            f.as_object_mut().map(|f| f.remove("panel"));
        }
        let mut row = json!({ "photo_id": id, "findings": findings });
        for key in [
            "denoise_note",
            "simulated_blur",
            "local_with_no_area",
            "plan_check",
            "light_notes",
        ] {
            if !seen.info[key].is_null() {
                row[key] = seen.info[key].clone();
            }
        }
        rows.push(row);
    }
    let mut parts = vec![Part::Json(json!({
        "edit": name, "against": other, "photos": rows, "failed": failed.rows(), "left": ids[looked as usize..],
    }))];
    if !cells.is_empty() {
        let mut cells = cells.into_iter().peekable();
        let mut board_rows = Vec::new();
        while cells.peek().is_some() {
            board_rows.push(cells.by_ref().take(4).collect());
        }
        parts.push(Part::Jpeg(board::encode(board::compose(&board_rows)?)?));
    }
    Ok(parts)
}

fn inspect_edit(lib: &Library, id: PhotoId, name: &str, other: &str) -> Result<Vec<Part>> {
    let seen = inspect(lib, id, name, other)?;
    let (small_b, small_a) = &seen.small;
    let shape = small_a.width as f64 / small_a.height.max(1) as f64;
    let half = board::MAX_EDGE / 2 - 12;
    let frame = |w: usize, h: usize| (w as f64).min(h as f64 * shape).max(1.0);
    let w = frame(half, if seen.panels.len() > 2 { 880 } else { 1400 });
    let fit = w.max(w / shape) as usize;
    let top = board::compose(&[vec![
        Cell {
            label: format!("{id}  {other}"),
            image: board::shrink(small_b, fit),
        },
        Cell {
            label: format!("{id}  {name}"),
            image: board::shrink(small_a, fit),
        },
    ]])?;
    let mut crops = seen
        .panels
        .iter()
        .enumerate()
        .flat_map(|(i, (view, what))| {
            let cell = |img: &RgbImage, side: &str| Cell {
                label: format!("{}  {what}: {side}", i + 1),
                image: board::shrink(&cut(img, *view), DETAIL),
            };
            [cell(&seen.before, other), cell(&seen.after, name)]
        })
        .collect::<Vec<_>>()
        .into_iter()
        .peekable();
    let mut rows = Vec::new();
    while crops.peek().is_some() {
        rows.push(crops.by_ref().take(4).collect());
    }
    // The frame's row is two wide and the close ups four: draw them apart, then stack.
    let img = if rows.is_empty() {
        top
    } else {
        board::stack(top, board::compose(&rows)?)
    };
    let mut info = seen.info;
    info["width"] = json!(img.width);
    info["height"] = json!(img.height);
    Ok(vec![Part::Json(info), Part::Jpeg(board::encode(img)?)])
}

fn inspect(lib: &Library, id: PhotoId, name: &str, other: &str) -> Result<Inspected> {
    let (photo, after, mut before) = lib.snapshot(|lib| {
        let photo = lib.find_photo(id)?;
        let after = edit_named(lib, &photo, name)?;
        let before = edit_named(lib, &photo, other)?;
        Ok((photo, after, before))
    })?;
    // The same framing and lens geometry (Upright, distortion, lens corrections), so the two
    // line up pixel for pixel; and the same noise reduction and
    // film grain, so a cleaner file isn't mistaken for smoothed skin, or grain for noise.
    before.crop = after.crop;
    if let Some(lens) = after.global.other.get("lensCorrections") {
        before
            .global
            .other
            .insert("lensCorrections".into(), lens.clone());
    } else {
        before.global.other.remove("lensCorrections");
    }
    for key in [
        "upright",
        "distortion",
        "denoise",
        "noise",
        "colorNoise",
        "grain",
        "grainSize",
        "grainRoughness",
    ] {
        before.set(key, after.global.more(key), false)?;
    }
    let faces = faces_on(lib, &photo, &after)?;
    let draw = |r: &Recipe| render::inspected(lib, &photo, r, None);
    let ((img_a, denoise), (img_b, _)) = (draw(&after)?, draw(&before)?);
    if denoise == "pending" {
        crate::denoise::queue_looked_at(lib, [photo.id])?;
    }
    let (small_a, small_b) = (
        board::shrink(&img_a, edit_check::EDGE),
        board::shrink(&img_b, edit_check::EDGE),
    );
    let (layers, people) = layers_on(lib, &photo, &after, &small_a)?;
    let pair = Pair::new(&small_b, &small_a)?;
    let mut findings = pair.findings(&layers, 2);
    if people.iter().any(|p| *p > 0.5) {
        let plain = draw(&Recipe {
            local: Vec::new(),
            ..after.clone()
        })?;
        let plain = board::shrink(&plain.0, edit_check::EDGE);
        findings.extend(edit_check::cut_outs(&plain, &small_a, &people, &layers));
    }
    let long = img_a.width.max(img_a.height) as f64;
    // Close ups worth showing: every kind of finding, the biggest faces, more findings.
    let mut panels: Vec<(CloseUp, String)> = Vec::new();
    let mut face_rows = Vec::new();
    let mut by_size: Vec<&FaceBox> = faces.iter().collect();
    by_size.sort_by(|a, b| (b.w * b.h).total_cmp(&(a.w * a.h)));
    for (rank, f) in by_size.iter().enumerate() {
        let (cx, cy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
        let mut row = json!({ "face": f.index });
        if let Some(c) = pair.face(f) {
            row["before"] = json!(c.before);
            row["after"] = json!(c.after);
        }
        // Skin at 1:1, from the middle of the face, no bigger than the face.
        let side = (f.w * img_a.width as f64)
            .min(f.h * img_a.height as f64)
            .min(DETAIL as f64);
        let skin = CloseUp {
            x: cx,
            y: cy,
            size: side / long,
        };
        if let Some(kept) = edit_check::detail_kept(&cut(&img_b, skin), &cut(&img_a, skin)) {
            row["detail_kept"] = json!(kept);
            if kept < edit_check::SMOOTHED {
                findings.push(Finding {
                    kind: Kind::LostTexture,
                    x: cx,
                    y: cy,
                    amount: kept,
                    local_id: None,
                    note: format!(
                        "face {} kept {:.0}% of its fine detail",
                        f.index,
                        kept * 100.0
                    ),
                });
            }
        }
        if rank < 2 {
            row["panel"] = json!(panels.len() + 1);
            let when = if denoise == "pending" {
                ", before Denoise"
            } else {
                ""
            };
            panels.push((
                native(&img_a, cx, cy),
                format!("face {}, 100%{when}", f.index),
            ));
        }
        face_rows.push(row);
    }
    let on_faces = panels.len();
    let spots = new_spots(&photo, &after, &before, &img_a);
    let mut found: Vec<(f64, f64, usize)> = Vec::new();
    let mut spot_rows = Vec::new();
    for (view, id) in spots.iter().take(SPOTS) {
        panels.push((*view, format!("Spot {id}")));
        spot_rows.push(json!({ "id": id, "panel": panels.len() }));
    }
    let most = PANELS + spot_rows.len();
    let mut shown: Vec<Kind> = Vec::new();
    findings.sort_by_key(|f| match f.kind {
        Kind::CutOut => 0,
        Kind::Seam | Kind::Halo | Kind::LostTexture => 1,
        _ => 2,
    });
    for repeat in [false, true] {
        for f in &findings {
            if shown.contains(&f.kind) != repeat {
                continue;
            }
            // Already on the board as a face.
            if f.kind == Kind::LostTexture {
                continue;
            }
            // One close up shows everything that is in it.
            let here = panels
                .iter()
                .skip(on_faces)
                .position(|(v, _)| v.shows(&img_a, f.x, f.y));
            if let Some(i) = here {
                found.push((f.x, f.y, on_faces + i + 1));
                continue;
            }
            if panels.len() >= most {
                continue;
            }
            shown.push(f.kind);
            let kind = to_json(f.kind)?;
            let what = kind.as_str().unwrap_or("finding").replace('_', " ");
            panels.push((
                CloseUp {
                    x: f.x,
                    y: f.y,
                    size: 0.16,
                },
                what,
            ));
            found.push((f.x, f.y, panels.len()));
        }
    }
    if panels.is_empty() {
        let (x, y) = edit_check::busiest(&small_a, DETAIL as f64 / long);
        panels.push((native(&img_a, x, y), "busiest spot, 100%".to_string()));
    }
    let findings: Vec<Value> = findings
        .iter()
        .map(|f| {
            let mut v = to_json(f)?;
            if let Some((_, _, n)) = found.iter().find(|(x, y, _)| *x == f.x && *y == f.y) {
                v["panel"] = json!(n);
            }
            Ok(v)
        })
        .collect::<Result<_>>()?;
    let layer_rows: Vec<Value> = layers
        .iter()
        .filter_map(|l| {
            let mut v = to_json(pair.layer(l)?).ok()?;
            v["id"] = json!(l.id);
            v["name"] = json!(l.name);
            Some(v)
        })
        .collect();
    let empty: Vec<&str> = layers
        .iter()
        .filter(|l| pair.layer(l).is_none())
        .map(|l| l.id.as_str())
        .collect();
    let mut info = json!({
        "photo_id": photo.id, "edit": name, "against": other,
        "findings": findings, "faces": face_rows, "local": layer_rows,
        "light": crate::signals::light(&small_a).line(), "light_before": crate::signals::light(&small_b).line(),
        "denoise": denoise,
    });
    if denoise == "pending" {
        // The New Year's Eve check, 2027-01-01: noisy close ups read as a reason to raise it.
        info["denoise_note"] = json!(DENOISE_PENDING);
    }
    // What the light does now, and where it departs from the Draft's plan.
    let reading = crate::light_read::read(&small_a, &faces);
    if let Some(plan) = lib.draft(photo.id, name).ok().and_then(|d| d.plan) {
        let check = super::reading::plan_check(&plan, &reading);
        if !check.is_empty() {
            info["plan_check"] = json!(check);
        }
    }
    if !reading.notes.is_empty() {
        info["light_notes"] = json!(reading.notes);
    }
    if !empty.is_empty() {
        info["local_with_no_area"] = json!(empty);
    }
    if !spot_rows.is_empty() {
        info["spots"] = json!(spot_rows);
        if spots.len() > SPOTS {
            info["spots_not_shown"] = json!(spots.len() - SPOTS);
        }
    }
    if after.lens_blur.active() {
        info["simulated_blur"] = json!(after.lens_blur.amount);
    }
    lib.record_inspection(photo.id, &after, &info["findings"])?;
    Ok(Inspected {
        before: img_b,
        after: img_a,
        small: (small_b, small_a),
        panels,
        faces: on_faces,
        info,
    })
}

/// Each active local adjustment's weight on the visible frame, the size of `frame`, and how
/// much of a person is where (empty without local adjustments).
fn layers_on(
    lib: &Library,
    photo: &Photo,
    r: &Recipe,
    frame: &RgbImage,
) -> Result<(Vec<Layer>, Vec<f32>)> {
    let active: Vec<&Local> = r
        .local
        .iter()
        .filter(|l| {
            !l.hidden
                && l.amount != Some(0.0)
                && l.opacity != Some(0.0)
                && l.adjust != Default::default()
        })
        .collect();
    if active.is_empty() {
        return Ok(Default::default());
    }
    // Masks are drawn on the whole frame before any local adjustment, then cropped.
    let whole = Recipe {
        crop: Default::default(),
        local: Vec::new(),
        ..r.clone()
    };
    let img = render::render_in(lib, photo, &whole, Some(1024))?;
    let subject = Mask::new(Shape::Subject);
    let masks: Vec<&Mask> = active.iter().map(|l| &l.mask).chain([&subject]).collect();
    let mut planes = weights(lib, photo, &img, &masks)?;
    let [a, b, c, d, tx, ty] = to_original(photo.width, photo.height, &r.crop);
    let (w, h) = (frame.width, frame.height);
    let on_frame = |plane: &[f32]| -> Vec<f32> {
        (0..w * h)
            .into_par_iter()
            .map(|i| {
                let u = ((i % w) as f64 + 0.5) / w as f64;
                let v = ((i / w) as f64 + 0.5) / h as f64;
                let x = ((a * u + c * v + tx) * img.width as f64) as usize;
                let y = ((b * u + d * v + ty) * img.height as f64) as usize;
                plane[y.min(img.height - 1) * img.width + x.min(img.width - 1)]
            })
            .collect()
    };
    let people = on_frame(&planes.pop().unwrap_or_default());
    let layers = active
        .into_iter()
        .zip(&planes)
        .map(|(l, plane)| Layer {
            id: l.id.clone(),
            name: if l.name.is_empty() {
                l.id.clone()
            } else {
                l.name.clone()
            },
            plane: on_frame(plane),
        })
        .collect();
    Ok((layers, people))
}
