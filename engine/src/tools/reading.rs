//! Light readings and References: the numbers an AI editor needs to see what a small preview
//! hides (a wall brighter than every face, a fifth of the frame near white), and the
//! photographers the person loves kept as targets to edit toward. See `crate::light_read` and
//! `crate::references`.

use super::drafts::{edit_named, faces_on};
use super::*;
use crate::board::{self, Cell};
use crate::library::Plan;
use crate::light_read::{self, Reading, Targets};
use crate::references::{self, Reference};

/// Photos one call reads: each is one render at the checks' size.
const MOST: usize = 12;

pub(super) fn specs() -> Vec<ToolSpec> {
    let ids =
        json!({ "type": "array", "items": { "type": "integer" }, "minItems": 1, "maxItems": MOST });
    let name = json!({ "type": "string" });
    vec![
        ToolSpec {
            name: "read_light",
            description: "What an edit's light does, measured on the render, where a preview can't show it: the frame's middle and brightest lightness (L*, 0-100), how much is near white, each face's lightness and which side its light comes from, and areas brighter than every face (rivals) with where they are. prescribe lists the techniques the Photo calls for, each with why, a start and what to check. \
With a Draft as edit, also checks it against its plan. With reference (or a plan that names one), the gaps to that Reference and whole-frame settings toward it. Read before you plan, and again before you show anyone.",
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "additionalProperties": false, "properties": {
                "photo_ids": ids,
                "edit": { "type": "string", "description": "A Draft, saved (default), original or \"version 3\"" },
                "reference": name } }),
            read_only: true,
        },
        ToolSpec {
            name: "fit_reference",
            description: "Whole-frame settings that bring each Photo's light and color into a Reference's range, worked out by rendering and measuring each Photo (twice), so a dark kitchen and a white wall get different numbers. Returns set (relative: pass it to save_draft with relative true), the reading after, and the gaps left, which are usually for the plan's wide falloffs. Saves nothing.",
            input_schema: json!({ "type": "object", "required": ["photo_ids", "reference"], "additionalProperties": false, "properties": {
                "photo_ids": ids, "reference": name,
                "from": { "type": "string", "description": "A Draft, saved (default) or original" } } }),
            read_only: true,
        },
        ToolSpec {
            name: "list_references",
            description: "The person's References: pictures they love, kept as a playbook. Each has a note in their words and the range its pictures keep: middle and brightest lightness, share near white, tone spread, color strength, how many colors, and how far faces sit above the room.",
            input_schema: json!({ "type": "object", "additionalProperties": false, "properties": {} }),
            read_only: true,
        },
        ToolSpec {
            name: "show_reference",
            description: "See a Reference's pictures on one board, with its note and range.",
            input_schema: json!({ "type": "object", "required": ["name"], "additionalProperties": false, "properties": { "name": name } }),
            read_only: true,
        },
        ToolSpec {
            name: "add_reference",
            description: "Keep pictures the person loves as a Reference, measured: 4 to 10 that share a look work best. paths are picture files on this Mac (JPEG, PNG, TIFF, HEIC); Argus keeps its own copies. The same name replaces it. Only with the person's pictures and words: ask whose work it is and what they love in it, and put that in note.",
            input_schema: json!({ "type": "object", "required": ["name", "paths"], "additionalProperties": false, "properties": {
                "name": name, "note": { "type": "string" },
                "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 24 } } }),
            read_only: false,
        },
        ToolSpec {
            name: "remove_reference",
            description: "Forget a Reference and its kept pictures. Edits made toward it stay.",
            input_schema: json!({ "type": "object", "required": ["name"], "additionalProperties": false, "properties": { "name": name } }),
            read_only: false,
        },
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadLight {
    photo_ids: Vec<PhotoId>,
    edit: Option<String>,
    reference: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FitReference {
    photo_ids: Vec<PhotoId>,
    reference: String,
    from: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddReference {
    name: String,
    #[serde(default)]
    note: String,
    paths: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    name: String,
}

impl Tools {
    pub(super) fn call_reading(
        &self,
        name: &str,
        args: Value,
        lib: Library,
        _batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "read_light" => {
                let a: ReadLight = parse(args)?;
                let (ids, edit) = (a.photo_ids.clone(), a.edit.clone());
                let parts = read_light(&lib, a)?;
                Ok(super::drafts::saved_hint(
                    &lib,
                    &ids,
                    edit.as_deref(),
                    parts,
                ))
            }
            "fit_reference" => fit_reference(&lib, parse(args)?),
            "list_references" => {
                let refs: Vec<Value> = references::list(&lib)?
                    .iter()
                    .map(|r| json!({ "name": r.name, "note": r.note, "pictures": r.pictures.len(), "targets": r.targets }))
                    .collect();
                one(json!({ "references": refs }))
            }
            "show_reference" => {
                let a: Named = parse(args)?;
                let r = references::find(&lib, &a.name)?;
                let cells: Vec<Cell> = references::pictures(&lib, &r)?
                    .iter()
                    .enumerate()
                    .map(|(i, img)| Cell {
                        label: format!("{}  {}", r.name, i + 1),
                        image: board::shrink(img, 480),
                    })
                    .collect();
                let mut cells = cells.into_iter().peekable();
                let mut rows = Vec::new();
                while cells.peek().is_some() {
                    rows.push(cells.by_ref().take(4).collect());
                }
                Ok(vec![
                    Part::Json(
                        json!({ "name": r.name, "note": r.note, "targets": r.targets, "readings": r.readings }),
                    ),
                    Part::Jpeg(board::encode(board::compose(&rows)?)?),
                ])
            }
            "add_reference" => {
                let a: AddReference = parse(args)?;
                let paths: Vec<PathBuf> = a.paths.iter().map(|p| export::expand_home(p)).collect();
                let r = references::add(&lib, &a.name, &a.note, &paths)?;
                one(
                    json!({ "name": r.name, "pictures": r.pictures.len(), "targets": r.targets, "readings": r.readings }),
                )
            }
            "remove_reference" => {
                let a: Named = parse(args)?;
                references::remove(&lib, &a.name)?;
                one(json!({ "removed": a.name }))
            }
            other => Err(unknown_tool(other)),
        }
    }
}

/// Render one edit of a Photo at the checks' size and read its light.
fn reading_of(lib: &Library, photo: &Photo, r: &Recipe) -> Result<Reading> {
    Ok(read_with_image(lib, photo, r)?.0)
}

fn read_with_image(lib: &Library, photo: &Photo, r: &Recipe) -> Result<(Reading, crate::RgbImage)> {
    let (img, _) = render::inspected(lib, photo, r, Some(crate::edit_check::EDGE))?;
    Ok((light_read::read(&img, &faces_on(lib, photo, r)?), img))
}

/// The techniques a Photo's edit calls for (Prescription): the reading, plus what the
/// Analysis, the level Fact and the distraction finder measure on the same render.
fn prescribe_for(
    lib: &Library,
    photo: &Photo,
    r: &Recipe,
    reading: &Reading,
    img: &crate::RgbImage,
) -> Result<Vec<crate::prescribe::Prescription>> {
    let analysis = render::analysis_with(lib, photo, true)?;
    let cover = analysis.coverage();
    let depth_spread = analysis.depth.as_ref().map(|d| {
        let mut v = d.plane.clone();
        v.sort_by(f32::total_cmp);
        let at = |q: f32| v[((v.len() - 1) as f32 * q) as usize];
        if v.is_empty() {
            0.0
        } else {
            at(0.9) - at(0.1)
        }
    });
    use crate::analyzers::level;
    let lean = crate::analyzers::facts(lib, photo, &["level"]).ok();
    let lean = lean.as_ref().and_then(|f| f.get("level"));
    let turn = lean.and_then(level::turn).filter(|_| r.crop.angle == 0.0);
    let keystone = lean
        .and_then(level::keystone)
        .filter(|_| r.global.more(crate::upright::SLIDER) == 0.0);
    let (w, h) = (img.width, img.height);
    let floats: Vec<f32> = img.data.iter().map(|&b| b as f32 / 255.0).collect();
    let distractions = crate::quiet::find(&floats, w, h, Some(&analysis), 3);
    let facts = crate::prescribe::Facts {
        reading: Some(reading),
        iso: photo.exposure.iso,
        faces: cover.faces,
        face_width: analysis.faces.iter().map(|f| f.w).reduce(f32::max),
        people: cover.people,
        sky: cover.sky,
        depth_spread,
        turn,
        keystone,
        distractions: &distractions,
        set: Some(&r.global),
    };
    Ok(crate::prescribe::prescribe(&facts))
}

/// Where a reading departs from the plan it was made to: places to look, not verdicts.
pub(super) fn plan_check(plan: &Plan, r: &Reading) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(m) = plan.middle {
        if (r.middle - m).abs() > 6.0 {
            out.push(format!(
                "The plan puts the frame's middle at {m}; it sits at {}.",
                r.middle
            ));
        }
    }
    if let Some(v) = r.rivals.first() {
        out.push(format!(
            "The plan has {:?} leading, but an area at the {} ({}% of the frame) is brighter than every face.",
            plan.leads, v.place, v.covers
        ));
    }
    out
}

fn targets_named(lib: &Library, name: Option<&str>) -> Result<Option<(String, Targets)>> {
    Ok(match name {
        Some(n) => {
            let r: Reference = references::find(lib, n)?;
            Some((r.name, r.targets))
        }
        None => None,
    })
}

fn read_light(lib: &Library, a: ReadLight) -> Result<Vec<Part>> {
    if a.photo_ids.len() > MOST {
        return Err(Error(format!("read up to {MOST} Photos a call")));
    }
    let edit = a.edit.as_deref().unwrap_or("saved").trim().to_string();
    let asked = targets_named(lib, a.reference.as_deref())?;
    let (mut rows, mut failed) = (Vec::new(), Vec::new());
    for &id in &a.photo_ids {
        let row = (|| -> Result<Value> {
            let photo = lib.find_photo(id)?;
            let recipe = edit_named(lib, &photo, &edit)?;
            let (reading, img) = read_with_image(lib, &photo, &recipe)?;
            let plan = lib.draft(id, &edit).ok().and_then(|d| d.plan);
            let mut row = json!({ "photo_id": id, "light": reading });
            match prescribe_for(lib, &photo, &recipe, &reading, &img) {
                Ok(p) => row["prescribe"] = json!(p),
                Err(e) => row["prescribe_error"] = json!(e.to_string()),
            }
            let targets = match (&asked, plan.as_ref().and_then(|p| p.reference.as_deref())) {
                (Some(t), _) => Some(t.clone()),
                (None, Some(n)) => targets_named(lib, Some(n))?,
                _ => None,
            };
            if let Some(p) = &plan {
                row["plan"] = json!(p);
                row["plan_check"] = json!(plan_check(p, &reading));
            }
            if let Some((name, t)) = targets {
                row["reference"] = json!(name);
                row["gaps"] = json!(light_read::gaps(&reading, &t));
                row["toward"] = json!(light_read::toward(&reading, &t)
                    .into_iter()
                    .collect::<BTreeMap<_, _>>());
            }
            Ok(row)
        })();
        match row {
            Ok(r) => rows.push(r),
            Err(e) => failed.push(json!({ "photo_id": id, "error": e.to_string() })),
        }
    }
    if rows.is_empty() {
        if let Some(f) = failed.first() {
            return Err(Error(f["error"].as_str().unwrap_or("nothing read").into()));
        }
    }
    one(json!({ "edit": edit, "photos": rows, "failed": failed,
        "scale": "L* 0 black to 100 white; very_bright is percent of the frame at 85+; across and down are stops, + right and lower half brighter" }))
}

fn fit_reference(lib: &Library, a: FitReference) -> Result<Vec<Part>> {
    if a.photo_ids.len() > MOST {
        return Err(Error(format!("fit up to {MOST} Photos a call")));
    }
    let r = references::find(lib, &a.reference)?;
    let t = &r.targets;
    let from = a.from.as_deref().unwrap_or("saved").trim().to_string();
    let (mut rows, mut failed) = (Vec::new(), Vec::new());
    for &id in &a.photo_ids {
        let row = (|| -> Result<Value> {
            let photo = lib.find_photo(id)?;
            let base = edit_named(lib, &photo, &from)?;
            let before = reading_of(lib, &photo, &base)?;
            let mut set: BTreeMap<String, Value> = light_read::toward(&before, t)
                .into_iter()
                .map(|(k, v)| (k.to_string(), json!(v)))
                .collect();
            let try_set = |set: &BTreeMap<String, Value>| -> Result<Reading> {
                let mut r = base.clone();
                settings::put(lib, &photo, &mut r, set, true)?;
                r.global = r.global.clamped();
                reading_of(lib, &photo, &r)
            };
            let mut after = try_set(&set)?;
            // Tone curves bend the stops: one more step on exposure, measured.
            let want = t.middle.typical.clamp(t.middle.low, t.middle.high);
            if (after.middle - want).abs() > 3.0 {
                let ev = set.get("exposure").and_then(Value::as_f64).unwrap_or(0.0);
                let more = light_read::stops(after.middle, want);
                let ev = ((ev + more) * 100.0).round() / 100.0;
                set.insert("exposure".into(), json!(ev.clamp(-3.0, 3.0)));
                after = try_set(&set)?;
            }
            Ok(json!({ "photo_id": id, "set": set, "relative": true,
                "before": { "middle": before.middle, "brightest": before.brightest, "very_bright": before.very_bright, "spread": before.spread, "color": before.color },
                "after": after,
                "gaps_left": light_read::gaps(&after, t) }))
        })();
        match row {
            Ok(r) => rows.push(r),
            Err(e) => failed.push(json!({ "photo_id": id, "error": e.to_string() })),
        }
    }
    if rows.is_empty() {
        if let Some(f) = failed.first() {
            return Err(Error(
                f["error"].as_str().unwrap_or("nothing fitted").into(),
            ));
        }
    }
    one(
        json!({ "reference": r.name, "note": r.note, "targets": r.targets, "from": from, "photos": rows, "failed": failed }),
    )
}
