//! AI Denoise, Lightroom's Denoise: a learned denoiser runs once over a RAW's full-size
//! demosaiced image and the result is kept as the Photo's denoised base. The Recipe's
//! `denoise` Amount (0..100, 0 = off) blends the base with the plain demosaic at render time,
//! so moving the slider is as cheap as any other.
//!
//! The base is computed once per Photo ([`compute`], by the `denoise` Queue job, `denoise_photo`
//! or an export that needs it) and kept in the Library's cache folder ([`base_file`]), so
//! Clear cache drops it and it comes back on demand. Until it exists, a Photo renders as if
//! Denoise were off. RAW Photos only, as in Lightroom.
//!
//! The model is SCUNet's blind real-noise model (`scunet_color_real_psnr`, Apache-2.0, see
//! `engine/models/manifest.json`), run in overlapping tiles: through Core ML on the Mac (GPU
//! and Neural Engine, ADR 0015), and through tract on the CPU like every other model (ADR
//! 0013) elsewhere, when Core ML fails, or with `ARGUS_DENOISE_BACKEND=cpu` ([`Backend`]). It was trained on sRGB images, so the linear camera RGB of stage 3 is
//! brightened to use the range and sRGB-encoded on the way in, and decoded on the way out.

use crate::analyzers::runtime::{floats, ndarray, Lazy, Tensor};
use crate::library::{Photo, CACHE_DIR};
use crate::pipeline::{
    demosaic_bilinear, normalize_white_balance, resize_area, srgb_decode, srgb_encode,
};
use crate::recipe::Recipe;
use crate::{Error, Result};
use rayon::prelude::*;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Bump when the base would come out different, so stale bases are recomputed.
pub const VERSION: u32 = 1;

/// Tile size the model was exported at, and how far tiles overlap so their seams blend.
/// 16 px, not 32: a 61 MP frame takes 1,080 tiles instead of 1,247 (13% less model time),
/// and on two A7R V crops the result moved at most 1.9 8-bit steps (p99.9 0.7) from a 64 px
/// overlap, as close as 32 px came (1.5, p99.9 0.8) and under Core ML's own drift from the
/// CPU (2026-12-01). Bases made at 32 px stay valid, so VERSION is unchanged.
pub const TILE: usize = 256;
pub const OVERLAP: usize = 16;

static MODEL: Lazy = Lazy::new(
    include_bytes!("../models/scunet_color_real_f16.onnx"),
    &[1, 3, TILE, TILE],
);

/// Tiles per Core ML call (`predictionsFromBatch`), so the GPU stays fed between tiles. The
/// model itself takes one tile: a version converted at a batch of 8 hung in Metal on the Mac
/// (2026-10-21).
const COREML_BATCH: usize = 8;

/// The same network converted for Core ML by `scripts/models/scunet_coreml.py`.
#[cfg(target_os = "macos")]
static COREML: crate::coreml::Lazy = crate::coreml::Lazy::new(
    &[
        (
            "Manifest.json",
            include_bytes!("../models/scunet_color_real.mlpackage/Manifest.json"),
        ),
        (
            "Data/com.apple.CoreML/model.mlmodel",
            include_bytes!(
                "../models/scunet_color_real.mlpackage/Data/com.apple.CoreML/model.mlmodel"
            ),
        ),
        (
            "Data/com.apple.CoreML/weights/weight.bin",
            include_bytes!(
                "../models/scunet_color_real.mlpackage/Data/com.apple.CoreML/weights/weight.bin"
            ),
        ),
    ],
    &[1, 3, TILE, TILE],
    "input",
    "output",
);

/// Where the model runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// tract on the CPU: every platform, the reference the tests check.
    Cpu,
    /// Core ML on the Mac's GPU and Neural Engine (ADR 0015).
    CoreMl,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Backend::Cpu => "cpu",
            Backend::CoreMl => "coreml",
        }
    }

    /// Core ML when it loads (macOS only), else the CPU. `ARGUS_DENOISE_BACKEND=cpu` forces
    /// the CPU.
    pub fn best() -> Backend {
        Self::pick().0
    }

    /// [`Backend::best`], and why Core ML was passed over when it should have run: it
    /// failed to load, or has a batch out past its limit. Never quietly the CPU on a Mac.
    fn pick() -> (Backend, Option<String>) {
        if std::env::var("ARGUS_DENOISE_BACKEND").as_deref() == Ok("cpu") {
            return (Backend::Cpu, None);
        }
        #[cfg(target_os = "macos")]
        {
            match COREML.get() {
                Ok(m) if m.usable() => (Backend::CoreMl, None),
                Ok(_) => (Backend::Cpu, Some("Core ML is busy".into())),
                Err(e) => (Backend::Cpu, Some(e.0)),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            (Backend::Cpu, None)
        }
    }

    /// Make sure the model loads here, so a failure shows before the first tile.
    fn load(self) -> Result<()> {
        match self {
            Backend::Cpu => MODEL.get().map(|_| ()),
            #[cfg(target_os = "macos")]
            Backend::CoreMl => COREML.get().map(|_| ()),
            #[cfg(not(target_os = "macos"))]
            Backend::CoreMl => Err(Error("Core ML runs only on macOS".into())),
        }
    }

    /// Planar `3xTILExTILE` tiles through the model, outputs in the same order.
    fn run(self, tiles: Vec<Vec<f32>>) -> Result<Vec<Vec<f32>>> {
        let outs = match self {
            Backend::Cpu => tiles
                .into_par_iter()
                .map(|input| {
                    let input = ndarray::Array4::from_shape_vec((1, 3, TILE, TILE), input)
                        .map_err(|e| Error(format!("denoise tile: {e}")))?;
                    let out = MODEL.run(Tensor::from(input))?;
                    Ok(floats(&out[0])?.to_vec())
                })
                .collect::<Result<Vec<_>>>()?,
            Backend::CoreMl => {
                let mut outs = Vec::with_capacity(tiles.len());
                for chunk in tiles.chunks(COREML_BATCH) {
                    outs.extend(self.predict_batch(chunk.to_vec())?);
                }
                outs
            }
        };
        if outs.iter().any(|v| v.len() != 3 * TILE * TILE) {
            return Err(Error("denoise model gave a tile of the wrong size".into()));
        }
        Ok(outs)
    }

    #[cfg(target_os = "macos")]
    fn predict_batch(self, batch: Vec<Vec<f32>>) -> Result<Vec<Vec<f32>>> {
        COREML.get()?.predict(batch)
    }

    #[cfg(not(target_os = "macos"))]
    fn predict_batch(self, _batch: Vec<Vec<f32>>) -> Result<Vec<Vec<f32>>> {
        Err(Error("Core ML runs only on macOS".into()))
    }
}

/// The Recipe's Denoise Amount as a blend weight, 0 (off) to 1. See [`weight`].
pub fn amount(recipe: &Recipe) -> f32 {
    weight(recipe.global.more("denoise"))
}

/// Blend weight for an Amount of 0..100: 1 - (1 - a)^2, so the middle of the slider already
/// takes three quarters of the noise out (a straight blend left Amount 50 visibly grainy,
/// where Lightroom's 50 is clean) and the top end eases into the model's full, smoother look.
pub fn weight(amount: f64) -> f32 {
    let a = (amount / 100.0).clamp(0.0, 1.0) as f32;
    1.0 - (1.0 - a) * (1.0 - a)
}

// A deep crop magnifies noise. Lift the estimate gently rather than adding
// a fixed strength to every high-ISO frame. Never turn a clean frame noisy.
fn cropped_amount(visible: f64, crop: &crate::geometry::Crop) -> f64 {
    let base = crate::noise::auto_amount(visible);
    if base == 0.0 {
        return base;
    }
    let stops = -(crop.w * crop.h).clamp(0.125, 1.0).log2();
    crate::noise::auto_amount(visible * (1.0 + 0.10 * stops)).min(base + 8.0)
}

#[test]
fn crop_boost_is_bounded_and_leaves_clean_frames_alone() {
    let crop = crate::geometry::Crop {
        w: 0.4,
        h: 0.4,
        ..Default::default()
    };
    let base = crate::noise::auto_amount(0.17);
    assert_eq!(cropped_amount(0.02, &crop), 0.0);
    assert!(cropped_amount(0.17, &crop) > base && cropped_amount(0.17, &crop) <= base + 8.0);
}

/// Auto Denoise: give an AI-made Recipe for a RAW the Denoise Amount its measured noise
/// calls for ([`crate::noise::auto_amount`] of the noise the edit's Exposure shows), unless
/// the Recipe already says (a person's or a hero's Denoise, even 0, always wins). The noise
/// fit is the `noise` Fact, measured once per Photo. Returns the Amount set, if any.
pub fn auto_fill(
    lib: &crate::library::Library,
    photo: &Photo,
    recipe: &mut Recipe,
) -> Result<Option<f64>> {
    if photo.kind != "raw" || recipe.global.other.contains_key("denoise") {
        return Ok(None);
    }
    let facts = crate::analyzers::facts(lib, photo, &["noise"])?;
    let Some(model) = facts.get("noise").and_then(crate::analyzers::noise::read) else {
        return Ok(None);
    };
    let amount = cropped_amount(
        crate::noise::visible(&model, recipe.global.exposure),
        &recipe.crop,
    );
    if amount <= 0.0 {
        return Ok(None);
    }
    recipe
        .global
        .other
        .insert("denoise".into(), serde_json::json!(amount));
    Ok(Some(amount))
}

