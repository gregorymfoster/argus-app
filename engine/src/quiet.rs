//! **Quiet** (GLOSSARY): what an editor does on almost every frame before anything clever,
//! taking the shout out of things that pull the eye away from the subject: a white sign, a
//! red cup, a lit window at the edge. Each thing is pulled toward its own surroundings, in
//! light and in colour, so it stays in the picture but stops competing. Nothing around it
//! gets darker, so there is no grey smudge and no outline.
//!
//! Where it works is a smooth field: full far from the faces and the subject, strongest near
//! the frame's edges, gone where the eye should land. What it changes is per pixel: only how
//! much brighter or more colourful a pixel is than its neighbourhood. [`find`] names what it
//! would quiet, for the AI's plan.
//!
//! Runs on the Mask path ([`crate::local`]) after the Light sliders and before the
//! neighbourhood effects, on sRGB-encoded floats.

use crate::effects::gauss;
use crate::masks::refine::resize;
use crate::masks::Analysis;
use crate::pipeline::LUMA;
use crate::recipe::Adjust;
use rayon::prelude::*;
use serde::Serialize;

/// The slider, 0..100, in Effects and in the AI tools.
pub const SLIDER: &str = "quiet";

/// The working grid's long edge: the field and the neighbourhoods are smooth, so they are
/// worked out small and sampled up.
const GRID: usize = 256;
/// A neighbourhood, as a share of the long edge (one standard deviation).
const AROUND: f32 = 0.06;
/// At 100: the share of a pixel's excess lightness and colour over its surroundings taken away.
const TAKE_LIGHT: f32 = 0.85;
const TAKE_COLOUR: f32 = 0.9;
/// Differences smaller than this are texture, not a distraction.
/// A score this high is a plainly loud thing (pull 1). Set on the fixture RAWs (2027-01-01):
/// the street market and the gym score 0.35 to 0.6, the boat portraits and landscapes below.
const LOUD: f32 = 1.0;
const SLACK: f32 = 0.02;

pub fn active(a: &Adjust) -> bool {
    a.more(SLIDER) > 0.0
}

/// One thing that competes with the subject, for the plan's `quiet` list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Distraction {
    /// Its centre, 0..1 of the upright frame.
    pub x: f32,
    pub y: f32,
    /// Where it is, in words an AI can copy into a plan: "bright top-left corner".
    pub place: String,
    /// What makes it shout: "bright", "colourful" or "bright and colourful".
    pub why: &'static str,
    /// How hard it pulls, 0..1.
    pub pull: f32,
}

/// Smooth planes on the working grid.
struct Planes {
    gw: usize,
    gh: usize,
    /// How much quieting each cell gets, 0..1.
    field: Vec<f32>,
    /// The neighbourhood's luma and colourfulness.
    luma: Vec<f32>,
    chroma: Vec<f32>,
    /// Luma and colourfulness of each cell itself, for [`find`].
    own_luma: Vec<f32>,
    own_chroma: Vec<f32>,
}

fn chroma(p: &[f32]) -> f32 {
    p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])
}

fn luma(p: &[f32]) -> f32 {
    LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2]
}

fn planes(img: &[f32], w: usize, h: usize, analysis: Option<&Analysis>) -> Planes {
    let s = GRID as f32 / w.max(h) as f32;
    let (gw, gh) = (
        ((w as f32 * s).round() as usize).max(2),
        ((h as f32 * s).round() as usize).max(2),
    );
    let l: Vec<f32> = img.par_chunks(3).map(luma).collect();
    let c: Vec<f32> = img.par_chunks(3).map(chroma).collect();
    let (own_luma, own_chroma) = (resize(&l, w, h, gw, gh), resize(&c, w, h, gw, gh));
    let sigma = AROUND * gw.max(gh) as f32;
    let luma = gauss(&own_luma, gw, gh, sigma);
    let chroma = gauss(&own_chroma, gw, gh, sigma);
    let field = field(gw, gh, analysis);
    Planes {
        gw,
        gh,
        field,
        luma,
        chroma,
        own_luma,
        own_chroma,
    }
}

