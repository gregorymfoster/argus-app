//! Light readings: what a render's light does, in numbers an AI editor can act on. Small
//! previews hide what matters most in a dark room: a wall brighter than every face, a fifth
//! of the frame near white, a face lit from the left. A [`Reading`] says so plainly, and a
//! Reference's [`Targets`] say where a photographer the person loves keeps the same numbers.
//!
//! Lightness is CIELAB L* (0 black, 100 white) on the rendered sRGB picture, so a reading of a
//! Photo and of a JPEG someone admires mean the same thing. It measures; it never judges
//! taste: the notes point at what to look at, and the plan says what to do about it.

use crate::edit_check::FaceBox;
use crate::edit_head::lab;
use crate::RgbImage;
use serde::{Deserialize, Serialize};

/// Long edge the reading works at: plenty for areas and percentiles, quick on any render.
const EDGE: usize = 512;
/// L* from which a pixel counts as very bright.
pub const VERY_BRIGHT: f32 = 85.0;
/// Chroma from which a pixel has a color worth counting.
const COLORFUL: f32 = 15.0;
/// Hue families (30° each) and the share of colorful pixels one needs to count.
const FAMILIES: usize = 12;
const FAMILY_SHARE: f64 = 0.1;
/// Cells across the long edge when looking for areas that outshine the faces.
const CELLS: usize = 32;
/// Smallest share of the frame, percent, that a bright area needs to pull the eye.
const RIVAL_COVERS: f64 = 1.5;
/// How much brighter than the brightest face an area must be to count as a rival.
const RIVAL_BEYOND: f32 = 4.0;

/// How one face is lit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FaceLight {
    /// `analyze_photo`'s face number.
    pub index: usize,
    /// Median L* of the face's middle, and of its brighter side.
    pub light: f64,
    pub bright_side: f64,
    /// `light` above the frame's middle lightness.
    pub above_middle: f64,
    /// Where the light comes from, as the difference in stops between the two halves of the
    /// face: + means the right half (as seen) and the bottom half are brighter.
    pub across: f64,
    pub down: f64,
    /// Plain words: "from the left, 0.6 stop across the face".
    pub from: String,
}

/// An area brighter than every face: a wall, a window, a lit table.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Rival {
    /// Its bounds on the frame, 0..1.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Share of the frame, percent, and its mean L*.
    pub covers: f64,
    pub light: f64,
    /// L* above the brightest face's bright side.
    pub beyond_face: f64,
    /// "right edge", "top left", "middle".
    pub place: String,
}

/// What a render's light does.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Reading {
    /// Median L*, and the 99th percentile: where the brightest areas sit.
    pub middle: f64,
    pub brightest: f64,
    /// Percent of the frame at L* 85 or more.
    pub very_bright: f64,
    /// L* between the 10th and 90th percentiles: how far the tones spread.
    pub spread: f64,
    /// Chroma of the colorful pixels (their median), and how many hue families share the
    /// frame (each at least a tenth of the colorful pixels).
    pub color: f64,
    pub colors: usize,
    /// Percent of the frame that has a color worth counting.
    pub colorful: f64,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub faces: Vec<FaceLight>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub rivals: Vec<Rival>,
    /// What stands out, in plain words, worst first.
    pub notes: Vec<String>,
}

/// Lab pixels of a picture at [`EDGE`].
struct Lab {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}

fn to_lab(img: &RgbImage) -> Lab {
    let step = (img.width.max(img.height) as f64 / EDGE as f64).max(1.0);
    let w = ((img.width as f64 / step) as usize).max(1);
    let h = ((img.height as f64 / step) as usize).max(1);
    let src = img.data.as_chunks::<3>().0;
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let (y0, y1) = (
            (y as f64 * step) as usize,
            (((y + 1) as f64 * step) as usize),
        );
        for x in 0..w {
            let (x0, x1) = (
                (x as f64 * step) as usize,
                (((x + 1) as f64 * step) as usize),
            );
            let (mut sum, mut n) = ([0f32; 3], 0f32);
            for yy in y0..y1.clamp(y0 + 1, img.height) {
                for xx in x0..x1.clamp(x0 + 1, img.width) {
                    let p = src[yy * img.width + xx];
                    (0..3).for_each(|c| sum[c] += p[c] as f32);
                    n += 1.0;
                }
            }
            px.push(lab(sum.map(|s| s / n)));
        }
    }
    Lab { w, h, px }
}

