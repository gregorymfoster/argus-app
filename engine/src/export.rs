//! Export: Photos out of Argus as files, laid out like Lightroom's Export dialog (file
//! settings, image sizing, file naming, metadata, location), simplified.
//!
//! - **Format**: JPEG (quality 50..100), HEIC (macOS only: the system's own encoder, through
//!   `sips`, at the same quality), TIFF (8-bit, uncompressed), or Original: a copy of
//!   the untouched original with an XMP sidecar holding its Recipe and Verdict, so the work
//!   travels to Lightroom (Lightroom reads `<name>.xmp` next to a RAW when it imports it).
//! - **Size**: full, or a long edge, a short edge (Instagram's 1080) or megapixels, measured
//!   on the cropped Photo. **Output sharpening** for screen (low, standard, high), as in
//!   Lightroom's Export, sharpens the resized pixels a little so they don't look soft.
//! - **Naming** follows docs/naming.md (no spaces, ever): `shoot` (the default) gives
//!   `2026-10-18_Boat-Trip_DSC08005.jpg`, `sequence` gives `2026-10-18_Boat-Trip_001.jpg`,
//!   `original` keeps `DSC08005.jpg`. Files go in a folder named after the Shoot under
//!   the chosen location unless `shoot_folder` is off.
//! - **Metadata**: a JPEG keeps the original's capture metadata (camera, lens, date,
//!   exposure, copyright) and never its location, serial numbers or maker notes.
//!
//! Nothing is ever overwritten: a name that exists gets `-2`, `-3`. Each file is written
//! under a temporary name and renamed into place, so an interrupted export never leaves a
//! half-written file under a real name.

use crate::library::{Photo, Verdict};
use crate::recipe::{Adjust, Recipe};
use crate::{naming, render, Error, Result};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Jpeg,
    /// HEIC through macOS's own encoder; a JPEG elsewhere is the alternative.
    Heic,
    Tiff,
    /// The original file, untouched, plus an XMP sidecar.
    Original,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Naming {
    /// `<Shoot>_<original name>`.
    #[default]
    Shoot,
    /// `<Shoot>_<001>`, numbered from `sequence_start`.
    Sequence,
    /// The original's own name.
    Original,
}

/// Lightroom's Output sharpening for screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sharpen {
    Low,
    Standard,
    High,
}