/// Where `photo`'s denoised base lives: `cache/denoise/` in its Library, named by the
/// original's content hash (which also names its preview). None for non-RAW Photos.
pub fn base_file(photo: &Photo) -> Option<PathBuf> {
    if photo.kind != "raw" {
        return None;
    }
    let hash = photo.preview.file_name()?.to_str()?.split('.').next()?;
    let root = photo.preview.parent()?.parent()?.parent()?;
    Some(
        root.join(CACHE_DIR)
            .join("denoise")
            .join(format!("{hash}.v{VERSION}.bin")),
    )
}

/// Long edge of the view-size base: the size the Edit view renders at Fit (the tool layer's
/// `MAX_PREVIEW_EDGE`, held equal there).
pub const VIEW_EDGE: usize = 1536;

/// Which base. Denoise is made at the size it is looked at (Greg, 2026-12-15): the model's
/// time goes with the pixels, and a 61 MP frame shown at Fit is 1.6 MP.
/// - View: the Edit view's own [`VIEW_EDGE`] image, 35 tiles for a 61 MP frame. Prepare and
///   a first open make this one, and every render up to that size takes its Denoise from it.
/// - Half: 280 tiles, made when a zoom goes past the view size, ahead of the full one.
/// - Full: 1,080 tiles, what a 1:1 view and an export use.
///
/// A render bigger than the best base made so far shows that base scaled up meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Full,
    Half,
    View,
}

impl Size {
    pub fn name(self) -> &'static str {
        match self {
            Size::Full => "full",
            Size::Half => "half",
            Size::View => "view",
        }
    }

    /// The size a `denoise` job's `size` argument names.
    pub fn parse(name: &str) -> Option<Size> {
        [Size::Full, Size::Half, Size::View]
            .into_iter()
            .find(|s| s.name() == name)
    }
}

/// Where `photo`'s half-size base lives, beside the full one.
pub fn half_file(photo: &Photo) -> Option<PathBuf> {
    Some(base_file(photo)?.with_extension("half.bin"))
}

/// Where `photo`'s view-size base lives, beside the full one.
pub fn view_file(photo: &Photo) -> Option<PathBuf> {
    Some(base_file(photo)?.with_extension("view.bin"))
}

/// Where `photo`'s base of `size` lives. None for non-RAW Photos.
pub fn file_of(photo: &Photo, size: Size) -> Option<PathBuf> {
    match size {
        Size::Full => base_file(photo),
        Size::Half => half_file(photo),
        Size::View => view_file(photo),
    }
}

/// The biggest base made so far: full, else half, else view size.
pub fn ready(photo: &Photo) -> Option<PathBuf> {
    full_ready(photo)
        .or_else(|| half_ready(photo))
        .or_else(|| view_file(photo).filter(|f| f.is_file()))
}

/// The half-size base, if it has been computed.
fn half_ready(photo: &Photo) -> Option<PathBuf> {
    half_file(photo).filter(|f| f.is_file())
}

/// The base a render at `long_edge` (None: full size) takes its Denoise from: the view-size
/// one for a render it covers, so the Edit view looks the same before and after a bigger
/// base lands and never reads ~300 MB to show 1.6 MP; else the biggest made so far.
pub fn ready_for(photo: &Photo, long_edge: Option<usize>) -> Option<PathBuf> {
    let view = || view_file(photo).filter(|f| f.is_file());
    match long_edge {
        Some(e) if e <= VIEW_EDGE => view().or_else(|| ready(photo)),
        _ => ready(photo),
    }
}

/// The full-size base, if it has been computed.
pub fn full_ready(photo: &Photo) -> Option<PathBuf> {
    base_file(photo).filter(|f| f.is_file())
}

/// After a Recipe is saved: when it asks for Denoise and the base doesn't exist yet, queue
/// the `denoise` job ahead of everything, if the person is looking: they saved it, or it is
/// the Photo on their screen (an Agent edit or an accepted Suggestion there). Any other AI
/// edit's Amount (Auto Denoise sets one on every noisy RAW) waits until the person opens the
/// Photo ([`queue_on_open`]) or exports it: a 61 MP base is about 330 MB and half a minute of
/// the Mac's GPU, too much to make for a whole party Shoot nobody looks at.
pub fn queue_if_needed(
    lib: &mut crate::library::Library,
    photo: crate::library::PhotoId,
    recipe: &serde_json::Value,
    author: crate::library::Author,
) -> Result<()> {
    let looking = author == crate::library::Author::Person || focused(lib)? == Some(photo);
    if !looking {
        return Ok(());
    }
    queue_base(lib, photo, recipe)
}

/// Setting holding the Photo the person has open ([`queue_on_open`]).
const FOCUSED: &str = "focused_photo";

/// The person opened `photo`: remember it as the one on screen, and if its Recipe has a
/// Denoise Amount and the base is missing, make it now, ahead of the Queue.
pub fn queue_on_open(
    lib: &mut crate::library::Library,
    photo: crate::library::PhotoId,
) -> Result<()> {
    lib.set_setting(FOCUSED, &serde_json::json!(photo))?;
    // A precompute of its half-size base, queued for an idle moment, runs now instead. Its
    // full-size base doesn't: editing at Fit never shows it ([`queue_full_for_view`]).
    lib.raise_job(&format!("denoise:{photo}"), crate::jobs::PRIORITY_FOCUS)?;
    let Some(r) = lib.read_recipe(photo)? else {
        return Ok(());
    };
    queue_base(lib, photo, &r.recipe)
}

fn queue_base(
    lib: &mut crate::library::Library,
    photo: crate::library::PhotoId,
    recipe: &serde_json::Value,
) -> Result<()> {
    let on = recipe["global"]["denoise"]
        .as_f64()
        .is_some_and(|v| v > 0.0);
    if !on {
        return Ok(());
    }
    let Some(p) = lib.photo(photo)? else {
        return Ok(());
    };
    if base_file(&p).is_none() || full_ready(&p).is_some() {
        return Ok(());
    }
    if ready(&p).is_some() {
        // A base already shows the Amount at every size the Edit view renders at Fit. Bigger
        // ones wait for a zoom or an export (2026-12-12: the full one made on every open took
        // about a minute of the GPU per Photo while Greg edited).
        return Ok(());
    }
    // Nothing yet: the view-size base, 35 tiles of the full one's 1,080.
    crate::jobs::enqueue(
        lib,
        "denoise",
        &serde_json::json!({ "photo_id": photo, "size": Size::View.name() }),
        Some(crate::jobs::PRIORITY_FOCUS),
        None,
    )?;
    // A precompute already queued for it at low priority jumps ahead now.
    lib.raise_job(&format!("denoise:{photo}"), crate::jobs::PRIORITY_FOCUS)?;
    Ok(())
}

/// Priority of the full-size base for a Photo the person has open: right behind that Photo's
/// own work, ahead of everything in the background, and not held for an idle Mac.
pub const PRIORITY_FULL_OPEN: i64 = crate::jobs::PRIORITY_FOCUS_NEXT;

/// A render of `photo` at `long_edge` px is on its way to the screen (a zoomed Loupe or Edit
/// view, `render_detail`): when that is bigger than the view-size base covers and the Recipe
/// has a Denoise Amount, queue the bigger bases right behind the open Photo's work: the
/// half-size one first (a quarter of the wait), then, for a view past half size, the full
/// one. Until they land the view shows the best base so far scaled up. Returns whether it
/// queued the full-size base.
pub fn queue_full_for_view(
    lib: &mut crate::library::Library,
    photo: &Photo,
    recipe: &Recipe,
    long_edge: u32,
) -> Result<bool> {
    if base_file(photo).is_none()
        || amount(recipe) == 0.0
        || long_edge as usize <= VIEW_EDGE
        || full_ready(photo).is_some()
    {
        return Ok(false);
    }
    if half_ready(photo).is_none() {
        // Its own key: the `denoise` job for this Photo may still be making the view base.
        crate::jobs::enqueue(
            lib,
            "denoise",
            &serde_json::json!({ "photo_id": photo.id, "size": Size::Half.name() }),
            Some(PRIORITY_FULL_OPEN),
            Some(&half_key(photo.id)),
        )?;
    }
    // Half the original's long edge (0 while its size is unknown: queue to be safe).
    let covered = photo.width.max(photo.height) / 2;
    if long_edge <= covered {
        return Ok(false);
    }
    queue_full(lib, photo.id, PRIORITY_FULL_OPEN, false, false)?;
    Ok(true)
}