fn percentile(sorted: &[f32], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let i = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[i] as f64
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Stops between two L* values (their relative luminance).
pub fn stops(from: f64, to: f64) -> f64 {
    let y = |l: f64| ((l.max(1.0) + 16.0) / 116.0).powi(3);
    (y(to) / y(from)).log2()
}

/// Where on the frame a point is, in words.
fn place(x: f64, y: f64) -> String {
    let col = match x {
        x if x < 0.33 => "left",
        x if x > 0.67 => "right",
        _ => "",
    };
    let row = match y {
        y if y < 0.33 => "top",
        y if y > 0.67 => "bottom",
        _ => "",
    };
    match (row, col) {
        ("", "") => "middle".into(),
        ("", c) => format!("{c} side"),
        (r, "") => r.to_string(),
        (r, c) => format!("{r} {c}"),
    }
}

/// Read a render's light. `faces` are on the same frame (`inspect_edit`'s boxes).
pub fn read(img: &RgbImage, faces: &[FaceBox]) -> Reading {
    let lab = to_lab(img);
    if lab.px.is_empty() {
        return Reading::default();
    }
    let mut ls: Vec<f32> = lab.px.iter().map(|p| p[0]).collect();
    ls.sort_by(f32::total_cmp);
    let n = ls.len() as f64;
    let middle = percentile(&ls, 0.5);
    let very_bright = ls.iter().filter(|&&l| l >= VERY_BRIGHT).count() as f64 / n * 100.0;

    let chroma = |p: &[f32; 3]| p[1].hypot(p[2]);
    let mut colorful: Vec<f32> = lab
        .px
        .iter()
        .map(chroma)
        .filter(|&c| c >= COLORFUL)
        .collect();
    colorful.sort_by(f32::total_cmp);
    let mut hues = [0usize; FAMILIES];
    for p in lab.px.iter().filter(|p| chroma(p) >= COLORFUL) {
        let deg = p[2].atan2(p[1]).to_degrees().rem_euclid(360.0);
        hues[(deg as usize / (360 / FAMILIES)).min(FAMILIES - 1)] += 1;
    }
    let families = hues
        .iter()
        .filter(|&&c| !colorful.is_empty() && c as f64 >= colorful.len() as f64 * FAMILY_SHARE)
        .count();

    let face_lights: Vec<FaceLight> = faces
        .iter()
        .filter_map(|f| face_light(&lab, f, middle))
        .collect();
    let rivals = face_lights
        .iter()
        .map(|f| f.bright_side)
        .max_by(f64::total_cmp)
        .map(|top| rivals(&lab, faces, top))
        .unwrap_or_default();

    let mut reading = Reading {
        middle: r1(middle),
        brightest: r1(percentile(&ls, 0.99)),
        very_bright: r1(very_bright),
        spread: r1(percentile(&ls, 0.9) - percentile(&ls, 0.1)),
        color: r1(percentile(&colorful, 0.5)),
        colors: families,
        colorful: r1(colorful.len() as f64 / n * 100.0),
        faces: face_lights,
        rivals,
        notes: Vec::new(),
    };
    reading.notes = notes(&reading);
    reading
}

/// How a face is lit: the middle of its box, skipping hair at the top and the chin's edge.
fn face_light(lab: &Lab, f: &FaceBox, middle: f64) -> Option<FaceLight> {
    let (w, h) = (lab.w as f64, lab.h as f64);
    let x0 = ((f.x + f.w * 0.2) * w) as usize;
    let x1 = ((f.x + f.w * 0.8) * w).ceil() as usize;
    let y0 = ((f.y + f.h * 0.25) * h) as usize;
    let y1 = ((f.y + f.h * 0.9) * h).ceil() as usize;
    let (x1, y1) = (x1.min(lab.w), y1.min(lab.h));
    if x1 <= x0 + 1 || y1 <= y0 + 1 {
        return None;
    }
    let mid_x = (x0 + x1) / 2;
    let mid_y = (y0 + y1) / 2;
    let (mut all, mut left, mut right, mut top, mut bottom) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for y in y0..y1 {
        for x in x0..x1 {
            let l = lab.px[y * lab.w + x][0];
            all.push(l);
            if x < mid_x { &mut left } else { &mut right }.push(l);
            if y < mid_y { &mut top } else { &mut bottom }.push(l);
        }
    }
    let med = |v: &mut Vec<f32>| {
        v.sort_by(f32::total_cmp);
        percentile(v, 0.5)
    };
    all.sort_by(f32::total_cmp);
    let light = percentile(&all, 0.5);
    let (l, r, t, b) = (
        med(&mut left),
        med(&mut right),
        med(&mut top),
        med(&mut bottom),
    );
    let across = stops(l, r);
    let down = stops(t, b);
    let side = match across {
        a if a <= -0.25 => Some("left"),
        a if a >= 0.25 => Some("right"),
        _ => None,
    };
    let from = match (side, down) {
        (Some(s), _) => format!("from the {s}, {:.1} stop across the face", across.abs()),
        (None, d) if d <= -0.35 => format!("from above, {:.1} stop down the face", d.abs()),
        (None, d) if d >= 0.35 => "from below".into(),
        _ => "flat, from the front".into(),
    };
    Some(FaceLight {
        index: f.index,
        light: r1(light),
        bright_side: r1(percentile(&all, 0.8)),
        above_middle: r1(light - middle),
        across: r2(across),
        down: r2(down),
        from,
    })
}

/// Areas at least [`RIVAL_COVERS`] of the frame that outshine the brightest face.
fn rivals(lab: &Lab, faces: &[FaceBox], top: f64) -> Vec<Rival> {
    let cell = (lab.w.max(lab.h) / CELLS).max(1);
    let (cw, ch) = (lab.w.div_ceil(cell), lab.h.div_ceil(cell));
    let near_face = |cx: usize, cy: usize| {
        let (x, y) = (
            (cx as f64 + 0.5) * cell as f64 / lab.w as f64,
            (cy as f64 + 0.5) * cell as f64 / lab.h as f64,
        );
        faces
            .iter()
            .any(|f| x >= f.x && x <= f.x + f.w && y >= f.y && y <= f.y + f.h)
    };
    let mut light = vec![0f64; cw * ch];
    let mut bright = vec![false; cw * ch];
    for cy in 0..ch {
        for cx in 0..cw {
            let (mut sum, mut n) = (0f64, 0f64);
            for y in cy * cell..((cy + 1) * cell).min(lab.h) {
                for x in cx * cell..((cx + 1) * cell).min(lab.w) {
                    sum += lab.px[y * lab.w + x][0] as f64;
                    n += 1.0;
                }
            }
            let l = sum / n.max(1.0);
            light[cy * cw + cx] = l;
            bright[cy * cw + cx] = l > top + RIVAL_BEYOND as f64 && !near_face(cx, cy);
        }
    }
    let mut seen = vec![false; cw * ch];
    let mut out = Vec::new();
    for start in 0..cw * ch {
        if !bright[start] || seen[start] {
            continue;
        }
        let (mut stack, mut cells) = (vec![start], Vec::new());
        seen[start] = true;
        while let Some(i) = stack.pop() {
            cells.push(i);
            let (x, y) = (i % cw, i / cw);
            let mut next = |nx: usize, ny: usize| {
                let j = ny * cw + nx;
                if bright[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                next(x - 1, y);
            }
            if x + 1 < cw {
                next(x + 1, y);
            }
            if y > 0 {
                next(x, y - 1);
            }
            if y + 1 < ch {
                next(x, y + 1);
            }
        }
        let covers = cells.len() as f64 / (cw * ch) as f64 * 100.0;
        if covers < RIVAL_COVERS {
            continue;
        }
        let xs = cells.iter().map(|i| i % cw);
        let ys = cells.iter().map(|i| i / cw);
        let (x0, x1) = (xs.clone().min().unwrap_or(0), xs.max().unwrap_or(0) + 1);
        let (y0, y1) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0) + 1);
        let mean = cells.iter().map(|&i| light[i]).sum::<f64>() / cells.len() as f64;
        let fx = |c: usize| (c * cell) as f64 / lab.w as f64;
        let fy = |c: usize| (c * cell) as f64 / lab.h as f64;
        let (x, y, w, h) = (
            fx(x0),
            fy(y0),
            fx(x1).min(1.0) - fx(x0),
            fy(y1).min(1.0) - fy(y0),
        );
        out.push(Rival {
            x: r2(x),
            y: r2(y),
            w: r2(w),
            h: r2(h),
            covers: r1(covers),
            light: r1(mean),
            beyond_face: r1(mean - top),
            place: place(x + w / 2.0, y + h / 2.0),
        });
    }
    out.sort_by(|a, b| (b.covers * b.beyond_face).total_cmp(&(a.covers * a.beyond_face)));
    out.truncate(4);
    out
}