/// Where the eye should land, 0..1 per cell: near faces (and the body under each), the
/// people the segmenter found, or the middle of the frame when there are neither.
fn attention(gw: usize, gh: usize, analysis: Option<&Analysis>) -> Vec<f32> {
    let faces: Vec<_> = analysis
        .map(|a| a.faces.iter().filter(|f| f.w > 0.0).collect())
        .unwrap_or_default();
    let people = analysis.map(|a| {
        let n = crate::masks::models::SEG_SIZE;
        let p: Vec<f32> = a.class("background").iter().map(|v| 1.0 - v).collect();
        let p = resize(&p, n, n, gw, gh);
        gauss(&p, gw, gh, 0.04 * gw.max(gh) as f32)
    });
    let aspect = gw as f32 / gh as f32;
    (0..gw * gh)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % gw) as f32 / gw as f32, (i / gw) as f32 / gh as f32);
            let mut a = 0.0f32;
            for f in &faces {
                let (cx, cy, r) = (f.x + f.w / 2.0, f.y + f.h / 2.0, f.w.max(0.02));
                // The face, and the body a face width or two below it.
                for (oy, spread) in [(0.0, 2.2), (1.8, 2.6)] {
                    let dx = (x - cx) * aspect / (r * aspect);
                    let dy = (y - (cy + oy * r * aspect)) / (r * aspect);
                    let d2 = (dx * dx + dy * dy) / (spread * spread);
                    a = a.max((-0.5 * d2).exp());
                }
            }
            if let Some(p) = &people {
                a = a.max(0.9 * p[i].clamp(0.0, 1.0));
            }
            if faces.is_empty() && people.as_ref().is_none_or(|p| p.iter().all(|v| *v < 0.05)) {
                // No people: the middle, where a subject usually sits.
                let (dx, dy) = ((x - 0.5) / 0.22, (y - 0.5) / 0.22);
                a = a.max((-0.5 * (dx * dx + dy * dy)).exp());
            }
            a
        })
        .collect()
}

fn field(gw: usize, gh: usize, analysis: Option<&Analysis>) -> Vec<f32> {
    let a = attention(gw, gh, analysis);
    let field: Vec<f32> = (0..gw * gh)
        .map(|i| {
            let (x, y) = (
                (i % gw) as f32 / (gw - 1) as f32,
                (i / gw) as f32 / (gh - 1) as f32,
            );
            // Edges pull the eye out of the frame: quiet them most.
            let edge = x.min(1.0 - x).min(y).min(1.0 - y);
            let near_edge = 1.0 - (edge / 0.22).min(1.0);
            (1.0 - a[i]).powf(1.2) * (0.55 + 0.45 * near_edge)
        })
        .collect();
    gauss(&field, gw, gh, 0.03 * gw.max(gh) as f32)
}

/// Quiet what competes with the subject, by the `quiet` slider.
pub fn apply(img: &mut [f32], w: usize, h: usize, analysis: Option<&Analysis>, a: &Adjust) {
    let k = (a.more(SLIDER) / 100.0).clamp(0.0, 1.0) as f32;
    if k <= 0.0 || w < 4 || h < 4 {
        return;
    }
    let p = planes(img, w, h, analysis);
    let up = |v: &[f32]| resize(v, p.gw, p.gh, w, h);
    let (field, around_l, around_c) = (up(&p.field), up(&p.luma), up(&p.chroma));
    img.par_chunks_mut(3).enumerate().for_each(|(i, px)| {
        let f = k * field[i];
        if f <= 1e-3 {
            return;
        }
        let l = luma(px);
        let over_l = (l - around_l[i] - SLACK).max(0.0);
        let c = chroma(px);
        let over_c = (c - around_c[i] - SLACK).max(0.0);
        if over_l <= 0.0 && over_c <= 0.0 {
            return;
        }
        // Light: scale the pixel so its luma comes down toward the neighbourhood's.
        let new_l = l - f * TAKE_LIGHT * over_l;
        let gain = if l > 1e-4 { new_l / l } else { 1.0 };
        // Colour: pull toward grey by the share of its colour that is excess.
        let keep = if c > 1e-4 {
            1.0 - f * TAKE_COLOUR * over_c / c
        } else {
            1.0
        };
        for v in px.iter_mut() {
            let g = *v * gain;
            *v = (new_l + (g - new_l) * keep).clamp(0.0, 1.0);
        }
    });
}

/// What [`apply`] would quiet most, strongest first (up to `most`), so the AI can name it in
/// its plan and check it went quiet.
pub fn find(
    img: &[f32],
    w: usize,
    h: usize,
    analysis: Option<&Analysis>,
    most: usize,
) -> Vec<Distraction> {
    if w < 4 || h < 4 {
        return vec![];
    }
    let p = planes(img, w, h, analysis);
    let (gw, gh) = (p.gw, p.gh);
    let score: Vec<(f32, f32, f32)> = (0..gw * gh)
        .map(|i| {
            let bl = (p.own_luma[i] - p.luma[i] - SLACK).max(0.0);
            let bc = (p.own_chroma[i] - p.chroma[i] - SLACK).max(0.0);
            (p.field[i] * (bl + 0.7 * bc), bl, bc)
        })
        .collect();
    // Peaks: the best cell in its neighbourhood, a twentieth of the frame across.
    let r = (gw.max(gh) / 20).max(2) as isize;
    let mut peaks: Vec<(usize, f32)> = (0..gw * gh)
        .filter(|&i| {
            let s = score[i].0;
            if s < 0.02 {
                return false;
            }
            let (x, y) = ((i % gw) as isize, (i / gw) as isize);
            (-r..=r).all(|dy| {
                (-r..=r).all(|dx| {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= gw as isize || ny >= gh as isize {
                        return true;
                    }
                    let j = ny as usize * gw + nx as usize;
                    score[j].0 < s || (score[j].0 == s && j >= i)
                })
            })
        })
        .map(|i| (i, score[i].0))
        .collect();
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    peaks
        .into_iter()
        .take(most)
        .map(|(i, s)| {
            let (x, y) = ((i % gw) as f32 / gw as f32, (i / gw) as f32 / gh as f32);
            let (_, bl, bc) = score[i];
            let why = match (bl > 0.03, bc > 0.04) {
                (true, true) => "bright and colourful",
                (false, true) => "colourful",
                _ => "bright",
            };
            Distraction {
                x,
                y,
                place: place(x, y),
                why,
                pull: (s / LOUD).clamp(0.0, 1.0),
            }
        })
        .collect()
}

