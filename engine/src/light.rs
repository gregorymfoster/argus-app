//! The light a good editor paints with when there is time: **Light pools**, **Face light**
//! and **Skin match** (GLOSSARY). Each is a smooth field laid over the whole picture, placed
//! by where the faces are but never cut to a person's outline, so walls, hair and shoulders
//! change together and nobody looks pasted in (Greg, 2027-01-01: "the masking around the
//! people looks a little bit too fake"). Prototyped on the New Year's Eve Shoot first.
//!
//! Runs on the Mask path ([`crate::local`]) after retouching and before the neighbourhood
//! effects, on sRGB-encoded floats. Fields are worked out on a coarse grid and sampled
//! bilinearly: they change over a face width, never from one pixel to the next.

use crate::masks::models::Face;
use crate::pipeline::{srgb_decode, srgb_encode, LUMA};
use crate::recipe::Adjust;
use rayon::prelude::*;

/// The sliders, 0..100 each, in Effects and in the AI tools.
pub const SLIDERS: &[&str] = &["lightPools", "faceLight", "skinMatch"];

/// True when any of the three is set.
pub fn active(a: &Adjust) -> bool {
    SLIDERS.iter().any(|k| a.more(k) > 0.0)
}

/// How wide a pool of light is around a face, in face widths (one standard deviation).
/// Narrower pools leave a lit disc on the wall beside a head.
const POOL_SPREAD: f32 = 4.5;
/// At 100: how far the light near faces is raised and the rest of the room lowered, in stops.
const POOL_KEY: f32 = 0.3;
const POOL_FALL: f32 = -1.2;
/// At 100: the warmth near faces (multipliers on linear RGB) and how much colour the
/// room away from people loses.
const POOL_WARM: [f32; 3] = [1.05, 1.0, 0.93];
const POOL_DESAT: f32 = 0.2;
/// Light pools roll the brightest tones off from this sRGB level, so a clipped lamp or a
/// white wall next to people comes down with the room instead of staying paper white.
/// The New Year's Eve edits, 2027-01-01: at 100 those stayed 3.4 L* too light at the median
/// and 8.9 at the 90th percentile until the curve's top was pulled to 80-95%.
const POOL_KNEE: f32 = 0.8;
/// At 100, the share of the range above the knee that white gives up: it lands at 0.9.
const POOL_SHOULDER: f32 = 0.5;
/// At 100, Face light makes the light and shade already across a face this much stronger.
const FACE_GAIN: f32 = 0.4;
/// Face light and Skin match fade out over this many face widths.
const FACE_SPREAD: f32 = 0.9;
/// Most a face's skin colour is moved towards the others', as a ratio per channel.
const SKIN_MOST: f32 = 0.06;
/// Where weights overlap, divide by at least this, so a field fades to nothing away from
/// faces instead of stretching one face's value across the wall.
const FLOOR: f32 = 0.6;
/// Grid cell of the coarse fields, in pixels of the image at hand.
const CELL: usize = 8;