/// An AI app was shown these Photos with a Denoise Amount and no base to show it from: make
/// their view-size bases now, so its next look has them. Like an open Photo's they don't
/// wait for an idle Mac, which an AI app rendering one proof after another never leaves
/// (2027-01-01: Picks it made after Prepare said "pending" all night).
pub fn queue_looked_at(
    lib: &crate::library::Library,
    photos: impl IntoIterator<Item = crate::library::PhotoId>,
) -> Result<()> {
    let mut lib = crate::library::Library::open(lib.root())?;
    let queued = Some(crate::library::JobStatus::Queued);
    let queued = lib.jobs(queued, Some("denoise"), 10_000)?;
    for id in photos {
        // One queued ahead is skipped for a frame that Auto wouldn't denoise or that isn't a
        // Pick, so this takes its place.
        for job in &queued {
            if job.args["photo_id"] == id && job.args["precompute"] == true {
                lib.cancel_job(job.id)?;
            }
        }
        crate::jobs::enqueue(
            &mut lib,
            "denoise",
            &serde_json::json!({ "photo_id": id, "size": Size::View.name(), "looked_at": true }),
            Some(crate::jobs::PRIORITY_FOCUS_NEXT),
            None,
        )?;
    }
    Ok(())
}

/// The Queue key of the half-size base a zoom asks for ([`queue_full_for_view`]).
pub fn half_key(photo: crate::library::PhotoId) -> String {
    format!("denoise_half:{photo}")
}

/// Priority of the full-size base that follows a precomputed half-size one: the very last
/// thing the Queue does, on an idle Mac.
pub const PRIORITY_FULL_IDLE: i64 = 1;

/// Queue `photo`'s full-size base (`denoise_full`), or raise the one already queued.
/// `precompute`: made ahead for a Pick (or, with `keeper`, a likely keeper), so it gives way
/// to the cache cap and is skipped once the Photo is no longer one.
pub fn queue_full(
    lib: &mut crate::library::Library,
    photo: crate::library::PhotoId,
    priority: i64,
    precompute: bool,
    keeper: bool,
) -> Result<()> {
    crate::jobs::enqueue(
        lib,
        "denoise_full",
        &serde_json::json!({ "photo_id": photo, "precompute": precompute, "keeper": keeper }),
        Some(priority),
        None,
    )?;
    lib.raise_job(&format!("denoise_full:{photo}"), priority)?;
    Ok(())
}

/// Priority of a Pick's precomputed base: below every other background job, and a model
/// kind, so it runs only while the Mac is idle (or overnight) and never ahead of the open
/// Photo.
pub const PRIORITY_PRECOMPUTE: i64 = 2;
pub const PRIORITY_PRECOMPUTE_PICK: i64 = 3;
pub(crate) const PRIORITY_NEXT_PICK: i64 = 4;

/// How much the Library's cache may hold in denoised bases: about 130 half-size A7R V bases
/// (~75 MB), a party Shoot's likely keepers with room to spare, or 33 full-size ones (~300 MB).
/// 20 GB until 2026-11-29, then 5 GB ("Research a 2x faster, leaner Argus"); 10 GB since
/// 2026-12-12, when 5 GB of older Shoots' bases left a night's Prepare room for 4 of its 92
/// keepers and Greg's editing waited on Denoise (**Proposed** size).
/// A precompute makes room only by dropping bases nobody has looked at for [`STALE`]
/// ([`make_room_to_precompute`]); past the cap, a base the person asks for drops the least
/// recently used ([`evict`]), never the one just made or the open Photo's.
pub const CACHE_CAP: u64 = 10 * 1024 * 1024 * 1024;

/// How long a base goes unread before a precompute may drop it for a newer Shoot's: a night's
/// Prepare never undoes itself, and last week's Shoot gives way to last night's.
pub const STALE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// `photos` were made Picks: queue each RAW's base at [`PRIORITY_PRECOMPUTE`], so moving the
/// Denoise slider on a Pick is instant. The job decides when it runs whether the frame is
/// noisy enough to be worth it ([`wants_precompute`]); queueing costs nothing.
pub fn queue_precompute(
    lib: &mut crate::library::Library,
    photos: &[crate::library::PhotoId],
) -> Result<()> {
    for &id in photos {
        let Some(p) = lib.photo(id)? else { continue };
        if p.in_drive || base_file(&p).is_none() || full_ready(&p).is_some() {
            continue;
        }
        // An actual Pick goes ahead of speculative keepers, even if
        // Prepare already put the same work on the Queue.
        lib.raise_job(&format!("denoise:{id}"), PRIORITY_PRECOMPUTE_PICK)?;
        // A likely keeper made only its view-size base ahead; now it's a Pick, the full one
        // follows on an idle Mac.
        if ready(&p).is_some() {
            queue_full(lib, id, PRIORITY_FULL_IDLE, true, false)?;
            continue;
        }
        crate::jobs::enqueue(
            lib,
            "denoise",
            &serde_json::json!({ "photo_id": id, "precompute": true, "size": Size::View.name() }),
            Some(PRIORITY_PRECOMPUTE_PICK),
            None,
        )?;
    }
    Ok(())
}

/// Prepare ([`crate::prepare`]): queue a base for each likely keeper, Pick or not, behind
/// its Suggestions. Same job as a Pick's precompute, so a later Pick doesn't queue it twice;
/// it runs only for a frame noisy enough to want Denoise, and stops at the cache cap.
pub fn queue_keepers(
    lib: &mut crate::library::Library,
    photos: &[crate::library::PhotoId],
) -> Result<()> {
    for &id in photos {
        let Some(p) = lib.photo(id)? else { continue };
        if p.in_drive || base_file(&p).is_none() || ready(&p).is_some() {
            continue;
        }
        crate::jobs::enqueue(
            lib,
            "denoise",
            &serde_json::json!({ "photo_id": id, "precompute": true, "keeper": true, "size": Size::View.name() }),
            Some(PRIORITY_PRECOMPUTE),
            None,
        )?;
    }
    Ok(())
}

/// Once per Library: queue precomputed bases for the Picks made before precomputing existed.
pub fn backfill_picks(lib: &mut crate::library::Library) -> Result<()> {
    const DONE: &str = "denoise_precompute_backfill";
    if lib.setting(DONE)?.is_some() {
        return Ok(());
    }
    lib.set_setting(DONE, &serde_json::json!(1))?;
    let picks: Vec<_> = lib
        .list_photos(&crate::library::PhotoFilter {
            shoot: None,
            verdict: Some(crate::library::Verdict::Pick),
        })?
        .into_iter()
        .filter(|p| p.kind == "raw")
        .map(|p| p.id)
        .collect();
    queue_precompute(lib, &picks)
}

/// Whether a precompute for `photo` is worth half a minute of GPU and ~330 MB: still a Pick,
/// and its Recipe has a Denoise Amount or Auto Denoise would give it one.
pub fn wants_precompute(
    lib: &crate::library::Library,
    photo: &Photo,
    recipe: &Recipe,
    keeper: bool,
) -> Result<bool> {
    // Prepare's precompute is for a likely keeper: anything but a Reject.
    let still = if keeper {
        photo.verdict != crate::library::Verdict::Reject
    } else {
        photo.verdict == crate::library::Verdict::Pick
    };
    if !still || base_file(photo).is_none() {
        return Ok(false);
    }
    if let Some(v) = recipe.global.other.get("denoise").and_then(|v| v.as_f64()) {
        return Ok(v > 0.0);
    }
    let facts = crate::analyzers::facts(lib, photo, &["noise"])?;
    Ok(facts
        .get("noise")
        .and_then(crate::analyzers::noise::read)
        .is_some_and(|m| {
            cropped_amount(
                crate::noise::visible(&m, recipe.global.exposure),
                &recipe.crop,
            ) > 0.0
        }))
}

/// Keep the Library's denoised bases under `cap` bytes: drop the least recently used (by
/// modified time, which [`base_at`] refreshes on every read) except `keep`. Returns how
/// many were dropped.
pub fn evict(root: &Path, cap: u64, keep: &[PathBuf]) -> Result<usize> {
    let dir = root.join(CACHE_DIR).join("denoise");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(0);
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let path = e.path();
            (m.is_file() && path.extension().is_some_and(|x| x == "bin"))
                .then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), path))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    let mut dropped = 0;
    for (_, len, path) in files {
        if total <= cap {
            break;
        }
        if keep.contains(&path) {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
            dropped += 1;
        }
    }
    Ok(dropped)
}