impl Sharpen {
    fn amount(self) -> f32 {
        match self {
            Sharpen::Low => 0.35,
            Sharpen::Standard => 0.7,
            Sharpen::High => 1.1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    /// The export location the person chose.
    pub folder: PathBuf,
    /// Put each Photo in a folder named after its Shoot under `folder` (Lightroom's "Put
    /// in Subfolder"; docs/naming.md).
    pub shoot_folder: bool,
    pub format: Format,
    /// Ignored for Original.
    pub size: Size,
    /// Output sharpening for screen; None is off.
    pub sharpen: Option<Sharpen>,
    /// JPEG quality, 50..100. With `max_bytes`, the most it may use.
    pub quality: u8,
    /// JPEG only: the best quality whose whole file stays under this (Lightroom's Limit File
    /// Size To).
    pub max_bytes: Option<usize>,
    pub naming: Naming,
    /// Copy the original's location (its GPS IFD) into rendered files. Off by default:
    /// Lightroom's "Remove Location Info", on unless the person unticks it.
    pub keep_location: bool,
    /// Display P3 for JPEG and HEIC (TIFF stays sRGB); the profile travels in the file.
    pub primaries: crate::pipeline::Primaries,
    /// A text watermark drawn on rendered files (never on an Original).
    pub watermark: Option<crate::watermark::Watermark>,
    /// The number of the first Photo in a `sequence` (callers exporting one Photo per call
    /// pass its position).
    pub sequence_start: usize,
}

/// Image Sizing: how big the delivered file is, of the cropped Photo. All None: full size.
#[derive(Debug, Clone, Copy, Default)]
pub struct Size {
    pub long_edge: Option<usize>,
    /// Short edge in pixels, in place of `long_edge` (Instagram's 1080).
    pub short_edge: Option<usize>,
    /// Megapixels, in place of `long_edge`.
    pub megapixels: Option<f64>,
    /// The file is at least this long on its long edge, whatever the others say, and a Photo
    /// without the pixels is enlarged to it. Nothing else ever enlarges.
    pub min_long_edge: Option<usize>,
}

impl Size {
    pub fn long_edge(edge: usize) -> Self {
        Self {
            long_edge: Some(edge),
            ..Default::default()
        }
    }
}

/// One Photo to export, with what Export needs to know about it.
pub struct Item<'a> {
    pub photo: &'a Photo,
    /// The Recipe as rendered: the Photo's own, with its Look folded in.
    pub recipe: &'a Recipe,
    pub verdict: Verdict,
    pub shoot_name: &'a str,
    /// The Photo's Mask analysis, when the Recipe has AI Masks ([`render::masks_for`]).
    pub masks: Option<std::sync::Arc<crate::masks::Analysis>>,
    /// The Keywords the Photo keeps, written as `dc:subject` and `lr:hierarchicalSubject`.
    pub keywords: Vec<crate::naming::Keyword>,
    /// The caption the Photo keeps, written as `dc:description` (IPTC Description).
    pub caption: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Exported {
    pub photo_id: i64,
    pub path: PathBuf,
    /// The XMP sidecar, for the Original format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidecar: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    /// The JPEG or HEIC quality it was saved at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<u8>,
    /// Digest of the exact encoded output, before any other app can change it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(skip)]
    pub(crate) proof: Option<Vec<u8>>,
    /// The Photo had fewer pixels than [`Size::min_long_edge`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enlarged: bool,
    /// Written before, by the run this export resumes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub resumed: bool,
}

/// `~/x` -> `$HOME/x`, so callers can pass the folder as the UI shows it.
pub fn expand_home(folder: &str) -> PathBuf {
    match (folder.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(folder),
    }
}

/// A Shoot's name as a file-name part (docs/naming.md): `2026-10-18_Boat-Trip`. Shoots
/// named before those rules (`Boat trip`) get their first frame's date and lose spaces.
pub fn shoot_part(shoot_name: &str, captured_at: &str) -> String {
    let parts = naming::parse_shoot_name(shoot_name);
    match parts.date.as_deref().or(naming::capture_date(captured_at)) {
        Some(date) => naming::shoot_name(date, &parts.title),
        None => match naming::slug(&parts.title) {
            s if s.is_empty() => "Argus".into(),
            s => s,
        },
    }
}

/// The file name for the `index`th Photo of an export, with its extension.
pub fn file_name(item: &Item, naming: Naming, index: usize, total: usize, ext: &str) -> String {
    let shoot = || shoot_part(item.shoot_name, &item.photo.captured_at);
    match naming {
        Naming::Original => naming::export_file_name("", &item.photo.file_name, ext),
        Naming::Shoot => naming::export_file_name(&shoot(), &item.photo.file_name, ext),
        Naming::Sequence => {
            let width = total.max(index).to_string().len().max(3);
            format!("{}_{index:0width$}.{ext}", shoot())
        }
    }
}

/// How a failure of a full export disk begins: the tool layer marks it `disk_full` and the
/// Export stops there instead of failing every Photo left (2026-11-30 stress run).
pub const DISK_FULL: &str = "The export folder's disk is full";

/// Free space below which an Export doesn't start a Photo (ARGUS_FAKE_FREE_BYTES fakes it).
const MIN_FREE: u64 = 16 << 20;

/// A write that failed, said as a sentence: the folder, and what to do when it can't be fixed
/// by trying again.
fn io(path: &Path, e: std::io::Error) -> Error {
    use std::io::ErrorKind as K;
    let folder = path.parent().unwrap_or(path).display();
    Error(match e.kind() {
        K::StorageFull | K::QuotaExceeded => {
            format!("{DISK_FULL} ({folder}). Free up space or pick another folder")
        }
        K::PermissionDenied | K::ReadOnlyFilesystem => {
            format!("Argus can't write to {folder} (not allowed). Pick another folder")
        }
        _ => format!("{}: {e}", path.display()),
    })
}

/// Where a resumable Export writes a Photo ([`export_to`]).
#[derive(Clone, Copy)]
pub struct Slot<'a> {
    /// The name a run recorded for this Photo before it was killed (a resumed run).
    pub reuse: Option<Reuse<'a>>,
    /// Told each name before `create_new` tries it, so a kill in between leaves nothing the
    /// run doesn't know about.
    pub intent: &'a dyn Fn(&Path) -> Result<()>,
    /// Told the name the Photo claims, before anything is written to it.
    pub claimed: &'a dyn Fn(&Path) -> Result<()>,
}

/// A name a run recorded before it was killed.
#[derive(Clone, Copy)]
pub enum Reuse<'a> {
    /// Claimed: the name is the run's, whatever its files hold (a copy renamed into place
    /// before its .xmp, say), so it is written again under the same name.
    Claimed(&'a Path),
    /// About to be claimed: the run's only while its files are missing or empty; a file
    /// with bytes in it was already there, so the Photo claims another name.
    Intent(&'a Path),
}

const NO_SLOT: Slot<'static> = Slot {
    reuse: None,
    intent: &|_| Ok(()),
    claimed: &|_| Ok(()),
};

/// The temporary file a Photo is written to before it is renamed to `path`.
pub fn tmp_of(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.argus-tmp"))
}

/// Whether the file at `path` is whole: written and renamed into place. A claimed name
/// holds an empty file until then, so anything longer is a finished file.
pub fn finished(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() > 0)
}

