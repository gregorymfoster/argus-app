//! Render a Photo from its original with a Recipe: the one path the tools, the CLI and
//! export share. RAW Photos go through [`crate::develop`]; JPEG Photos through
//! [`crate::develop_rgb8`]. Originals are only read.

use crate::develop::{white::White, Process};
use crate::library::{read_rgb_upright, Library, Photo};
use crate::masks::Analysis;
use crate::pipeline::Primaries;
use crate::recipe::Recipe;
use crate::{
    decode, develop, develop_rgb8_scaled, Demosaiced, DevelopOptions, Error, Result, RgbImage,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

/// What the Mask models see in a Photo: the `segment`, `sky` and `faces` Facts (ADR
/// 0013), kept in memory while the preview is unchanged so slider drags don't re-read them.
pub fn analysis(lib: &Library, photo: &Photo) -> Result<Arc<Analysis>> {
    analysis_with(lib, photo, false)
}

/// [`analysis`], with the depth map too when `depth` (Lens Blur), computing it the first
/// time.
pub fn analysis_with(lib: &Library, photo: &Photo, depth: bool) -> Result<Arc<Analysis>> {
    type Stamp = (u64, SystemTime);
    type Mem = HashMap<PathBuf, (Stamp, Arc<Analysis>)>;
    static MEM: OnceLock<Mutex<Mem>> = OnceLock::new();
    let mem = MEM.get_or_init(Default::default);
    let stamp = std::fs::metadata(&photo.preview)
        .map(|m| (m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
        .map_err(|e| Error(format!("preview of Photo {}: {e}", photo.id)))?;
    if let Some((at, a)) = mem.lock().unwrap().get(&photo.preview) {
        if *at == stamp && (!depth || a.depth.is_some()) {
            return Ok(a.clone());
        }
    }
    let mut ids = crate::masks::ANALYSIS_FACTS.to_vec();
    if depth {
        ids.push(crate::masks::DEPTH_FACT);
    }
    let facts = crate::analyzers::facts(lib, photo, &ids)?;
    let a = Arc::new(Analysis::from_facts(&facts)?);
    mem.lock()
        .unwrap()
        .insert(photo.preview.clone(), (stamp, a.clone()));
    Ok(a)
}

/// The Analysis `recipe` needs, if it has AI Masks, retouching or Lens Blur. A Photo that
/// can't be analysed renders with the analysis made from the render itself.
pub fn masks_for(lib: &Library, photo: &Photo, recipe: &Recipe) -> Option<Arc<Analysis>> {
    if !recipe.needs_masks() {
        return None;
    }
    match analysis_with(lib, photo, recipe.lens_blur.active()) {
        Ok(a) => Some(a),
        Err(e) => {
            eprintln!("masks: {e}; analysing the render instead");
            None
        }
    }
}

/// [`render_photo`] with the Analysis its Masks need, read from the Library.
pub fn render_in(
    lib: &Library,
    photo: &Photo,
    recipe: &Recipe,
    long_edge: Option<usize>,
) -> Result<RgbImage> {
    if photo.original() == crate::library::Original::InDrive {
        return Err(Error::original_in_drive(&photo.file_name));
    }
    render_photo(photo, recipe, long_edge, masks_for(lib, photo, recipe))
}

/// Render `photo` with `recipe`, the long edge at most `long_edge` (full size if None).
/// `analysis` is the Photo's [`Analysis`] when the Recipe has AI Masks (see [`masks_for`]);
/// without one, AI Masks use an analysis of the render.
pub fn render_photo(
    photo: &Photo,
    recipe: &Recipe,
    long_edge: Option<usize>,
    analysis: Option<Arc<Analysis>>,
) -> Result<RgbImage> {
    render_photo_in(photo, recipe, long_edge, analysis, Primaries::Srgb)
}

/// [`render_photo`] with the output in `primaries` (Export's Display P3).
pub fn render_photo_in(
    photo: &Photo,
    recipe: &Recipe,
    long_edge: Option<usize>,
    analysis: Option<Arc<Analysis>>,
    primaries: Primaries,
) -> Result<RgbImage> {
    render_photo_held(photo, recipe, long_edge, analysis, primaries, None)
}

/// [`render_photo_in`] with a denoised base made for this render only (an Export's,
/// [`crate::denoise::for_export`]) in place of the cached one.
pub fn render_photo_held(
    photo: &Photo,
    recipe: &Recipe,
    long_edge: Option<usize>,
    analysis: Option<Arc<Analysis>>,
    primaries: Primaries,
    held: Option<crate::denoise::Held>,
) -> Result<RgbImage> {
    let base = held
        .map(Base::Held)
        .or_else(|| cached_base(photo, recipe, long_edge));
    render_with_base(photo, recipe, long_edge, analysis, primaries, base)
}

fn cached_base(photo: &Photo, recipe: &Recipe, long_edge: Option<usize>) -> Option<Base> {
    if crate::denoise::amount(recipe) > 0.0 {
        crate::denoise::ready_for(photo, long_edge).map(Base::File)
    } else {
        None
    }
}

/// Resolve the cached base exactly once. A worker finishing during a render must
/// never cause the returned JPEG to be described as denoised after the fact.
pub(crate) fn inspected(
    lib: &Library,
    photo: &Photo,
    recipe: &Recipe,
    long_edge: Option<usize>,
) -> Result<(RgbImage, &'static str)> {
    inspected_with(photo, recipe, long_edge, masks_for(lib, photo, recipe))
}

/// [`inspected`] with the Analysis already read, so renders can run off the Library's thread.
pub(crate) fn inspected_with(
    photo: &Photo,
    recipe: &Recipe,
    long_edge: Option<usize>,
    analysis: Option<Arc<Analysis>>,
) -> Result<(RgbImage, &'static str)> {
    if photo.original() == crate::library::Original::InDrive {
        return Err(Error::original_in_drive(&photo.file_name));
    }
    let base = cached_base(photo, recipe, long_edge);
    let state = match &base {
        Some(Base::File(p)) if Some(p.clone()) == crate::denoise::half_file(photo) => "half",
        Some(Base::File(p)) if Some(p.clone()) == crate::denoise::view_file(photo) => "view",
        Some(_) => "full",
        None if crate::denoise::amount(recipe) == 0.0 => "off",
        None if photo.kind != "raw" => "unsupported",
        None => "pending",
    };
    let img = render_with_base(photo, recipe, long_edge, analysis, Primaries::Srgb, base)?;
    Ok((img, state))
}

fn render_with_base(
    photo: &Photo,
    recipe: &Recipe,
    long_edge: Option<usize>,
    analysis: Option<Arc<Analysis>>,
    primaries: Primaries,
    base: Option<Base>,
) -> Result<RgbImage> {
    let mut img = develop_photo(photo, recipe, long_edge, analysis, primaries, base)?;
    crate::heal::apply(&mut img, &recipe.spots);
    let mut img = crate::geometry::apply(img, &recipe.crop);
    crate::effects::post_crop(&mut img, &recipe.render_adjust());
    Ok(img)
}

fn develop_photo(
    photo: &Photo,
    recipe: &Recipe,
    long_edge: Option<usize>,
    analysis: Option<Arc<Analysis>>,
    primaries: Primaries,
    base: Option<Base>,
) -> Result<RgbImage> {
    let path = Path::new(&photo.path);
    if !path.exists() {
        return Err(Error(format!(
            "the original of Photo {} is not reachable at {} (drive offline?)",
            photo.id, photo.path
        )));
    }
    match photo.kind.as_str() {
        "raw" => {
            // AI Denoise: blend the denoised base in once it exists (crate::denoise).
            let amount = crate::denoise::amount(recipe);
            let base = base.filter(|_| amount > 0.0);
            match long_edge
                .map(|e| demosaiced(path, e, recipe))
                .transpose()?
                .flatten()
            {
                Some(d) => {
                    let d = match base {
                        Some(Base::File(b)) => {
                            let den = denoised(&b, d.width, d.height)?;
                            Arc::new(blended(&d, &den.rgb, amount)?)
                        }
                        Some(Base::Held(h)) => {
                            let den = h.fit(d.width, d.height)?;
                            Arc::new(blended(&d, &den, amount)?)
                        }
                        None => d,
                    };
                    Ok(d.finish_in(
                        &crate::pipeline::Look::DEFAULT,
                        recipe,
                        analysis.as_deref(),
                        primaries,
                    ))
                }
                None => match base {
                    Some(b) => {
                        let raw = decode(path)?.made_for(recipe);
                        let (w, h) = raw.crop_size();
                        let mosaic = crate::pipeline::normalize_white_balance(&raw);
                        let mut rgb = crate::pipeline::demosaic_bilinear(&mosaic, w, h, raw.cfa);
                        raw.process.quiet(&mut rgb, w, h, true);
                        let d = Demosaiced {
                            width: w,
                            height: h,
                            rgb,
                            camera: raw.camera(),
                            thumb: Arc::new(crate::develop::thumb_of_raw(&raw)),
                            window: crate::develop::WHOLE,
                            orientation: raw.orientation,
                            scale: 1.0,
                            lens: crate::lens::Lens::new(raw.lens.clone()),
                        };
                        drop(raw);
                        let den = match b {
                            Base::File(f) => crate::denoise::base_for(&f, w, h)?,
                            Base::Held(held) => held.fit(w, h)?,
                        };
                        let d = blended(&d, &den, amount)?;
                        Ok(d.finish_in(
                            &crate::pipeline::Look::DEFAULT,
                            recipe,
                            analysis.as_deref(),
                            primaries,
                        ))
                    }
                    None => full_size(path, recipe, analysis, primaries),
                },
            }
        }
        "jpeg" | "png" | "heic" | "tiff" => {
            let mut img = read_rgb_upright(path)?;
            let full = img.width().max(img.height()) as f32;
            if let Some(e) = long_edge.map(|e| e as u32) {
                if img.width().max(img.height()) > e {
                    img = img.resize(e, e, image::imageops::FilterType::Triangle);
                }
            }
            let rgb = img.to_rgb8();
            let src = RgbImage {
                width: rgb.width() as usize,
                height: rgb.height() as usize,
                data: rgb.into_raw(),
            };
            let scale = src.width.max(src.height) as f32 / full;
            let mut out = develop_rgb8_scaled(&src, recipe, analysis.as_deref(), scale);
            primaries.from_srgb8(&mut out.data);
            Ok(out)
        }
        other => Err(Error(format!("can't render a {other} Photo yet"))),
    }
}

/// Where a render's denoised base comes from.
enum Base {
    File(std::path::PathBuf),
    Held(crate::denoise::Held),
}

fn full_size(
    path: &Path,
    recipe: &Recipe,
    analysis: Option<Arc<Analysis>>,
    primaries: Primaries,
) -> Result<RgbImage> {
    Ok(develop(
        &decode(path)?.made_for(recipe),
        &DevelopOptions {
            recipe: recipe.clone(),
            analysis,
            primaries,
            ..Default::default()
        },
    ))
}

/// `d` with the denoised base `den` (same size) blended over it at `amount`.
fn blended(d: &Demosaiced, den: &[f32], amount: f32) -> Result<Demosaiced> {
    if den.len() != d.rgb.len() {
        return Err(Error(format!(
            "denoised base is {} values, the image {}",
            den.len(),
            d.rgb.len()
        )));
    }
    let mut rgb = d.rgb.clone();
    crate::denoise::blend_detail(&mut rgb, den, d.width, amount);
    Ok(Demosaiced {
        rgb,
        width: d.width,
        height: d.height,
        camera: d.camera.clone(),
        thumb: d.thumb.clone(),
        window: d.window,
        orientation: d.orientation,
        scale: d.scale,
        lens: d.lens.fresh(),
    })
}

/// Which RAW (or denoised base) at which size: the file's length, inode and modified time
/// stand in for its content. A denoised base's modified time moves on every read (it marks
/// the base recently used for [`crate::denoise::evict`]), so a base goes by its inode
/// alone: a base is only ever replaced by a rename, which brings a new inode.
#[derive(PartialEq, Eq, Clone)]
struct Key {
    path: PathBuf,
    len: u64,
    inode: u64,
    modified: Option<SystemTime>,
    long_edge: usize,
    source: Source,
}

/// What a cached file is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A RAW, prepared for a rendering.
    Raw(Process),
    /// A denoised base. Reading one moves its modified time, so the cache must not key on it.
    Base,
}

/// Recent RAWs taken through stages 1-3, newest first. Decoding a 61 MP RAW costs ~0.2 s
/// and demosaicing another ~0.1 s, while colour and tone at 1536 px take ~10 ms, so the
/// Edit screen's sliders re-render from here. A 1536 px entry is ~19 MB, a 3072 px one ~75 MB.
static DEMOSAICED: Mutex<VecDeque<(Key, Arc<Demosaiced>)>> = Mutex::new(VecDeque::new());
const CACHE_BYTES: usize = 256 << 20;
// The open Photo and its Denoise base both fit at every size Edit draws at Fit (Drag preview,
// view, Retina), or each drag would decode the RAW again.
const _: () = {
    const RGB_F32: usize = 12;
    assert!(2 * RGB_F32 * (768 * 512 + 1536 * 1024 + 3072 * 2048) <= CACHE_BYTES);
};

/// Stages 1-3 for `path` at `long_edge`, from the cache when it has them. None when the
/// RAW is no bigger than `long_edge`.
fn demosaiced(path: &Path, long_edge: usize, recipe: &Recipe) -> Result<Option<Arc<Demosaiced>>> {
    let source = Source::Raw(Process::of(&recipe.global));
    // Decode outside the lock, so other Photos render meanwhile.
    cached(path, long_edge, source, || {
        Ok(Demosaiced::new(&decode(path)?.made_for(recipe), long_edge))
    })
}

/// The light the camera balanced RAW `photo` for, from the image its measuring renders share.
pub(crate) fn as_shot(photo: &Photo) -> Result<White> {
    let path = Path::new(&photo.path);
    Ok(
        match demosaiced(path, crate::auto::MEASURE_EDGE, &Recipe::default())? {
            Some(d) => d.camera.as_shot(),
            None => decode(path)?.camera().as_shot(),
        },
    )
}

/// The denoised base `file` at the size of a [`demosaiced`] image with long edge
/// `long_edge` (only `rgb`, `width` and `height` are meaningful).
fn denoised(file: &Path, width: usize, height: usize) -> Result<Arc<Demosaiced>> {
    cached(file, width.max(height), Source::Base, || {
        let rgb = crate::denoise::base_for(file, width, height)?;
        Ok(Some(Demosaiced {
            width,
            height,
            rgb,
            camera: Default::default(),
            thumb: Default::default(),
            window: crate::develop::WHOLE,
            orientation: crate::Orientation::Normal,
            scale: 1.0,
            lens: Default::default(),
        }))
    })?
    .ok_or_else(|| Error("denoised base is empty".into()))
}

/// A full or half-size Denoise file is a single compressed stream. For
/// provisional detail reuse the base Edit already fitted to its view. A
/// cache miss leaves the expensive disk read to the settled render.
pub(crate) fn warm_denoised(file: &Path) -> Result<Option<Arc<Demosaiced>>> {
    cached(file, crate::denoise::VIEW_EDGE, Source::Base, || Ok(None))
}

/// `make()` for `path` at `long_edge`, through the cache of recent images.
fn cached(
    path: &Path,
    long_edge: usize,
    source: Source,
    make: impl FnOnce() -> Result<Option<Demosaiced>>,
) -> Result<Option<Arc<Demosaiced>>> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
    let key = Key {
        path: path.to_path_buf(),
        len: meta.len(),
        inode: meta.ino(),
        modified: match source {
            Source::Raw(_) => meta.modified().ok(),
            Source::Base => None,
        },
        long_edge,
        source,
    };
    {
        let mut cache = DEMOSAICED.lock().unwrap();
        if let Some(i) = cache.iter().position(|(k, _)| *k == key) {
            let hit = cache.remove(i).unwrap();
            let d = hit.1.clone();
            cache.push_front(hit);
            return Ok(Some(d));
        }
    }
    // A bigger image of the same file already in memory, a whole multiple of this size: shrink
    // it instead (~3 ms against a RAW decode of ~0.3 s), so the Edit screen's first Drag
    // preview (768 from 1536) is quick. Only whole multiples: an area resize by 2 of an area
    // resize is the same image, while 1024 to 800 would soften it (exports, denoise checks).
    let bigger = DEMOSAICED
        .lock()
        .unwrap()
        .iter()
        .filter(|(k, _)| {
            k.path == key.path
                && k.len == key.len
                && k.inode == key.inode
                && k.modified == key.modified
                && k.source == key.source
                && long_edge > 0
                && k.long_edge > long_edge
                && k.long_edge % long_edge == 0
        })
        .min_by_key(|(k, _)| k.long_edge)
        .map(|(_, d)| d.clone());
    let made = match bigger.and_then(|b| b.downsized(long_edge)) {
        Some(d) => Some(d),
        None => make()?,
    };
    let Some(d) = made.map(Arc::new) else {
        return Ok(None);
    };
    let mut cache = DEMOSAICED.lock().unwrap();
    cache.retain(|(k, _)| *k != key);
    cache.push_front((key, d.clone()));
    let mut total = 0;
    cache.retain(|(_, v)| {
        total += v.bytes();
        total <= CACHE_BYTES || Arc::ptr_eq(v, &d)
    });
    Ok(Some(d))
}

#[test]
fn provisional_denoise_reuses_only_the_current_view_without_inflating_a_cold_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test.v1.bin");
    std::fs::write(&file, b"cold").unwrap();
    assert!(warm_denoised(&file).unwrap().is_none());
    let view = cached(&file, crate::denoise::VIEW_EDGE, Source::Base, || {
        Ok(Some(Demosaiced {
            width: 2,
            height: 1,
            rgb: vec![0.5; 6],
            camera: Default::default(),
            thumb: Default::default(),
            window: crate::develop::WHOLE,
            orientation: crate::Orientation::Normal,
            scale: 1.,
            lens: Default::default(),
        }))
    })
    .unwrap()
    .unwrap();
    assert!(Arc::ptr_eq(&view, &warm_denoised(&file).unwrap().unwrap()));
    let replacement = dir.path().join("new");
    std::fs::write(&replacement, b"warm").unwrap();
    std::fs::rename(replacement, &file).unwrap();
    assert!(warm_denoised(&file).unwrap().is_none());
}

