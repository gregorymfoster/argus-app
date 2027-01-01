//! **Under-eye** (GLOSSARY): lifting the dark, often violet crescent under each eye toward
//! the cheek below it, as a retoucher's dodge under the eyes does. Lines, pores and lashes
//! stay: each pixel is lifted by a gain, not replaced, and only as far as it is darker than
//! the cheek, so a lit under-eye is left alone and nothing turns into a pale patch.
//!
//! The area is a soft ellipse a little below each eye landmark, fading to nothing before the
//! lash line, so the lift never rings the eye. A Retouch slider, 0..100, on every face.

use crate::masks::models::Face;
use crate::masks::smoothstep;

/// The Recipe slider (Retouch).
pub const SLIDER: &str = "underEye";
/// The most a pixel is lifted at 100: a third of a stop and a bit.
const MOST_GAIN: f32 = 1.3;
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

pub fn active(a: &crate::recipe::Adjust) -> bool {
    a.more(SLIDER) > 0.0
}

/// Lift under the eyes of each face in an RGB float image `w`×`h`; `amount` 0..1.
pub fn apply(img: &mut [f32], w: usize, h: usize, faces: &[Face], amount: f32) {
    if amount <= 0.0 {
        return;
    }
    for f in faces {
        let fw = f.w * w as f32;
        if fw < 40.0 {
            continue;
        }
        for e in f.eyes {
            under_one(
                img,
                w,
                h,
                [e[0] * w as f32, e[1] * h as f32],
                fw,
                amount.min(1.0),
            );
        }
    }
}

fn luma(img: &[f32], i: usize) -> f32 {
    LUMA[0] * img[i * 3] + LUMA[1] * img[i * 3 + 1] + LUMA[2] * img[i * 3 + 2]
}

