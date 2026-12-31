//! Click and box selection with SAM 2.1 Hiera-S (Meta, Apache-2.0), the model behind
//! `select` Masks once it is in the models folder; until then [`super::select::grow`]
//! stands in. Files and hashes: argus-releases tag `models-deep-2026-12-31` ([`files`]).
//!
//! The encoder runs once per Photo (about 0.8 s on the Mac) and its embeddings are kept in
//! memory for the last few Photos, so each click after the first costs one decoder run
//! (about 22 ms). The decoder is built once per prompt shape (how many points, box or not),
//! because padding the points changes SAM's answer.

use crate::analyzers::runtime::{self, ndarray, Input, Model, Tensor};
use crate::masks::refine;
use crate::masks::select::{Area, Pick};
use crate::{Error, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tract_onnx::prelude::{tvec, IntoTensor};

pub const ENCODER_FILE: &str = "sam2.1-hiera-small-encoder-f16.onnx";
pub const DECODER_FILE: &str = "sam2.1-hiera-small-decoder-f16.onnx";
const SIZE: usize = 1024;
/// The decoder's mask side.
const OUT: usize = 256;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];
/// Photos whose embeddings are kept (each about 17 MB).
const KEEP: usize = 4;

/// Whether SAM is in the models folder.
pub fn available() -> bool {
    let d = crate::meaning::dir();
    d.join(ENCODER_FILE).is_file() && d.join(DECODER_FILE).is_file()
}

/// Where the files are published: argus-releases, a prerelease that is never `latest`.
const RELEASE: &str =
    "https://github.com/gregorymfoster/argus-releases/releases/download/models-deep-2026-12-31";

/// The files and their hashes, as the release lists them. Kept here, not in
/// `engine/models/manifest.json`: that folder is Git LFS, which cloud sessions can't push.
/// Both are Apache-2.0 (onnx-community/sam2.1-hiera-small-ONNX, weights stored float16).
fn sam_files() -> Vec<crate::meaning::ModelFile> {
    let f = |file: &str, bytes, sha256: &str| crate::meaning::ModelFile {
        file: file.into(),
        bytes,
        sha256: sha256.into(),
    };
    vec![
        f(
            ENCODER_FILE,
            81_521_221,
            "e2f03bd2f1a4460c6fb11fd523f99c5e7f18bffdd69ff8ac709f6e09861fcb20",
        ),
        f(
            DECODER_FILE,
            10_632_952,
            "2967eded0cf95cb7efbea6cffa1d27877b7b86e618cca74fc609847bab6e96ff",
        ),
    ]
}

/// Everything Deep mode downloads: SAM, and OWLv2 for select by words ([`super::owl`]).
/// Every file Deep mode's selection needs: SAM and OWLv2. The one list that both the
/// download and the status read, so one can't fetch less than the other counts (0.1.43
/// fetched SAM only and select-by-words never turned on).
pub fn files() -> Vec<crate::meaning::ModelFile> {
    let mut f = sam_files();
    f.extend(super::owl::files());
    f
}

/// Deep mode's downloaded models and how much is on disk.
pub fn status() -> crate::meaning::Status {
    crate::meaning::status_of(&files(), available() && super::owl::available())
}

/// Fetch SAM and OWLv2 into the models folder (resumes, checks each sha256), as `meaning` does.
pub fn download(progress: &dyn Fn(u64, u64)) -> Result<()> {
    let base = std::env::var("ARGUS_MODEL_URL").unwrap_or_else(|_| RELEASE.into());
    download_into(&crate::meaning::dir(), &base, progress)
}

/// `download` into `dir` from `base`, for tests.
pub fn download_into(dir: &std::path::Path, base: &str, progress: &dyn Fn(u64, u64)) -> Result<()> {
    crate::meaning::download_to(dir, base, &files(), progress)
}

/// The encoder's three outputs for one Photo.
pub struct Embeddings([Tensor; 3]);

fn encoder() -> Result<&'static Model> {
    static M: OnceLock<std::result::Result<Model, String>> = OnceLock::new();
    M.get_or_init(|| {
        runtime::load_file(
            &crate::meaning::dir().join(ENCODER_FILE),
            &[1, 3, SIZE, SIZE],
        )
        .map_err(|e| e.0)
    })
    .as_ref()
    .map_err(|e| Error(e.clone()))
}

fn decoder(points: usize, boxes: usize) -> Result<Model> {
    static M: OnceLock<Mutex<HashMap<(usize, usize), Model>>> = OnceLock::new();
    let map = M.get_or_init(Default::default);
    if let Some(m) = map
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(points, boxes))
    {
        return Ok(m.clone());
    }
    let m = runtime::load_file_inputs(
        &crate::meaning::dir().join(DECODER_FILE),
        &[
            Input::F32(&[1, 1, points, 2]),
            Input::I64(&[1, 1, points]),
            Input::F32(&[1, boxes, 4]),
            Input::F32(&[1, 32, 256, 256]),
            Input::F32(&[1, 64, 128, 128]),
            Input::F32(&[1, 256, 64, 64]),
        ],
    )?;
    map.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert((points, boxes), m.clone());
    Ok(m)
}

