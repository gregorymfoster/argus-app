//! Recipe tools: read, write and edit a Photo's Recipe, and render it.

use super::*;
use crate::library::StagedEdit;

pub(super) fn specs() -> Vec<ToolSpec> {
    let id = json!({ "type": "integer" });
    let ids = json!({ "type": "array", "items": { "type": "integer" }, "minItems": 1 });
    vec![
        ToolSpec {
            name: "read_recipe",
            description: "Read a Photo's current Recipe (its JSON edit settings) and Version, or null if it was never edited.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": { "photo_id": id } }),
            read_only: true,
        },
        ToolSpec {
            name: "write_recipe",
            description: "Save a whole Recipe as a new Version on one or many Photos, as one undoable batch: {\"schema\":1, \"global\":{sliders}, \"look\":null, \"correction\":{...}, \"local\":[]}, sliders as in edit_recipe. Prefer edit_recipe to change a few settings. Originals are never touched.",
            input_schema: json!({ "type": "object", "required": ["photo_ids", "recipe"], "properties": {
                "photo_ids": ids, "expected":{"type":"object","description":"Pass revisions from review_selection to reject intervening changes, including retries."}, "recipe": { "type": "object" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "edit_recipe",
            description: EDIT_RECIPE_DOC,
            input_schema: json!({ "type": "object", "required": ["photo_ids", "set"], "properties": {
                "photo_ids": ids, "expected":{"type":"object","description":"Pass revisions from review_selection to reject intervening changes, including retries."},
                "set": { "type": "object", "additionalProperties": { "type": ["number", "array", "string", "object"] },
                    "description": "Setting path -> value, e.g. {\"exposure\": 0.3, \"temp\": -10, \"hsl.blue.sat\": -20, \"crop.aspect\": \"4:5\"}; a list only for curve.<rgb|red|green|blue> and pointColor" },
                "relative": { "type": "boolean", "description": "Add to the current values instead of replacing them (default false)" } } }),
            read_only: false,
        },
        ToolSpec {
            name:"propose_edits",
            description:"Give each reviewed Photo its own edit_recipe settings. By default stages Suggestions for review in Argus. Only with an explicit request to apply now, set apply to true for a single undoable batch. Omit excluded Photos. Any stale revision cancels the entire call.",
            input_schema:json!({"type":"object","required":["expected","edits"],"properties":{
                "expected":{"type":"object","description":"revisions from review_selection"},
                "apply":{"type":"boolean","default":false},
                "edits":{"type":"array","minItems":1,"items":{"type":"object","required":["photo_id","set"],"properties":{
                    "photo_id":id,"set":{"type":"object"},"relative":{"type":"boolean"},"note":{"type":"string"}}}}
            }}),
            read_only:false,
        },
        ToolSpec {
            name: "render_photo",
            description: "See a Photo with its edits: renders it from the original with its current Recipe (or the `recipe` you pass, without saving it) and returns a JPEG (long edge 1024 by default, at most 1536) and `light`, the render measured (luma percentiles, clipped and crushed percent, zones, mid-tone colour cast): trust those numbers over your eye for brightness and clipping. About a second for a RAW.",
            input_schema: json!({ "type": "object", "required": ["photo_id"], "properties": {
                "photo_id": id,
                "set":{"type":"object","description":"Try edit_recipe slider paths on the selected Recipe without saving."},
                "relative":{"type":"boolean"}, "compact":{"type":"boolean","description":"Omit the full Recipe and numeric light_stats."},
                "compare":{"type":"boolean","description":"Place the saved edit beside the requested one, in its framing."},
                "original":{"type":"boolean","description":"Show the original first. With compare: original, saved, draft."},
                "before_version":{"type":"integer","description":"Show this Version instead of the saved edit. Use 0 for original."},
                "region": inspection::region_schema(),
                "face":{"type":"integer","minimum":0,"description":"1:1 crop around this analyze_photo face. long_edge sets its size (default 512)."},
                "version":id, "framing_version":id, "long_edge": { "type": "integer", "minimum": 64, "maximum": MAX_PREVIEW_EDGE },
                "recipe": { "type": "object", "description": "Try a Recipe without saving it" },
                "preset": { "type": "string", "description": "Try a Preset (list_presets) on top, without saving it" },
                "amount": { "type": "number", "minimum": 0, "maximum": 200, "description": "The Preset's Amount, percent (default 100)" } } }),
            read_only: true,
        },
    ]
}

impl Tools {
    pub(super) fn call_edit(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "read_recipe" => {
                let a: PhotoArg = parse(args)?;
                lib.find_photo(a.photo_id)?;
                lib.snapshot(|lib| {
                    let mut saved = to_json(lib.read_recipe(a.photo_id)?)?;
                    if !saved.is_null() {
                        saved["revision"] = json!(lib.revision(a.photo_id)?);
                    }
                    one(saved)
                })
            }
            "write_recipe" => lib.atomic(|lib| {
                let a: WriteRecipe = parse(args)?;
                lib.check_revisions(&a.photo_ids, a.expected.as_ref())?;
                if !a.recipe.is_object() {
                    return Err(Error("recipe must be a JSON object".into()));
                }
                let mut recipe = Recipe::from_value(&a.recipe)?;
                if let Some(k) = recipe.other.keys().next() {
                    return Err(Error(format!(
                        "unknown Recipe field {k:?}: sliders go under \"global\" (e.g. {{\"global\": {{\"exposure\": 0.3}}}}); top-level fields are schema, global, look, correction and local"
                    )));
                }
                recipe.global = recipe.global.clamped();
                for &id in &a.photo_ids {
                    lib.find_photo(id)?;
                }
                let batch = batch_or(lib, batch, "write_recipe")?;
                let mut versions = BTreeMap::new();
                for &id in &a.photo_ids {
                    versions.insert(
                        id,
                        lib.write_recipe(id, &recipe.to_value(), Author::Ai, Some(batch))?,
                    );
                }
                let revisions = lib.revisions(&a.photo_ids)?;
                one(json!({ "batch_id": batch, "revisions": revisions, "versions": versions }))
            }),
            "propose_edits"=>{
                let a:ProposeEdits=parse(args)?;
                for edit in &a.edits {
                    settings::read_heads(&lib,&[edit.photo_id],&edit.set);
                }
                lib.atomic(|lib|{
                let ids:Vec<_>=a.edits.iter().map(|e|e.photo_id).collect();
                lib.check_revisions(&ids,Some(&a.expected))?;
                let mut edits=Vec::new();
                for edit in a.edits {
                    if edit.set.is_empty(){return Err(Error("set at least one setting per Photo".into()));}
                    let photo=lib.find_photo(edit.photo_id)?;
                    let mut recipe=lib.current_recipe(edit.photo_id)?;
                    settings::put(lib,&photo,&mut recipe,&edit.set,edit.relative)?;
                    edits.push(StagedEdit{photo:edit.photo_id,title:"Assistant edit".into(),note:edit.note,recipe:recipe.to_value()});
                }
                if !a.apply {
                    return one(json!({"applied":false,"suggestion_ids":lib.stage_edits(&edits)?,"photo_ids":ids}));
                }
                let batch=batch_or(lib,batch,"Assistant edits")?;
                for edit in edits {
                    lib.write_recipe(edit.photo,&edit.recipe,Author::Ai,Some(batch))?;
                }
                one(json!({"applied":true,"batch_id":batch,"photo_ids":ids,"revisions":lib.revisions(&ids)?}))
            })},
            "edit_recipe" => {
                let a: EditRecipe = parse(args)?;
                settings::read_heads(&lib, &a.photo_ids, &a.set);
                lib.atomic(|lib| {
                lib.check_revisions(&a.photo_ids, a.expected.as_ref())?;
                if a.set.is_empty() {
                    return Err(Error("set at least one setting".into()));
                }
                let mut next = Vec::new();
                for &id in &a.photo_ids {
                    let photo = lib.find_photo(id)?;
                    let mut r = lib.current_recipe(id)?;
                    settings::put(lib, &photo, &mut r, &a.set, a.relative)?;
                    next.push((id, r));
                }
                let batch = batch_or(lib, batch, "edit_recipe")?;
                let mut out = BTreeMap::new();
                for (id, r) in next {
                    let version = lib.write_recipe(id, &r.to_value(), Author::Ai, Some(batch))?;
                    // The global sliders, plus any other part of the Recipe this call
                    // touched (lensBlur, crop, ...), so the reply shows what changed.
                    let v = r.to_value();
                    let mut reply = json!({ "version": version, "global": r.global });
                    for path in a.set.keys() {
                        let head = path.split('.').next().unwrap_or(path);
                        if head != "global" && head != "version" {
                            if let Some(part) = v.get(head) {
                                reply[head] = part.clone();
                            }
                        }
                    }
                    out.insert(id, reply);
                }
                let revisions = lib.revisions(&a.photo_ids)?;
                one(json!({ "batch_id": batch, "revisions": revisions, "photos": out }))
            })
            }
            "render_photo" => render_parts(&lib, parse(args)?, MAX_PREVIEW_EDGE),
            other => Err(unknown_tool(other)),
        }
    }
}

const EDIT_RECIPE_DOC: &str = "Change a few edit settings on one or many Photos as one undoable batch, keeping the rest of each Recipe. \
Settings follow Lightroom's Edit panel, its names and units; 0 means unchanged unless a default is given. \
LIGHT: exposure in stops (-5..5); contrast, highlights, shadows, whites, blacks -100..100. \
TONE CURVE: curve.<highlights|lights|darks|shadows> -100..100 bend one tonal region (lights +20 brightens upper mids, shadows -20 deepens the low end); \
curve.<splitShadows|splitMidtones|splitHighlights> 0..100 move the region borders (defaults 25, 50, 75); \
curve.rgb, curve.red, curve.green, curve.blue: point curves as a list [[in, out], ...] on 0..255 (e.g. a fade: [[0, 20], [255, 255]]; [] resets); \
curve.refineSat 0..100 (default 100) keeps that much of the curves' saturation change. \
COLOR: temp (+ warmer, - cooler) and tint (+ magenta, - green) -100..100, relative to as shot (white_balance sets them from a preset or a grey point); \
vibrance (muted colours, spares skin) and saturation -100..100 (saturation -100 is black and white). \
COLOR MIXER: hsl.<red|orange|yellow|green|aqua|blue|purple|magenta>.<hue|sat|lum> -100..100 (skin lives in orange; skies in blue and aqua). \
POINT COLOR: pointColor, a list of {hue 0..360, sat 0..100, lum 0..100 (the colour to target, as sampled), hueShift, satShift, lumShift -100..100, range 0..100 (default 50)} for one exact colour. \
COLOR GRADING: grading.<shadows|midtones|highlights|global>.hue 0..360 (0 red, 40 orange, 60 yellow, 120 green, 200 teal, 220 blue, 280 purple), .sat 0..100 (10-30 is subtle), .lum -100..100; \
grading.blending 0..100 (default 50, how much the ranges overlap), grading.balance -100..100 (+ gives highlights more of the range). Teal shadows + orange highlights is the classic film grade. \
EFFECTS: texture -100..100 (fine detail: + crisper, - smoother skin); clarity -100..100 (midtone local contrast: + punchy, - soft glow); dehaze -100..100 (+ cuts haze and adds depth, - adds atmosphere); \
vignette -100..100 (post-crop: - darker corners, + lighter) with vignetteMidpoint 0..100 (default 50, higher = smaller), vignetteRoundness -100..100, vignetteFeather 0..100 (default 50), vignetteHighlights 0..100 (protects bright corners); \
ATTENTION: quiet 0..100 takes the shout out of what pulls the eye from the subject (a bright sign, a red cup, a lit window at an edge): each thing is pulled toward its own surroundings in light and colour, strongest near the frame's edges and gone by the faces and the subject, with no smudge or outline (30-60 on most frames, 80+ for a busy street). read_light's `prescribe` names what it would quiet. \
LIGHT (people photos, the whole frame, never cut to a person): lightPools 0..100 is a wide warm pool of light around the faces while the rest of the room falls darker and a little less colourful (50-70 on a party or a dim room); faceLight 0..100 makes the light and shade already across each face stronger, so faces look sculpted, not flat (30-50); skinMatch 0..100 moves every face's skin colour towards the group's, for mixed light (40-60, needs two faces); keepSkin 0..100 gives skin-coloured pixels back their own hue and saturation under a strong grade (a cold white balance, colour grading, the mixer), keeping the grade's lightness (50-80 with a bold grade, off otherwise). \
FILM: film 0..100 is colour negative film on warm paper: pales highlights, leans reds to gold, softens black and white, keeps skin and brightness (50-80 reads as film, not as a filter); \
halation 0..100 is the faint red-orange glow film has round lamps and string lights, and touches nothing else (20-40); \
glow 0..100 is light spreading softly from the bright parts, a diffusion filter or Orton print: backlight, golden hour, window light, weddings (10-25 a subtle filter, 40+ dreamy; leave it off detailed landscapes and flat midday light); \
grain 0..100 is film grain, in the picture's own density, strongest in the midtones, the same at any size (10-25 is 400 film, 40 is pushed), with grainSize 0..100 (default 25, a 35 mm frame) and grainRoughness 0..100 (default 50, higher = clumpier). \
DETAIL: sharpen 0..150 (Lightroom applies 40 to RAWs), sharpenRadius 0.5..3 px (default 1), sharpenDetail 0..100 (default 25), sharpenMasking 0..100 (higher = edges only); \
noise 0..100 luminance noise reduction with noiseDetail (default 50) and noiseContrast; colorNoise 0..100 with colorNoiseDetail and colorNoiseSmoothness (default 50). Detail shows at full size more than in a small render. \
denoise 0..100 is AI Denoise (RAW only, like Lightroom's Denoise; 0 = off, 50 is a good start for high-ISO indoor and night shots, higher looks smoother and waxier): far cleaner than noise, which it replaces. Auto Denoise already sets it on noisy RAWs from the noise measured in the file (none on clean frames, about 60 at ISO 12800 indoors, at most 70), so leave it unless the person asks or you want it smoother or crisper. The first time it runs the model over the whole frame as a background job (minutes); renders show it once that finishes. \
OPTICS: lensCorrections \"off\" (default), \"on\" (distortion, vignetting and chromatic aberration, from the lens data Sony writes into each ARW; a DNG that brings its own corrections, such as a Leica Q's, always uses them) or \"camera\" (only the corrections the camera made to its own JPEG); removeCA 1 removes lateral chromatic aberration; defringePurple, defringeGreen 0..20 take colour out of fringes at strong edges; distortion -100..100 (+ straightens barrel); upright -15..15 degrees stands up converging verticals (+ when they meet above the frame; read_light's prescribe measures it); lensVignette -100..100 (+ brightens dark lens corners) with lensVignetteMidpoint (default 50). \
CALIBRATION: calibration.shadowsTint -100..100 (+ magenta); calibration.<red|green|blue>.<hue|sat> -100..100 shift the camera primaries (blue sat +30 is a popular richer-colour trick). \
LENS BLUR (Lightroom's, from a depth model; nothing is generated): lensBlur.amount 0..100 (0 = off; 40-60 reads as a fast prime, 100 is very shallow), lensBlur.boost 0..100 (default 50, how much out-of-focus highlights bloom), lensBlur.bokeh \"circle\" | \"bubble\" | \"blade\" | \"ring\", lensBlur.focus [from, to] on depth 0 (farthest) .. 100 (nearest), or null to focus on the subject (the default); lensBlur.focusBrush and lensBlur.blurBrush take brush dots [{x, y, r}] to keep areas sharp or blur them. view_depth shows the depth map, the focal range and the range around a point. \
RETOUCH: skin (natural smoothing of every person's skin), evenTone (evens blotchy colour and redness in skin, keeps light and texture), evenLight (evens the light and dark patches side light leaves in skin, as dodge and burn does, keeps pores and lines; 20-40 on a close face, the gentle alternative to skin), eyes (brighter, crisper eyes), underEye (lifts the dark under each eye toward the cheek, keeps lines; 20-40) and teeth (whiter teeth), 0..100, found by local models. \
correction.exposure (stops) and correction.wbK (Kelvin) for the per-Photo baseline under a Look, and correction.face (stops of light on faces). \
crop.turns rotates (Lightroom's Rotate Left / Right) in quarter turns clockwise, 0..3, before the rest; \
crop.angle straightens in degrees (-45..45, + turns clockwise); crop.x, crop.y, crop.w, crop.h crop as fractions 0..1 of the \
rotated, straightened frame (never shows empty corners). crop.aspect \"1:1\", \"4:5\" or \"16:9\" (width:height) takes the largest crop of that shape inside the x, y, w, h you pass with it, or inside the whole Photo, centred but holding the faces in it: look at the result. To rotate several Photos use rotate_photos. \
For changes to one region (the sky, a face, a drawn area) use add_mask. Check the result with render_photo.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditRecipe {
    photo_ids: Vec<PhotoId>,
    expected: Option<BTreeMap<PhotoId, String>>,
    set: BTreeMap<String, Value>,
    #[serde(default)]
    relative: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteRecipe {
    photo_ids: Vec<PhotoId>,
    expected: Option<BTreeMap<PhotoId, String>>,
    recipe: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeEdits {
    expected: BTreeMap<PhotoId, String>,
    #[serde(default)]
    apply: bool,
    edits: Vec<ProposedEdit>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposedEdit {
    photo_id: PhotoId,
    set: BTreeMap<String, Value>,
    #[serde(default)]
    relative: bool,
    #[serde(default)]
    note: String,
}
