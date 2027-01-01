//! Finding things by words with OWLv2 B/16 (Google, Apache-2.0): "the glasses", "a plant".
//! It gives boxes, and SAM ([`super::sam`]) turns each box into a Mask, so `words` Masks
//! reach anything the person can name, not only the kinds Argus already finds.
//!
//! The image half runs once per Photo (about 2.9 s on the Mac) and is kept for the last
//! few Photos; each query is one text run (about 12 ms). Files: argus-releases
//! `models-deep-2026-12-31` ([`files`]), the text half's CLIP BPE in `owlv2-vocab.json` and
//! `owlv2-merges.txt`.

use crate::analyzers::runtime::{self, ndarray, Input, Model, Tensor};
use crate::masks::refine;
use crate::masks::select::Area;
use crate::{Error, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tract_onnx::prelude::{tvec, IntoTensor};

pub const IMAGE_FILE: &str = "owlv2-base-patch16-ensemble-image-f16.onnx";
pub const TEXT_FILE: &str = "owlv2-base-patch16-ensemble-text-f16.onnx";
pub const VOCAB_FILE: &str = "owlv2-vocab.json";
pub const MERGES_FILE: &str = "owlv2-merges.txt";
const SIZE: usize = 960;
const PATCHES: usize = 3600;
const DIMS: usize = 512;
/// The text tower's fixed length.
const TOKENS: usize = 16;
const START: i64 = 49406;
const END: i64 = 49407;
const MEAN: [f32; 3] = [0.481_454_66, 0.457_827_5, 0.408_210_73];
const STD: [f32; 3] = [0.268_629_5, 0.261_302_6, 0.275_777_1];
/// Photos whose patch embeddings are kept (each about 7 MB).
const KEEP: usize = 4;
/// A box counts when it scores at least this (on 2026-12-31's sample photo, "glasses" scored
/// 0.57, "a beard" 0.32, "a plant" 0.10, and "a dog", absent, 0.007), and at least this
/// share of the best box's score, so one strong find doesn't drag in weak ones.
const FLOOR: f32 = 0.08;
const SHARE: f32 = 0.5;
/// Everyday things a find could be instead, by their plainest names: no two for one thing, and
/// no kinds of another ("sunglasses"), which would count against what they are.
const THINGS: [&str; 44] = [
    "a bottle",
    "a can",
    "a glass",
    "a cup",
    "a bowl",
    "a plate",
    "a vase",
    "a candle",
    "a lamp",
    "a phone",
    "a camera",
    "a bag",
    "a hat",
    "glasses",
    "a mask",
    "a tie",
    "a shirt",
    "a jacket",
    "a dress",
    "trousers",
    "a shoe",
    "a chair",
    "a sofa",
    "a table",
    "a pillow",
    "a curtain",
    "a window",
    "a door",
    "a mirror",
    "a picture",
    "a sign",
    "a book",
    "a box",
    "a plant",
    "a flower",
    "a tree",
    "food",
    "a dog",
    "a cat",
    "a person",
    "a hand",
    "a car",
    "a bicycle",
    "a screen",
];
/// A find stays when it is at least this share as good a fit as the best one ([`meant`]).
const FITS: f32 = 2.0 / 3.0;

/// The files and their hashes, as the release lists them (not in engine/models, which is
/// Git LFS).
pub fn files() -> Vec<crate::meaning::ModelFile> {
    let f = |file: &str, bytes, sha256: &str| crate::meaning::ModelFile {
        file: file.into(),
        bytes,
        sha256: sha256.into(),
    };
    vec![
        f(
            IMAGE_FILE,
            182_590_257,
            "4d8808e68d0a6cf3098489326e86192784d97a7173cdcf8cad9b5ded9e90d847",
        ),
        f(
            TEXT_FILE,
            127_004_807,
            "bf01fe08a076f386c7b18bae5d1dcecf5a6378b2474945087021fa3dd1ec3735",
        ),
        f(
            VOCAB_FILE,
            1_059_962,
            "e089ad92ba36837a0d31433e555c8f45fe601ab5c221d4f607ded32d9f7a4349",
        ),
        f(
            MERGES_FILE,
            524_619,
            "9fd691f7c8039210e0fced15865466c65820d09b63988b0174bfe25de299051a",
        ),
    ]
}

/// Whether OWLv2 is in the models folder.
pub fn available() -> bool {
    let d = crate::meaning::dir();
    files().iter().all(|f| d.join(&f.file).is_file())
}

fn load(
    cell: &'static OnceLock<std::result::Result<Model, String>>,
    file: &str,
    inputs: &[Input],
) -> Result<&'static Model> {
    cell.get_or_init(|| {
        runtime::load_file_inputs(&crate::meaning::dir().join(file), inputs).map_err(|e| e.0)
    })
    .as_ref()
    .map_err(|e| Error(e.clone()))
}

