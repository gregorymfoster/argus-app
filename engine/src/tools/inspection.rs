//! Render saved and unsaved Recipes at the same framing. Only bounded JPEGs cross MCP.
use super::*;
use crate::RgbImage;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RenderPhoto {
    set: Option<BTreeMap<String, Value>>,
    #[serde(default)]
    relative: bool,
    #[serde(default)]
    compact: bool,
    #[serde(default)]
    compare: bool,
    #[serde(default)]
    original: bool,
    before_version: Option<i64>,
    region: Option<Region>,
    face: Option<usize>,
    version: Option<i64>,
    framing_version: Option<i64>,
    pub(super) photo_id: PhotoId,
    pub(super) long_edge: Option<u32>,
    pub(super) recipe: Option<Value>,
    /// Try a Preset on top (not saved), at `amount` percent (default 100).
    preset: Option<String>,
    amount: Option<f64>,
}

pub(super) fn region_schema() -> Value {
    json!({"type":"object","required":["x","y"],"additionalProperties":false,
        "description":"1:1 detail centered at x,y on the visible image after crop and rotation. edge in pixels, default 512.",
        "properties":{"x":{"type":"number","minimum":0,"maximum":1},
            "y":{"type":"number","minimum":0,"maximum":1},
            "edge":{"type":"integer","minimum":32,"maximum":MAX_PREVIEW_EDGE}}})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Region {
    x: f64,
    y: f64,
    edge: Option<u32>,
}

impl Region {
    fn validate(&self) -> Result<()> {
        if !(0.0..=1.0).contains(&self.x) || !(0.0..=1.0).contains(&self.y) {
            return Err(Error("Detail center outside visible frame".into()));
        }
        if self
            .edge
            .is_some_and(|e| !(32..=MAX_PREVIEW_EDGE).contains(&e))
        {
            return Err(Error(format!(
                "Choose a detail edge between 32 and {MAX_PREVIEW_EDGE} pixels"
            )));
        }
        Ok(())
    }

    fn face(
        lib: &Library,
        photo: &Photo,
        index: usize,
        matrix: [f64; 6],
        edge: Option<u32>,
    ) -> Result<Self> {
        use crate::analyzers::{faces, facts};
        let boxes = faces::read(&facts(lib, photo, &["faces"])?["faces"]);
        let face = boxes
            .get(index)
            .ok_or_else(|| Error(format!("No face {index} on Photo {}", photo.id)))?;
        let [a, b, c, d, tx, ty] = matrix;
        let u = (face.x + face.w / 2.0) as f64 - tx;
        let v = (face.y + face.h / 2.0) as f64 - ty;
        let det = a * d - b * c;
        Ok(Self {
            x: (d * u - c * v) / det,
            y: (a * v - b * u) / det,
            edge,
        })
    }

    fn extract(&self, img: RgbImage) -> (RgbImage, Value) {
        let edge = self.edge.unwrap_or(512) as usize;
        let (w, h) = (edge.min(img.width), edge.min(img.height));
        let origin = |center: f64, frame: usize, length: usize| {
            ((center * frame as f64).round() as usize)
                .saturating_sub(length / 2)
                .min(frame - length)
        };
        let x = origin(self.x, img.width, w);
        let y = origin(self.y, img.height, h);
        let mut data = Vec::with_capacity(w * h * 3);
        for row in img.data.chunks_exact(img.width * 3).skip(y).take(h) {
            data.extend_from_slice(&row[x * 3..(x + w) * 3]);
        }
        (
            RgbImage {
                width: w,
                height: h,
                data,
            },
            json!({"left":x,"top":y,"width":w,"height":h,
            "frame_width":img.width,"frame_height":img.height,"scale":1}),
        )
    }
}

fn beside(before: &[RgbImage], after: &RgbImage) -> Result<RgbImage> {
    if before
        .iter()
        .any(|b| b.width != after.width || b.height != after.height)
    {
        return Err(Error("Comparison frames have different dimensions".into()));
    }
    let stride = after.width * 3;
    let panels = before.len() + 1;
    let mut data = Vec::with_capacity(after.data.len() * panels);
    for y in 0..after.height {
        for img in before.iter().chain(std::iter::once(after)) {
            data.extend_from_slice(&img.data[y * stride..(y + 1) * stride]);
        }
    }
    Ok(RgbImage {
        width: after.width * panels,
        height: after.height,
        data,
    })
}

pub(super) fn render_parts(lib: &Library, a: RenderPhoto, max_edge: u32) -> Result<Vec<Part>> {
    if a.face.is_some() && a.region.is_some() {
        return Err(Error("Choose face or region".into()));
    }
    // Read the Look, Recipe, historical Versions and revision in one snapshot.
    // Decode after releasing it: face and Mask analysis can write Facts.
    let (photo, revision, recipe, effective, before) = lib.snapshot(|lib| {
        let photo = lib.find_photo(a.photo_id)?;
        let revision = lib.revision(photo.id)?;
        let mut recipe = match (&a.recipe, a.version) {
            (Some(_), Some(_)) => return Err(Error("Choose recipe or version".into())),
            (Some(v), None) => Recipe::from_value(v)?,
            (None, Some(n)) => lib.saved_recipe(a.photo_id, n)?,
            _ => lib.current_recipe(a.photo_id)?,
        };
        if let Some(n) = a.framing_version {
            recipe.crop = lib.saved_recipe(a.photo_id, n)?.crop;
        }
        if let Some(id) = &a.preset {
            let amount = a.amount.unwrap_or(100.0) / 100.0;
            let yours = crate::presets::yours(lib)?;
            let p = crate::presets::find_in(lib, id)?;
            recipe = crate::presets::apply_among(&recipe, &p, amount, &yours)?;
        }
        if let Some(settings) = &a.set {
            for (k, v) in settings {
                recipe.set_value(k, v, a.relative)?;
            }
        }
        // Read panels in display order. Version 0 is the untouched original.
        let mut before = Vec::new();
        if a.original && a.before_version != Some(0) {
            before.push((json!(0), Recipe::default()));
        }
        if a.compare || a.before_version.is_some() {
            before.push(match a.before_version {
                None => (json!("saved"), lib.current_recipe(photo.id)?),
                Some(n) => (json!(n), lib.saved_recipe(photo.id, n)?),
            });
        }
        for (_, r) in &mut before {
            r.crop = recipe.crop;
            *r = lib.with_look(&photo, r)?;
        }
        let effective = lib.with_look(&photo, &recipe)?;
        Ok((photo, revision, recipe, effective, before))
    })?;
    let transform = crate::geometry::to_original(photo.width, photo.height, &recipe.crop);
    let region = match a.face {
        Some(index) => Some(Region::face(lib, &photo, index, transform, a.long_edge)?),
        None => a.region,
    };
    if let Some(region) = &region {
        region.validate()?;
    }
    let edge = region
        .is_none()
        .then(|| a.long_edge.unwrap_or(1024).clamp(64, max_edge) as usize);
    let draw = |r: &Recipe| -> Result<_> {
        let (img, state) = render::inspected(lib, &photo, r, edge)?;
        let (img, bounds) = match &region {
            Some(reg) => reg.extract(img),
            None => (img, Value::Null),
        };
        Ok((
            img,
            bounds,
            json!({"requested":r.global.more("denoise"),"state":state}),
        ))
    };
    let (img, bounds, denoise) = draw(&effective)?;
    let light = crate::signals::light(&img);
    let source = if a.set.is_some()
        || a.recipe.is_some()
        || a.preset.is_some()
        || a.framing_version.is_some()
    {
        "draft"
    } else if a.version.is_some() {
        "version"
    } else {
        "saved"
    };
    let mut info = json!({"photo_id":photo.id,"revision":revision,"source":source,"version":a.version,
        "denoise":denoise,"uses_current_look":recipe.look.is_some(),"to_original":transform,
        "light":light.line()});
    if !a.compact {
        info["recipe"] = recipe.to_value();
        info["light_stats"] = json!(light);
    }
    if !bounds.is_null() {
        info["region"] = bounds;
    }
    let img = if before.is_empty() {
        img
    } else {
        let mut legend = json!({"right":source});
        let mut panels = Vec::new();
        for ((label, r), position) in before.into_iter().zip(["left", "middle"]) {
            let (panel, _, state) = draw(&r)?;
            legend[position] = label;
            legend[format!("denoise_{position}")] = state;
            legend[format!("light_{position}")] = json!(crate::signals::light(&panel).line());
            panels.push(panel);
        }
        info["comparison"] = legend;
        beside(&panels, &img)?
    };
    info["width"] = json!(img.width);
    info["height"] = json!(img.height);
    Ok(vec![
        Part::Json(info),
        Part::Jpeg(render::encode_jpeg(
            &img,
            if region.is_some() { 96 } else { 85 },
        )?),
    ])
}

pub(super) fn export_spec() -> ToolSpec {
    ToolSpec{
        name:"inspect_export",
        description:"See the actual JPEG, HEIC (Mac) or TIFF from the last recorded Export. Pass its export settings. Returns a verified preview or native detail. Optionally pin the BLAKE3 digest from export_plan.",
        input_schema:json!({"type":"object","required":["photo_id","export"],"properties":{
            "photo_id":{"type":"integer"},"export":{"type":"object","required":["folder"],"properties":{"folder":{"type":"string"}}},
            "digest":{"type":"string"},"long_edge":{"type":"integer","minimum":64,"maximum":MAX_PREVIEW_EDGE},
            "region":region_schema(),
            "face":{"type":"integer","minimum":0,"description":"1:1 detail of this face using the framing recorded at Export."}
        }}),
        read_only:true,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inspect {
    photo_id: PhotoId,
    export: Value,
    digest: Option<String>,
    region: Option<Region>,
    face: Option<usize>,
    long_edge: Option<u32>,
}

pub(super) fn inspect_export(lib: &Library, args: Value) -> Result<Vec<Part>> {
    let mut a: Inspect = parse(args)?;
    if !a.export.is_object() {
        return Err(Error("Pass Export settings".into()));
    }
    let folder = export::expand_home(
        a.export["folder"]
            .as_str()
            .ok_or_else(|| Error("Pass the export folder".into()))?,
    );
    a.export["photo_ids"] = json!([a.photo_id]);
    let settings: exports::ExportPhotos = parse(a.export)?;
    let receipt=lib.export_receipt(a.photo_id,&settings.destination())?.ok_or_else(||Error("No recorded Export at this destination. Check export settings and Usage recording.".into()))?;
    let invalid =
        || Error("Export file is missing or has changed. Check export_plan with verify.".into());
    let path = Path::new(receipt["path"].as_str().ok_or_else(invalid)?);
    let digest = receipt["digest"].as_str().ok_or_else(invalid)?;
    if a.digest.as_deref().is_some_and(|d| d != digest)
        || !path.starts_with(&folder)
        || !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && receipt["bytes"] == m.len())
        || !path
            .canonicalize()
            .is_ok_and(|p| folder.canonicalize().is_ok_and(|f| p.starts_with(f)))
    {
        return Err(invalid());
    }
    // Decode precisely the bytes hashed, even if the destination changes after the read.
    let bytes = std::fs::read(path).map_err(|_| invalid())?;
    if blake3::hash(&bytes).to_hex().as_str() != digest {
        return Err(invalid());
    }
    let photo = lib.find_photo(a.photo_id)?;
    let region = match (a.face, a.region) {
        (Some(_), Some(_)) => return Err(Error("Choose face or region".into())),
        (Some(index), None) => {
            let recipe = Recipe::from_value(&receipt["recipe"])?;
            Some(Region::face(
                lib,
                &photo,
                index,
                crate::geometry::to_original(photo.width, photo.height, &recipe.crop),
                a.long_edge,
            )?)
        }
        (_, r) => r,
    };
    if let Some(region) = &region {
        region.validate()?;
    }
    let img = decode_export(&bytes, receipt["format"] == "heic")?;
    let edge = a.long_edge.unwrap_or(1024).clamp(64, MAX_PREVIEW_EDGE);
    let mut info = json!({"photo_id":a.photo_id,"source":"export","verified":true,"digest":digest,
        "revision":receipt["revision"],"current_revision":lib.revision(a.photo_id)?,"format":receipt["format"]});
    let rgb = if region.is_none() && img.width().max(img.height()) > edge {
        img.resize(edge, edge, image::imageops::FilterType::Triangle)
            .into_rgb8()
    } else {
        img.into_rgb8()
    };
    let img = RgbImage {
        width: rgb.width() as usize,
        height: rgb.height() as usize,
        data: rgb.into_raw(),
    };
    let img = if let Some(r) = region {
        let (img, bounds) = r.extract(img);
        info["region"] = bounds;
        img
    } else {
        img
    };
    info["width"] = json!(img.width);
    info["height"] = json!(img.height);
    info["light"] = json!(crate::signals::light(&img).line());
    let jpeg = render::encode_jpeg(&img, 96)?;
    // Argus embeds this profile for Display P3 JPEGs. Keep it on the preview.
    let profile = crate::icc::display_p3();
    let jpeg = if receipt["format"] == "jpeg"
        && bytes[..bytes.len().min(131072)]
            .windows(profile.len())
            .any(|w| w == profile)
    {
        crate::icc::with_icc(&jpeg, &profile)
    } else {
        jpeg
    };
    Ok(vec![Part::Json(info), Part::Jpeg(jpeg)])
}

fn decode_export(bytes: &[u8], heic: bool) -> Result<image::DynamicImage> {
    if heic && cfg!(target_os = "macos") {
        // sips is the same system codec used in export::heic. Work on a private
        // copy of the already verified bytes, never the original file.
        let convert = || -> std::io::Result<_> {
            let dir = tempfile::tempdir()?;
            let input = dir.path().join("verified.heic");
            let output = dir.path().join("proof.tiff");
            std::fs::write(&input, bytes)?;
            let result = std::process::Command::new("/usr/bin/sips")
                .args([
                    "-m",
                    "/System/Library/ColorSync/Profiles/sRGB Profile.icc",
                    "-s",
                    "format",
                    "tiff",
                ])
                .arg(input)
                .arg("--out")
                .arg(&output)
                .output()?;
            if !result.status.success() {
                return Err(std::io::Error::other("HEIC conversion failed"));
            }
            std::fs::read(output)
        };
        let tiff = convert().map_err(|e| Error(format!("Read HEIC: {e}")))?;
        return image::load_from_memory(&tiff).map_err(|e| Error(format!("Read HEIC: {e}")));
    }
    image::load_from_memory(bytes).map_err(|e| Error(format!("Read Export: {e}")))
}