/// Bytes the Library's denoised bases take now.
pub fn cache_bytes(root: &Path) -> u64 {
    std::fs::read_dir(root.join(CACHE_DIR).join("denoise"))
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

/// Whether a precompute fits under [`CACHE_CAP`] (room for one more base), after dropping
/// the least recently used bases that have gone unread for [`STALE`]. Fresher bases (this
/// Prepare's, the Shoot being edited) are never dropped for a precompute: once they fill the
/// cap it stops, so an idle Mac doesn't make bases only to throw them away.
pub fn make_room_to_precompute(root: &Path, size: Size) -> Result<bool> {
    make_room(root, size, PRIORITY_NEXT_PICK)
}

// Leave space for the open frame and the next three half-size previews.
// A likely keeper gets a smaller share than a Pick. Foreground work can
// use the full cap and evict cold files as usual.
fn precompute_cap(priority: i64) -> u64 {
    let reserve_mib = if priority >= PRIORITY_NEXT_PICK {
        400
    } else if priority >= PRIORITY_PRECOMPUTE_PICK {
        700
    } else {
        1024
    };
    CACHE_CAP - reserve_mib * 1024 * 1024
}

pub(crate) fn make_room(root: &Path, size: Size, priority: i64) -> Result<bool> {
    let cap = precompute_cap(priority);
    let need = match size {
        Size::Full => 400,
        Size::Half => 100,
        Size::View => 12,
    } * 1024
        * 1024;
    // Never spend the last 2 GiB of free disk space on speculative work.
    if crate::library::free_bytes(root).is_some_and(|free| free < need + 2 * 1024 * 1024 * 1024) {
        return Ok(false);
    }
    let fits = |root: &Path| cache_bytes(root) + need <= cap;
    if fits(root) {
        return Ok(true);
    }
    let Some(before) = std::time::SystemTime::now().checked_sub(STALE) else {
        return Ok(false);
    };
    let Ok(entries) = std::fs::read_dir(root.join(CACHE_DIR).join("denoise")) else {
        return Ok(false);
    };
    let mut stale: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let t = m.modified().ok()?;
            (m.is_file() && t < before && e.path().extension().is_some_and(|v| v == "bin"))
                .then(|| (t, e.path()))
        })
        .collect();
    stale.sort();
    for (_, path) in stale {
        if fits(root) {
            break;
        }
        let _ = std::fs::remove_file(path);
    }
    Ok(fits(root))
}

/// The Photo the person has open, if [`queue_on_open`] saw one.
pub fn focused(lib: &crate::library::Library) -> Result<Option<crate::library::PhotoId>> {
    Ok(lib.setting(FOCUSED)?.and_then(|v| v.as_i64()))
}

/// How a base was made: where the model ran and the seconds each stage took, so a slow
/// Denoise says why. The Queue's `denoise` job keeps it in its result and the Debug log gets
/// it as a `denoise` event.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Made {
    /// Which base ([`Size::name`]).
    pub size: &'static str,
    /// The runtime that made the base ([`Backend::name`]).
    pub backend: &'static str,
    /// Core ML should have made the base but the CPU did: it failed part way, failed to
    /// load or was busy.
    pub fell_back: bool,
    pub tiles: usize,
    /// Reading the RAW and demosaicing it.
    pub decode_s: f64,
    /// The model over every tile (both tries when it fell back).
    pub model_s: f64,
    /// Writing the base.
    pub save_s: f64,
}

/// What a base does when Core ML fails or is out ([`coreml_out`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IfCoreMlFails {
    /// Redo the frame on the CPU, about ten times slower: someone is waiting for it.
    UseCpu,
    /// Leave it: a base made ahead isn't worth minutes of every core ([`GaveUp`]).
    GiveUp,
}

/// A base made ahead was left unmade because Core ML failed or is out: why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GaveUp(pub String);

/// A base, or why it was left unmade.
pub type OrGaveUp<T> = std::result::Result<T, GaveUp>;

/// True while Core ML has a batch out past its limit ([`crate::watchdog`]) or has failed
/// to load, so Denoise would run on the CPU. Never loads the model. `ARGUS_COREML_OUT=1|0`
/// fakes it.
pub fn coreml_out() -> bool {
    if let Ok(v) = std::env::var("ARGUS_COREML_OUT") {
        return v == "1";
    }
    #[cfg(target_os = "macos")]
    {
        COREML.loaded().is_some_and(|m| !m.usable()) || COREML.failed().is_some()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Compute `photo`'s denoised base unless it exists: decode the RAW, demosaic at full size,
/// run the model, write the base. Returns its path. `progress(done, total)` counts tiles.
pub fn compute(photo: &Photo, progress: &dyn Fn(usize, usize)) -> Result<PathBuf> {
    Ok(compute_timed(photo, Size::Full, progress)?.0)
}

/// [`compute`], also saying how the base was made (None when it already existed).
pub fn compute_timed(
    photo: &Photo,
    size: Size,
    progress: &dyn Fn(usize, usize),
) -> Result<(PathBuf, Option<Made>)> {
    compute_or(photo, size, IfCoreMlFails::UseCpu, progress)?
        .map_err(|gave_up| Error(format!("denoise: {}", gave_up.0)))
}

/// [`compute_timed`] for a base that may be left unmade ([`IfCoreMlFails::GiveUp`]).
pub fn compute_or(
    photo: &Photo,
    size: Size,
    or: IfCoreMlFails,
    progress: &dyn Fn(usize, usize),
) -> Result<OrGaveUp<(PathBuf, Option<Made>)>> {
    let file = file_of(photo, size).ok_or_else(|| {
        Error(format!(
            "Photo {} is not a RAW, so it can't be denoised",
            photo.id
        ))
    })?;
    if file.is_file() {
        return Ok(Ok((file, None)));
    }
    // One maker per base: an Export and the Queue asking for the same Photo's base used to
    // run the model twice side by side, each at half speed (2026-12-04).
    let Some(_making) = Making::claim(&file) else {
        return Ok(Ok((file, None)));
    };
    let (held, mut made) = match make(photo, size.into(), or, progress)? {
        Ok(done) => done,
        Err(gave_up) => return Ok(Err(gave_up)),
    };
    let t = std::time::Instant::now();
    save(&file, &held.rgb, held.w, held.h)?;
    made.save_s = secs(t);
    crate::debug_log::event(
        "denoise",
        serde_json::json!({ "photo_id": photo.id, "made": made }),
    );
    Ok(Ok((file, Some(made))))
}

/// A denoised base held in memory rather than in the cache: what an Export makes for a
/// Photo whose base isn't there, rendered straight from memory. Writing ~300 MB only to
/// read it back and delete it cost about 6.5 s a Photo on Greg's Mac (2026-12-05).
pub struct Held {
    rgb: Vec<f32>,
    w: usize,
    h: usize,
}

impl Held {
    /// Its long edge in pixels: the grid it was made on.
    pub fn long_edge(&self) -> usize {
        self.w.max(self.h)
    }

    /// The base on the `w` x `h` grid of the image it blends into, as [`base_for`].
    pub fn fit(self, w: usize, h: usize) -> Result<Vec<f32>> {
        fit(self.rgb, self.w, self.h, w, h, "held in memory")
    }
}

/// Where an Export's full-size base comes from.
pub enum ForExport {
    /// The cache has it (or another maker just made it).
    File(PathBuf),
    /// Made for this Export only, never written.
    Held(Held),
}

/// The base for an Export developed at `long_edge` (None: full size): a cached base that
/// covers that size, or the full one another thread is making; else one made here on the
/// render's own grid and kept in memory. A 2048 px export of a 61 MP frame so runs the model
/// over about 54 tiles instead of the full base's 1,080 (2026-12-21).
pub fn for_export(photo: &Photo, long_edge: Option<usize>) -> Result<ForExport> {
    let file = file_of(photo, Size::Full).ok_or_else(|| {
        Error(format!(
            "Photo {} is not a RAW, so it can't be denoised",
            photo.id
        ))
    })?;
    if file.is_file() {
        return Ok(ForExport::File(file));
    }
    let grid = match long_edge {
        None => Grid::Full,
        Some(e) => {
            if let Some(f) = covering(photo, e) {
                return Ok(ForExport::File(f));
            }
            Grid::Edge(e)
        }
    };
    // Only the full base is shared with the Queue; a smaller one is this Export's own.
    let _making = match grid {
        Grid::Full => match Making::claim(&file) {
            Some(m) => Some(m),
            None => return Ok(ForExport::File(file)),
        },
        _ => None,
    };
    let (held, made) = make(photo, grid, IfCoreMlFails::UseCpu, &|_, _| {})?
        .map_err(|gave_up| Error(format!("denoise: {}", gave_up.0)))?;
    crate::debug_log::event(
        "denoise",
        serde_json::json!({ "photo_id": photo.id, "made": made, "held": true }),
    );
    Ok(ForExport::Held(held))
}

/// Whether an Export developed at `long_edge` (None: full size) finds a base it can use,
/// so it won't run the model ([`for_export`]).
pub fn covers_export(photo: &Photo, long_edge: Option<usize>) -> bool {
    full_ready(photo).is_some() || long_edge.and_then(|e| covering(photo, e)).is_some()
}

/// A cached half or view-size base at least `long_edge` px on its long edge, the one a
/// render at that size reads ([`ready_for`]).
fn covering(photo: &Photo, long_edge: usize) -> Option<PathBuf> {
    let half_edge = photo.width.max(photo.height) as usize / 2;
    if long_edge <= VIEW_EDGE {
        if let Some(f) = view_file(photo).filter(|f| f.is_file()) {
            return Some(f);
        }
    }
    half_ready(photo).filter(|_| long_edge <= half_edge)
}

/// Seconds since `t`, to the hundredth: an uncompressed 61 MP RAW reads and demosaics in
/// under 0.05 s on an M4 Max, which tenths logged as 0.0 (2026-12-06).
fn secs(t: std::time::Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 100.0).round() / 100.0
}

/// Decode, demosaic and denoise `photo` at `size`, quantized the way [`save`] stores it so a
/// held base renders exactly like a saved one. `save_s` is left 0.
/// The grid a base is made on: a [`Size`]'s, or an Export's own long edge.
#[derive(Clone, Copy)]
enum Grid {
    Full,
    Half,
    Edge(usize),
}

impl From<Size> for Grid {
    fn from(size: Size) -> Grid {
        match size {
            Size::Full => Grid::Full,
            Size::Half => Grid::Half,
            Size::View => Grid::Edge(VIEW_EDGE),
        }
    }
}

impl Grid {
    fn name(self) -> &'static str {
        match self {
            Grid::Full => "full",
            Grid::Half => "half",
            Grid::Edge(VIEW_EDGE) => "view",
            Grid::Edge(_) => "export",
        }
    }
}