/// What the image half found: a box and an embedding per patch.
pub struct Patches {
    /// cx, cy, w, h in 0..1 of the padded square.
    boxes: Vec<[f32; 4]>,
    embeds: Vec<f32>,
    shift: Vec<f32>,
    scale: Vec<f32>,
    /// The Photo's width and height over the padded square's side.
    fit: (f32, f32),
}

impl Patches {
    /// How well the words (as [`text`] gives them) name what patch `i` sees, 0..1.
    fn score(&self, i: usize, words: &[f32]) -> f32 {
        let e = &self.embeds[i * DIMS..(i + 1) * DIMS];
        let dot: f32 = e.iter().zip(words).map(|(a, b)| a * b).sum();
        1.0 / (1.0 + (-(dot + self.shift[i]) * self.scale[i]).exp())
    }
}

/// The Photo padded bottom-right to a square with mid grey, 960 square, CLIP-normalised.
fn input(rgb: &[f32], w: usize, h: usize) -> Tensor {
    let s = w.max(h);
    let mut planes = vec![0f32; 3 * SIZE * SIZE];
    for c in 0..3 {
        let mut sq = vec![0.5f32; s * s];
        for y in 0..h {
            for x in 0..w {
                sq[y * s + x] = rgb[(y * w + x) * 3 + c];
            }
        }
        let r = refine::resize(&sq, s, s, SIZE, SIZE);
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

/// The Photo's patches, from memory when `key` (what the Photo is) was run before.
pub fn patches(key: [u8; 32], rgb: &[f32], w: usize, h: usize) -> Result<Arc<Patches>> {
    type Kept = Mutex<Vec<([u8; 32], Arc<Patches>)>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    static IMAGE: OnceLock<std::result::Result<Model, String>> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    if let Some((_, p)) = kept
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(k, _)| *k == key)
    {
        return Ok(p.clone());
    }
    let model = load(&IMAGE, IMAGE_FILE, &[Input::F32(&[1, 3, SIZE, SIZE])])?;
    let out = model
        .run(tvec!(input(rgb, w, h).into()))
        .map_err(|e| Error(format!("OWLv2 image: {e}")))?;
    let get = |i: usize| -> Result<Vec<f32>> {
        Ok(runtime::floats(
            &out.get(i)
                .ok_or_else(|| Error("OWLv2: missing output".into()))?
                .clone()
                .into_tensor(),
        )?
        .to_vec())
    };
    let boxes = get(0)?;
    let (embeds, shift, scale) = (get(2)?, get(3)?, get(4)?);
    if boxes.len() != PATCHES * 4 || embeds.len() != PATCHES * DIMS {
        return Err(Error("OWLv2 gave outputs of the wrong size".into()));
    }
    let s = w.max(h) as f32;
    let p = Arc::new(Patches {
        boxes: boxes.chunks(4).map(|b| [b[0], b[1], b[2], b[3]]).collect(),
        embeds,
        shift,
        scale,
        fit: (w as f32 / s, h as f32 / s),
    });
    let mut k = kept.lock().unwrap_or_else(|e| e.into_inner());
    k.push((key, p.clone()));
    if k.len() > KEEP {
        k.remove(0);
    }
    Ok(p)
}

/// The words as a unit vector in the patches' space.
fn text(words: &str) -> Result<Vec<f32>> {
    static TEXT: OnceLock<std::result::Result<Model, String>> = OnceLock::new();
    static SEEN: OnceLock<Mutex<HashMap<String, Vec<f32>>>> = OnceLock::new();
    let seen = SEEN.get_or_init(Default::default);
    if let Some(v) = seen.lock().unwrap_or_else(|e| e.into_inner()).get(words) {
        return Ok(v.clone());
    }
    let (ids, mask) = bpe()?.encode(words);
    let t = |v: Vec<i64>| -> Tensor {
        ndarray::Array2::from_shape_vec((1, TOKENS), v)
            .expect("shape")
            .into()
    };
    let model = load(
        &TEXT,
        TEXT_FILE,
        &[Input::I64(&[1, TOKENS]), Input::I64(&[1, TOKENS])],
    )?;
    let out = model
        .run(tvec!(t(ids).into(), t(mask).into()))
        .map_err(|e| Error(format!("OWLv2 text: {e}")))?;
    let v = runtime::floats(&out[0].clone().into_tensor())?.to_vec();
    seen.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(words.to_string(), v.clone());
    Ok(v)
}

/// Where the words are: boxes 0..1 on the Photo, best first, overlapping finds merged.
pub fn find(p: &Patches, words: &str) -> Result<Vec<(f32, Area)>> {
    let q = text(words)?;
    let mut scored: Vec<(f32, usize)> = (0..PATCHES).map(|i| (p.score(i, &q), i)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = scored.first().map(|s| s.0).unwrap_or(0.0);
    let mut out: Vec<(f32, usize, Area)> = Vec::new();
    for (s, i) in scored {
        if s < FLOOR || s < best * SHARE {
            break;
        }
        let [cx, cy, bw, bh] = p.boxes[i];
        let (fx, fy) = p.fit;
        let a = Area {
            x0: ((cx - bw / 2.0) / fx).clamp(0.0, 1.0) as f64,
            y0: ((cy - bh / 2.0) / fy).clamp(0.0, 1.0) as f64,
            x1: ((cx + bw / 2.0) / fx).clamp(0.0, 1.0) as f64,
            y1: ((cy + bh / 2.0) / fy).clamp(0.0, 1.0) as f64,
        };
        if out.iter().all(|(_, _, b)| iou(&a, b) < 0.5) {
            out.push((s, i, a));
        }
        if out.len() == 8 {
            break;
        }
    }
    if out.len() > 1 {
        let things = THINGS.iter().map(|t| text(t)).collect::<Result<Vec<_>>>()?;
        let scores: Vec<(f32, f32)> = out
            .iter()
            .map(|(s, i, _)| {
                (
                    *s,
                    things.iter().map(|t| p.score(*i, t)).fold(0.0, f32::max),
                )
            })
            .collect();
        let mut meant = meant(&scores).into_iter();
        out.retain(|_| meant.next().unwrap_or(false));
    }
    Ok(out.into_iter().map(|(s, _, a)| (s, a)).collect())
}

/// Which finds the words mean, from how well each fits the words and how well the best of
/// [`THINGS`] does. "the spray bottle" fits a can a little too, but "a can" fits it far
/// better. Each is held to the find the words fit best, not to a fixed bar: a plain word beats
/// "his navy blazer" on the blazer as well.
fn meant(scores: &[(f32, f32)]) -> Vec<bool> {
    let fit = |&(words, thing): &(f32, f32)| words / words.max(thing);
    let best = scores.iter().map(fit).fold(0.0, f32::max);
    scores.iter().map(|s| fit(s) >= best * FITS).collect()
}

/// How a `words` Mask is found: as a Mask kind Argus already has (Some), or by OWLv2 and
/// SAM (None). With both models installed only a bare kind word ("sky", "the hair",
/// "everyone") keeps its trained Mask, so "the bride" finds her and not everyone; without
/// them, the stand-in's word list ([`super::select::from_words`]) or an error.
pub fn plan(text: &str) -> Result<Option<super::Shape>> {
    if !(available() && super::sam::available()) {
        return super::select::from_words(text).map(Some);
    }
    let t = text.trim().to_lowercase();
    let t = ["the ", "a ", "an ", "all the ", "all "]
        .iter()
        .find_map(|p| t.strip_prefix(p))
        .unwrap_or(&t)
        .trim();
    const KINDS: [&str; 14] = [
        "sky",
        "skies",
        "clouds",
        "hair",
        "face",
        "faces",
        "skin",
        "background",
        "backdrop",
        "subject",
        "people",
        "everyone",
        "person",
        "persons",
    ];
    Ok(if KINDS.contains(&t) {
        Some(super::select::from_words(t)?)
    } else {
        None
    })
}

/// A `words` Mask found by OWLv2 then SAM: each box OWLv2 finds becomes a SAM box prompt,
/// and the Mask is their union. Nothing found is an empty Mask, not an error.
pub fn select(
    key: [u8; 32],
    rgb: &[f32],
    guide: &[f32],
    w: usize,
    h: usize,
    text: &str,
) -> Result<Vec<f32>> {
    let found = find(&*patches(key, rgb, w, h)?, text)?;
    let mut out = vec![0f32; w * h];
    if found.is_empty() {
        return Ok(out);
    }
    let emb = super::sam::embeddings(key, rgb, w, h)?;
    for (_, area) in found {
        let p = super::sam::select(&emb, guide, w, h, &[], Some(area))?;
        out.iter_mut().zip(p).for_each(|(o, v)| *o = o.max(v));
    }
    Ok(out)
}

fn iou(a: &Area, b: &Area) -> f64 {
    let ix = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0.0);
    let iy = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0.0);
    let inter = ix * iy;
    let area = |r: &Area| (r.x1 - r.x0) * (r.y1 - r.y0);
    inter / (area(a) + area(b) - inter).max(1e-9)
}

