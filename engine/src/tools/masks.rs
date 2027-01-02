//! Photo analysis, Mask and Spot (Heal and Clone) tools.

use super::*;

pub(super) fn specs() -> Vec<ToolSpec> {
    let id = json!({ "type": "integer" });
    let ids = json!({ "type": "array", "items": { "type": "integer" }, "minItems": 1 });
    vec![
        ToolSpec {
            name: "analyze_photo",
            description: "What the local specialist models see in a Photo: its faces (numbered from 0, left to right, with boxes as 0..1 of the image, and per face whether the eyes are closed and how sharp they are: focus about 1 = as sharp as anything in the frame, under 0.25 = soft), how much of the frame is people, skin, hair and sky, and its sharpness, brightness and clipping. Use it before targeting one face, checking a Photo has sky, or judging focus and blinks. A second or two the first time, then cached.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": { "photo_id": id } }),
            read_only: true,
        },
        ToolSpec {
            name: "add_mask",
            description: ADD_MASK_DOC,
            input_schema: json!({ "type": "object", "required": ["photo_ids", "mask", "adjust"], "properties": { "expected":{"type":"object","description":"Use revisions from review_selection."},
                "photo_ids": ids,
                "mask": { "type": "object", "description": MASK_KINDS },
                "adjust": { "type": "object", "additionalProperties": { "type": "number" },
                    "description": "Slider deltas inside the Mask, same paths and units as edit_recipe, e.g. {\"exposure\": -0.3, \"highlights\": -20}" },
                "name": { "type": "string", "description": "Shown to the person, e.g. \"Sky\" or \"Her face\"" },
                "amount": { "type": "number", "description": "Lightroom's Mask Amount, 0..200 percent (default 100): scales the whole adjustment" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "edit_mask",
            description: "Change one local adjustment (a layer in Deep mode): its sliders (set, same paths as edit_recipe; relative adds), its Amount (0..200, Lightroom's), its Mask, its name, or how it layers: opacity (0..100), blend (normal, multiply, screen, overlay, softLight, luminosity, color), hidden, group (a group name; empty string ungroups). Ids are in read_recipe's local list.",
            input_schema: json!({ "type": "object", "required": ["photo_id", "local_id"], "properties": { "expected":{"type":"object","description":"Use revisions from review_selection."},
                "photo_id": id, "local_id": { "type": "string" },
                "set": { "type": "object", "additionalProperties": { "type": "number" } },
                "relative": { "type": "boolean" },
                "mask": { "type": "object", "description": "Replaces the Mask" },
                "name": { "type": "string" },
                "amount": { "type": "number", "description": "0..200 percent, 100 is the sliders as set" },
                "opacity": { "type": "number", "description": "0..100 percent: how much of the finished layer shows" },
                "blend": { "type": "string", "enum": ["normal", "multiply", "screen", "overlay", "softLight", "luminosity", "color"],
                    "description": "luminosity keeps a tone move from shifting colour; color changes colour only" },
                "hidden": { "type": "boolean" },
                "group": { "type": "string", "description": "Folds the layer into this group; empty string ungroups" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "remove_mask",
            description: "Remove one local adjustment (and its Mask) from a Photo's Recipe, as a new undoable Version.",
            input_schema: json!({ "type": "object", "required": ["photo_id", "local_id"], "properties": { "expected":{"type":"object","description":"Use revisions from review_selection."},
                "photo_id": id, "local_id": { "type": "string" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "view_mask",
            description: "See where a Mask lands before or after using it: the Photo rendered with its Recipe and the Mask tinted red, plus the share of the frame it covers. Pass a saved local_id or a mask to try.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": {
                "photo_id": id,
                "local_id": { "type": "string" },
                "mask": { "type": "object" },
                "recipe": { "type": "object", "description": "Preview on this draft without saving." },
                "long_edge": { "type": "integer", "minimum": 64, "maximum": MAX_PREVIEW_EDGE },
                "as": { "type": "string", "enum": ["overlay", "weights"],
                    "description": "overlay (default): tinted over the render; weights: the Mask alone as greyscale, white = full" },
                "whole": { "type": "boolean", "description": "Show the whole upright frame Masks are drawn on, before rotate, straighten and crop (default false)" } } }),
            read_only: true,
        },
        ToolSpec {
            name: "deep_models",
            description: "Whether Deep mode's selection models are installed: SAM 2.1 (select Masks find the whole thing clicked or boxed) and OWLv2 (words Masks find anything named, e.g. \"the glasses\"), a one-time 403 MB download into the models folder. Without them, select Masks follow colour edges and words Masks know only sky, hair, faces, skin, people, subject and background. `download: true` queues the download (progress on the Queue).",
            input_schema: json!({ "type": "object", "properties": { "download": { "type": "boolean" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "layer_stats",
            description: "How each Layer (local adjustment) of a Photo lands, as numbers: per Layer, top of the stack first, the share of the frame its Mask covers and, under that Mask, lightness (L*, 0..100), warmth (b*), tint (a*), chroma and clipped share, before the Layers and after the whole stack; the same for the whole frame. Hidden Layers are listed, not measured. A cheap check after add_mask or edit_mask, and the way to match one Layer across a Shoot's Photos. Pass recipe to measure a draft.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": {
                "photo_id": id,
                "recipe": { "type": "object", "description": "Measure this draft without saving." },
                "long_edge": { "type": "integer", "minimum": 64, "maximum": MAX_PREVIEW_EDGE, "description": "Size measured at (default 384)." } } }),
            read_only: true,
        },
        ToolSpec {
            name: "match_layer",
            description: "Carry one Layer from a Photo to other Photos so it lands the same on each: copies the Layer (its Mask re-resolves on every Photo) and solves its Exposure and Temp per Photo until lightness and warmth under its Mask match the source's (layer_stats' after values). A Layer with the same id is replaced. Reports per Photo what it set, how close it got, Photos where the Mask found nothing (missed), and Photos too unlike the source to match (unlike: a slider that would move more than 2 stops of Exposure or 40 Temp from the source keeps the source's value).",
            input_schema: json!({ "type": "object", "required": ["from_photo", "local_id", "photo_ids"], "properties": { "expected":{"type":"object","description":"Use revisions from review_selection."},
                "from_photo": id, "local_id": { "type": "string" }, "photo_ids": ids,
                "recipe": { "type": "object", "description": "The source Photo's unsaved draft." },
                "dry_run": { "type": "boolean", "description": "Return the solved Recipes without saving." } } }),
            read_only: false,
        },
        ToolSpec {
            name: "view_depth",
            description: "Lens Blur's depth map for a Photo (computed the first time, a few seconds): an image from cool (far) to warm (near) with what's outside the focal range dimmed, the focal range lensBlur uses now (0 far .. 100 near), a histogram of depths far to near, and with x, y the focal range around that point (Lightroom's point focus) to set as lensBlur.focus.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": {
                "photo_id": id,
                "x": { "type": "number", "minimum": 0, "maximum": 1, "description": "A point to focus on, 0..1 of the uncropped upright width" },
                "y": { "type": "number", "minimum": 0, "maximum": 1 },
                "long_edge": { "type": "integer", "minimum": 64, "maximum": MAX_PREVIEW_EDGE } } }),
            read_only: true,
        },
        ToolSpec {
            name: "add_spot",
            description: ADD_SPOT_DOC,
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "properties": {
                "photo_ids": ids,
                "x": { "type": "number", "minimum": 0, "maximum": 1, "description": "Centre, 0..1 of the uncropped upright image's width" },
                "y": { "type": "number", "minimum": 0, "maximum": 1, "description": "Centre, 0..1 of its height" },
                "r": { "type": "number", "minimum": heal::MIN_R, "maximum": heal::MAX_REMOVE_R, "description": "Radius as a fraction of the long edge (0.01 is a blemish on a half-body portrait); up to 0.15, or 0.35 for remove" },
                "dots": { "type": "array", "items": { "type": "object", "required": ["x", "y", "r"] },
                    "description": "A brushed stroke instead of a circle: dots {x, y, r} like a brush Mask's (r up to 0.15 each). Use it to cover a stray hair, a strap or a sign that isn't round" },
                "mode": { "type": "string", "enum": ["heal", "clone", "remove"], "description": "heal (default) blends into the surroundings; clone copies exactly; remove fills the area from what's around it (a passer-by, a sign, a strap), no source needed" },
                "from": { "type": "object", "description": "Source centre {x, y}; omit to let Argus pick one nearby" },
                "feather": { "type": "number", "minimum": 0, "maximum": 100, "description": "Soft edge (default 50)" },
                "opacity": { "type": "number", "minimum": 0, "maximum": 100, "description": "Default 100" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "find_blemishes",
            description: "Passing marks on each close face (a spot, a red bump, a scratch) to heal, found at full detail: each comes as add_spot arguments. Moles, freckles and scars are never proposed; look at each one close up before adding it. Saves nothing.",
            input_schema: json!({ "type": "object", "required": ["photo_ids"], "additionalProperties": false, "properties": {
                "photo_ids": ids } }),
            read_only: true,
        },
        ToolSpec {
            name: "edit_spot",
            description: "Change one Heal or Clone Spot: move it (x, y), resize it (r), move its source (from {x, y}) or pick a different source (repick), switch mode, or change feather and opacity. Ids are in read_recipe's spots list.",
            input_schema: json!({ "type": "object", "required": ["photo_id", "spot_id"], "properties": {
                "photo_id": id, "spot_id": { "type": "string" },
                "x": { "type": "number" }, "y": { "type": "number" }, "r": { "type": "number" },
                "from": { "type": "object" }, "repick": { "type": "boolean" },
                "mode": { "type": "string", "enum": ["heal", "clone"] },
                "feather": { "type": "number" }, "opacity": { "type": "number" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "remove_spot",
            description: "Remove one Heal or Clone Spot by id, or every Spot with all: true, as a new undoable Version.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": {
                "photo_id": id, "spot_id": { "type": "string" }, "all": { "type": "boolean" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "pick_spot_source",
            description: "Where Argus would copy from for a Spot at x, y with radius r: a nearby patch of the Photo (rendered with recipe, or its saved Recipe) that continues the spot's surroundings. Changes nothing.",
            input_schema: json!({ "type": "object", "required": ["photo_id", "x", "y", "r"], "properties": {
                "photo_id": id, "x": { "type": "number" }, "y": { "type": "number" }, "r": { "type": "number" },
                "recipe": { "type": "object", "description": "A draft Recipe to pick against instead of the saved one" },
                "avoid": { "type": "array", "items": { "type": "object" }, "description": "Sources {x, y} to skip, for a different pick" } } }),
            read_only: true,
        },
    ]
}

impl Tools {
    pub(super) fn call_masks(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "analyze_photo" => {
                let a: PhotoArg = parse(args)?;
                analyze_photo(&lib, &lib.find_photo(a.photo_id)?)
            }
            "add_mask" => add_mask(&mut lib, parse(args)?, batch),
            "edit_mask" => edit_mask(&mut lib, parse(args)?, batch),
            "remove_mask" => {
                let a: LocalArg = parse(args)?;
                lib.atomic(|lib| {
                    let ids = [a.photo_id];
                    lib.check_revisions(&ids, a.expected.as_ref())?;
                    lib.find_photo(a.photo_id)?;
                    let mut r = lib.current_recipe(a.photo_id)?;
                    r.local_mut(&a.local_id)?;
                    r.local.retain(|l| l.id != a.local_id);
                    let batch = batch_or(lib, batch, "remove_mask")?;
                    let version = lib.write_recipe(a.photo_id, &r.to_value(), Author::Ai, Some(batch))?;
                    let revisions = lib.revisions(&ids)?;
                    one(json!({ "batch_id": batch, "revisions": revisions, "version": version, "local": r.local }))
                })
            }
            "view_mask" => view_mask(&lib, parse(args)?),
            "deep_models" => {
                #[derive(Deserialize)]
                struct A {
                    #[serde(default)]
                    download: bool,
                }
                let a: A = parse(args)?;
                let mut v = json!(crate::masks::sam::status());
                if a.download && !v["installed"].as_bool().unwrap_or(false) {
                    let (job, _) = crate::jobs::enqueue(
                        &mut lib,
                        "download_model",
                        &json!({ "model": "deep" }),
                        None,
                        None,
                    )?;
                    v["job_id"] = json!(job);
                }
                one(v)
            }
            "layer_stats" => layer_stats(&lib, parse(args)?),
            "match_layer" => match_layer(&mut lib, parse(args)?, batch),
            "view_depth" => view_depth(&lib, parse(args)?),
            "add_spot" => add_spot(&mut lib, parse(args)?, batch),
            "find_blemishes" => find_blemishes(&lib, parse(args)?),
            "edit_spot" => edit_spot(&mut lib, parse(args)?, batch),
            "remove_spot" => remove_spot(&mut lib, parse(args)?, batch),
            "pick_spot_source" => {
                let a: PickSpotSource = parse(args)?;
                let photo = lib.find_photo(a.photo_id)?;
                let recipe = match &a.recipe {
                    Some(v) => Recipe::from_value(v)?,
                    None => lib.current_recipe(a.photo_id)?,
                };
                let from = spot_source(&lib, &photo, &recipe, (a.x, a.y, a.r), &a.avoid)?;
                one(json!({ "from": from }))
            }
            other => Err(unknown_tool(other)),
        }
    }
}

const MASK_DOC: &str = "Mask kinds (JSON, \"kind\" plus fields): \
subject (every person), background (all but the people), faces (face skin; \"face\": n picks one face, numbered from 0 left to right as analyze_photo lists them), \
skin (face and body skin), hair, sky; \
person {person?: n, parts: [face_skin|body_skin|eyes|teeth|hair|whole]} (Lightroom's Select People: those parts of person n, or of everyone); \
brush {dots: [{x, y, r}], erase?: [{x, y, r}]}, linear {from: {x, y}, to: {x, y}} (full at from, none at to), \
radial {x, y, rx, ry, feather? 0..1 (default 0.5)}, \
luminance {lo, hi, smooth?} (tones of the picture as it renders, 0 black to 1 white: render_photo's `light` numbers over 100. It fades out past lo and hi, \
by 0.06 with the default smooth 0.25, up to 0.25 with 1, and not at all with 0), \
color {points: [{x, y}], range? 0..1 (default 0.5)} (colours like the render's at those points, Lightroom's Color Range). \
select {points?: [{x, y, keep?: false to leave out}], box?: {x0, y0, x1, y1}} (Select Object: the thing you click on or box; follows its edges), \
words {text} (select by words, e.g. \"the sky\" or \"people\"; until the words model is installed it knows sky, hair, faces, skin, people, subject and background). \
Add \"invert\": true to flip any Mask, and \"edge\": {smooth 0..100, shift -100..100 (grows, or shrinks when negative), feather 0..100} to refine its edge (Select and Mask). Combine Masks with \"components\": [{\"op\": \"add\"|\"subtract\"|\"intersect\", \"kind\": ...}], \
e.g. {\"kind\": \"sky\", \"components\": [{\"op\": \"intersect\", \"kind\": \"luminance\", \"lo\": 0.6, \"hi\": 1}]} for only the bright sky, \
or {\"kind\": \"subject\", \"components\": [{\"op\": \"subtract\", \"kind\": \"faces\"}]} for clothes and hair but not faces. x and y are 0..1 of the upright image's width and height; rx is a fraction of the width, ry of the height, a dot's r of the long edge. \
AI kinds come from local models on this Mac and follow the image's edges.";

const ADD_SPOT_DOC: &str = "Lightroom's Heal and Clone: cover a small circle (a blemish, a stray hair, sensor dust, a speck in the sky) \
with pixels copied from elsewhere in the same Photo. Nothing is generated. heal keeps the source's texture and matches the colour and light around the spot; \
clone copies it exactly (for edges and patterns). Argus picks a nearby source unless from is given. \
Several photo_ids put the same Spot on each, with its own source (sensor dust in the same place on every frame). \
Coordinates are on the uncropped upright image, like Masks. One undoable batch; check it with render_photo. \
remove (Photoshop's Content-Aware Fill without generation) fills a circle or a brushed stroke of dots from the texture around it, for distractions up to about a third of the frame.";

/// Every [`masks::Shape`] as an AI app writes it.
const MASK_KINDS: &str = "Found by models: {\"kind\": \"subject\"}, background, skin, hair, sky; {\"kind\": \"faces\", \"face\": 0} (every face without face); \
{\"kind\": \"person\", \"person\": 0, \"parts\": [\"face_skin\", \"body_skin\", \"eyes\", \"teeth\", \"hair\", \"whole\"]}. \
Drawn, 0..1 on the uncropped upright image: {\"kind\": \"radial\", \"x\": 0.5, \"y\": 0.4, \"rx\": 0.2, \"ry\": 0.3, \"feather\": 0.5}; \
{\"kind\": \"linear\", \"from\": {\"x\": 0.5, \"y\": 0}, \"to\": {\"x\": 0.5, \"y\": 0.4}} (full at from, gone at to); {\"kind\": \"gradient\", \"side\": \"left\" | \"right\" | \"bottom\", \"extent\": 0.4}; {\"kind\": \"brush\", \"dots\": [{\"x\", \"y\", \"r\"}], \"erase\": []}. \
By tone or color: {\"kind\": \"luminance\", \"lo\": 0.7, \"hi\": 1, \"smooth\": 0.25} (tones as they render, 0 black to 1 white: render_photo's `light` numbers over 100. \
It fades out past lo and hi, by 0.06 here and not at all with smooth 0. In a dark picture that is a lot: most of it can sit under 0.2); {\"kind\": \"color\", \"points\": [{\"x\", \"y\"}], \"range\": 0.5}. \
By distance: {\"kind\": \"depth\", \"lo\": 0, \"hi\": 0.35} (0 the farthest thing, 1 the nearest; far layers lighter, softer and cooler for depth, a near band darker, a deep room behind people, with no outline). \
What you point at: {\"kind\": \"select\", \"points\": [{\"x\": 0.5, \"y\": 0.4}, {\"x\": 0.2, \"y\": 0.3, \"keep\": false}], \"box\": {\"x0\", \"y0\", \"x1\", \"y1\"}} (clicks to keep or leave out, a box around it, or both); {\"kind\": \"words\", \"text\": \"the red car\"}. \
invert: true turns it round. components: [{\"op\": \"add\" | \"subtract\" | \"intersect\", \"kind\": ...}] combines it with others.";

const ADD_MASK_DOC: &str = "Add a local adjustment to one or many Photos as one undoable batch: slider deltas that apply only inside a Mask, \
added to the global sliders (e.g. sky {\"exposure\": -0.4, \"highlights\": -30, \"dehaze\": 20}; a face {\"exposure\": 0.3, \"skin\": 30, \"texture\": -15}). \
Light, colour, curve, grading and retouch settings work in a Mask, plus texture, clarity, dehaze, sharpen, noise, colorNoise and defringe. \
Returns each Photo's new local id for edit_mask and remove_mask. Check it with view_mask or render_photo.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalArg {
    expected: Option<BTreeMap<PhotoId, String>>,
    photo_id: PhotoId,
    local_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddSpot {
    expected: agent::Expected,
    photo_ids: Vec<PhotoId>,
    x: Option<f64>,
    y: Option<f64>,
    r: Option<f64>,
    #[serde(default)]
    dots: Vec<crate::masks::Dot>,
    mode: Option<heal::SpotMode>,
    from: Option<heal::Point>,
    feather: Option<f64>,
    opacity: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditSpot {
    expected: agent::Expected,
    photo_id: PhotoId,
    spot_id: String,
    x: Option<f64>,
    y: Option<f64>,
    r: Option<f64>,
    from: Option<heal::Point>,
    #[serde(default)]
    repick: bool,
    mode: Option<heal::SpotMode>,
    feather: Option<f64>,
    opacity: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveSpot {
    expected: agent::Expected,
    photo_id: PhotoId,
    spot_id: Option<String>,
    #[serde(default)]
    all: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickSpotSource {
    photo_id: PhotoId,
    x: f64,
    y: f64,
    r: f64,
    recipe: Option<Value>,
    #[serde(default)]
    avoid: Vec<heal::Point>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddMask {
    expected: Option<BTreeMap<PhotoId, String>>,
    photo_ids: Vec<PhotoId>,
    mask: Value,
    adjust: BTreeMap<String, Value>,
    name: Option<String>,
    amount: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditMask {
    expected: Option<BTreeMap<PhotoId, String>>,
    photo_id: PhotoId,
    local_id: String,
    #[serde(default)]
    set: BTreeMap<String, Value>,
    #[serde(default)]
    relative: bool,
    mask: Option<Value>,
    name: Option<String>,
    amount: Option<f64>,
    opacity: Option<Value>,
    blend: Option<Value>,
    hidden: Option<Value>,
    group: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewMask {
    recipe: Option<Value>,
    photo_id: PhotoId,
    local_id: Option<String>,
    mask: Option<Value>,
    long_edge: Option<u32>,
    #[serde(rename = "as", default)]
    view: MaskView,
    /// The whole upright frame, before the Photo's rotate, straighten and crop.
    #[serde(default)]
    whole: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindBlemishes {
    photo_ids: Vec<PhotoId>,
}

/// Each close face's marks, read on the upright uncropped edit (Spots already there count)
/// at a size where a face is [`blemish::READ_FACE_PX`] wide.
fn find_blemishes(lib: &Library, a: FindBlemishes) -> Result<Vec<Part>> {
    use crate::blemish;
    use crate::masks::models::SEG_SIZE;
    let mut rows = Vec::new();
    for &id in &a.photo_ids {
        let photo = lib.find_photo(id)?;
        let analysis = render::analysis_with(lib, &photo, false)?;
        let widest = analysis.faces.iter().map(|f| f.w).fold(0.0f32, f32::max);
        if widest < blemish::CLOSE_FACE {
            rows.push(json!({ "photo_id": id, "blemishes": [], "note": "no face close enough to retouch" }));
            continue;
        }
        let edge = (blemish::READ_FACE_PX / widest).clamp(1024.0, 4096.0) as usize;
        let whole = Recipe {
            crop: Default::default(),
            ..lib.current_recipe(id)?
        };
        let img = render::render_in(lib, &photo, &whole, Some(edge))?;
        let rgb: Vec<f32> = img.data.iter().map(|&v| v as f32 / 255.0).collect();
        let face_skin = analysis.class("face_skin");
        let skin = |x: f32, y: f32| {
            let at = |v: f32| ((v * SEG_SIZE as f32) as usize).min(SEG_SIZE - 1);
            if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                return 0.0;
            }
            face_skin[at(y) * SEG_SIZE + at(x)]
        };
        let found = blemish::find(&rgb, img.width, img.height, &analysis.faces, &skin);
        let spots: Vec<Value> = found
            .iter()
            .map(|b| json!({ "add_spot": { "photo_ids": [id], "x": round4(b.x), "y": round4(b.y), "r": round4(b.r), "mode": "heal" },
                "face": b.face, "redder": b.redder, "darker": b.darker }))
            .collect();
        rows.push(json!({ "photo_id": id, "blemishes": spots }));
    }
    one(json!({ "photos": rows }))
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

#[derive(Deserialize)]
struct ViewDepth {
    photo_id: PhotoId,
    x: Option<f64>,
    y: Option<f64>,
    long_edge: Option<u32>,
}

#[derive(Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum MaskView {
    #[default]
    Overlay,
    Weights,
}

fn parse_mask(v: &Value) -> Result<Mask> {
    serde_json::from_value(v.clone()).map_err(|e| Error(format!("bad mask: {e}. {MASK_DOC}")))
}

/// Refuse a `faces` Mask that names a face the Photo doesn't have.
fn check_mask(lib: &Library, photo: &Photo, mask: &Mask) -> Result<()> {
    for m in mask.all() {
        check_one_mask(lib, photo, m)?;
    }
    Ok(())
}

fn check_one_mask(lib: &Library, photo: &Photo, m: &Mask) -> Result<()> {
    if let Shape::Faces { face: Some(i) }
    | Shape::Person {
        person: Some(i), ..
    } = m.shape
    {
        let n = render::analysis(lib, photo)?.faces.len();
        if i >= n {
            return Err(Error(format!(
                "Photo {} has {n} face(s), numbered from 0 left to right; there is no face {i}",
                photo.id
            )));
        }
    }
    if let Shape::Words { text } = &m.shape {
        crate::masks::owl::plan(text)?;
    }
    if let Shape::Select { points, area, .. } = &m.shape {
        if points.iter().all(|p| !p.keep) && area.is_none() {
            return Err(Error(
                "a select Mask needs a click on what to select or a box around it".into(),
            ));
        }
    }
    Ok(())
}

/// One local adjustment to put in a Recipe: a new one, or a change to the one with this id.
#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalChange {
    pub id: Option<String>,
    pub name: Option<String>,
    pub mask: Option<Value>,
    #[serde(default)]
    pub adjust: BTreeMap<String, Value>,
    #[serde(default)]
    pub relative: bool,
    pub amount: Option<f64>,
    pub opacity: Option<Value>,
    pub blend: Option<Value>,
    pub hidden: Option<Value>,
    pub group: Option<Value>,
}

/// Put `c` in `r`: change the local adjustment with its id, or add one (with that id, or a
/// new one named after the Mask). Returns the id.
pub(super) fn put_local(
    lib: &Library,
    photo: &Photo,
    r: &mut Recipe,
    c: &LocalChange,
) -> Result<String> {
    let mask = c.mask.as_ref().map(parse_mask).transpose()?;
    if let Some(m) = &mask {
        check_mask(lib, photo, m)?;
    }
    // By id, or, without one, the Layer already drawn with this very Mask: saving a Draft again
    // with the same Layers changes them instead of stacking a second copy on each.
    let at = match (&c.id, &mask) {
        (Some(id), _) => r.local.iter().position(|l| &l.id == id),
        (None, Some(m)) => r.local.iter().position(|l| &l.mask == m),
        (None, None) => None,
    };
    let mut l = match (at, mask) {
        (Some(i), mask) => {
            let mut l = r.local[i].clone();
            l.mask = mask.unwrap_or(l.mask);
            l
        }
        (None, Some(mask)) => Local {
            id: match &c.id {
                Some(id) => entry_id(id)?,
                None => new_local_id(r, mask.kind()),
            },
            name: default_name(&mask),
            mask,
            adjust: Default::default(),
            amount: None,
            source: Some("ai".into()),
            opacity: None,
            blend: Default::default(),
            hidden: false,
            group: None,
            other: Default::default(),
        },
        (None, None) => {
            let have: Vec<&str> = r.local.iter().map(|l| l.id.as_str()).collect();
            return Err(Error(format!(
                "no local adjustment {:?}; this Recipe has {have:?}. A new one needs a mask",
                c.id.as_deref().unwrap_or("")
            )));
        }
    };
    if let Some(n) = &c.name {
        l.name = n.clone();
    }
    if let Some(a) = c.amount {
        l.set_amount(a);
    }
    let layering = [
        ("opacity", &c.opacity),
        ("blend", &c.blend),
        ("hidden", &c.hidden),
        ("group", &c.group),
    ];
    for (path, v) in layering {
        if let Some(v) = v {
            l.set(path, v, false)?;
        }
    }
    for (path, v) in &c.adjust {
        l.set(path, v, c.relative)?;
    }
    let id = l.id.clone();
    match at {
        Some(i) => r.local[i] = l,
        None => r.local.push(l),
    }
    Ok(id)
}

/// An id a caller chose, kept to what a `local.<id>.<setting>` path can name.
fn entry_id(id: &str) -> Result<String> {
    let ok = !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then(|| id.to_string())
        .ok_or_else(|| Error(format!("{id:?}: an id is letters, digits, - and _")))
}

fn default_name(m: &Mask) -> String {
    let n = match m.shape {
        Shape::Faces { face: Some(i) } => return format!("Face {}", i + 1),
        Shape::Faces { face: None } => "Faces",
        Shape::Subject => "Subject",
        Shape::Background => "Background",
        Shape::Skin => "Skin",
        Shape::Hair => "Hair",
        Shape::Sky => "Sky",
        Shape::Person {
            person: Some(i), ..
        } => return format!("Person {}", i + 1),
        Shape::Person { person: None, .. } => "People",
        Shape::Brush { .. } => "Brush",
        Shape::Linear { .. } | Shape::Gradient { .. } => "Gradient",
        Shape::Radial { .. } => "Radial",
        Shape::Luminance { .. } => "Luminance range",
        Shape::Color { .. } => "Color range",
        Shape::Depth { .. } => "Depth range",
        Shape::Select { .. } => "Selection",
        Shape::Words { ref text } => return capitalise(text.trim()),
    };
    if m.invert {
        format!("Not {}", n.to_lowercase())
    } else {
        n.into()
    }
}

/// A local id not yet used in this Recipe, e.g. `sky-2`.
fn new_local_id(r: &Recipe, kind: &str) -> String {
    (1..)
        .map(|n| {
            if n == 1 {
                kind.to_string()
            } else {
                format!("{kind}-{n}")
            }
        })
        .find(|id| r.local.iter().all(|l| &l.id != id))
        .expect("an unused id")
}

fn add_mask(lib: &mut Library, a: AddMask, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let change = LocalChange {
        name: a.name,
        mask: Some(a.mask),
        adjust: a.adjust,
        amount: a.amount,
        ..Default::default()
    };
    let mut next = Vec::new();
    for &id in &a.photo_ids {
        let photo = lib.find_photo(id)?;
        let mut r = lib.current_recipe(id)?;
        let local_id = put_local(lib, &photo, &mut r, &change)?;
        next.push((id, local_id, r));
    }
    lib.atomic(|lib| {
        lib.check_revisions(&a.photo_ids, a.expected.as_ref())?;
        let batch = batch_or(lib, batch, "add_mask")?;
        let mut out = BTreeMap::new();
        for (id, local_id, r) in next {
            let version = lib.write_recipe(id, &r.to_value(), Author::Ai, Some(batch))?;
            out.insert(id, json!({ "version": version, "local_id": local_id }));
        }
        one(json!({ "batch_id": batch,"revisions":lib.revisions(&a.photo_ids)?, "photos": out }))
    })
}

fn edit_mask(lib: &mut Library, a: EditMask, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let photo = lib.find_photo(a.photo_id)?;
    let mut r = lib.current_recipe(a.photo_id)?;
    r.local_mut(&a.local_id)?;
    let change = LocalChange {
        id: Some(a.local_id.clone()),
        name: a.name,
        mask: a.mask,
        adjust: a.set,
        relative: a.relative,
        amount: a.amount,
        opacity: a.opacity,
        blend: a.blend,
        hidden: a.hidden,
        group: a.group,
    };
    put_local(lib, &photo, &mut r, &change)?;
    let local = r.local_mut(&a.local_id)?.clone();
    lib.atomic(|lib| {
        let ids = [a.photo_id];
        lib.check_revisions(&ids, a.expected.as_ref())?;
        let batch = batch_or(lib, batch, "edit_mask")?;
        let version = lib.write_recipe(a.photo_id, &r.to_value(), Author::Ai, Some(batch))?;
        let revisions = lib.revisions(&ids)?;
        one(json!({ "batch_id": batch, "revisions": revisions, "version": version, "local": local }))
    })
}

/// Each Mask's weight (0..1) on `img`, the uncropped render before any local adjustment.
pub(super) fn weights(
    lib: &Library,
    photo: &Photo,
    img: &crate::RgbImage,
    masks: &[&Mask],
) -> Result<Vec<Vec<f32>>> {
    let guide: Vec<f32> = img
        .data
        .chunks(3)
        .map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0)
        .collect();
    let analysis = if masks.iter().any(|m| m.needs_analysis()) {
        let depth = masks.iter().any(|m| m.needs_depth());
        Some(render::analysis_with(lib, photo, depth)?)
    } else {
        None
    };
    let rgb: Vec<f32> = img.data.iter().map(|&v| v as f32 / 255.0).collect();
    let canvas = Canvas {
        width: img.width,
        height: img.height,
        guide: &guide,
        rgb: Some(&rgb),
        analysis: analysis.as_deref(),
    };
    masks.iter().map(|m| canvas.plane(m)).collect()
}

/// Long edge of the render a Spot's source is picked on: plenty for a nearby match, and
/// quick from the Edit screen's cache of demosaiced RAWs.
const SPOT_PICK_EDGE: usize = 1024;

/// Where a Spot at `x`, `y`, `r` should copy from, judged on the Photo rendered with
/// `recipe` uncropped (Spots live on the whole frame, earlier Spots included).
fn spot_source(
    lib: &Library,
    photo: &Photo,
    recipe: &Recipe,
    (x, y, r): (f64, f64, f64),
    avoid: &[heal::Point],
) -> Result<heal::Point> {
    let whole = Recipe {
        crop: Default::default(),
        ..recipe.clone()
    };
    let img = render::render_in(lib, photo, &whole, Some(SPOT_PICK_EDGE))?;
    Ok(heal::find_source_except(&img, x, y, r, avoid))
}

/// A Spot id not yet used in this Recipe: `spot`, `spot-2`, ...
fn new_spot_id(r: &Recipe) -> String {
    (1..)
        .map(|n| {
            if n == 1 {
                "spot".to_string()
            } else {
                format!("spot-{n}")
            }
        })
        .find(|id| r.spots.iter().all(|s| &s.id != id))
        .expect("an unused id")
}

fn check_point(what: &str, x: f64, y: f64) -> Result<()> {
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return Err(Error(format!(
            "{what} ({x}, {y}) is outside the Photo: x and y are 0..1 of the upright image"
        )));
    }
    Ok(())
}

/// One Spot to put in a Recipe: a new one (a circle at x, y, r, or a brushed stroke of
/// dots), or a change to the one with this id.
#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct SpotChange {
    pub id: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub r: Option<f64>,
    #[serde(default)]
    pub dots: Vec<crate::masks::Dot>,
    pub mode: Option<heal::SpotMode>,
    /// Where it copies from; omitted on a new Spot, Argus picks a patch nearby.
    pub from: Option<heal::Point>,
    pub feather: Option<f64>,
    pub opacity: Option<f64>,
}

/// The circle that holds a brushed stroke: its centre and reach.
fn stroke_circle(dots: &[crate::masks::Dot]) -> Result<(f64, f64, f64)> {
    if dots.len() > heal::MAX_DOTS {
        return Err(Error(format!(
            "{} dots is over the {} a stroke keeps",
            dots.len(),
            heal::MAX_DOTS
        )));
    }
    for d in dots {
        check_point("a dot", d.x, d.y)?;
        if !(heal::MIN_R..=heal::MAX_R).contains(&d.r) {
            return Err(Error(format!(
                "a dot's r {} is out of range {}..{}",
                d.r,
                heal::MIN_R,
                heal::MAX_R
            )));
        }
    }
    let n = dots.len() as f64;
    let cx = dots.iter().map(|d| d.x).sum::<f64>() / n;
    let cy = dots.iter().map(|d| d.y).sum::<f64>() / n;
    let reach = dots
        .iter()
        .map(|d| (d.x - cx).hypot(d.y - cy) + d.r)
        .fold(0.0, f64::max);
    Ok((cx, cy, reach.clamp(heal::MIN_R, heal::MAX_REMOVE_R)))
}

/// Put `c` in `recipe`: change the Spot with its id, or add one. Returns the Spot.
pub(super) fn put_spot(
    lib: &Library,
    photo: &Photo,
    recipe: &mut Recipe,
    c: &SpotChange,
) -> Result<heal::Spot> {
    let at =
        c.id.as_ref()
            .and_then(|id| recipe.spots.iter().position(|s| &s.id == id));
    let was = at.map(|i| recipe.spots[i].clone());
    let old = was.as_ref();
    let mode = c.mode.or(old.map(|s| s.mode)).unwrap_or_default();
    let max_r = if mode == heal::SpotMode::Remove {
        heal::MAX_REMOVE_R
    } else {
        heal::MAX_R
    };
    let (x, y, r) = if c.dots.is_empty() {
        let circle = (
            c.x.or(old.map(|s| s.x)),
            c.y.or(old.map(|s| s.y)),
            c.r.or(old.map(|s| s.r)),
        );
        let (Some(x), Some(y), Some(r)) = circle else {
            return Err(Error(
                "give x, y and r for a circle, or dots for a brushed stroke".into(),
            ));
        };
        check_point("the Spot", x, y)?;
        if !(heal::MIN_R..=max_r).contains(&r) {
            return Err(Error(format!(
                "r {r} is out of range {}..{max_r} (a fraction of the long edge){}",
                heal::MIN_R,
                if mode == heal::SpotMode::Remove {
                    ""
                } else {
                    "; use mode remove for bigger things"
                }
            )));
        }
        (x, y, r)
    } else {
        let (x, y, r) = stroke_circle(&c.dots)?;
        (x, y, r.min(max_r))
    };
    if let Some(f) = c.from {
        check_point("from", f.x, f.y)?;
    }
    let from = match (c.from, old) {
        (Some(f), _) => f,
        (None, Some(s)) => s.from,
        (None, None) if mode == heal::SpotMode::Remove => heal::Point { x, y },
        (None, None) => spot_source(lib, photo, recipe, (x, y, r), &[])?,
    };
    let mut spot = heal::Spot {
        id: match (old, &c.id) {
            (Some(s), _) => s.id.clone(),
            (None, Some(id)) => entry_id(id)?,
            (None, None) => new_spot_id(recipe),
        },
        mode,
        x,
        y,
        r,
        from,
        feather: c
            .feather
            .or(old.map(|s| s.feather))
            .unwrap_or(heal::DEFAULT_FEATHER),
        opacity: c.opacity.or(old.map(|s| s.opacity)).unwrap_or(100.0),
        source: old.map_or(Some("ai".into()), |s| s.source.clone()),
        dots: c.dots.clone(),
    };
    if let (Some(s), true) = (old, spot.dots.is_empty()) {
        // A stroke moves with its centre.
        spot.dots = s.dots_at(x, y);
    }
    let spot = spot.clamped();
    match at {
        Some(i) => recipe.spots[i] = spot.clone(),
        None => recipe.spots.push(spot.clone()),
    }
    Ok(spot)
}

fn add_spot(lib: &mut Library, a: AddSpot, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let change = SpotChange {
        id: None,
        x: a.x,
        y: a.y,
        r: a.r,
        dots: a.dots,
        mode: a.mode,
        from: a.from,
        feather: a.feather,
        opacity: a.opacity,
    };
    let mut next = Vec::new();
    for &id in &a.photo_ids {
        let photo = lib.find_photo(id)?;
        let mut r = lib.current_recipe(id)?;
        let spot = put_spot(lib, &photo, &mut r, &change)?;
        next.push((id, spot, r));
    }
    agent::reviewed(lib, &a.expected, &a.photo_ids, |lib| {
        let batch = batch_or(lib, batch, "add_spot")?;
        let mut out = BTreeMap::new();
        for (id, spot, r) in next {
            let version = lib.write_recipe(id, &r.to_value(), Author::Ai, Some(batch))?;
            out.insert(id, json!({ "version": version, "spot": spot }));
        }
        one(json!({ "batch_id": batch, "photos": out }))
    })
}

fn edit_spot(lib: &mut Library, a: EditSpot, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let photo = lib.find_photo(a.photo_id)?;
    let mut r = lib.current_recipe(a.photo_id)?;
    r.spot_mut(&a.spot_id)?;
    let change = SpotChange {
        id: Some(a.spot_id.clone()),
        x: a.x,
        y: a.y,
        r: a.r,
        dots: Vec::new(),
        mode: a.mode,
        from: a.from,
        feather: a.feather,
        opacity: a.opacity,
    };
    let s = put_spot(lib, &photo, &mut r, &change)?;
    if a.repick {
        let (x, y, rad, id, was) = (s.x, s.y, s.r.min(heal::MAX_R), s.id, s.from);
        // Pick against everything but this Spot, so it doesn't copy its own patch.
        let without = Recipe {
            spots: r.spots.iter().filter(|s| s.id != id).cloned().collect(),
            ..r.clone()
        };
        let from = spot_source(lib, &photo, &without, (x, y, rad), &[was])?;
        r.spot_mut(&id)?.from = from;
    }
    let spot = r.spot_mut(&a.spot_id)?.clone();
    agent::reviewed(lib, &a.expected, &[a.photo_id], |lib| {
        let batch = batch_or(lib, batch, "edit_spot")?;
        let version = lib.write_recipe(a.photo_id, &r.to_value(), Author::Ai, Some(batch))?;
        one(json!({ "batch_id": batch, "version": version, "spot": spot }))
    })
}

fn remove_spot(lib: &mut Library, a: RemoveSpot, batch: Option<BatchId>) -> Result<Vec<Part>> {
    lib.find_photo(a.photo_id)?;
    let mut r = lib.current_recipe(a.photo_id)?;
    match (&a.spot_id, a.all) {
        (Some(id), false) => {
            r.spot_mut(id)?;
            r.spots.retain(|s| &s.id != id);
        }
        (None, true) => r.spots.clear(),
        _ => return Err(Error("pass either spot_id or all: true".into())),
    }
    agent::reviewed(lib, &a.expected, &[a.photo_id], |lib| {
        let batch = batch_or(lib, batch, "remove_spot")?;
        let version = lib.write_recipe(a.photo_id, &r.to_value(), Author::Ai, Some(batch))?;
        one(json!({ "batch_id": batch, "version": version, "spots": r.spots }))
    })
}

fn mean(p: &[f32]) -> f64 {
    let s: f64 = p.par_iter().map(|&v| v as f64).sum();
    (s / p.len().max(1) as f64 * 1000.0).round() / 1000.0
}

fn analyze_photo(lib: &Library, photo: &Photo) -> Result<Vec<Part>> {
    use crate::analyzers::{self, eyes, faces, signals};
    let ids: Vec<&str> = analyzers::REGISTRY
        .iter()
        .filter(|a| a.available() && !a.on_demand())
        .map(|a| a.id())
        .collect();
    let facts = analyzers::facts(lib, photo, &ids)?;
    let r3 = |v: f32| (v as f64 * 1000.0).round() / 1000.0;
    let reads = facts.get("eyes").map(eyes::read).unwrap_or_default();
    let face_list: Vec<Value> = facts
        .get("faces")
        .map(faces::read)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mut v = json!({ "face": i, "x": r3(f.x), "y": r3(f.y), "w": r3(f.w), "h": r3(f.h), "score": r3(f.score) });
            if let Some(e) = reads.iter().find(|e| e.face == i && e.read) {
                v["eyes_closed"] = json!(e.eyes_closed);
                v["blink"] = json!(e.blink);
                v["focus"] = json!(e.focus);
            }
            v
        })
        .collect();
    let seg = &facts["segment"].value["coverage"];
    let num = |v: &Value| v.as_f64().unwrap_or(0.0);
    let people = 1.0 - num(&seg["background"]);
    let skin = num(&seg["face_skin"]) + num(&seg["body_skin"]);
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    one(json!({
        "photo_id": photo.id,
        "faces": face_list,
        "coverage": { "people": round(people), "skin": round(skin),
                      "hair": seg["hair"], "sky": facts["sky"].value["coverage"] },
        "signals": facts.get("signals").map(signals::read),
        "summary": analyzers::caption(&facts),
    }))
}

fn view_depth(lib: &Library, a: ViewDepth) -> Result<Vec<Part>> {
    use crate::lens_blur;
    let photo = lib.find_photo(a.photo_id)?;
    let recipe = lib.current_recipe(a.photo_id)?;
    let analysis = render::analysis_with(lib, &photo, true)?;
    let depth = analysis
        .depth
        .as_ref()
        .ok_or_else(|| Error(format!("no depth map for Photo {}", photo.id)))?;
    let n = crate::masks::models::SEG_SIZE;
    let subject: Vec<f32> = analysis
        .class("background")
        .iter()
        .map(|v| 1.0 - v)
        .collect();
    let subject = crate::masks::refine::resize(&subject, n, n, depth.width, depth.height);
    let range = lens_blur::focus_range(&recipe.lens_blur, depth, Some(&subject));
    // The depth on the whole frame, its edges snapped to the photo's as a render does.
    let edge = a.long_edge.unwrap_or(1024).clamp(64, MAX_PREVIEW_EDGE) as usize;
    let whole = Recipe {
        crop: Default::default(),
        local: Vec::new(),
        lens_blur: Default::default(),
        ..recipe.clone()
    };
    let img = render::render_in(lib, &photo, &whole, Some(edge))?;
    let guide: Vec<f32> = img
        .data
        .chunks(3)
        .map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0)
        .collect();
    let full = lens_blur::depth_at_size(depth, &guide, img.width, img.height);
    let view = crate::RgbImage {
        width: img.width,
        height: img.height,
        data: lens_blur::visualize(&full, range),
    };
    let pct = |v: f32| (v as f64 * 1000.0).round() / 10.0;
    let mut out = json!({
        "photo_id": photo.id,
        "focus": [pct(range[0]), pct(range[1])],
        "subject": recipe.lens_blur.focus.is_none(),
        "histogram": depth.histogram(32).iter().map(|v| (*v as f64 * 1000.0).round() / 1000.0).collect::<Vec<_>>(),
            "width": view.width, "height": view.height,
    });
    if let (Some(x), Some(y)) = (a.x, a.y) {
        out["at"] = json!(lens_blur::focus_at(depth, x, y));
    }
    Ok(vec![
        Part::Json(out),
        Part::Jpeg(render::encode_jpeg(&view, 85)?),
    ])
}

fn view_mask(lib: &Library, a: ViewMask) -> Result<Vec<Part>> {
    let photo = lib.find_photo(a.photo_id)?;
    let own = match &a.recipe {
        Some(r) => Recipe::from_value(r)?,
        None => lib.current_recipe(a.photo_id)?,
    };
    let recipe = lib.with_look(&photo, &own)?;
    let mask = match (&a.local_id, &a.mask) {
        (Some(id), None) => recipe
            .local
            .iter()
            .find(|l| &l.id == id)
            .map(|l| l.mask.clone())
            .ok_or_else(|| Error(format!("no local adjustment {id:?} on Photo {}", photo.id)))?,
        (None, Some(m)) => parse_mask(m)?,
        _ => return Err(Error("pass either local_id or mask".into())),
    };
    check_mask(lib, &photo, &mask)?;
    let edge = a.long_edge.unwrap_or(1024).clamp(64, MAX_PREVIEW_EDGE) as usize;
    // Masks live on the whole frame, so look at it uncropped and crop the view last. They
    // are drawn on the render before any local adjustment, as a render draws them, so range
    // Masks see the same tones and colours.
    let whole = Recipe {
        crop: Default::default(),
        local: Vec::new(),
        ..recipe.clone()
    };
    // A weights-only ellipse needs just the upright dimensions. Even an
    // original stored in Drive can answer this request without a download.
    let geometry = a.view == MaskView::Weights
        && photo.width.min(photo.height) > 0
        && mask.all().into_iter().all(|m| {
            matches!(
                m.shape,
                Shape::Radial { .. } | Shape::Linear { .. } | Shape::Gradient { .. }
            )
        });
    let img = if geometry {
        let scale = (edge as f64 / photo.width.max(photo.height) as f64).min(1.);
        let dim = |v: u32| (f64::from(v) * scale).round().max(1.) as usize;
        crate::RgbImage {
            width: dim(photo.width),
            height: dim(photo.height),
            data: Vec::new(),
        }
    } else {
        render::render_in(lib, &photo, &whole, Some(edge))?
    };
    let w = weights(lib, &photo, &img, &[&mask])?.remove(0);
    let out: Vec<u8> = if a.view == MaskView::Weights {
        w.iter()
            .flat_map(|&k| [(k * 255.0 + 0.5) as u8; 3])
            .collect()
    } else {
        img.data
            .chunks(3)
            .zip(&w)
            .flat_map(|(p, &k)| {
                let k = k * 0.55;
                let tint = [255.0, 40.0, 40.0];
                std::array::from_fn::<u8, 3, _>(|c| (p[c] as f32 * (1.0 - k) + tint[c] * k) as u8)
            })
            .collect()
    };
    let view = crate::RgbImage {
        width: img.width,
        height: img.height,
        data: out,
    };
    let view = if a.whole {
        view
    } else {
        crate::geometry::apply(view, &recipe.crop)
    };
    Ok(vec![
        Part::Json(
            json!({ "photo_id": photo.id, "kind": mask.kind(), "coverage": mean(&w),
            "to_original":crate::geometry::to_original(photo.width,photo.height,&if a.whole {Default::default()} else {recipe.crop}),
            "width": view.width, "height": view.height }),
        ),
        Part::Jpeg(render::encode_jpeg(&view, 85)?),
    ])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayerStats {
    photo_id: PhotoId,
    recipe: Option<Value>,
    long_edge: Option<u32>,
}

/// Lightness, colour and clipping under a Mask's weights, in CIELAB, rounded for reading.
fn under(img: &crate::RgbImage, w: &[f32]) -> Value {
    let (mut n, mut l, mut a, mut b, mut c, mut clip) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    for (p, &k) in img.data.chunks(3).zip(w) {
        if k <= 0.0 {
            continue;
        }
        let k = f64::from(k);
        let [pl, pa, pb] =
            crate::edit_head::lab([f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]);
        n += k;
        l += k * f64::from(pl);
        a += k * f64::from(pa);
        b += k * f64::from(pb);
        c += k * f64::from(pa.hypot(pb));
        if p.iter().any(|&v| v >= 254) || p.iter().all(|&v| v <= 1) {
            clip += k;
        }
    }
    let r = |v: f64| (v / n.max(1e-9) * 10.0).round() / 10.0;
    json!({ "lightness": r(l), "warmth": r(b), "tint": r(a), "chroma": r(c), "clipped_pct": r(clip * 100.0) })
}

/// The base render a Recipe's Masks are drawn on (no Layers, no crop), ready to resolve Masks.
struct Base {
    img: crate::RgbImage,
    guide: Vec<f32>,
    rgb: Vec<f32>,
    analysis: Option<std::sync::Arc<crate::masks::Analysis>>,
}

impl Base {
    fn new(lib: &Library, photo: &Photo, stack: &Recipe, edge: usize) -> Result<Base> {
        let base = Recipe {
            local: Vec::new(),
            crop: Default::default(),
            ..stack.clone()
        };
        let img = render::render_in(lib, photo, &base, Some(edge))?;
        let guide = img
            .data
            .chunks(3)
            .map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0)
            .collect();
        let rgb = img.data.iter().map(|&v| v as f32 / 255.0).collect();
        let analysis = if stack
            .local
            .iter()
            .any(|l| !l.hidden && l.mask.needs_analysis())
        {
            Some(render::analysis_with(lib, photo, stack.needs_depth())?)
        } else {
            None
        };
        Ok(Base {
            img,
            guide,
            rgb,
            analysis,
        })
    }

    fn plane(&self, lib: &Library, photo: &Photo, mask: &Mask) -> Result<Vec<f32>> {
        check_mask(lib, photo, mask)?;
        Canvas {
            width: self.img.width,
            height: self.img.height,
            guide: &self.guide,
            rgb: Some(&self.rgb),
            analysis: self.analysis.as_deref(),
        }
        .plane(mask)
    }
}

/// The whole stack rendered on the uncropped frame, the same size as its [`Base`].
fn stacked(
    lib: &Library,
    photo: &Photo,
    stack: &Recipe,
    base: &Base,
    edge: usize,
) -> Result<crate::RgbImage> {
    if stack.local.iter().all(|l| l.hidden) {
        return Ok(base.img.clone());
    }
    let whole = Recipe {
        crop: Default::default(),
        ..stack.clone()
    };
    let img = render::render_in(lib, photo, &whole, Some(edge))?;
    if (img.width, img.height) != (base.img.width, base.img.height) {
        return Err(Error(
            "the render with Layers came out a different size".into(),
        ));
    }
    Ok(img)
}

fn covers(w: &[f32]) -> f64 {
    w.iter().map(|&k| f64::from(k)).sum::<f64>() / w.len().max(1) as f64
}

fn layer_stats(lib: &Library, a: LayerStats) -> Result<Vec<Part>> {
    let photo = lib.find_photo(a.photo_id)?;
    let own = match &a.recipe {
        Some(r) => Recipe::from_value(r)?,
        None => lib.current_recipe(a.photo_id)?,
    };
    let stack = lib.with_look(&photo, &own)?;
    let edge = a.long_edge.unwrap_or(384).clamp(64, MAX_PREVIEW_EDGE) as usize;
    let base = Base::new(lib, &photo, &stack, edge)?;
    let after = stacked(lib, &photo, &stack, &base, edge)?;
    let mut layers = Vec::new();
    // Top of the stack first, as the Layers panel lists them.
    for l in stack.local.iter().rev() {
        if l.hidden {
            layers.push(json!({ "id": l.id, "name": l.name, "hidden": true }));
            continue;
        }
        let w = base.plane(lib, &photo, &l.mask)?;
        layers.push(json!({
            "id": l.id,
            "name": l.name,
            "covers_pct": (covers(&w) * 1000.0).round() / 10.0,
            "before": under(&base.img, &w),
            "after": under(&after, &w),
        }));
    }
    let all = vec![1.0; base.img.width * base.img.height];
    Ok(vec![Part::Json(json!({
        "photo_id": photo.id,
        "frame": { "before": under(&base.img, &all), "after": under(&after, &all) },
        "layers": layers,
    }))])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MatchLayer {
    expected: Option<BTreeMap<PhotoId, String>>,
    from_photo: PhotoId,
    local_id: String,
    photo_ids: Vec<PhotoId>,
    /// The source Photo's draft, when it isn't saved yet.
    recipe: Option<Value>,
    /// Solve and return the Recipes without saving them.
    #[serde(default)]
    dry_run: bool,
}

/// Long edge Match layer measures at: enough for a Mask's mean, cheap enough for ~15 renders.
const MATCH_EDGE: usize = 256;
/// Most a match moves a Layer's Exposure (stops) or Temp from the source's own: light
/// changing through a Shoot stays well inside these, an unrelated scene doesn't.
const MATCH_MOST_EV: f64 = 2.0;
const MATCH_MOST_TEMP: f64 = 40.0;
/// Under this share of the frame a Layer's Mask found nothing worth matching on a Photo
/// (the Apply popover flags the same).
use crate::carry::MISS_COVER;

/// Bisect one slider of `layer` on `photo` until `read` under its Mask reaches `goal`.
/// `read` rises with the slider (Exposure brightens, Temp warms).
#[allow(clippy::too_many_arguments)]
fn solve(
    lib: &Library,
    photo: &Photo,
    r: &Recipe,
    at: usize,
    w: &[f32],
    base: &Base,
    set: fn(&mut crate::recipe::Local, f64),
    range: (f64, f64),
    read: &str,
    goal: f64,
) -> Result<(f64, f64)> {
    let (mut lo, mut hi) = range;
    let mut best = (0.0, f64::INFINITY, 0.0);
    for _ in 0..8 {
        let mid = (lo + hi) / 2.0;
        let mut t = r.clone();
        set(&mut t.local[at], mid);
        let img = stacked(lib, photo, &lib.with_look(photo, &t)?, base, MATCH_EDGE)?;
        let got = under(&img, w)[read].as_f64().unwrap_or(0.0);
        if (got - goal).abs() < best.1 {
            best = (mid, (got - goal).abs(), got);
        }
        if got < goal {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok((best.0, best.2))
}

fn match_layer(lib: &mut Library, a: MatchLayer, batch: Option<BatchId>) -> Result<Vec<Part>> {
    let from = lib.find_photo(a.from_photo)?;
    let own = match &a.recipe {
        Some(r) => Recipe::from_value(r)?,
        None => lib.current_recipe(a.from_photo)?,
    };
    // A click selection finds the same thing on each Photo it goes to.
    let src = crate::carry::anchor(lib, &from, &lib.with_look(&from, &own)?)?;
    let layer = src
        .local
        .iter()
        .find(|l| l.id == a.local_id)
        .cloned()
        .ok_or_else(|| Error(format!("no Layer {:?} on Photo {}", a.local_id, from.id)))?;
    let base = Base::new(lib, &from, &src, MATCH_EDGE)?;
    let w = base.plane(lib, &from, &layer.mask)?;
    let goal = under(&stacked(lib, &from, &src, &base, MATCH_EDGE)?, &w);
    let (goal_l, goal_b) = (
        goal["lightness"].as_f64().unwrap_or(50.0),
        goal["warmth"].as_f64().unwrap_or(0.0),
    );

    let mut out = BTreeMap::new();
    let mut writes = Vec::new();
    for &id in a.photo_ids.iter().filter(|&&id| id != a.from_photo) {
        let photo = lib.find_photo(id)?;
        let mut r = lib.current_recipe(id)?;
        let at = match r.local.iter().position(|l| l.id == layer.id) {
            Some(i) => {
                r.local[i] = layer.clone();
                i
            }
            None => {
                r.local.push(layer.clone());
                r.local.len() - 1
            }
        };
        let shown = lib.with_look(&photo, &r)?;
        let base = Base::new(lib, &photo, &shown, MATCH_EDGE)?;
        let w = base.plane(lib, &photo, &layer.mask)?;
        if covers(&w) < MISS_COVER {
            out.insert(
                id,
                json!({ "missed": true, "note": "the Mask found nothing here; copied as is" }),
            );
            writes.push((id, r));
            continue;
        }
        // A match this far from the Layer's own sliders means another scene, not other
        // light: that slider keeps the source's value, and the Photo says so.
        let (own_e, own_t) = (layer.adjust.exposure, layer.adjust.temp);
        let (exposure, mut l) = solve(
            lib,
            &photo,
            &r,
            at,
            &w,
            &base,
            |l, v| l.adjust.exposure = v,
            (-4.0, 4.0),
            "lightness",
            goal_l,
        )?;
        let far_e = (exposure - own_e).abs() > MATCH_MOST_EV;
        r.local[at].adjust.exposure = if far_e {
            own_e
        } else {
            (exposure * 100.0).round() / 100.0
        };
        let (temp, mut b) = solve(
            lib,
            &photo,
            &r,
            at,
            &w,
            &base,
            |l, v| l.adjust.temp = v,
            (-100.0, 100.0),
            "warmth",
            goal_b,
        )?;
        let far_t = (temp - own_t).abs() > MATCH_MOST_TEMP;
        r.local[at].adjust.temp = if far_t { own_t } else { temp.round() };
        if far_e || far_t {
            let img = stacked(lib, &photo, &lib.with_look(&photo, &r)?, &base, MATCH_EDGE)?;
            let got = under(&img, &w);
            l = got["lightness"].as_f64().unwrap_or(l);
            b = got["warmth"].as_f64().unwrap_or(b);
        }
        let mut v = json!({
            "exposure": r.local[at].adjust.exposure,
            "temp": r.local[at].adjust.temp,
            "lightness": l, "warmth": b,
            "off_by": { "lightness": ((l - goal_l) * 10.0).round() / 10.0, "warmth": ((b - goal_b) * 10.0).round() / 10.0 },
        });
        if far_e || far_t {
            let kept = match (far_e, far_t) {
                (true, true) => "Exposure and Temp",
                (true, false) => "Exposure",
                _ => "Temp",
            };
            v["unlike"] = json!(true);
            v["note"] = json!(format!(
                "this Photo is too unlike the source to match (it needed Exposure {:+.1}, Temp {:+.0}); {kept} kept as on the source",
                exposure, temp
            ));
        }
        out.insert(id, v);
        writes.push((id, r));
    }
    let ids: Vec<PhotoId> = writes.iter().map(|(id, _)| *id).collect();
    if ids.is_empty() {
        return Err(Error(
            "pick Photos other than the one the Layer comes from".into(),
        ));
    }
    if a.dry_run {
        let recipes: BTreeMap<PhotoId, Value> =
            writes.iter().map(|(id, r)| (*id, r.to_value())).collect();
        return one(
            json!({ "goal": { "lightness": goal_l, "warmth": goal_b }, "photos": out, "recipes": recipes }),
        );
    }
    lib.atomic(|lib| {
        lib.check_revisions(&ids, a.expected.as_ref())?;
        let batch = batch_or(lib, batch, "match_layer")?;
        for (id, r) in &writes {
            lib.write_recipe(*id, &r.to_value(), Author::Ai, Some(batch))?;
        }
        let revisions = lib.revisions(&ids)?;
        one(json!({ "batch_id": batch, "revisions": revisions, "goal": { "lightness": goal_l, "warmth": goal_b }, "photos": out }))
    })
}

fn capitalise(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_else(|| "Words".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_mask_says_how_to_write_every_kind() {
        let e = serde_json::from_value::<crate::masks::Shape>(json!({ "kind": "?" })).unwrap_err();
        let e = e.to_string();
        let kinds: Vec<&str> = e.split('`').skip(3).step_by(2).collect();
        assert!(kinds.len() > 10, "{e}");
        for kind in kinds {
            assert!(MASK_KINDS.contains(kind), "{kind}");
        }
    }
}