/// What an Export stopped part way leaves: an empty claimed name and its temporary file.
pub fn clear_unfinished(path: &Path) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() == 0) {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_file(tmp_of(path));
}

/// [`claim`], or the names a killed run recorded (the main file first): always when it had
/// claimed them, and while they are missing or empty when it was only about to. Formal model:
/// `formal/ExportRun.tla` (Top, Reopen).
fn claim_again(folder: &Path, stem: &str, exts: &[&str], slot: Slot) -> Result<Vec<PathBuf>> {
    let (p, claimed) = match slot.reuse {
        Some(Reuse::Claimed(p)) => (p, true),
        Some(Reuse::Intent(p)) => (p, false),
        None => return claim(folder, stem, exts, slot.intent),
    };
    let paths: Vec<PathBuf> = exts.iter().map(|e| p.with_extension(e)).collect();
    let fits = p.parent() == Some(folder)
        && paths[0] == p
        && (claimed || paths.iter().all(|q| !finished(q)));
    if !fits {
        return claim(folder, stem, exts, slot.intent);
    }
    for q in &paths {
        // A missing file is opened the way `claim` would: create_new for a name only
        // intended, so a file that appeared meanwhile is never shared.
        let mut o = OpenOptions::new();
        o.write(true);
        if claimed {
            o.create(true).truncate(false);
        } else {
            o.create_new(true);
        }
        match o.open(q) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && !finished(q) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return claim(folder, stem, exts, slot.intent)
            }
            Err(e) => return Err(io(q, e)),
        }
    }
    Ok(paths)
}

/// Claim free names `<stem>.<ext>` (or `<stem>-N.<ext>`, as `naming::unique_name` counts)
/// for every extension at once, by creating them empty, which is atomic: two exports
/// running side by side never get the same name. Returns the paths in `exts` order.
/// `intent` hears each name (the main file's) before it is tried.
fn claim(
    folder: &Path,
    stem: &str,
    exts: &[&str],
    intent: &dyn Fn(&Path) -> Result<()>,
) -> Result<Vec<PathBuf>> {
    'next: for n in 1.. {
        let base = if n == 1 {
            stem.to_string()
        } else {
            format!("{stem}-{n}")
        };
        intent(&folder.join(format!("{base}.{}", exts[0])))?;
        let mut claimed: Vec<PathBuf> = Vec::new();
        for ext in exts {
            let path = folder.join(format!("{base}.{ext}"));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => claimed.push(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    for p in claimed {
                        let _ = std::fs::remove_file(p);
                    }
                    continue 'next;
                }
                Err(e) => return Err(io(&path, e)),
            }
        }
        return Ok(claimed);
    }
    unreachable!()
}

/// Write `bytes` to the claimed `path` through a temporary file and a rename.
fn put(path: &Path, write: impl FnOnce(&mut File) -> std::io::Result<()>) -> Result<u64> {
    let tmp = tmp_of(path);
    let res = (|| {
        let mut f = File::create(&tmp)?;
        write(&mut f)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        std::fs::metadata(path).map(|m| m.len())
    })();
    res.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(path);
        io(path, e)
    })
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Export one Photo. `index` and `total` place it in the export, for sequence names.
pub fn export(item: &Item, opts: &Options, index: usize, total: usize) -> Result<Exported> {
    export_to(item, opts, index, total, NO_SLOT)
}