fn make(
    photo: &Photo,
    grid: Grid,
    or: IfCoreMlFails,
    progress: &dyn Fn(usize, usize),
) -> Result<OrGaveUp<(Held, Made)>> {
    // Before the RAW is read: nothing to do while Core ML is out.
    if or == IfCoreMlFails::GiveUp && coreml_out() {
        return Ok(Err(GaveUp("Core ML is busy".into())));
    }
    let t = std::time::Instant::now();
    let raw = crate::decode(&photo.original_file()?)?;
    let (rgb, w, h) = match grid {
        Grid::Full => {
            let (w, h) = raw.crop_size();
            let rgb = demosaic_bilinear(&normalize_white_balance(&raw), w, h, raw.cfa);
            (rgb, w, h)
        }
        // The grid a render at half size or below starts from ([`crate::Demosaiced::new`]).
        Grid::Half => crate::pipeline::normalize_demosaic_half(&raw),
        // The image a render at this long edge starts from (the Edit view's at VIEW_EDGE);
        // a RAW no bigger than that is its full size.
        Grid::Edge(edge) => match crate::Demosaiced::new(&raw, edge) {
            Some(d) => (d.rgb, d.width, d.height),
            None => {
                let (w, h) = raw.crop_size();
                let rgb = demosaic_bilinear(&normalize_white_balance(&raw), w, h, raw.cfa);
                (rgb, w, h)
            }
        },
    };
    drop(raw);
    let decode_s = secs(t);
    let t = std::time::Instant::now();
    let (mut out, backend, fell_back) = match denoise_saying(&rgb, w, h, or, progress)? {
        Ok(done) => done,
        Err(gave_up) => return Ok(Err(gave_up)),
    };
    drop(rgb);
    let model_s = secs(t);
    out.par_iter_mut()
        .for_each(|v| *v = dequantize(quantize(*v)));
    let made = Made {
        size: grid.name(),
        backend: backend.name(),
        fell_back,
        tiles: tiles(w, h),
        decode_s,
        model_s,
        save_s: 0.0,
    };
    Ok(Ok((Held { rgb: out, w, h }, made)))
}

fn quantize(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}

fn dequantize(q: u16) -> f32 {
    q as f32 / 65535.0
}

/// Whether a base is being made in this process now: work that shares the GPU with it and
/// that nobody waits for (Keywords) lets it finish first.
pub fn making() -> bool {
    !MAKING.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// The bases being made in this process now ([`Making`]).
static MAKING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
static MADE: std::sync::Condvar = std::sync::Condvar::new();

/// This thread is making the base at `file`; dropped when done, made or not. Public for
/// tests.
pub struct Making(PathBuf);

impl Making {
    /// Claim `file`. When another thread is making it, wait for that one and return None if
    /// it left the base made; claim it if that one failed. The lock is held only to look at
    /// the list, never across the model.
    pub fn claim(file: &Path) -> Option<Making> {
        let mut making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
        let mut waited = false;
        while making.iter().any(|f| f == file) {
            waited = true;
            making = MADE.wait(making).unwrap_or_else(|e| e.into_inner());
        }
        if waited && file.is_file() {
            return None;
        }
        making.push(file.to_path_buf());
        Some(Making(file.to_path_buf()))
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        let mut making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
        making.retain(|f| f != &self.0);
        drop(making);
        MADE.notify_all();
    }
}

const MAGIC: &[u8; 8] = b"ARGUSDN1";

/// Write a base: magic, width, height, then deflated linear RGB as little-endian u16.
/// Written beside and renamed, so a killed write never leaves half a base.
fn save(file: &Path, rgb: &[f32], w: usize, h: usize) -> Result<()> {
    let io = |e: std::io::Error| Error(format!("{}: {e}", file.display()));
    let dir = file.parent().expect("base file has a folder");
    std::fs::create_dir_all(dir).map_err(io)?;
    let tmp = file.with_extension("part");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp).map_err(io)?);
    out.write_all(MAGIC).map_err(io)?;
    out.write_all(&(w as u32).to_le_bytes()).map_err(io)?;
    out.write_all(&(h as u32).to_le_bytes()).map_err(io)?;
    let mut z = flate2::write::DeflateEncoder::new(out, flate2::Compression::fast());
    for row in rgb.chunks(w * 3) {
        let bytes: Vec<u8> = row
            .iter()
            .flat_map(|v| quantize(*v).to_le_bytes())
            .collect();
        z.write_all(&bytes).map_err(io)?;
    }
    z.finish().map_err(io)?.flush().map_err(io)?;
    std::fs::rename(&tmp, file).map_err(io)
}

/// How many bases have been read from disk, for tests that a render reuses one in memory.
static LOADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many times a base has been read from disk in this process.
pub fn base_loads() -> usize {
    LOADS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Read a base back as linear RGB at full size: (rgb, width, height).
fn load(file: &Path) -> Result<(Vec<f32>, usize, usize)> {
    LOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let io = |e: std::io::Error| Error(format!("denoised base {}: {e}", file.display()));
    let mut f = std::io::BufReader::new(std::fs::File::open(file).map_err(io)?);
    let mut head = [0u8; 16];
    f.read_exact(&mut head).map_err(io)?;
    if &head[..8] != MAGIC {
        return Err(Error(format!("{} is not a denoised base", file.display())));
    }
    let w = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(head[12..16].try_into().unwrap()) as usize;
    let mut z = flate2::read::DeflateDecoder::new(f);
    let mut rgb = vec![0f32; w * h * 3];
    let mut row = vec![0u8; w * 6];
    for out in rgb.chunks_mut(w * 3) {
        z.read_exact(&mut row).map_err(io)?;
        for (o, b) in out.iter_mut().zip(row.as_chunks::<2>().0) {
            *o = dequantize(u16::from_le_bytes(*b));
        }
    }
    Ok((rgb, w, h))
}

/// The base in `file`, of any [`Size`], on the `w` x `h` grid of the image it blends into:
/// pixel for pixel what [`crate::Demosaiced::new`] makes at that size (halved by 2x2 quads
/// when that path halves, then area-resized), or a smaller base scaled up when the image is
/// bigger than it.
pub fn base_for(file: &Path, w: usize, h: usize) -> Result<Vec<f32>> {
    let (rgb, bw, bh) = load(file)?;
    // Mark it recently used, so the cache cap ([`evict`]) drops colder bases first.
    if let Ok(f) = std::fs::File::options().write(true).open(file) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
    fit(rgb, bw, bh, w, h, &file.display().to_string())
}

/// A base of `bw` x `bh` brought to the `w` x `h` grid ([`base_for`]); `what` names it in
/// an error.
fn fit(rgb: Vec<f32>, bw: usize, bh: usize, w: usize, h: usize, what: &str) -> Result<Vec<f32>> {
    if (bw, bh) == (w, h) {
        return Ok(rgb);
    }
    let t = w.max(h);
    if bw.max(bh) < t {
        return Ok(upscale(&rgb, bw, bh, w, h));
    }
    let (rgb, bw, bh) = if t * 2 <= bw.max(bh) {
        halve(&rgb, bw, bh)
    } else {
        (rgb, bw, bh)
    };
    let (rgb, bw, bh) = if bw.max(bh) > t {
        resize_area(&rgb, bw, bh, t)
    } else {
        (rgb, bw, bh)
    };
    // A Drag preview shrunk from a bigger render can round its short edge the other way
    // (768x513 from 1536x1025, where the base comes to 768x512): same long edge, short edge
    // one off. Resample the base onto it; on a tiny grid one pixel is a real mismatch.
    let rounded = w.min(h) >= 64
        && if w >= h {
            bw == w && bh.abs_diff(h) == 1
        } else {
            bh == h && bw.abs_diff(w) == 1
        };
    if rounded {
        return Ok(upscale(&rgb, bw, bh, w, h));
    }
    if (bw, bh) != (w, h) {
        return Err(Error(format!(
            "denoised base {what} comes to {bw}x{bh}, the image is {w}x{h}"
        )));
    }
    Ok(rgb)
}

/// 2x2 box average to (w/2, h/2), the grid of [`crate::pipeline::demosaic_half`].
fn halve(rgb: &[f32], w: usize, h: usize) -> (Vec<f32>, usize, usize) {
    let (ow, oh) = (w / 2, h / 2);
    let mut out = vec![0f32; ow * oh * 3];
    out.par_chunks_mut(ow * 3)
        .enumerate()
        .for_each(|(y, orow)| {
            let (r0, r1) = (&rgb[y * 2 * w * 3..], &rgb[(y * 2 + 1) * w * 3..]);
            for (x, px) in orow.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                for (c, v) in px.iter_mut().enumerate() {
                    let i = x * 6 + c;
                    *v = (r0[i] + r0[i + 3] + r1[i] + r1[i + 3]) * 0.25;
                }
            }
        });
    (out, ow, oh)
}