fn notes(r: &Reading) -> Vec<String> {
    let mut notes = Vec::new();
    for v in &r.rivals {
        notes.push(format!(
            "An area at the {} ({}% of the frame) is {} L brighter than the brightest face: it pulls the eye away from the people.",
            v.place, v.covers, v.beyond_face
        ));
    }
    if r.very_bright > 8.0 {
        notes.push(format!(
            "{}% of the frame is near white (L {VERY_BRIGHT}+); in a dark room that reads as washed out.",
            r.very_bright
        ));
    }
    if let Some(f) = r.faces.iter().max_by(|a, b| a.light.total_cmp(&b.light)) {
        if f.above_middle < 3.0 && r.faces.len() <= 3 {
            notes.push(format!(
                "The brightest face is only {} L above the frame's middle: nothing leads the eye to it.",
                f.above_middle
            ));
        }
    }
    let lit: Vec<&FaceLight> = r.faces.iter().filter(|f| f.across.abs() >= 0.25).collect();
    if let Some(f) = lit.first() {
        notes.push(format!(
            "Face {} is lit {}: keep that side brighter.",
            f.index, f.from
        ));
    }
    if r.spread > 75.0 {
        notes.push(format!(
            "Tones spread {} L from dark to bright: that is hard contrast.",
            r.spread
        ));
    }
    notes
}