/// [`export`], into `slot`: a resumable run's claimed name.
pub fn export_to(
    item: &Item,
    opts: &Options,
    index: usize,
    total: usize,
    slot: Slot,
) -> Result<Exported> {
    let folder = &if opts.shoot_folder {
        opts.folder.join(naming::export_folder_name(&shoot_part(
            item.shoot_name,
            &item.photo.captured_at,
        )))
    } else {
        opts.folder.clone()
    };
    std::fs::create_dir_all(folder).map_err(|e| io(folder, e))?;
    // No room for even a small JPEG: say so before spending a render on it.
    if crate::library::free_bytes(folder).is_some_and(|free| free < MIN_FREE) {
        return Err(io(
            &folder.join("x"),
            std::io::Error::from(std::io::ErrorKind::StorageFull),
        ));
    }
    // Where the original is meant to be: a render never writes over it (checked below).
    let original = Path::new(&item.photo.path);
    let stem_of = |ext: &str| {
        let name = file_name(item, opts.naming, index, total, ext);
        name.rsplit_once('.')
            .map_or(name.as_str(), |(stem, _)| stem)
            .to_string()
    };
    match opts.format {
        Format::Original => {
            let original = &item.photo.original_file()?;
            let ext = original
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_else(|| "raw".into());
            let paths = claim_again(folder, &stem_of(&ext), &[&ext, "xmp"], slot)?;
            (slot.claimed)(&paths[0])?;
            let (copy, xmp) = (&paths[0], &paths[1]);
            if same_file(copy, original) {
                return Err(Error(
                    "Argus won't write over an original; choose another folder".into(),
                ));
            }
            let bytes = put(copy, |f| {
                std::io::copy(&mut File::open(original)?, f).map(|_| ())
            })?;
            put(xmp, |f| f.write_all(sidecar(item).as_bytes()))?;
            Ok(Exported {
                photo_id: item.photo.id,
                path: copy.clone(),
                sidecar: Some(xmp.clone()),
                digest: None,
                proof: None,
                width: item.photo.width,
                height: item.photo.height,
                bytes,
                quality: None,
                enlarged: false,
                resumed: false,
            })
        }
        Format::Jpeg | Format::Heic | Format::Tiff => {
            // AI Denoise needs its base; an export waits for it rather than leaving it out.
            // A base made only for this export stays in memory and is never written: an
            // exported party Shoot of noisy RAWs would otherwise leave ~330 MB per frame in the
            // cache, and the write and read-back cost ~6.5 s a frame (2026-12-05).
            let (out_edge, develop) = edges(item.photo, item.recipe, opts.size);
            let held = if crate::denoise::amount(item.recipe) > 0.0
                && crate::denoise::base_file(item.photo).is_some()
            {
                match crate::denoise::for_export(item.photo, develop)? {
                    crate::denoise::ForExport::Held(h) => Some(h),
                    crate::denoise::ForExport::File(_) => None,
                }
            } else {
                None
            };
            let primaries = match opts.format {
                Format::Tiff => crate::pipeline::Primaries::Srgb,
                _ => opts.primaries,
            };
            let rendered = render::render_photo_held(
                item.photo,
                item.recipe,
                develop,
                item.masks.clone(),
                primaries,
                held,
            );
            let mut img = match out_edge {
                Some(e) => fit_long_edge(rendered?, e),
                None => rendered?,
            };
            let least = opts.size.min_long_edge.unwrap_or(0);
            let enlarged = img.width.max(img.height) < least;
            if enlarged {
                img = resized(img, least);
            }
            // Keep a small sRGB copy before delivery-only effects. A Display P3
            // render must never be shown as though it had sRGB primaries.
            let proof = match primaries {
                crate::pipeline::Primaries::Srgb => preview(&img, out_edge.is_none()),
                crate::pipeline::Primaries::DisplayP3 => None,
            };
            if let Some(s) = opts.sharpen {
                sharpen(&mut img, s.amount());
            }
            if let Some(w) = &opts.watermark {
                crate::watermark::apply(&mut img, w)?;
            }
            let ext = match opts.format {
                Format::Jpeg => "jpg",
                Format::Heic => "heic",
                _ => "tif",
            };
            let path = claim_again(folder, &stem_of(ext), &[ext], slot)?.remove(0);
            (slot.claimed)(&path)?;
            if same_file(&path, original) {
                return Err(Error(
                    "Argus won't write over an original; choose another folder".into(),
                ));
            }
            let (data, quality) = encode(&img, item, opts, primaries, &path)
                .inspect_err(|_| clear_unfinished(&path))?;
            let bytes = put(&path, |f| f.write_all(&data))?;
            Ok(Exported {
                photo_id: item.photo.id,
                path,
                sidecar: None,
                proof,
                digest: Some(blake3::hash(&data).to_hex().to_string()),
                width: img.width as u32,
                height: img.height as u32,
                bytes,
                quality,
                enlarged,
                resumed: false,
            })
        }
    }
}

pub(crate) const PROOF_EDGE: usize = 800;
/// Raise it when the same Recipe and source can render differently: the grid's previews,
/// proofs and exports made before are then drawn again.
pub const RENDER_VERSION: u32 = 8;

fn preview(img: &crate::RgbImage, full: bool) -> Option<Vec<u8>> {
    let edge = img.width.max(img.height);
    if edge <= PROOF_EDGE {
        return (full || edge == PROOF_EDGE)
            .then(|| render::encode_jpeg(img, 85).ok())
            .flatten();
    }
    // Borrow the delivered pixels. Cloning a 61 MP frame just to resize it
    // would cost about 180 MB.
    let src = image::ImageBuffer::<image::Rgb<u8>, _>::from_raw(
        img.width as u32,
        img.height as u32,
        img.data.as_slice(),
    )?;
    let fit = |n: usize| ((n * PROOF_EDGE + edge / 2) / edge).max(1) as u32;
    let (w, h) = (fit(img.width), fit(img.height));
    let thumb = image::imageops::thumbnail(&src, w, h);
    render::encode_jpeg(
        &crate::RgbImage {
            width: w as usize,
            height: h as usize,
            data: thumb.into_raw(),
        },
        85,
    )
    .ok()
}