/// Interleaved RGB resized to `dw` x `dh`, bilinear at pixel centres: a half-size base shown
/// on the full-size grid until the full base is made.
pub fn upscale(rgb: &[f32], w: usize, h: usize, dw: usize, dh: usize) -> Vec<f32> {
    if (w, h) == (dw, dh) {
        return rgb.to_vec();
    }
    upscale_window(rgb, (w, h), (dw, dh), (0, 0), (dw, dh))
}

/// The view base is small enough for a provisional native-pixel tile.
/// Never inflate a full 61 MP base to show the patch.
pub(crate) fn view_window(
    file: &Path,
    frame: (usize, usize),
    origin: (usize, usize),
    size: (usize, usize),
) -> Result<Vec<f32>> {
    let (rgb, w, h) = load(file)?;
    Ok(upscale_window(&rgb, (w, h), frame, origin, size))
}

pub(crate) fn upscale_window(
    rgb: &[f32],
    (w, h): (usize, usize),
    (dw, dh): (usize, usize),
    (left, top): (usize, usize),
    (width, height): (usize, usize),
) -> Vec<f32> {
    let (sx, sy) = (w as f32 / dw as f32, h as f32 / dh as f32);
    let mut out = vec![0f32; width * height * 3];
    out.par_chunks_mut(width * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let y = y + top;
            let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (h - 1) as f32);
            let y0 = fy as usize;
            let y1 = (y0 + 1).min(h - 1);
            let ty = fy - y0 as f32;
            let (r0, r1) = (&rgb[y0 * w * 3..], &rgb[y1 * w * 3..]);
            for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let fx = (((x + left) as f32 + 0.5) * sx - 0.5).clamp(0.0, (w - 1) as f32);
                let x0 = fx as usize;
                let x1 = (x0 + 1).min(w - 1);
                let tx = fx - x0 as f32;
                for (c, v) in px.iter_mut().enumerate() {
                    let a = r0[x0 * 3 + c] + (r0[x1 * 3 + c] - r0[x0 * 3 + c]) * tx;
                    let b = r1[x0 * 3 + c] + (r1[x1 * 3 + c] - r1[x0 * 3 + c]) * tx;
                    *v = a + (b - a) * ty;
                }
            }
        });
    out
}

/// Lightroom's Amount: blend the denoised image over the plain one, in place.
pub fn blend(noisy: &mut [f32], denoised: &[f32], amount: f32) {
    noisy
        .par_iter_mut()
        .zip(denoised.par_iter())
        .for_each(|(n, d)| *n += amount * (d - *n));
}

/// Keep fine luminance texture around coherent edges (hair, eyes and skin).
/// Read the gradient from the clean base so random chroma noise cannot trip it.
/// The endpoints stay exact and highlights never exceed the original peak.
pub(crate) fn blend_detail(rgb: &mut [f32], clean: &[f32], width: usize, amount: f32) {
    if amount >= 1. {
        rgb.copy_from_slice(clean);
        return;
    }
    if amount <= 0. || width == 0 {
        return;
    }
    let stride = width * 3;
    rgb.par_chunks_mut(stride).enumerate().for_each(|(y, row)| {
        for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let i = y * stride + x * 3;
            let d = &clean[i..i + 3];
            let green = d[1];
            let gx = if x > 0 {
                (green - clean[i - 2]).abs()
            } else {
                0.
            };
            let gy = if y > 0 {
                (green - clean[i - stride + 1]).abs()
            } else {
                0.
            };
            let edge = ((gx.max(gy) - 0.008) * 10.).clamp(0., 1.);
            let peak = d[0].max(d[1]).max(d[2]);
            let highlight = ((peak - 0.8) * 5.).clamp(0., 1.);
            let detail = ((p[0] - d[0]) + 2. * (p[1] - d[1]) + (p[2] - d[2])) * 0.25;
            let restore = amount
                * (1. - amount)
                * 0.55
                * edge
                * (1. - highlight)
                * detail.clamp(-0.045, 0.045);
            for c in 0..3 {
                let w = amount * (1. - highlight * 0.45 * (1. - amount));
                p[c] = (p[c] + w * (d[c] - p[c]) + restore).clamp(d[c].min(p[c]), d[c].max(p[c]));
            }
        }
    });
}

/// How many model tiles a `w` x `h` image takes (for progress and time estimates).
pub fn tiles(w: usize, h: usize) -> usize {
    starts(w).len() * starts(h).len()
}

/// Denoise interleaved linear RGB (`w * h * 3`, 0..1) on the [`Backend::best`] runtime.
/// `progress(done, total)` is called before the first tile and after each row of tiles.
pub fn denoise(
    rgb: &[f32],
    w: usize,
    h: usize,
    progress: &dyn Fn(usize, usize),
) -> Result<Vec<f32>> {
    match denoise_saying(rgb, w, h, IfCoreMlFails::UseCpu, progress)? {
        Ok(done) => Ok(done.0),
        Err(gave_up) => Err(Error(format!("denoise: {}", gave_up.0))),
    }
}

/// [`denoise`], also saying which runtime made the result and whether the first one failed
/// part way, so the CPU redid the frame (or, with [`IfCoreMlFails::GiveUp`], nothing did).
fn denoise_saying(
    rgb: &[f32],
    w: usize,
    h: usize,
    or: IfCoreMlFails,
    progress: &dyn Fn(usize, usize),
) -> Result<OrGaveUp<(Vec<f32>, Backend, bool)>> {
    if or == IfCoreMlFails::GiveUp && coreml_out() {
        return Ok(Err(GaveUp("Core ML is busy".into())));
    }
    let (backend, passed_over) = Backend::pick();
    if let Some(why) = &passed_over {
        if or == IfCoreMlFails::GiveUp {
            crate::debug_log::event(
                "denoise_gave_up",
                serde_json::json!({ "backend": Backend::CoreMl.name(), "error": why }),
            );
            return Ok(Err(GaveUp(why.clone())));
        }
        crate::debug_log::event(
            "denoise_fallback",
            serde_json::json!({ "backend": Backend::CoreMl.name(), "error": why }),
        );
        eprintln!("denoise: Core ML passed over ({why}), using the CPU");
    }
    match denoise_on(backend, rgb, w, h, progress) {
        Err(e) if backend != Backend::Cpu && or == IfCoreMlFails::GiveUp => {
            crate::debug_log::event(
                "denoise_gave_up",
                serde_json::json!({ "backend": backend.name(), "error": e.0 }),
            );
            Ok(Err(GaveUp(e.0)))
        }
        Err(e) if backend != Backend::Cpu => {
            crate::debug_log::event(
                "denoise_fallback",
                serde_json::json!({ "backend": backend.name(), "error": e.0 }),
            );
            eprintln!(
                "denoise: {} failed ({}), using the CPU",
                backend.name(),
                e.0
            );
            Ok(Ok((
                denoise_on(Backend::Cpu, rgb, w, h, progress)?,
                Backend::Cpu,
                true,
            )))
        }
        done => Ok(Ok((done?, backend, passed_over.is_some()))),
    }
}