/// A range a measure should fall in, and its most typical value.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Range {
    pub low: f64,
    pub typical: f64,
    pub high: f64,
}

impl Range {
    fn of(values: &[f64]) -> Option<Self> {
        let mut v: Vec<f64> = values.to_vec();
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        Some(Self {
            low: r1(v[0]),
            typical: r1(v[v.len() / 2]),
            high: r1(v[v.len() - 1]),
        })
    }
}

/// Where a Reference keeps its light and color: the range its pictures span.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Targets {
    pub middle: Range,
    pub brightest: Range,
    pub very_bright: Range,
    pub spread: Range,
    pub color: Range,
    pub colors: Range,
    /// How far above the middle the brightest face sits, when the pictures have faces.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub face_above_middle: Option<Range>,
}

impl Targets {
    /// The ranges a set of readings spans. None for no readings.
    pub fn of(readings: &[Reading]) -> Option<Self> {
        let get = |f: fn(&Reading) -> f64| Range::of(&readings.iter().map(f).collect::<Vec<_>>());
        let faces: Vec<f64> = readings
            .iter()
            .filter_map(|r| {
                r.faces
                    .iter()
                    .map(|f| f.above_middle)
                    .max_by(f64::total_cmp)
            })
            .collect();
        Some(Self {
            middle: get(|r| r.middle)?,
            brightest: get(|r| r.brightest)?,
            very_bright: get(|r| r.very_bright)?,
            spread: get(|r| r.spread)?,
            color: get(|r| r.color)?,
            colors: get(|r| r.colors as f64)?,
            face_above_middle: Range::of(&faces),
        })
    }
}

