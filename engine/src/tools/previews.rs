//! The app and the assistant share the same per-frame proposals.
//! JPEGs travel separately from the legend for image-aware clients.
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyPreviewArgs {
    change: crate::apply_preview::Change,
    photo_ids: Vec<PhotoId>,
    long_edge: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FramingArgs {
    photo_ids: Vec<PhotoId>,
    /// Also propose punch-ins; straighten only when left out.
    #[serde(default)]
    crop: bool,
    /// Render each proposal this big; only the proposals when left out.
    long_edge: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShootLookArgs {
    hero_id: PhotoId,
    /// The hero's Recipe as it stands on screen; its saved one when left out.
    recipe: Option<Value>,
    /// Which frames; every frame of the Shoot that isn't a Reject when left out.
    photo_ids: Option<Vec<PhotoId>>,
    /// Render each frame this big; only the match when left out.
    long_edge: Option<u32>,
}

pub(super) fn specs() -> Vec<ToolSpec> {
    let ids = json!({"type":"array","items":{"type":"integer"},"minItems":1});
    let edge = json!({"type":"integer","minimum":64,"maximum":crate::auto::MEASURE_EDGE});
    vec![
        inspection::export_spec(),
        ToolSpec{
            name:"denoise_status", description:"Denoise base availability (half or full), active job and progress. Check before judging noise.",
            input_schema:json!({"type":"object","required":["photo_id"],"properties":{"photo_id":{"type":"integer"}}}),
            read_only:true,
        },
        ToolSpec{
            name:"face_crops", description:"Original preview crops for face comparisons, indexed by photo_id and zero-based face number. Use render_photo with face for edited 1:1 detail.",
            input_schema:json!({"type":"object","required":["faces"],"properties":{
                "faces":{"type":"array","items":{"type":"object","required":["photo_id","face"],"properties":{"photo_id":{"type":"integer"},"face":{"type":"integer","minimum":0}}},"minItems":1,"maxItems":30},
                "edge":{"type":"integer","minimum":32,"maximum":512}}}),
            read_only:true,
        },
        ToolSpec{
            name:"apply_preview",description:"Preview Auto or Paste before saving. change is {kind: auto}, {kind: paste, from, groups?}, {kind: sync_look, from} or {kind: recipes, recipes: {photo_id: Recipe}}. image_index counts JPEGs from zero.",
            input_schema:json!({"type":"object","required":["photo_ids","change"],"properties":{
                "photo_ids":ids,"change":{"type":"object"},"long_edge":edge}}),
            read_only:true,
        },
        ToolSpec{
            name:"shoot_look_preview",description:"Preview the hero's match on selected Photos. Check exceptions before apply_shoot_look. Include long_edge for JPEGs indexed from zero.",
            input_schema:json!({"type":"object","required":["hero_id"],"properties":{
                "hero_id":{"type":"integer"},"recipe":{"type":"object"},"photo_ids":ids,"long_edge":edge}}),
            read_only:true,
        },
        ToolSpec{
            name:"framing_preview",description:"Preview Crop & straighten without saving. Include long_edge for JPEGs indexed from zero.",
            input_schema:json!({"type":"object","required":["photo_ids"],"properties":{
                "photo_ids":ids,"crop":{"type":"boolean"},"long_edge":edge}}),
            read_only:true,
        },
    ]
}

impl Tools {
    pub(super) fn call_preview(
        &self,
        name: &str,
        args: Value,
        lib: Library,
        _batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        let start = std::time::Instant::now();
        let mut images = vec![];
        let mut info = json!({});
        let mut tile = |mut v: Value, jpeg: Option<Vec<u8>>| {
            if let Some(bytes) = jpeg {
                v["image_index"] = json!(images.len());
                images.push(Part::Jpeg(bytes));
            }
            v
        };
        let size = |edge: u32| edge.clamp(64, crate::auto::MEASURE_EDGE as u32) as usize;
        let frames: Vec<Value> = match name {
            "inspect_export" => return inspection::inspect_export(&lib, args),
            "denoise_status" => return denoise_status(&lib, parse(args)?),
            "face_crops" => return face_crops(&lib, parse(args)?),
            "shoot_look_preview" => {
                let a: ShootLookArgs = parse(args)?;
                let hero = lib.find_photo(a.hero_id)?;
                let recipe = match a.recipe {
                    Some(v) => Recipe::from_value(&v)?,
                    None => lib.current_recipe(hero.id)?,
                };
                let ids = match a.photo_ids {
                    Some(ids) => ids,
                    None => lib
                        .shoot_photos(hero.shoot_id)?
                        .into_iter()
                        .filter(|p| p.verdict != Verdict::Reject)
                        .map(|p| p.id)
                        .collect(),
                };
                let pv =
                    crate::shoot_look::preview(&lib, &hero, &recipe, &ids, a.long_edge.map(size))?;
                info = json!({"hero_id":pv.hero_id,"anchors":pv.anchors});
                pv.frames
                    .into_iter()
                    .map(|f| tile(json!(f), f.jpeg))
                    .collect()
            }
            "apply_preview" => {
                let a: ApplyPreviewArgs = parse(args)?;
                crate::apply_preview::preview(
                    &lib,
                    &a.change,
                    &a.photo_ids,
                    size(a.long_edge.unwrap_or(224)),
                )?
                .into_iter()
                .map(|f| tile(json!(f), f.jpeg))
                .collect()
            }
            "framing_preview" => {
                let a: FramingArgs = parse(args)?;
                crate::framing::propose(&lib, &a.photo_ids, a.crop, a.long_edge.map(size))?
                    .into_iter()
                    .map(|f| tile(json!(f), f.jpeg))
                    .collect()
            }
            _ => return Err(unknown_tool(name)),
        };
        info["ms"] = json!(start.elapsed().as_millis() as u64);
        info["frames"] = Value::Array(frames);
        images.insert(0, Part::Json(info));
        Ok(images)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Faces {
    faces: Vec<crate::library::FaceRef>,
    edge: Option<u32>,
}

fn face_crops(lib: &Library, a: Faces) -> Result<Vec<Part>> {
    if a.faces.is_empty() || a.faces.len() > 30 {
        return Err(Error("Choose 1 to 30 faces".into()));
    }
    let paths = crate::people::face_crops(lib, &a.faces, a.edge.unwrap_or(160))?;
    let mut out = vec![];
    let mut frames = vec![];
    for face in a.faces {
        let mut item = json!(face);
        if let Some(Some(path)) = paths.get(&format!("{}-{}", face.photo_id, face.face)) {
            let bytes = std::fs::read(lib.root().join(path))
                .map_err(|e| Error(format!("Read face preview: {e}")))?;
            item["image_index"] = json!(out.len());
            out.push(Part::Jpeg(bytes));
        } else {
            item["error"] = json!("No such face");
        }
        frames.push(item);
    }
    out.insert(
        0,
        Part::Json(json!({"source":"original_preview","frames":frames})),
    );
    Ok(out)
}

fn denoise_status(lib: &Library, a: PhotoArg) -> Result<Vec<Part>> {
    let photo = lib.find_photo(a.photo_id)?;
    // The bases in the order they are made: view size, half (a zoom's), full. The one
    // running, else the first one waiting.
    let mut jobs = Vec::new();
    for key in [
        format!("denoise:{}", photo.id),
        crate::denoise::half_key(photo.id),
        format!("denoise_full:{}", photo.id),
    ] {
        jobs.extend(lib.active_job(&key)?);
    }
    let at = jobs
        .iter()
        .position(|j| j.status == crate::library::JobStatus::Running)
        .unwrap_or(0);
    let job = (!jobs.is_empty()).then(|| jobs.swap_remove(at));
    let job = match job {
        Some(j) => {
            let ran = lib.job_elapsed_seconds(j.id)?.unwrap_or(0.);
            let eta = (j.done > 0 && j.total > j.done)
                .then(|| ran * (j.total - j.done) as f64 / j.done as f64);
            json!({"id":j.id,"status":j.status,"full":j.kind=="denoise_full","done":j.done,"total":j.total,"eta_s":eta})
        }
        None => Value::Null,
    };
    one(json!({"raw":crate::denoise::base_file(&photo).is_some(),
        "ready":crate::denoise::ready(&photo).is_some(),"half":crate::denoise::half_file(&photo).is_some_and(|f| f.is_file()),"full":crate::denoise::full_ready(&photo).is_some(),"job":job}))
}