fn under_one(img: &mut [f32], w: usize, h: usize, eye: [f32; 2], fw: f32, amount: f32) {
    let (cx, cy) = (eye[0], eye[1] + 0.11 * fw);
    let (rx, ry) = (0.13 * fw, 0.06 * fw);
    let weight = |x: f32, y: f32| {
        let d = ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2);
        (1.0 - d).max(0.0).powi(2)
    };
    let span = |c: f32, r: f32, n: usize| {
        (
            (c - r).floor().max(0.0) as usize,
            ((c + r).ceil() as usize + 1).min(n),
        )
    };
    // The cheek below, as the level to lift toward: its median, so a freckle doesn't count.
    let cheek_at = (eye[0], eye[1] + 0.26 * fw);
    let cr = 0.05 * fw;
    let (cx0, cx1) = span(cheek_at.0, cr, w);
    let (cy0, cy1) = span(cheek_at.1, cr, h);
    let mut cheek: Vec<(f32, [f32; 3])> = Vec::new();
    for y in cy0..cy1 {
        for x in cx0..cx1 {
            let i = y * w + x;
            cheek.push((luma(img, i), [img[i * 3], img[i * 3 + 1], img[i * 3 + 2]]));
        }
    }
    if cheek.len() < 9 {
        return;
    }
    cheek.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (cheek_l, cheek_rgb) = cheek[cheek.len() / 2];
    if cheek_l <= 0.02 {
        return;
    }
    // The cheek's colour as shares of its light: under-eyes run violet; pull toward it.
    let share = cheek_rgb.map(|c| c / cheek_l);
    let cheek_rg = cheek_rgb[0] / cheek_rgb[1].max(1e-4);
    let (x0, x1) = span(cx, rx, w);
    let (y0, y1) = span(cy, ry, h);
    // Lightness read a little soft, so a pore or a lash tip doesn't set its own lift.
    let r = ((fw * 0.01).round() as isize).max(1);
    let (bw, bh) = (x1 - x0, y1 - y0);
    let mut soft = vec![0.0f32; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            let (mut s, mut n) = (0.0, 0.0);
            for dy in -r..=r {
                for dx in -r..=r {
                    let (sx, sy) = (x0 as isize + x as isize + dx, y0 as isize + y as isize + dy);
                    if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                        s += luma(img, sy as usize * w + sx as usize);
                        n += 1.0;
                    }
                }
            }
            soft[y * bw + x] = s / n;
        }
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let k = weight(x as f32 + 0.5, y as f32 + 0.5) * amount;
            if k <= 0.0 {
                continue;
            }
            let l = soft[(y - y0) * bw + (x - x0)].max(1e-4);
            // Only as far as it is darker than the cheek.
            let dark = smoothstep(cheek_l * 0.98, cheek_l * 0.7, l);
            let i = (y * w + x) * 3;
            let p = [img[i], img[i + 1], img[i + 2]];
            // Skin only: where the ellipse reaches past a turned face onto a wall or hair,
            // the colour differs from the cheek's and nothing changes.
            let rg = p[0] / p[1].max(1e-4);
            let like = smoothstep(0.25, 0.1, (rg / cheek_rg - 1.0).abs());
            let (k, dark) = (k * like, dark * like);
            if k <= 0.0 {
                continue;
            }
            let gain = 1.0 + ((cheek_l / l).min(MOST_GAIN) - 1.0).max(0.0) * k * dark;
            let pl = LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2];
            let tint = 0.5 * k * dark;
            for c in 0..3 {
                let toward = pl * share[c];
                img[i + c] = (p[c] + (toward - p[c]) * tint) * gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 400;
    const H: usize = 400;

    fn face() -> Face {
        Face {
            x: 0.25,
            y: 0.2,
            w: 0.5,
            h: 0.6,
            score: 0.9,
            eyes: [[0.4, 0.4], [0.6, 0.4]],
            nose: [0.5, 0.52],
            mouth: [[0.44, 0.65], [0.56, 0.65]],
        }
    }

    /// Skin, a dark violet band under each eye, and a dark eye.
    fn img() -> Vec<f32> {
        let mut v = Vec::with_capacity(W * H * 3);
        for y in 0..H {
            for x in 0..W {
                let (fx, fy) = (x as f32 / W as f32, y as f32 / H as f32);
                let mut p = [0.75f32, 0.58, 0.48];
                let under = (fy - 0.44).abs() < 0.02
                    && ((fx - 0.4).abs() < 0.04 || (fx - 0.6).abs() < 0.04);
                if under {
                    p = [0.55, 0.45, 0.45];
                }
                if (fy - 0.4).abs() < 0.01 && ((fx - 0.4).abs() < 0.03 || (fx - 0.6).abs() < 0.03) {
                    p = [0.1, 0.08, 0.07];
                }
                v.extend(p);
            }
        }
        v
    }

    fn at(v: &[f32], fx: f32, fy: f32) -> [f32; 3] {
        let i = ((fy * H as f32) as usize * W + (fx * W as f32) as usize) * 3;
        [v[i], v[i + 1], v[i + 2]]
    }

    #[test]
    fn the_dark_under_the_eye_lifts_toward_the_cheek_and_the_eye_and_cheek_stay() {
        let before = img();
        let mut after = before.clone();
        apply(&mut after, W, H, &[face()], 1.0);
        let l = |p: [f32; 3]| LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2];
        let (b, a) = (at(&before, 0.4, 0.445), at(&after, 0.4, 0.445));
        assert!(l(a) > l(b) * 1.15, "lifted {} -> {}", l(b), l(a));
        assert!(
            l(a) <= l(at(&before, 0.4, 0.55)) + 0.01,
            "no brighter than the cheek"
        );
        assert!(a[2] / l(a) < b[2] / l(b), "less violet");
        assert_eq!(at(&after, 0.4, 0.4), at(&before, 0.4, 0.4), "the eye");
        assert_eq!(at(&after, 0.4, 0.55), at(&before, 0.4, 0.55), "the cheek");
        let mut walled = before.clone();
        // A brown wall where a turned face ends, inside the ellipse: not skin, not lifted.
        for y in 170..195 {
            for x in 178..186 {
                walled[(y * W + x) * 3..(y * W + x) * 3 + 3].copy_from_slice(&[0.4, 0.22, 0.12]);
            }
        }
        let mut lifted = walled.clone();
        apply(&mut lifted, W, H, &[face()], 1.0);
        assert_eq!(
            at(&lifted, 0.455, 0.45),
            at(&walled, 0.455, 0.45),
            "the wall"
        );
        let mut none = before.clone();
        apply(&mut none, W, H, &[face()], 0.0);
        assert_eq!(none, before);
    }
}