/// One measure outside a Reference's range.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Gap {
    pub measure: &'static str,
    pub now: f64,
    pub want: Range,
    pub say: String,
}

/// A measure: its name, now, the range, and what to say when above or below it.
type Row<'a> = (&'static str, Option<f64>, Option<Range>, &'a str, &'a str);

/// How a reading differs from `t`, the measures outside their range, biggest miss first.
pub fn gaps(r: &Reading, t: &Targets) -> Vec<Gap> {
    let face = r
        .faces
        .iter()
        .map(|f| f.above_middle)
        .max_by(f64::total_cmp);
    let rows: [Row; 7] = [
        (
            "middle",
            Some(r.middle),
            Some(t.middle),
            "darker overall",
            "brighter overall",
        ),
        (
            "brightest",
            Some(r.brightest),
            Some(t.brightest),
            "bring the brightest areas down",
            "let the brightest areas go brighter",
        ),
        (
            "very_bright",
            Some(r.very_bright),
            Some(t.very_bright),
            "less of the frame near white",
            "more of the frame near white",
        ),
        (
            "spread",
            Some(r.spread),
            Some(t.spread),
            "softer contrast",
            "more contrast",
        ),
        (
            "color",
            Some(r.color),
            Some(t.color),
            "quieter color",
            "stronger color",
        ),
        (
            "colors",
            Some(r.colors as f64),
            Some(t.colors),
            "fewer colors sharing the frame",
            "more colors",
        ),
        (
            "face_above_middle",
            face,
            t.face_above_middle,
            "let the faces sit closer to the room",
            "faces should lead: take light off the room around them",
        ),
    ];
    let mut out: Vec<(f64, Gap)> = rows
        .into_iter()
        .filter_map(|(measure, now, want, high, low)| {
            let (now, want) = (now?, want?);
            let scale = (want.high - want.low).max(match measure {
                "colors" => 1.0,
                "very_bright" => 2.0,
                _ => 5.0,
            });
            let (miss, say) = if now > want.high {
                ((now - want.high) / scale, high)
            } else if now < want.low {
                ((want.low - now) / scale, low)
            } else {
                return None;
            };
            Some((
                miss,
                Gap {
                    measure,
                    now,
                    want,
                    say: format!(
                        "{say} ({measure} {now}, the Reference {}-{})",
                        want.low, want.high
                    ),
                },
            ))
        })
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|(_, g)| g).collect()
}