fn bpe() -> Result<&'static Bpe> {
    static B: OnceLock<std::result::Result<Bpe, String>> = OnceLock::new();
    B.get_or_init(|| {
        let d = crate::meaning::dir();
        let read = |f: &str| std::fs::read_to_string(d.join(f)).map_err(|e| format!("{f}: {e}"));
        Bpe::new(&read(VOCAB_FILE)?, &read(MERGES_FILE)?)
    })
    .as_ref()
    .map_err(|e| Error(e.clone()))
}

/// CLIP's byte-level BPE, as OWLv2's text tower was trained on.
pub struct Bpe {
    vocab: HashMap<String, i64>,
    ranks: HashMap<(String, String), usize>,
    bytes: [char; 256],
}

impl Bpe {
    pub fn new(vocab: &str, merges: &str) -> std::result::Result<Bpe, String> {
        let vocab: HashMap<String, i64> =
            serde_json::from_str(vocab).map_err(|e| format!("{VOCAB_FILE}: {e}"))?;
        let ranks = merges
            .lines()
            .skip(1)
            .filter_map(|l| l.split_once(' '))
            .enumerate()
            .map(|(i, (a, b))| ((a.to_string(), b.to_string()), i))
            .collect();
        // GPT-2's byte-to-unicode table: printable bytes map to themselves, the rest to
        // code points from 256 up.
        let mut bytes = ['\0'; 256];
        let mut n = 0;
        for b in 0..256u32 {
            let printable =
                (33..=126).contains(&b) || (161..=172).contains(&b) || (174..=255).contains(&b);
            bytes[b as usize] = if printable {
                char::from_u32(b).unwrap_or('?')
            } else {
                n += 1;
                char::from_u32(255 + n).unwrap_or('?')
            };
        }
        Ok(Bpe {
            vocab,
            ranks,
            bytes,
        })
    }