/// [`denoise`] on a chosen runtime (`argus denoise --compare` runs both).
pub fn denoise_on(
    backend: Backend,
    rgb: &[f32],
    w: usize,
    h: usize,
    progress: &dyn Fn(usize, usize),
) -> Result<Vec<f32>> {
    if rgb.len() != w * h * 3 || w == 0 || h == 0 {
        return Err(Error(format!(
            "denoise: {w}x{h} image with {} values",
            rgb.len()
        )));
    }
    if std::env::var_os("ARGUS_DENOISE_FAKE").is_some() {
        return Ok(fake(rgb, w, h));
    }
    backend.load()?;
    let gain = gain(rgb);
    let xs = starts(w);
    let ys = starts(h);
    let total = xs.len() * ys.len();
    progress(0, total);
    let mut acc = vec![0f32; w * h * 3];
    let mut weight = vec![0f32; w * h];
    for (row, &y0) in ys.iter().enumerate() {
        let inputs = xs
            .par_iter()
            .map(|&x0| tile_input(rgb, w, h, x0, y0, gain))
            .collect();
        let tiles = backend.run(inputs)?;
        for (&x0, out) in xs.iter().zip(&tiles) {
            for ty in 0..TILE {
                let Some(y) = inside(y0 + ty, h) else {
                    continue;
                };
                let wy = ramp(ty);
                for tx in 0..TILE {
                    let Some(x) = inside(x0 + tx, w) else {
                        continue;
                    };
                    let k = wy * ramp(tx);
                    let p = y * w + x;
                    weight[p] += k;
                    for c in 0..3 {
                        acc[p * 3 + c] += k * out[c * TILE * TILE + ty * TILE + tx];
                    }
                }
            }
        }
        progress((row + 1) * xs.len(), total);
    }
    unweight(&mut acc, &weight, rgb, w, gain);
    Ok(acc)
}

/// The summed tiles back to linear camera RGB: each pixel divided by its blend weight,
/// decoded from sRGB and the brightening gain undone. A row at a time on every core: on one
/// core this pass took 1.18 s of a 61 MP frame on the 4-core cloud box, 0.40 s this way
/// (median of 5, 2026-12-14).
fn unweight(acc: &mut [f32], weight: &[f32], rgb: &[f32], w: usize, gain: f32) {
    acc.par_chunks_mut(w * 3)
        .zip(weight.par_chunks(w))
        .zip(rgb.par_chunks(w * 3))
        .for_each(|((acc, weight), rgb)| {
            for (p, &k) in weight.iter().enumerate() {
                for c in 0..3 {
                    let i = p * 3 + c;
                    let v = srgb_decode((acc[i] / k).clamp(0.0, 1.0)) / gain;
                    // Where the brightened input clipped, the model never saw the real value.
                    acc[i] = if rgb[i] * gain >= 0.999 { rgb[i] } else { v };
                }
            }
        });
}

/// `ARGUS_DENOISE_FAKE=1` (tests, UI checks): a 5x5 box blur in place of the model, so a
/// whole frame "denoises" in a second instead of minutes on a cloud CPU.
fn fake(rgb: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0f32; rgb.len()];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut sum = [0f32; 3];
            let mut n = 0.0;
            for yy in y.saturating_sub(2)..(y + 3).min(h) {
                for xx in x.saturating_sub(2)..(x + 3).min(w) {
                    for c in 0..3 {
                        sum[c] += rgb[(yy * w + xx) * 3 + c];
                    }
                    n += 1.0;
                }
            }
            for c in 0..3 {
                row[x * 3 + c] = sum[c] / n;
            }
        }
    });
    out
}

/// Tiles run over the image padded by OVERLAP on every side (mirrored), so no tile edge,
/// where the model sees least context, falls on the picture. Tile origins in that padded
/// frame: TILE wide, stepping TILE - OVERLAP, the last one flush with the far edge.
fn starts(n: usize) -> Vec<usize> {
    let padded = n + 2 * OVERLAP;
    if padded <= TILE {
        return vec![0];
    }
    let step = TILE - OVERLAP;
    let mut v: Vec<usize> = (0..)
        .map(|i| i * step)
        .take_while(|&s| s + TILE < padded)
        .collect();
    v.push(padded - TILE);
    v
}

/// The image coordinate of padded coordinate `v`, if it is on the picture.
fn inside(v: usize, n: usize) -> Option<usize> {
    v.checked_sub(OVERLAP).filter(|&i| i < n)
}

/// The image coordinate to sample for padded coordinate `v`: mirrored past the edges.
fn mirror(v: usize, n: usize) -> usize {
    let i = v as isize - OVERLAP as isize;
    let period = 2 * n.max(1) as isize;
    let m = i.rem_euclid(period);
    (if m < n as isize { m } else { period - 1 - m }) as usize
}

/// Blend weight of tile pixel `t`: a linear ramp over the overlap at both ends, so
/// neighbouring tiles fade into each other. Every picture pixel lies at least OVERLAP
/// inside some tile, so its weights never sum to zero.
fn ramp(t: usize) -> f32 {
    let d = t.min(TILE - 1 - t) as f32 + 0.5;
    (d / OVERLAP as f32).clamp(1e-3, 1.0)
}

/// Brighten dark frames so the model sees the noise at a level it was trained on: the
/// 99.9th percentile of the brightest channel goes to 0.9, never darker, at most 16x.
fn gain(rgb: &[f32]) -> f32 {
    let mut hist = [0u32; 1024];
    let mut n = 0u32;
    for px in rgb.as_chunks::<3>().0.iter().step_by(7) {
        let m = px[0].max(px[1]).max(px[2]).clamp(0.0, 1.0);
        hist[(m * 1023.0) as usize] += 1;
        n += 1;
    }
    let mut seen = 0;
    let cut = n - n / 1000;
    let p = hist
        .iter()
        .position(|&c| {
            seen += c;
            seen >= cut
        })
        .unwrap_or(1023) as f32
        / 1023.0;
    (0.9 / p.max(1e-4)).clamp(1.0, 16.0)
}