/// Lay the three onto `img` (`w` x `h`, interleaved, sRGB-encoded 0..1). `faces` are in
/// normalised coordinates of this image.
pub fn apply(img: &mut [f32], w: usize, h: usize, faces: &[Face], a: &Adjust) {
    let faces: Vec<&Face> = faces.iter().filter(|f| f.w > 0.0 && f.h > 0.0).collect();
    if faces.is_empty() || w < 4 || h < 4 || !active(a) {
        return;
    }
    let k = |key| (a.more(key) / 100.0) as f32;
    let (pools, face, skin) = (k("lightPools"), k("faceLight"), k("skinMatch"));
    let spots: Vec<Spot> = faces.iter().map(|f| Spot::of(f, img, w, h)).collect();
    let target = skin_target(&spots);
    let grid = Grid::new(w, h);
    // Per cell: exposure in stops, warmth 0..1 and the room's share 0..1, skin ratio.
    let cells: Vec<[f32; 6]> = (0..grid.gw * grid.gh)
        .into_par_iter()
        .map(|i| {
            let (x, y) = grid.centre(i);
            let mut ev = 0.0;
            let (mut near, mut warm) = (0.0f32, 0.0);
            if pools > 0.0 {
                near = spots
                    .iter()
                    .map(|s| s.weight(x, y, POOL_SPREAD))
                    .fold(0.0, f32::max);
                ev += pools * (POOL_KEY * near + POOL_FALL * (1.0 - near));
                warm = pools * near;
            }
            let (mut shade, mut sum) = (0.0, 0.0);
            let mut ratio = [0.0f32; 3];
            for s in &spots {
                let g = s.weight(x, y, FACE_SPREAD);
                sum += g;
                shade += g * s.slope(x, y);
                if let Some(t) = target {
                    for (r, k) in ratio.iter_mut().zip(s.towards(t)) {
                        *r += g * (k - 1.0);
                    }
                }
            }
            let d = sum.max(FLOOR);
            ev += face * FACE_GAIN * (shade / d).clamp(-1.25, 1.25);
            let r = ratio.map(|v| 1.0 + skin * v / d);
            [ev, warm, pools * (1.0 - near), r[0], r[1], r[2]]
        })
        .collect();
    img.par_chunks_mut(3 * w).enumerate().for_each(|(y, row)| {
        for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let [ev, warm, room, r0, r1, r2] = grid.sample(&cells, x, y);
            let mut lin = p.map(srgb_decode);
            let gain = ev.exp2();
            let heat: [f32; 3] = std::array::from_fn(|c| 1.0 + (POOL_WARM[c] - 1.0) * warm);
            let s = skin_likeness(&lin);
            let skin = [r0, r1, r2].map(|v| 1.0 + (v - 1.0) * s);
            for c in 0..3 {
                lin[c] *= gain * heat[c] * skin[c];
            }
            if room > 0.0 {
                let l = LUMA[0] * lin[0] + LUMA[1] * lin[1] + LUMA[2] * lin[2];
                // Skin keeps its colour wherever it is: hands and legs away from a face
                // went grey otherwise.
                let keep = 1.0 - POOL_DESAT * room * (1.0 - s);
                lin = lin.map(|v| l + (v - l) * keep);
            }
            *p = lin.map(|v| shoulder(srgb_encode(v.max(0.0)).clamp(0.0, 1.0), pools));
        }
    });
}

/// The Light pools shoulder: tones above the knee keep less of their height the stronger
/// the pools. A tone curve, the same at every pixel, so it draws no outline.
fn shoulder(v: f32, pools: f32) -> f32 {
    if v <= POOL_KNEE || pools <= 0.0 {
        return v;
    }
    let t = (v - POOL_KNEE) / (1.0 - POOL_KNEE);
    // Slope 1 at the knee, easing off towards white, and never falling.
    let c = 2.0 * pools * POOL_SHOULDER;
    let kept = t - c * t * t / 2.0;
    POOL_KNEE + (1.0 - POOL_KNEE) * kept
}

/// How the light falls across one face, in stops per face width: `[x, y]`, x to the
/// right and y down (a face lit from the left has a negative x). Fitted on the face's
/// skin only, so a mask, beard or hair doesn't fake a direction. None when too little
/// skin shows. `img` is sRGB-encoded 0..1, `w` x `h`, interleaved.
pub fn face_light(img: &[f32], w: usize, h: usize, face: &Face) -> Option<[f32; 2]> {
    let s = Spot::of(face, img, w, h);
    s.tone.map(|_| [s.gx, s.gy])
}