/// The delivered file's long edge for `size` (None: the cropped Photo's own), and the long
/// edge to develop the whole frame at to get it ([`develop_edge`]). Never more than the
/// Photo has: enlarging to [`Size::min_long_edge`] happens after the render.
pub fn edges(photo: &Photo, recipe: &Recipe, size: Size) -> (Option<usize>, Option<usize>) {
    let least = size.min_long_edge.unwrap_or(0);
    let Some((w, h)) = cropped(photo, recipe) else {
        let edge = size.long_edge.map(|e| e.max(least));
        return (edge, edge);
    };
    let ratio = w.max(h) / w.min(h);
    let full = w.max(h);
    let want = match (size.short_edge, size.megapixels) {
        (Some(s), _) => s as f64 * ratio,
        (None, Some(mp)) if mp > 0.0 => (mp * 1e6 * ratio).sqrt(),
        _ => match size.long_edge {
            Some(e) => e as f64,
            None => return (None, None),
        },
    };
    let want = want.max(least as f64);
    // Never upscale: a size past the Photo's own is full size.
    if want >= full {
        return (None, None);
    }
    let out = want.round().max(64.0) as usize;
    (Some(out), develop_edge(photo, (w, h), out))
}

/// The cropped Photo's size in original pixels (turned, straightened, cropped), or None
/// while the Photo's size is unknown.
fn cropped(photo: &Photo, recipe: &Recipe) -> Option<(f64, f64)> {
    let (w, h) = (photo.width as f64, photo.height as f64);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let c = recipe.crop.clamped();
    // A Rotate by a quarter swaps the frame the crop is measured on.
    let (w, h) = if c.turns % 2 == 1 { (h, w) } else { (w, h) };
    let k = crate::geometry::inscribed_scale(w, h, c.angle);
    Some((w * c.w * k, h * c.h * k))
}

/// The long edge to develop the whole frame at so that, once cropped to `cropped`, the file
/// is `out` px on its long edge (None: full size). Lightroom's Long Edge is the delivered
/// file's: a half-width crop exported at 2048 px used to come out about 1,365 px (fixed
/// 2026-12-21). A cropped frame develops a pixel over, so rounding never leaves the file
/// short; [`fit_long_edge`] trims the rest. An uncropped one develops at `out` exactly.
fn develop_edge(photo: &Photo, (cw, ch): (f64, f64), out: usize) -> Option<usize> {
    let frame = photo.width.max(photo.height) as usize;
    let crop = cw.max(ch);
    let over = usize::from(crop < frame as f64 - 0.5);
    let edge = (out as f64 * frame as f64 / crop).ceil() as usize + over;
    (edge < frame).then_some(edge)
}

/// Bring `img` to exactly `out` px on its long edge when the develop rounded it a pixel or
/// two over ([`develop_edge`]); a smaller image is left alone (never upscale).
fn fit_long_edge(img: crate::RgbImage, out: usize) -> crate::RgbImage {
    if img.width.max(img.height) <= out {
        return img;
    }
    resized(img, out)
}

fn resized(img: crate::RgbImage, out: usize) -> crate::RgbImage {
    let edge = img.width.max(img.height);
    let scale = |n: usize| ((n * out + edge / 2) / edge).max(1) as u32;
    let (w, h) = (scale(img.width), scale(img.height));
    let Some(src) = image::ImageBuffer::<image::Rgb<u8>, _>::from_raw(
        img.width as u32,
        img.height as u32,
        img.data,
    ) else {
        unreachable!("an RgbImage holds width x height x 3 bytes")
    };
    let out = image::imageops::resize(&src, w, h, image::imageops::FilterType::CatmullRom);
    crate::RgbImage {
        width: w as usize,
        height: h as usize,
        data: out.into_raw(),
    }
}