    /// Token ids and attention mask, start and end marks included, padded to 16 with "!".
    pub fn encode(&self, text: &str) -> (Vec<i64>, Vec<i64>) {
        let pad = self.vocab.get("!").copied().unwrap_or(0);
        let mut ids = vec![START];
        for word in split(&text.to_lowercase()) {
            let mapped: String = word.bytes().map(|b| self.bytes[b as usize]).collect();
            for piece in self.merge(&mapped) {
                if let Some(&id) = self.vocab.get(&piece) {
                    ids.push(id);
                }
            }
        }
        ids.truncate(TOKENS - 1);
        ids.push(END);
        let mut mask = vec![1; ids.len()];
        mask.resize(TOKENS, 0);
        ids.resize(TOKENS, pad);
        (ids, mask)
    }

    fn merge(&self, word: &str) -> Vec<String> {
        let chars: Vec<char> = word.chars().collect();
        let Some((last, rest)) = chars.split_last() else {
            return vec![];
        };
        let mut parts: Vec<String> = rest.iter().map(|c| c.to_string()).collect();
        parts.push(format!("{last}</w>"));
        while parts.len() > 1 {
            let best = (0..parts.len() - 1)
                .filter_map(|i| {
                    self.ranks
                        .get(&(parts[i].clone(), parts[i + 1].clone()))
                        .map(|&r| (r, i))
                })
                .min();
            let Some((_, i)) = best else { break };
            let (a, b) = (parts[i].clone(), parts[i + 1].clone());
            let mut next = Vec::with_capacity(parts.len());
            let mut j = 0;
            while j < parts.len() {
                if j + 1 < parts.len() && parts[j] == a && parts[j + 1] == b {
                    next.push(format!("{a}{b}"));
                    j += 2;
                } else {
                    next.push(parts[j].clone());
                    j += 1;
                }
            }
            parts = next;
        }
        parts
    }
}