/// The Photo stretched to 1024 square, ImageNet-normalised, channels first.
fn input(rgb: &[f32], w: usize, h: usize) -> Tensor {
    let mut planes = vec![0f32; 3 * SIZE * SIZE];
    for c in 0..3 {
        let chan: Vec<f32> = rgb.iter().skip(c).step_by(3).copied().collect();
        let r = refine::resize(&chan, w, h, SIZE, SIZE);
        for (o, v) in planes[c * SIZE * SIZE..(c + 1) * SIZE * SIZE]
            .iter_mut()
            .zip(r)
        {
            *o = (v - MEAN[c]) / STD[c];
        }
    }
    ndarray::Array4::from_shape_vec((1, 3, SIZE, SIZE), planes)
        .expect("shape")
        .into()
}

/// The Photo's embeddings, from memory when `key` (what the Photo is) was encoded before.
pub fn embeddings(key: [u8; 32], rgb: &[f32], w: usize, h: usize) -> Result<Arc<Embeddings>> {
    type Kept = Mutex<Vec<([u8; 32], Arc<Embeddings>)>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    if let Some((_, e)) = kept
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(k, _)| *k == key)
    {
        return Ok(e.clone());
    }
    let out = encoder()?
        .run(tvec!(input(rgb, w, h).into()))
        .map_err(|e| Error(format!("SAM encoder: {e}")))?;
    let mut it = out.into_iter().map(|t| t.into_tensor());
    let (Some(a), Some(b), Some(c)) = (it.next(), it.next(), it.next()) else {
        return Err(Error("SAM encoder gave fewer than three outputs".into()));
    };
    let e = Arc::new(Embeddings([a, b, c]));
    let mut k = kept.lock().unwrap_or_else(|e| e.into_inner());
    k.push((key, e.clone()));
    if k.len() > KEEP {
        k.remove(0);
    }
    Ok(e)
}

/// What was clicked or boxed, as a 0..1 plane at `w` x `h`, its edges refined on `guide`.
pub fn select(
    emb: &Embeddings,
    guide: &[f32],
    w: usize,
    h: usize,
    picks: &[Pick],
    area: Option<Area>,
) -> Result<Vec<f32>> {
    let s = SIZE as f32;
    let pts: Vec<f32> = picks
        .iter()
        .flat_map(|p| {
            [
                p.x.clamp(0.0, 1.0) as f32 * s,
                p.y.clamp(0.0, 1.0) as f32 * s,
            ]
        })
        .collect();
    let labels: Vec<i64> = picks.iter().map(|p| i64::from(p.keep)).collect();
    let boxes: Vec<f32> = area
        .map(|a| {
            let (x0, x1) = (a.x0.min(a.x1), a.x0.max(a.x1));
            let (y0, y1) = (a.y0.min(a.y1), a.y0.max(a.y1));
            [x0, y0, x1, y1]
                .map(|v| v.clamp(0.0, 1.0) as f32 * s)
                .to_vec()
        })
        .unwrap_or_default();
    let (n, b) = (picks.len(), boxes.len() / 4);
    if n == 0 && b == 0 {
        return Ok(vec![0.0; w * h]);
    }
    let t = |shape: &[usize], v: Vec<f32>| -> Result<Tensor> {
        Ok(ndarray::ArrayD::from_shape_vec(shape, v)
            .map_err(|e| Error(format!("SAM prompt: {e}")))?
            .into())
    };
    let labels: Tensor = ndarray::ArrayD::from_shape_vec(vec![1, 1, n], labels)
        .map_err(|e| Error(format!("SAM prompt: {e}")))?
        .into();
    let out = decoder(n, b)?
        .run(tvec!(
            t(&[1, 1, n, 2], pts)?.into(),
            labels.into(),
            t(&[1, b, 4], boxes)?.into(),
            emb.0[0].clone().into(),
            emb.0[1].clone().into(),
            emb.0[2].clone().into(),
        ))
        .map_err(|e| Error(format!("SAM decoder: {e}")))?;
    let iou = runtime::floats(&out[0])?;
    let masks = runtime::floats(&out[1])?;
    // SAM gives three answers (part, object, whole); take the one it scores best.
    let best = (0..3)
        .max_by(|&a, &b| iou[a].total_cmp(&iou[b]))
        .unwrap_or(0);
    let logits = &masks[best * OUT * OUT..(best + 1) * OUT * OUT];
    let small: Vec<f32> = refine::resize(logits, OUT, OUT, w.min(SIZE), h.min(SIZE))
        .into_iter()
        .map(|l| 1.0 / (1.0 + (-l).exp()))
        .collect();
    Ok(refine::refine(
        &small,
        w.min(SIZE),
        h.min(SIZE),
        guide,
        w,
        h,
        0.004,
    ))
}