/// Unsharp mask on luminance (a 3x3 blur, so a fine radius at output size), the way
/// Lightroom sharpens for screen: detail gets crisper without colour fringes.
pub fn sharpen(img: &mut crate::RgbImage, amount: f32) {
    let (w, h) = (img.width, img.height);
    if w < 3 || h < 3 {
        return;
    }
    let luma: Vec<f32> = img
        .data
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32)
        .collect();
    const K: [[f32; 3]; 3] = [[1.0, 2.0, 1.0], [2.0, 4.0, 2.0], [1.0, 2.0, 1.0]];
    for y in 0..h {
        for x in 0..w {
            let mut blur = 0.0;
            for (dy, row) in K.iter().enumerate() {
                let yy = (y + dy).saturating_sub(1).min(h - 1);
                for (dx, k) in row.iter().enumerate() {
                    let xx = (x + dx).saturating_sub(1).min(w - 1);
                    blur += k * luma[yy * w + xx];
                }
            }
            let detail = (luma[y * w + x] - blur / 16.0) * amount;
            let i = (y * w + x) * 3;
            for c in &mut img.data[i..i + 3] {
                *c = (*c as f32 + detail).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// A JPEG as HEIC, through macOS's own encoder (`sips`, part of every Mac).
fn heic(jpeg: &[u8], quality: u8, near: &Path) -> Result<Vec<u8>> {
    if !cfg!(target_os = "macos") {
        return Err(Error(
            "HEIC export needs macOS (it uses the Mac's own encoder); choose JPEG here".into(),
        ));
    }
    let dir = near.parent().unwrap_or(Path::new("."));
    let name = near.file_name().unwrap_or_default().to_string_lossy();
    let src = dir.join(format!(".{name}.argus-src.jpg"));
    let out = dir.join(format!(".{name}.argus-heic.heic"));
    let res = (|| {
        std::fs::write(&src, jpeg).map_err(|e| io(&src, e))?;
        let run = std::process::Command::new("/usr/bin/sips")
            .args(["-s", "format", "heic", "-s", "formatOptions"])
            .arg(quality.to_string())
            .arg(&src)
            .arg("--out")
            .arg(&out)
            .output()
            .map_err(|e| Error(format!("HEIC: can't run sips: {e}")))?;
        if !run.status.success() {
            return Err(Error(format!(
                "HEIC: sips failed: {}",
                String::from_utf8_lossy(&run.stderr).trim()
            )));
        }
        std::fs::read(&out).map_err(|e| io(&out, e))
    })();
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out);
    res
}

/// The file as it is written, metadata and all, and the quality it got.
fn encode(
    img: &crate::RgbImage,
    item: &Item,
    opts: &Options,
    primaries: crate::pipeline::Primaries,
    path: &Path,
) -> Result<(Vec<u8>, Option<u8>)> {
    if opts.format == Format::Tiff {
        return Ok((encode_tiff(img)?, None));
    }
    let most = opts.quality.clamp(render::LEAST_QUALITY, 100);
    let complete = |jpeg: Vec<u8>| {
        let jpeg = match primaries {
            crate::pipeline::Primaries::DisplayP3 => {
                crate::icc::with_icc(&jpeg, &crate::icc::display_p3())
            }
            crate::pipeline::Primaries::Srgb => jpeg,
        };
        with_xmp(&with_exif(&jpeg, &exif(item, opts.keep_location)), item)
    };
    if let (Format::Jpeg, Some(max)) = (opts.format, opts.max_bytes) {
        // The metadata counts too: measured on the smallest JPEG there is.
        let dot = crate::RgbImage {
            width: 1,
            height: 1,
            data: vec![0; 3],
        };
        let dot = render::encode_jpeg(&dot, render::LEAST_QUALITY)?;
        let extra = complete(dot.clone()).len() - dot.len();
        let (jpeg, quality) = render::encode_jpeg_within(img, max.saturating_sub(extra), most)?;
        return Ok((complete(jpeg), Some(quality)));
    }
    let jpeg = complete(render::encode_jpeg(img, most)?);
    let data = match opts.format {
        Format::Heic => heic(&jpeg, most, path)?,
        _ => jpeg,
    };
    Ok((data, Some(most)))
}

fn encode_tiff(img: &crate::RgbImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    image::RgbImage::from_raw(img.width as u32, img.height as u32, img.data.clone())
        .ok_or_else(|| Error("tiff: bad image size".into()))?
        .write_to(&mut out, image::ImageFormat::Tiff)
        .map_err(|e| Error(format!("tiff encode: {e}")))?;
    Ok(out.into_inner())
}

/// Capture metadata worth keeping. Serial numbers and maker notes are never copied;
/// location (the GPS IFD) only when the person asks ([`Options::keep_location`]).
const KEEP_TAGS: &[exif::Tag] = &[
    exif::Tag::Make,
    exif::Tag::Model,
    exif::Tag::Artist,
    exif::Tag::Copyright,
    exif::Tag::DateTimeOriginal,
    exif::Tag::DateTimeDigitized,
    exif::Tag::OffsetTimeOriginal,
    exif::Tag::OffsetTimeDigitized,
    exif::Tag::ExposureTime,
    exif::Tag::FNumber,
    exif::Tag::ExposureProgram,
    exif::Tag::PhotographicSensitivity,
    exif::Tag::ExposureBiasValue,
    exif::Tag::MeteringMode,
    exif::Tag::Flash,
    exif::Tag::FocalLength,
    exif::Tag::FocalLengthIn35mmFilm,
    exif::Tag::LensMake,
    exif::Tag::LensModel,
];

fn ascii(s: &str) -> exif::Value {
    exif::Value::Ascii(vec![s.as_bytes().to_vec()])
}

/// The EXIF block (TIFF bytes) for an exported JPEG: the kept tags from the original,
/// upright orientation (renders are already upright), and Argus as the software. A
/// Photo whose original has no EXIF still gets its capture time and camera.
fn exif(item: &Item, keep_location: bool) -> Vec<u8> {
    let mut fields: Vec<exif::Field> = File::open(&item.photo.path)
        .ok()
        .and_then(|f| {
            exif::Reader::new()
                .read_from_container(&mut std::io::BufReader::new(f))
                .ok()
        })
        .map(|e| {
            e.fields()
                .filter(|f| {
                    f.ifd_num == exif::In::PRIMARY
                        && (KEEP_TAGS.contains(&f.tag)
                            || (keep_location && f.tag.context() == exif::Context::Gps))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let has = |fields: &[exif::Field], t| fields.iter().any(|f| f.tag == t);
    if !has(&fields, exif::Tag::DateTimeOriginal) && item.photo.captured_at.len() >= 19 {
        let t = &item.photo.captured_at[..19];
        let exif_time = format!("{} {}", t[..10].replace('-', ":"), &t[11..]);
        fields.push(exif::Field {
            tag: exif::Tag::DateTimeOriginal,
            ifd_num: exif::In::PRIMARY,
            value: ascii(&exif_time),
        });
    }
    if !has(&fields, exif::Tag::Model) && !item.photo.camera.is_empty() {
        fields.push(exif::Field {
            tag: exif::Tag::Model,
            ifd_num: exif::In::PRIMARY,
            value: ascii(&item.photo.camera),
        });
    }
    fields.push(exif::Field {
        tag: exif::Tag::Orientation,
        ifd_num: exif::In::PRIMARY,
        value: exif::Value::Short(vec![1]),
    });
    fields.push(exif::Field {
        tag: exif::Tag::Software,
        ifd_num: exif::In::PRIMARY,
        value: ascii("Argus"),
    });
    let mut w = exif::experimental::Writer::new();
    for f in &fields {
        w.push_field(f);
    }
    let mut out = Cursor::new(Vec::new());
    match w.write(&mut out, false) {
        Ok(()) => out.into_inner(),
        Err(_) => Vec::new(),
    }
}

/// Insert an EXIF APP1 segment right after a JPEG's SOI marker.
fn with_exif(jpeg: &[u8], tiff: &[u8]) -> Vec<u8> {
    let len = tiff.len() + 8;
    if tiff.is_empty() || len > u16::MAX as usize || !jpeg.starts_with(&[0xFF, 0xD8]) {
        return jpeg.to_vec();
    }
    let mut out = Vec::with_capacity(jpeg.len() + len + 2);
    out.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1]);
    out.extend_from_slice(&(len as u16).to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(tiff);
    out.extend_from_slice(&jpeg[2..]);
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn signed(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if v > 0.0 {
        format!("+{s}")
    } else {
        s
    }
}

/// An XMP sidecar Lightroom reads at import: the Basic panel and HSL as Camera Raw
/// settings, and Rejects as rating -1, as Bridge writes it (docs/naming.md; Lightroom
/// keeps Picks in its catalog only, so a Pick carries nothing). Lightroom renders with its
/// own engine, so the result is close to Argus's, not identical. White balance moves only
/// for JPEG originals: Argus's temp and tint are relative, and a RAW's Kelvin needs its
/// as-shot value.
pub fn sidecar(item: &Item) -> String {
    let a: Adjust = item.recipe.render_adjust();
    let mut crs: Vec<(String, String)> = vec![
        ("ProcessVersion".into(), "11.0".into()),
        ("HasSettings".into(), "True".into()),
        ("Exposure2012".into(), signed(a.exposure, 2)),
    ];
    for (name, v) in [
        ("Contrast2012", a.contrast),
        ("Highlights2012", a.highlights),
        ("Shadows2012", a.shadows),
        ("Whites2012", a.whites),
        ("Blacks2012", a.blacks),
        ("Vibrance", a.vibrance),
        ("Saturation", a.saturation),
    ] {
        crs.push((name.into(), signed(v.round(), 0)));
    }
    if item.photo.kind != "raw" && (a.temp != 0.0 || a.tint != 0.0) {
        crs.push(("WhiteBalance".into(), "Custom".into()));
        crs.push(("IncrementalTemperature".into(), signed(a.temp.round(), 0)));
        crs.push(("IncrementalTint".into(), signed(a.tint.round(), 0)));
    }
    let lr_bands = [
        "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
    ];
    for (band, s) in lr_bands.iter().zip(a.hsl.bands()) {
        crs.push((format!("HueAdjustment{band}"), signed(s.hue.round(), 0)));
        crs.push((
            format!("SaturationAdjustment{band}"),
            signed(s.sat.round(), 0),
        ));
        crs.push((
            format!("LuminanceAdjustment{band}"),
            signed(s.lum.round(), 0),
        ));
    }
    let attrs: String = crs
        .iter()
        .map(|(k, v)| format!("\n    crs:{k}=\"{}\"", xml_escape(v)))
        .collect();
    let rating = match item.verdict {
        Verdict::Reject => "\n    xmp:Rating=\"-1\"",
        _ => "",
    };
    let tags = xmp_tags(item);
    let close = if tags.is_empty() {
        "/>".to_string()
    } else {
        format!(">{tags}\n  </rdf:Description>")
    };
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Argus">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:lr="http://ns.adobe.com/lightroom/1.0/"
    xmp:CreatorTool="Argus"{rating}{attrs}{close}
 </rdf:RDF>
</x:xmpmeta>
"#
    )
}

/// The Keywords and caption as XMP elements (empty when there are none): `dc:subject`
/// with every level (IPTC Keywords), `lr:hierarchicalSubject` with full paths, and
/// `dc:description` (IPTC Description).
fn xmp_tags(item: &Item) -> String {
    let bag = |name: &str, items: &[String]| -> String {
        if items.is_empty() {
            return String::new();
        }
        let li: String = items
            .iter()
            .map(|k| format!("\n     <rdf:li>{}</rdf:li>", xml_escape(k)))
            .collect();
        format!("\n   <{name}>\n    <rdf:Bag>{li}\n    </rdf:Bag>\n   </{name}>")
    };
    let mut out = bag("dc:subject", &crate::naming::flat_keywords(&item.keywords));
    out += &bag(
        "lr:hierarchicalSubject",
        &crate::naming::hierarchical_subject(&item.keywords),
    );
    if let Some(c) = item
        .caption
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        out += &format!(
            "\n   <dc:description>\n    <rdf:Alt>\n     <rdf:li xml:lang=\"x-default\">{}</rdf:li>\n    </rdf:Alt>\n   </dc:description>",
            xml_escape(c)
        );
    }
    out
}

/// The JPEG with an XMP packet of its Keywords and caption after its EXIF, as Lightroom
/// embeds them, so Photos, Finder and stock sites see them. Nothing to say, no packet.
fn with_xmp(jpeg: &[u8], item: &Item) -> Vec<u8> {
    let tags = xmp_tags(item);
    if tags.is_empty() || !jpeg.starts_with(&[0xFF, 0xD8]) {
        return jpeg.to_vec();
    }
    let packet = format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Argus\">
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">
  <rdf:Description rdf:about=\"\"
    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"
    xmlns:lr=\"http://ns.adobe.com/lightroom/1.0/\">{tags}
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end=\"w\"?>"
    );
    const NS: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    let len = NS.len() + packet.len() + 2;
    if len > u16::MAX as usize {
        return jpeg.to_vec();
    }
    // After SOI, and after the EXIF APP1 when there is one: EXIF must come first.
    let mut at = 2;
    if jpeg.get(2..4) == Some(&[0xFF, 0xE1][..]) && jpeg.get(6..10) == Some(&b"Exif"[..]) {
        at = 4 + u16::from_be_bytes([jpeg[4], jpeg[5]]) as usize;
    }
    let mut out = Vec::with_capacity(jpeg.len() + len + 2);
    out.extend_from_slice(&jpeg[..at]);
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&(len as u16).to_be_bytes());
    out.extend_from_slice(NS);
    out.extend_from_slice(packet.as_bytes());
    out.extend_from_slice(&jpeg[at..]);
    out
}

/// AppleScript string literal.
fn applescript_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The AppleScript that imports `paths` into Apple Photos, into `album` when given (made if
/// missing). Photos copies the files into its own library; duplicates are skipped.
pub fn apple_photos_script(paths: &[PathBuf], album: Option<&str>) -> String {
    let files: Vec<String> = paths
        .iter()
        .map(|p| format!("POSIX file {}", applescript_str(&p.to_string_lossy())))
        .collect();
    let mut s = format!(
        "tell application \"Photos\"\n  set imported to import {{{}}} skip check duplicates false\n",
        files.join(", ")
    );
    if let Some(a) = album.map(str::trim).filter(|a| !a.is_empty()) {
        let a = applescript_str(a);
        s += &format!(
            "  if not (exists album {a}) then make new album named {a}\n  if imported is not missing value then add imported to album {a}\n"
        );
    }
    s += "end tell\n";
    s
}

/// Import exported files into Apple Photos (macOS only). Waits up to 5 minutes: the first
/// time, macOS asks the person to let Argus control Photos.
pub fn add_to_apple_photos(paths: &[PathBuf], album: Option<&str>) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(Error("Adding to Apple Photos needs macOS".into()));
    }
    if paths.is_empty() {
        return Ok(());
    }
    let mut child = crate::other_apps::applescript()?
        .arg("-e")
        .arg(apple_photos_script(paths, album))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| Error(format!("Apple Photos: can't run osascript: {e}")))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut e, &mut err);
                }
                let err = err.trim();
                return Err(Error(
                    if err.contains("-1743") || err.contains("Not authorized") {
                        "Apple Photos: Argus isn't allowed to control Photos. Allow it in System Settings › Privacy & Security › Automation".into()
                    } else {
                        format!("Apple Photos: {err}")
                    },
                ));
            }
            Ok(None) if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                return Err(Error("Apple Photos didn't answer in 5 minutes".into()));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(200)),
            Err(e) => return Err(Error(format!("Apple Photos: {e}"))),
        }
    }
}