/// The model's input for the tile at padded `(x0, y0)`: planar 0..1 sRGB, `3 * TILE * TILE`.
fn tile_input(rgb: &[f32], w: usize, h: usize, x0: usize, y0: usize, gain: f32) -> Vec<f32> {
    let mut input = Vec::with_capacity(3 * TILE * TILE);
    for c in 0..3 {
        for y in 0..TILE {
            let row = mirror(y0 + y, h) * w;
            for x in 0..TILE {
                let p = row + mirror(x0 + x, w);
                input.push(srgb_encode((rgb[p * 3 + c] * gain).clamp(0.0, 1.0)));
            }
        }
    }
    input
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second asker for a base being made waits for it instead of running the model again
    /// beside it, and gets the made base.
    #[test]
    fn one_maker_per_base() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.v1.bin");
        let first = Making::claim(&file).expect("free");
        let f = file.clone();
        let second = std::thread::spawn(move || Making::claim(&f).is_none());
        // The second one can't pass while the first holds the claim.
        std::thread::sleep(std::time::Duration::from_millis(100)); // sleep-ok: gives the waiter time to block
        assert!(!second.is_finished());
        std::fs::write(&file, b"base").unwrap();
        drop(first);
        assert!(second.join().unwrap(), "the waiter used the made base");
        // A maker that failed leaves no base: the next asker makes it.
        std::fs::remove_file(&file).unwrap();
        let again = Making::claim(&file);
        assert!(again.is_some());
    }

    #[test]
    fn a_base_fits_a_drag_preview_that_rounded_the_other_way() {
        // A 768x513 Drag preview shrunk from a 1536x1025 render; the base halves to 768x512.
        let rgb = vec![0.5f32; 1536 * 1024 * 3];
        let out = fit(rgb, 1536, 1024, 768, 513, "test").unwrap();
        assert_eq!(out.len(), 768 * 513 * 3);
        assert!(out.iter().all(|v| (v - 0.5).abs() < 1e-6));
        // Anything further off is still an error, not a stretched base.
        assert!(fit(vec![0.5; 1536 * 1024 * 3], 1536, 1024, 768, 520, "test").is_err());
    }

    #[test]
    fn evict_drops_the_coldest_bases_past_the_cap() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(CACHE_DIR).join("denoise");
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::SystemTime::now();
        let files: Vec<PathBuf> = (0..4)
            .map(|i| {
                let f = dir.join(format!("{i}.v1.bin"));
                std::fs::write(&f, vec![0u8; 100]).unwrap();
                let at = now - std::time::Duration::from_secs(100 - i * 10);
                std::fs::File::options()
                    .write(true)
                    .open(&f)
                    .unwrap()
                    .set_modified(at)
                    .unwrap();
                f
            })
            .collect();
        // 400 bytes, cap 250: the two oldest go, unless one is kept.
        assert_eq!(evict(tmp.path(), 250, &[files[0].clone()]).unwrap(), 2);
        let left: Vec<bool> = files.iter().map(|f| f.is_file()).collect();
        assert_eq!(left, [true, false, false, true]);
        assert_eq!(evict(tmp.path(), 1000, &[]).unwrap(), 0);
    }

    #[test]
    fn a_61_mp_frame_takes_1080_tiles() {
        // The model's whole cost; a bigger overlap or smaller tile shows up here first.
        assert_eq!(tiles(9504, 6336), 1080);
    }

    #[test]
    fn tiles_cover_every_pixel_and_end_flush() {
        for n in [1, 100, 192, 193, 256, 480, 481, 1000, 9504] {
            let s = starts(n);
            assert_eq!(*s.first().unwrap(), 0);
            if n + 2 * OVERLAP > TILE {
                assert_eq!(*s.last().unwrap(), n + 2 * OVERLAP - TILE);
            }
            for pair in s.windows(2) {
                assert!(pair[1] - pair[0] <= TILE - OVERLAP, "{n}: {s:?}");
            }
            // Every picture pixel is weighted mostly by tiles that see well around it.
            for i in 0..n {
                let v = i + OVERLAP;
                let best = s
                    .iter()
                    .filter(|&&a| v >= a && v < a + TILE)
                    .map(|&a| ramp(v - a))
                    .sum::<f32>();
                assert!(best >= 0.9, "{n}: pixel {i} only near a tile edge");
            }
        }
        assert_eq!(
            (
                mirror(0, 100),
                mirror(OVERLAP, 100),
                mirror(OVERLAP + 100, 100)
            ),
            (OVERLAP - 1, 0, 99)
        );
    }

    /// The row-parallel pass gives exactly what one pixel at a time gives, clipped pixels
    /// included.
    #[test]
    fn unweight_matches_one_pixel_at_a_time() {
        let (w, h, gain) = (641usize, 37usize, 3.5f32);
        let mut seed = 0x9E3779B97F4A7C15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let rgb: Vec<f32> = (0..w * h * 3).map(|_| next() * 0.4).collect();
        let weight: Vec<f32> = (0..w * h).map(|_| 0.001 + next() * 4.0).collect();
        let sums: Vec<f32> = weight
            .iter()
            .flat_map(|&k| [k, k, k])
            .map(|k| k * next())
            .collect();
        let want: Vec<f32> = (0..w * h * 3)
            .map(|i| {
                let v = srgb_decode((sums[i] / weight[i / 3]).clamp(0.0, 1.0)) / gain;
                if rgb[i] * gain >= 0.999 {
                    rgb[i]
                } else {
                    v
                }
            })
            .collect();
        assert!(rgb.iter().any(|v| v * gain >= 0.999), "no clipped pixel");
        let mut got = sums.clone();
        unweight(&mut got, &weight, &rgb, w, gain);
        assert_eq!(got, want);
    }

    #[test]
    fn gain_brightens_dark_frames_only() {
        assert_eq!(gain(&[0.95; 300]), 1.0);
        assert!((gain(&[0.09; 300]) - 10.0).abs() < 0.2);
        assert_eq!(gain(&[0.0; 300]), 16.0);
    }

    #[test]
    fn background_work_leaves_room_for_the_next_picks() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cache = root.join(CACHE_DIR).join("denoise");
        std::fs::create_dir_all(&cache).unwrap();
        let mb = 1024 * 1024;
        let f = std::fs::File::create(cache.join("fresh.bin")).unwrap();
        f.set_len(CACHE_CAP - 900 * mb).unwrap();
        assert!(!make_room(root, Size::Half, PRIORITY_PRECOMPUTE).unwrap());
        assert!(make_room(root, Size::Half, PRIORITY_PRECOMPUTE_PICK).unwrap());
        f.set_len(CACHE_CAP - 550 * mb).unwrap();
        assert!(!make_room(root, Size::Half, PRIORITY_PRECOMPUTE_PICK).unwrap());
        assert!(make_room(root, Size::Half, PRIORITY_NEXT_PICK).unwrap());
        f.set_len(CACHE_CAP - 450 * mb).unwrap();
        assert!(!make_room(root, Size::Half, PRIORITY_NEXT_PICK).unwrap());
    }

    /// 2026-12-12: 5 GB of older Shoots' bases left last night's Prepare room for 4 of its
    /// 92 keepers. A precompute now drops bases unread for a day, never fresher ones.
    #[test]
    fn a_precompute_drops_stale_bases_for_room_but_never_fresh_ones() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join(CACHE_DIR).join("denoise");
        std::fs::create_dir_all(&cache).unwrap();
        let mb = 1024 * 1024;
        let make = |name: &str, bytes: u64, age_h: u64| {
            let f = std::fs::File::create(cache.join(name)).unwrap();
            f.set_len(bytes).unwrap();
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs(age_h * 3600);
            f.set_modified(t).unwrap();
        };
        // Full but for 50 MB: two stale bases (old Shoots) and a fresh one (tonight's).
        let fresh = CACHE_CAP - 2 * 2000 * mb - 50 * mb;
        make("old1.v1.bin", 2000 * mb, 24 * 9);
        make("old2.v1.bin", 2000 * mb, 30);
        make("new.v1.half.bin", fresh, 2);
        assert!(make_room_to_precompute(dir.path(), Size::Half).unwrap());
        assert!(!cache.join("old1.v1.bin").exists(), "the oldest went first");
        assert!(cache.join("old2.v1.bin").exists(), "only as much as needed");
        assert!(cache.join("new.v1.half.bin").exists());
        // Nothing stale left that frees enough: tonight's bases stay and the precompute stops.
        std::fs::remove_file(cache.join("old2.v1.bin")).unwrap();
        make("new2.v1.bin", CACHE_CAP - fresh - 50 * mb, 1);
        assert!(!make_room_to_precompute(dir.path(), Size::Half).unwrap());
        assert!(cache.join("new.v1.half.bin").exists() && cache.join("new2.v1.bin").exists());
    }

    #[test]
    fn base_round_trips_and_matches_the_half_size_grid() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cache/denoise/x.v1.bin");
        let (w, h) = (9, 7);
        let rgb: Vec<f32> = (0..w * h * 3).map(|i| (i % 50) as f32 / 49.0).collect();
        save(&file, &rgb, w, h).unwrap();
        let back = base_for(&file, w, h).unwrap();
        assert!(back.iter().zip(&rgb).all(|(a, b)| (a - b).abs() < 1e-4));
        // Half-size path: the grid of demosaic_half (w/2, h/2), no resize needed.
        let halved = base_for(&file, 4, 3).unwrap();
        assert_eq!(halved.len(), 4 * 3 * 3);
        assert!(
            base_for(&file, 5, 3).is_err(),
            "a grid the base can't land on"
        );
        // A half-size base serves that grid as it is, and a bigger image scaled up.
        let half = dir.path().join("cache/denoise/x.v1.half.bin");
        save(&half, &halved, 4, 3).unwrap();
        let same = base_for(&half, 4, 3).unwrap();
        assert!(same.iter().zip(&halved).all(|(a, b)| (a - b).abs() < 1e-4));
        let up = base_for(&half, w, h).unwrap();
        assert_eq!(up.len(), w * h * 3);
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        assert!(
            (mean(&up) - mean(&halved)).abs() < 0.02,
            "scaled up, same picture"
        );
        assert_eq!((weight(0.0), weight(50.0), weight(100.0)), (0.0, 0.75, 1.0));
        let mut n = vec![0.0, 1.0];
        blend(&mut n, &[1.0, 0.0], 0.25);
        assert_eq!(n, vec![0.25, 0.75]);
    }

    /// The model removes most of the noise from a noisy gradient and keeps the gradient.
    #[test]
    fn texture_survives_without_restoring_color_noise() {
        let den = vec![
            0.1, 0.1, 0.1, 0.48, 0.48, 0.48, 0.51, 0.51, 0.51, 0.95, 0.95, 0.95,
        ];
        let mut n = den.iter().map(|v| v + 0.04).collect::<Vec<_>>();
        let original = n.clone();
        blend_detail(&mut n, &den, 4, 0.75);
        assert!(n[3] > 0.49 && n[3] < original[3]);
        assert!((n[6] - 0.52).abs() < 0.02);
        blend_detail(&mut n, &den, 4, 1.);
        assert_eq!(n, den);
    }

    /// Two tiles side by side, so the seam blend runs on real model output: one row costs what
    /// one tile does (tiles in a row run in parallel), where 300x260 took 2x2 tiles and ~11 s.
    #[test]
    fn model_removes_noise_and_keeps_the_picture() {
        let (w, h) = (360, 192);
        assert_eq!(tiles(w, h), 2);
        let mut seed = 7u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        let clean: Vec<f32> = (0..w * h * 3)
            .map(|i| 0.05 + 0.4 * ((i / 3) % w) as f32 / w as f32)
            .collect();
        let noisy: Vec<f32> = clean
            .iter()
            .map(|v| (v + noise() * 0.06).max(0.0))
            .collect();
        let t = std::time::Instant::now();
        let out = denoise(&noisy, w, h, &|_, _| {}).unwrap();
        eprintln!("{} tiles in {:?}", tiles(w, h), t.elapsed());
        let err = |a: &[f32]| {
            (a.iter()
                .zip(&clean)
                .map(|(x, y)| (x - y).powi(2))
                .sum::<f32>()
                / a.len() as f32)
                .sqrt()
        };
        let (before, after) = (err(&noisy), err(&out));
        eprintln!("rms error {before:.4} -> {after:.4}");
        assert!(after < before * 0.4, "{before} -> {after}");
    }
}
