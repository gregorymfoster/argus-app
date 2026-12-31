//! Click and box selection (Photoshop's Object Selection, Lightroom's Select Object), and
//! selecting by words.
//!
//! SAM 2.1 (Apache-2.0) will answer clicks and boxes once its model is in the models folder.
//! Until then, and on any Mac without it, a stand-in answers: an edge-aware region grow.
//! It measures how far each pixel is from the clicked points along the image, where crossing
//! a colour edge costs a lot, against how far it is from what is outside (minus clicks, the
//! outside of the box, or the frame's border), and keeps what is nearer the clicks. It finds
//! a coloured object on a plain backdrop well and a person in a crowd poorly, which is the
//! gap the model closes. The shape the Recipe stores is the same either way, so a Mask made
//! today re-resolves with the model later.

use super::{refine, Shape};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// One click: on what to select, or (`keep: false`, Alt-click) on what to leave out.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    pub x: f64,
    pub y: f64,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub keep: bool,
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// A box drawn around what to select, 0..1 of the frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// Long edge the stand-in grows its region at; the guided filter brings it to full size.
const GROW_EDGE: usize = 256;
/// How much crossing a colour edge costs against moving one pixel on flat colour.
const EDGE_COST: f32 = 60.0;

#[derive(PartialEq)]
struct Step(f32, usize);
impl Eq for Step {}
impl PartialOrd for Step {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Step {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0)
    }
}

/// Distance along the image from `seeds`: each step costs 1 plus how much colour changes.
fn geodesic(rgb: &[f32], w: usize, h: usize, seeds: &[usize]) -> Vec<f32> {
    let mut d = vec![f32::INFINITY; w * h];
    let mut q = BinaryHeap::new();
    for &s in seeds {
        d[s] = 0.0;
        q.push(Step(0.0, s));
    }
    while let Some(Step(c, i)) = q.pop() {
        if c > d[i] {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let near = [
            (x > 0).then(|| i - 1),
            (x + 1 < w).then(|| i + 1),
            (y > 0).then(|| i - w),
            (y + 1 < h).then(|| i + w),
        ];
        for j in near.into_iter().flatten() {
            let diff: f32 = (0..3)
                .map(|k| (rgb[i * 3 + k] - rgb[j * 3 + k]).abs())
                .sum();
            let n = c + 1.0 + EDGE_COST * diff;
            if n < d[j] {
                d[j] = n;
                q.push(Step(n, j));
            }
        }
    }
    d
}

fn shrink(rgb: &[f32], w: usize, h: usize) -> (Vec<f32>, usize, usize) {
    let s = (GROW_EDGE as f32 / w.max(h) as f32).min(1.0);
    let (gw, gh) = (
        ((w as f32 * s).round() as usize).max(2),
        ((h as f32 * s).round() as usize).max(2),
    );
    let mut out = vec![0f32; gw * gh * 3];
    for k in 0..3 {
        let plane: Vec<f32> = rgb.chunks(3).map(|p| p[k]).collect();
        let small = refine::resize(&plane, w, h, gw, gh);
        for (i, v) in small.into_iter().enumerate() {
            out[i * 3 + k] = v;
        }
    }
    (out, gw, gh)
}

/// The stand-in's answer for clicks and a box, 0..1 at `w` x `h`.
pub fn grow(
    rgb: &[f32],
    guide: &[f32],
    w: usize,
    h: usize,
    picks: &[Pick],
    area: Option<Area>,
) -> Result<Vec<f32>> {
    let (small, gw, gh) = shrink(rgb, w, h);
    let at = |x: f64, y: f64| {
        let (px, py) = (
            (x.clamp(0.0, 1.0) * (gw - 1) as f64).round() as usize,
            (y.clamp(0.0, 1.0) * (gh - 1) as f64).round() as usize,
        );
        py * gw + px
    };
    let mut fg: Vec<usize> = picks
        .iter()
        .filter(|p| p.keep)
        .map(|p| at(p.x, p.y))
        .collect();
    let mut bg: Vec<usize> = picks
        .iter()
        .filter(|p| !p.keep)
        .map(|p| at(p.x, p.y))
        .collect();
    let inside = |i: usize| {
        area.is_none_or(|a| {
            let (x, y) = (
                (i % gw) as f64 / (gw - 1) as f64,
                (i / gw) as f64 / (gh - 1) as f64,
            );
            x >= a.x0.min(a.x1) && x <= a.x0.max(a.x1) && y >= a.y0.min(a.y1) && y <= a.y0.max(a.y1)
        })
    };
    if let Some(a) = area {
        bg.extend((0..gw * gh).filter(|&i| !inside(i)));
        if fg.is_empty() {
            fg.push(at((a.x0 + a.x1) / 2.0, (a.y0 + a.y1) / 2.0));
        }
    } else {
        let border = (0..gw)
            .flat_map(|x| [x, (gh - 1) * gw + x])
            .chain((0..gh).flat_map(|y| [y * gw, y * gw + gw - 1]));
        bg.extend(border.filter(|i| !fg.contains(i)));
    }
    if fg.is_empty() {
        return Err(Error("a select Mask needs a click or a box".into()));
    }
    let (df, db) = (geodesic(&small, gw, gh, &fg), geodesic(&small, gw, gh, &bg));
    let coarse: Vec<f32> = (0..gw * gh)
        .map(|i| {
            if !inside(i) {
                return 0.0;
            }
            let t = db[i] / (df[i] + db[i]).max(1e-6);
            ((t - 0.4) / 0.2).clamp(0.0, 1.0)
        })
        .collect();
    Ok(refine::refine(
        &coarse,
        gw,
        gh,
        guide,
        w,
        h,
        1.0 / GROW_EDGE as f32,
    ))
}

/// Words the stand-in knows, as the Mask kinds that already find them. Anything else waits
/// for the open-vocabulary model (OWLv2, Apache-2.0).
pub fn from_words(text: &str) -> Result<Shape> {
    let t = text.trim().to_lowercase();
    let has = |w: &[&str]| {
        w.iter()
            .any(|w| t.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w))
    };
    Ok(if has(&["sky", "skies", "clouds"]) {
        Shape::Sky
    } else if has(&["hair"]) {
        Shape::Hair
    } else if has(&["face", "faces"]) {
        Shape::Faces { face: None }
    } else if has(&["skin"]) {
        Shape::Skin
    } else if has(&["background", "backdrop", "behind"]) {
        Shape::Background
    } else if has(&[
        "person", "people", "everyone", "man", "woman", "men", "women", "kid", "kids", "child",
        "children", "couple", "bride", "groom",
    ]) {
        Shape::Person {
            person: None,
            parts: vec![super::PersonPart::Whole],
        }
    } else if has(&["subject", "main"]) {
        Shape::Subject
    } else {
        return Err(Error(format!(
            "Finding {text:?} by words needs Deep mode's sharper selection (Settings › AI and Compute; AI apps: deep_models with download true). These work now: sky, hair, faces, skin, people, subject, background. Or click it with the Select tool."
        )));
    })
}