/// Whole-frame settings that move a reading toward `t`: a first step the AI then looks at.
/// Only global sliders, on purpose: the light of the room moves together, and what must go
/// quiet locally is the plan's job, done with wide falloffs.
pub fn toward(r: &Reading, t: &Targets) -> Vec<(&'static str, f64)> {
    let mut set = Vec::new();
    // Exposure: the frame's middle toward the Reference's typical middle, but never so far
    // that the brightest face drops below where the Reference keeps faces.
    let mut ev = stops(
        r.middle,
        t.middle.typical.clamp(t.middle.low, t.middle.high),
    );
    if let (Some(face), Some(want)) = (
        r.faces.iter().map(|f| f.light).max_by(f64::total_cmp),
        t.face_above_middle,
    ) {
        let face_after = face + (ev * 12.0);
        let floor = t.middle.low + want.low;
        if face_after < floor {
            ev += stops(face_after, floor) * 0.5;
        }
    }
    if ev.abs() >= 0.05 {
        set.push(("exposure", r2(ev.clamp(-2.0, 2.0))));
    }
    if r.very_bright > t.very_bright.high || r.brightest > t.brightest.high {
        let over = (r.very_bright - t.very_bright.high).max(0.0) * 2.0
            + (r.brightest - t.brightest.high).max(0.0) * 3.0;
        set.push(("highlights", -(over.clamp(10.0, 60.0)).round()));
        if r.brightest > t.brightest.high + 5.0 {
            set.push((
                "whites",
                -((r.brightest - t.brightest.high) * 2.0)
                    .clamp(5.0, 40.0)
                    .round(),
            ));
        }
    }
    if r.spread > t.spread.high + 3.0 {
        set.push((
            "contrast",
            -((r.spread - t.spread.high) * 1.5).clamp(5.0, 30.0).round(),
        ));
    } else if r.spread < t.spread.low - 3.0 {
        set.push((
            "contrast",
            ((t.spread.low - r.spread) * 1.5).clamp(5.0, 25.0).round(),
        ));
    }
    let color = t.color.typical;
    if r.color > t.color.high + 2.0 || r.color < t.color.low - 2.0 {
        set.push((
            "saturation",
            ((color - r.color) * 2.0).clamp(-40.0, 30.0).round(),
        ));
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of one grey with a face box and, optionally, a bright wall on the right.
    fn frame(grey: u8, face: u8, wall: Option<u8>) -> (RgbImage, Vec<FaceBox>) {
        let (w, h) = (600, 400);
        let mut data = vec![grey; w * h * 3];
        let f = FaceBox {
            index: 0,
            x: 0.2,
            y: 0.3,
            w: 0.15,
            h: 0.3,
        };
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f64 / w as f64, y as f64 / h as f64);
                let v = if fx >= f.x && fx < f.x + f.w && fy >= f.y && fy < f.y + f.h {
                    // Lit from the left: the left half brighter.
                    if fx < f.x + f.w / 2.0 {
                        face.saturating_add(30)
                    } else {
                        face
                    }
                } else if wall.is_some() && fx > 0.7 {
                    wall.unwrap()
                } else {
                    grey
                };
                data[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[v, v, v]);
            }
        }
        (
            RgbImage {
                width: w,
                height: h,
                data,
            },
            vec![f],
        )
    }

    #[test]
    fn a_wall_brighter_than_the_face_is_a_rival_and_said_plainly() {
        let (img, faces) = frame(60, 150, Some(235));
        let r = read(&img, &faces);
        assert_eq!(r.rivals.len(), 1, "{r:?}");
        let v = &r.rivals[0];
        assert!(
            v.x > 0.65 && v.covers > 25.0 && v.beyond_face > 10.0,
            "{v:?}"
        );
        assert_eq!(v.place, "right side");
        assert!(
            r.notes[0].contains("brighter than the brightest face"),
            "{:?}",
            r.notes
        );
        assert!(r.very_bright > 25.0);
    }

    #[test]
    fn a_face_that_leads_has_no_rival_and_its_light_side_is_found() {
        let (img, faces) = frame(50, 160, None);
        let r = read(&img, &faces);
        assert!(r.rivals.is_empty());
        let f = &r.faces[0];
        assert!(f.above_middle > 20.0, "{f:?}");
        assert!(
            f.across < -0.25 && f.from.starts_with("from the left"),
            "{f:?}"
        );
        assert!(r.notes.iter().any(|n| n.contains("lit from the left")));
    }

    #[test]
    fn a_bright_frame_gets_pulled_toward_a_dark_reference() {
        let refs: Vec<Reading> = [40u8, 55, 70]
            .iter()
            .map(|&g| {
                read(
                    &frame(g, g.saturating_add(70), None).0,
                    &frame(g, g + 70, None).1,
                )
            })
            .collect();
        let t = Targets::of(&refs).unwrap();
        let (img, faces) = frame(170, 190, Some(245));
        let r = read(&img, &faces);
        let g = gaps(&r, &t);
        assert!(
            g.iter()
                .any(|g| g.measure == "middle" && g.say.starts_with("darker")),
            "{g:?}"
        );
        assert!(g.iter().any(|g| g.measure == "very_bright"));
        let set = toward(&r, &t);
        let ev = set.iter().find(|s| s.0 == "exposure").unwrap().1;
        assert!(ev < -0.5, "{set:?}");
        assert!(set.iter().any(|s| s.0 == "highlights" && s.1 < 0.0));
        // Inside the range, nothing is a gap.
        assert!(gaps(&refs[1], &t).is_empty());
    }

    #[test]
    fn stops_are_relative_luminance() {
        assert!((stops(50.0, 50.0)).abs() < 1e-9);
        let one = stops(40.0, 52.0);
        assert!(one > 0.7 && one < 1.3, "{one}");
    }
}