/// Encode as JPEG (4:2:0, as cameras do).
pub fn encode_jpeg(img: &RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, quality);
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    enc.encode(
        &img.data,
        img.width as u16,
        img.height as u16,
        jpeg_encoder::ColorType::Rgb,
    )
    .map_err(|e| Error(format!("jpeg encode: {e}")))?;
    Ok(out)
}

/// A Photo's preview JPEG, decoded.
pub(crate) fn open_preview(p: &Photo) -> Result<image::DynamicImage> {
    image::open(&p.preview).map_err(|e| Error(format!("preview {}: {e}", p.preview.display())))
}

/// Encode a preview-sized `image` crate buffer as JPEG at quality 82 (contact sheets, face crops,
/// images sent to a model).
pub(crate) fn encode_preview_jpeg(img: &image::RgbImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 82)
        .encode(
            img.as_raw(),
            img.width() as u16,
            img.height() as u16,
            jpeg_encoder::ColorType::Rgb,
        )
        .map_err(|e| Error(format!("jpeg encode: {e}")))?;
    Ok(out)
}

/// 3x5 bitmap digits, one row per entry, high bit on the left.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// Draw `n` as white digits on a black tag, so a model can read cell numbers.
pub(crate) fn draw_number(img: &mut image::RgbImage, x: u32, y: u32, n: usize) {
    const SCALE: u32 = 4;
    let digits: Vec<usize> = n.to_string().bytes().map(|b| (b - b'0') as usize).collect();
    let (w, h) = (digits.len() as u32 * 4 * SCALE + SCALE, 7 * SCALE);
    for py in y..(y + h).min(img.height()) {
        for px in x..(x + w).min(img.width()) {
            img.put_pixel(px, py, image::Rgb([0, 0, 0]));
        }
    }
    for (i, &d) in digits.iter().enumerate() {
        for (row, bits) in DIGITS[d].iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) == 0 {
                    continue;
                }
                let gx = x + SCALE + (i as u32 * 4 + col) * SCALE;
                let gy = y + SCALE + row as u32 * SCALE;
                for py in gy..(gy + SCALE).min(img.height()) {
                    for px in gx..(gx + SCALE).min(img.width()) {
                        img.put_pixel(px, py, image::Rgb([255, 255, 255]));
                    }
                }
            }
        }
    }
}