/// CLIP's pre-split: contractions, runs of letters, single digits, runs of anything else
/// but spaces.
fn split(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '\'' {
            let rest: String = chars[i + 1..].iter().take(2).collect();
            if let Some(k) = ["re", "ve", "ll", "s", "t", "m", "d"]
                .iter()
                .find(|k| rest.starts_with(**k))
            {
                out.push(format!("'{k}"));
                i += 1 + k.len();
                continue;
            }
        }
        let start = i;
        if c.is_alphabetic() {
            while i < chars.len() && chars[i].is_alphabetic() {
                i += 1;
            }
        } else if c.is_numeric() {
            i += 1;
        } else {
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !chars[i].is_alphabetic()
                && !chars[i].is_numeric()
            {
                i += 1;
            }
        }
        out.push(chars[start..i].iter().collect());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_find_another_word_fits_far_better_is_left_out() {
        // "a spray bottle" on a test photo: two small clear bottles in the hand, then a dark
        // one and the wine on a shelf behind.
        let bottles = [(0.27, 0.32), (0.24, 0.40), (0.15, 0.45), (0.14, 0.46)];
        assert_eq!(meant(&bottles), [true, true, false, false]);
        // Words no plain one matches: every find is as good as the best.
        let blazers = [(0.10, 0.42), (0.09, 0.40), (0.08, 0.40)];
        assert_eq!(meant(&blazers), [true; 3]);
    }

    #[test]
    fn clip_splits_like_the_reference() {
        assert_eq!(split("a photo of a cat"), ["a", "photo", "of", "a", "cat"]);
        assert_eq!(
            split("the bride's 2 dogs!"),
            ["the", "bride", "'s", "2", "dogs", "!"]
        );
    }
}