/// A place in the frame in plain words: "top-left corner", "right edge", "bottom middle".
pub fn place(x: f32, y: f32) -> String {
    let col = if x < 0.33 {
        "left"
    } else if x > 0.67 {
        "right"
    } else {
        ""
    };
    let row = if y < 0.33 {
        "top"
    } else if y > 0.67 {
        "bottom"
    } else {
        ""
    };
    match (row, col) {
        ("", "") => "middle".into(),
        ("", c) => format!("{c} edge"),
        (r, "") => format!("{r} middle"),
        (r, c) => format!("{r}-{c} corner"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adjust(v: f64) -> Adjust {
        serde_json::from_value(serde_json::json!({ SLIDER: v })).unwrap()
    }

    /// A grey frame, a little noisy, with a bright white square near the top-right corner and
    /// a red one at the left edge.
    fn scene(w: usize, h: usize) -> Vec<f32> {
        let mut img = vec![0.0f32; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let j = (y * w + x) * 3;
                let n = ((x * 7 + y * 13) % 5) as f32 * 0.004;
                let mut p = [0.4 + n; 3];
                if (150..170).contains(&x) && (15..35).contains(&y) {
                    p = [0.97, 0.97, 0.97];
                }
                if (4..24).contains(&x) && (60..80).contains(&y) {
                    p = [0.75, 0.15, 0.12];
                }
                img[j..j + 3].copy_from_slice(&p);
            }
        }
        img
    }

    #[test]
    fn it_calms_the_bright_and_colourful_things_and_leaves_the_rest() {
        let (w, h) = (180, 120);
        let before = scene(w, h);
        let mut img = before.clone();
        apply(&mut img, w, h, None, &adjust(100.0));
        let at = |v: &[f32], x: usize, y: usize| {
            let j = (y * w + x) * 3;
            [v[j], v[j + 1], v[j + 2]]
        };
        let white = (at(&before, 160, 25), at(&img, 160, 25));
        assert!(
            luma(&white.1) < luma(&white.0) - 0.1,
            "the white square darkens: {white:?}"
        );
        let red = (at(&before, 14, 70), at(&img, 14, 70));
        assert!(
            chroma(&red.1) < chroma(&red.0) * 0.75,
            "the red goes quieter: {red:?}"
        );
        // The grey around them doesn't change: no smudge.
        for (x, y) in [(140, 25), (160, 45), (30, 70), (90, 60)] {
            let (b, a) = (at(&before, x, y), at(&img, x, y));
            assert!(
                (luma(&a) - luma(&b)).abs() < 0.01,
                "({x},{y}) {b:?} -> {a:?}"
            );
        }
        // At 0 nothing happens.
        let mut same = before.clone();
        apply(&mut same, w, h, None, &adjust(0.0));
        assert_eq!(same, before);
    }

    #[test]
    fn the_middle_is_left_alone_when_there_are_no_people() {
        let (w, h) = (180, 120);
        let mut before = vec![0.4f32; w * h * 3];
        for y in 50..70 {
            for x in 80..100 {
                let j = (y * w + x) * 3;
                before[j..j + 3].copy_from_slice(&[0.95, 0.95, 0.95]);
            }
        }
        let mut img = before.clone();
        apply(&mut img, w, h, None, &adjust(100.0));
        let j = (60 * w + 90) * 3;
        assert!(
            before[j] - img[j] < 0.08,
            "the subject in the middle keeps its light: {}",
            img[j]
        );
    }

    #[test]
    fn find_names_the_distractions_strongest_first() {
        let (w, h) = (180, 120);
        let found = find(&scene(w, h), w, h, None, 5);
        assert!(found.len() >= 2, "{found:?}");
        let names: Vec<&str> = found.iter().map(|d| d.place.as_str()).collect();
        assert!(names.contains(&"top-right corner"), "{names:?}");
        assert!(names.contains(&"left edge"), "{names:?}");
        assert!(
            found.iter().any(|d| d.why.contains("colourful")),
            "{found:?}"
        );
        assert!(found[0].pull > 0.0);
    }
}