/// One face: where it is, how big, the light across it and its skin colour.
struct Spot {
    cx: f32,
    cy: f32,
    /// Face width in pixels.
    fw: f32,
    /// How light changes across the face, in stops per face width (x right, y down).
    gx: f32,
    gy: f32,
    /// Mean skin colour as a ratio of luma (r/l, g/l, b/l), None without enough skin.
    tone: Option<[f32; 3]>,
    /// How much skin the face shows, for weighting the shared tone.
    area: f32,
}

impl Spot {
    fn of(f: &Face, img: &[f32], w: usize, h: usize) -> Spot {
        let (cx, cy) = ((f.x + f.w / 2.0) * w as f32, (f.y + f.h / 2.0) * h as f32);
        let (fw, fh) = ((f.w * w as f32).max(2.0), (f.h * h as f32).max(2.0));
        // The middle of the face: skin, not hair or background.
        let (rx, ry) = (0.38 * fw, 0.42 * fh);
        let x0 = (cx - rx).max(0.0) as usize;
        let x1 = ((cx + rx) as usize).min(w - 1);
        let y0 = (cy - ry).max(0.0) as usize;
        let y1 = ((cy + ry) as usize).min(h - 1);
        let step = ((fw / 40.0) as usize).max(1);
        // Least squares of log2 luma against (u, v) = offset / face width, skin only.
        let (mut n, mut su, mut sv, mut sl) = (0.0f64, 0.0, 0.0, 0.0);
        let (mut suu, mut svv, mut suv, mut sul, mut svl) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
        let mut tone = [0.0f64; 3];
        for y in (y0..=y1).step_by(step) {
            for x in (x0..=x1).step_by(step) {
                let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
                if dx * dx + dy * dy > 1.0 {
                    continue;
                }
                let j = (y * w + x) * 3;
                let lin = [img[j], img[j + 1], img[j + 2]].map(srgb_decode);
                let l = LUMA[0] * lin[0] + LUMA[1] * lin[1] + LUMA[2] * lin[2];
                let s = skin_likeness(&lin);
                if l < 0.004 || s < 0.3 {
                    continue;
                }
                let wt = f64::from(s);
                let (u, v) = (
                    f64::from((x as f32 - cx) / fw),
                    f64::from((y as f32 - cy) / fw),
                );
                let ll = f64::from(l.log2());
                n += wt;
                su += wt * u;
                sv += wt * v;
                sl += wt * ll;
                suu += wt * u * u;
                svv += wt * v * v;
                suv += wt * u * v;
                sul += wt * u * ll;
                svl += wt * v * ll;
                for c in 0..3 {
                    tone[c] += wt * f64::from(lin[c] / l);
                }
            }
        }
        let (mut gx, mut gy) = (0.0, 0.0);
        if n > 12.0 {
            // Centre the sums, then solve the 2x2 normal equations.
            let (mu, mv, ml) = (su / n, sv / n, sl / n);
            let cuu = suu / n - mu * mu;
            let cvv = svv / n - mv * mv;
            let cuv = suv / n - mu * mv;
            let cul = sul / n - mu * ml;
            let cvl = svl / n - mv * ml;
            let det = cuu * cvv - cuv * cuv;
            if det.abs() > 1e-9 {
                gx = ((cul * cvv - cvl * cuv) / det) as f32;
                gy = ((cvl * cuu - cul * cuv) / det) as f32;
            }
        }
        Spot {
            cx,
            cy,
            fw,
            gx: gx.clamp(-3.0, 3.0),
            gy: gy.clamp(-3.0, 3.0),
            tone: (n > 12.0).then(|| tone.map(|t| (t / n) as f32)),
            area: n as f32,
        }
    }

    /// 1 at the face's centre, fading as a Gaussian `spread` face widths wide.
    fn weight(&self, x: f32, y: f32, spread: f32) -> f32 {
        let s = spread * self.fw;
        let d2 = (x - self.cx).powi(2) + (y - self.cy).powi(2);
        (-d2 / (2.0 * s * s)).exp()
    }

    /// The face's own light plane at (x, y), in stops relative to its middle.
    fn slope(&self, x: f32, y: f32) -> f32 {
        (self.gx * (x - self.cx) + self.gy * (y - self.cy)) / self.fw
    }

    /// Per-channel ratio that moves this face's skin to `target`, held to [`SKIN_MOST`].
    fn towards(&self, target: [f32; 3]) -> [f32; 3] {
        match self.tone {
            Some(t) => std::array::from_fn(|c| {
                (target[c] / t[c].max(1e-4)).clamp(1.0 - SKIN_MOST, 1.0 + SKIN_MOST)
            }),
            None => [1.0; 3],
        }
    }
}

/// The skin colour every face is moved towards: their mean, by how much skin each shows.
/// None with fewer than two faces that show skin: one face has nothing to match.
fn skin_target(spots: &[Spot]) -> Option<[f32; 3]> {
    let toned: Vec<(&[f32; 3], f32)> = spots
        .iter()
        .filter_map(|s| s.tone.as_ref().map(|t| (t, s.area)))
        .collect();
    if toned.len() < 2 {
        return None;
    }
    let total: f32 = toned.iter().map(|(_, a)| a).sum();
    Some(std::array::from_fn(|c| {
        toned.iter().map(|(t, a)| t[c] * a).sum::<f32>() / total
    }))
}

/// 0..1: how much a linear colour looks like skin (warm hue, red over green over blue,
/// not grey). Soft, so nothing steps where it changes.
fn skin_likeness(lin: &[f32; 3]) -> f32 {
    let [r, g, b] = *lin;
    if r <= 1e-5 {
        return 0.0;
    }
    let (gr, br) = (g / r, b / r);
    // Skin sits near g/r 0.55..0.9 and b/r 0.3..0.8 in linear light.
    let bump = |v: f32, lo: f32, hi: f32| {
        let mid = (lo + hi) / 2.0;
        let half = (hi - lo) / 2.0;
        (1.0 - ((v - mid) / (half * 1.6)).powi(2)).max(0.0)
    };
    (bump(gr, 0.5, 0.92) * bump(br, 0.25, 0.85)).sqrt()
}

/// A coarse grid of cells [`CELL`] pixels wide over the image.
struct Grid {
    gw: usize,
    gh: usize,
}

impl Grid {
    fn new(w: usize, h: usize) -> Grid {
        Grid {
            gw: w.div_ceil(CELL) + 1,
            gh: h.div_ceil(CELL) + 1,
        }
    }

    fn centre(&self, i: usize) -> (f32, f32) {
        (((i % self.gw) * CELL) as f32, ((i / self.gw) * CELL) as f32)
    }

    fn sample<const N: usize>(&self, cells: &[[f32; N]], x: usize, y: usize) -> [f32; N] {
        let (fx, fy) = (x as f32 / CELL as f32, y as f32 / CELL as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.gw - 1), (y0 + 1).min(self.gh - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let at = |x: usize, y: usize| &cells[y * self.gw + x];
        std::array::from_fn(|c| {
            let top = at(x0, y0)[c] * (1.0 - tx) + at(x1, y0)[c] * tx;
            let bottom = at(x0, y1)[c] * (1.0 - tx) + at(x1, y1)[c] * tx;
            top * (1.0 - ty) + bottom * ty
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn adjust(v: serde_json::Value) -> Adjust {
        serde_json::from_value(v).unwrap()
    }

    fn face(x: f32, y: f32, s: f32) -> Face {
        Face {
            x,
            y,
            w: s,
            h: s * 1.2,
            score: 0.9,
            eyes: [[x + s * 0.3, y + s * 0.4], [x + s * 0.7, y + s * 0.4]],
            nose: [x + s * 0.5, y + s * 0.6],
            mouth: [[x + s * 0.35, y + s * 0.85], [x + s * 0.65, y + s * 0.85]],
        }
    }

    /// A flat wall with a skin-coloured face, lit from the left when `lit`.
    fn scene(w: usize, h: usize, f: &Face, lit: bool) -> Vec<f32> {
        let mut img = vec![0f32; w * h * 3];
        let (cx, cy) = ((f.x + f.w / 2.0) * w as f32, (f.y + f.h / 2.0) * h as f32);
        let (rx, ry) = (f.w * w as f32 / 2.0, f.h * h as f32 / 2.0);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
                let p: [f32; 3] = if dx * dx + dy * dy < 1.0 {
                    let l = if lit { 0.5 - 0.15 * dx } else { 0.5 };
                    [l, l * 0.75, l * 0.6]
                } else {
                    [0.45, 0.47, 0.44]
                };
                img[(y * w + x) * 3..][..3].copy_from_slice(&p);
            }
        }
        img
    }

    fn luma(img: &[f32], w: usize, x: usize, y: usize) -> f32 {
        let j = (y * w + x) * 3;
        LUMA[0] * img[j] + LUMA[1] * img[j + 1] + LUMA[2] * img[j + 2]
    }

    #[test]
    fn nothing_changes_at_zero_or_without_faces() {
        let (w, h) = (64, 48);
        let f = face(0.4, 0.3, 0.2);
        let img = scene(w, h, &f, true);
        let mut a = img.clone();
        apply(&mut a, w, h, &[f], &adjust(json!({})));
        assert_eq!(a, img);
        let mut b = img.clone();
        apply(
            &mut b,
            w,
            h,
            &[],
            &adjust(json!({"lightPools": 100, "faceLight": 100})),
        );
        assert_eq!(b, img);
    }

    #[test]
    fn light_pools_keep_the_face_and_darken_the_far_room() {
        let (w, h) = (400, 300);
        let f = face(0.45, 0.35, 0.08);
        let img = scene(w, h, &f, false);
        let mut out = img.clone();
        apply(&mut out, w, h, &[f], &adjust(json!({"lightPools": 100})));
        let (fx, fy) = (
            ((f.x + f.w / 2.0) * w as f32) as usize,
            ((f.y + f.h / 2.0) * h as f32) as usize,
        );
        assert!(luma(&out, w, fx, fy) >= luma(&img, w, fx, fy) - 1e-3);
        assert!(
            luma(&out, w, 2, 2) < luma(&img, w, 2, 2) - 0.05,
            "far corner darker"
        );
    }

    #[test]
    fn light_pools_bring_a_white_lamp_down_and_leave_the_face() {
        assert_eq!(shoulder(1.0, 0.0), 1.0);
        assert_eq!(shoulder(0.6, 1.0), 0.6);
        let top = shoulder(1.0, 1.0);
        assert!((top - 0.9).abs() < 1e-4, "white lands at {top}");
        // Smooth at the knee, and still rising to white: no tone swaps places.
        assert!((shoulder(0.801, 1.0) - 0.801).abs() < 1e-4);
        let ramp: Vec<f32> = (800..=1000)
            .map(|i| shoulder(i as f32 / 1000.0, 1.0))
            .collect();
        assert!(ramp.windows(2).all(|p| p[1] > p[0]));
        let (w, h) = (200, 150);
        let f = face(0.45, 0.35, 0.1);
        let mut img = scene(w, h, &f, false);
        // A lamp just beside the head, where the pool is brightest.
        let (lx, ly) = (
            ((f.x + f.w * 1.3) * w as f32) as usize,
            ((f.y + f.h / 2.0) * h as f32) as usize,
        );
        let j = (ly * w + lx) * 3;
        img[j..j + 3].copy_from_slice(&[1.0, 1.0, 1.0]);
        let mut out = img.clone();
        apply(&mut out, w, h, &[f], &adjust(json!({"lightPools": 100})));
        assert!(
            out[j + 1] <= 0.92,
            "a lamp beside the face comes down: {}",
            out[j + 1]
        );
    }

    /// The whole point: nothing steps at the face's outline. Across the edge between
    /// face and wall the change the tools make is as smooth as a field a face wide.
    #[test]
    fn no_step_at_the_outline_of_a_face() {
        let (w, h) = (400, 300);
        let f = face(0.45, 0.35, 0.1);
        let img = scene(w, h, &f, true);
        let mut out = img.clone();
        let all = adjust(json!({"lightPools": 100, "faceLight": 100, "skinMatch": 100}));
        apply(&mut out, w, h, &[f], &all);
        // Ratio of after to before along a row through the face: its jump from one pixel to
        // the next is tiny everywhere, at the outline too.
        let y = ((f.y + f.h / 2.0) * h as f32) as usize;
        let ratio: Vec<f32> = (0..w)
            .map(|x| luma(&out, w, x, y).max(1e-3) / luma(&img, w, x, y).max(1e-3))
            .collect();
        let worst = ratio
            .windows(2)
            .map(|p| (p[1] / p[0] - 1.0).abs())
            .fold(0.0, f32::max);
        assert!(worst < 0.03, "biggest change between neighbours {worst}");
    }

    #[test]
    fn face_light_strengthens_the_light_already_there() {
        let (w, h) = (400, 300);
        let f = face(0.45, 0.35, 0.12);
        let img = scene(w, h, &f, true);
        let mut out = img.clone();
        apply(&mut out, w, h, &[f], &adjust(json!({"faceLight": 100})));
        let (cx, cy) = ((f.x + f.w / 2.0) * w as f32, (f.y + f.h / 2.0) * h as f32);
        let off = (f.w * w as f32 * 0.3) as usize;
        let (l, r) = (cx as usize - off, cx as usize + off);
        let cy = cy as usize;
        let before = luma(&img, w, l, cy) / luma(&img, w, r, cy);
        let after = luma(&out, w, l, cy) / luma(&out, w, r, cy);
        assert!(after > before * 1.05, "lit side {before} -> {after}");
    }

    #[test]
    fn face_light_reads_the_side_the_light_comes_from() {
        let (w, h) = (400, 300);
        let f = face(0.45, 0.35, 0.12);
        // Brighter on the left (dx < 0), so light falls to the right: negative x.
        let [x, y] = face_light(&scene(w, h, &f, true), w, h, &f).unwrap();
        assert!(x < -0.2 && y.abs() < 0.1, "{x} {y}");
        assert_eq!(
            face_light(&vec![0.45; w * h * 3], w, h, &f),
            None,
            "a grey wall has no skin"
        );
    }

    #[test]
    fn skin_match_moves_two_faces_towards_each_other() {
        let (w, h) = (400, 200);
        let (a, b) = (face(0.15, 0.3, 0.12), face(0.7, 0.3, 0.12));
        let mut img = scene(w, h, &a, false);
        // The second face redder.
        let (cx, cy) = ((b.x + b.w / 2.0) * w as f32, (b.y + b.h / 2.0) * h as f32);
        let (rx, ry) = (b.w * w as f32 / 2.0, b.h * h as f32 / 2.0);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
                if dx * dx + dy * dy < 1.0 {
                    img[(y * w + x) * 3..][..3].copy_from_slice(&[0.55, 0.36, 0.3]);
                }
            }
        }
        let red = |img: &[f32], f: &Face| {
            let j = ((((f.y + f.h / 2.0) * h as f32) as usize) * w
                + ((f.x + f.w / 2.0) * w as f32) as usize)
                * 3;
            img[j] / img[j + 1]
        };
        let gap = red(&img, &b) - red(&img, &a);
        let mut out = img.clone();
        apply(&mut out, w, h, &[a, b], &adjust(json!({"skinMatch": 100})));
        let after = red(&out, &b) - red(&out, &a);
        assert!(after < gap * 0.9, "gap {gap} -> {after}");
    }
}
