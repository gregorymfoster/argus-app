//! **Upright** (GLOSSARY): standing up verticals that converge because the camera was
//! tipped up at a building or down at a table, as Lightroom's Transform › Vertical does.
//! The slider is the keystone in degrees: how far apart the lean of the verticals at the
//! frame's left and right edges is, positive when they meet above the frame. Auto
//! straighten measures it ([`crate::framing::level::Lean`]) and a Prescription starts there.
//!
//! Each row is scaled about the frame's middle so the verticals come out parallel. The row
//! at the wide end stays as it was and every other row widens, so no corner is left empty
//! and nothing needs a crop: the narrow end loses a little at its sides instead. Rows keep
//! their height, so it runs with the pre-crop effects like Distortion, after the light and
//! Masks, and everything in the frame moves together.

use rayon::prelude::*;

/// The Recipe slider (Optics), degrees.
pub const SLIDER: &str = "upright";

/// Stand the verticals up: `keystone` degrees of convergence (positive toward the top)
/// taken out of an RGB float image `w`×`h`.
pub fn apply(img: &mut Vec<f32>, w: usize, h: usize, keystone: f64) {
    if keystone.abs() < 0.05 || w < 4 || h < 4 {
        return;
    }
    // A vertical `d` pixels from the middle leans toward it by k·d radians: moving up one
    // row, it moves k·d pixels inward. Scaling a row by 1/(1 - k·up) puts it back.
    let k = keystone.to_radians() / w as f64;
    let cx = (w - 1) as f64 / 2.0;
    // The wide end keeps its width: the bottom when lines meet above, else the top.
    let pivot = if k > 0.0 { (h - 1) as f64 } else { 0.0 };
    let src = std::mem::take(img);
    let mut out = vec![0.0f32; src.len()];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        let up = pivot - y as f64;
        let f = (1.0 - k * up).clamp(0.2, 1.0);
        let line = &src[y * w * 3..(y + 1) * w * 3];
        for x in 0..w {
            let sx = (cx + (x as f64 - cx) * f).clamp(0.0, (w - 1) as f64);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(w - 1);
            let t = (sx - x0 as f64) as f32;
            for c in 0..3 {
                row[x * 3 + c] = line[x0 * 3 + c] * (1.0 - t) + line[x1 * 3 + c] * t;
            }
        }
    });
    *img = out;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framing::level;
    use crate::RgbImage;

    /// Dark posts on a plain wall that lean toward the middle going up, as a building does
    /// in a camera tipped up: `keystone` degrees between the edges.
    fn converging(keystone: f64) -> Vec<f32> {
        let (w, h) = (W, H);
        let k = keystone.to_radians() / w as f64;
        let cx = (w - 1) as f64 / 2.0;
        let mut v = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let up = (h - 1 - y) as f64;
                // Where this pixel was at the bottom row, before the lean pulled it in.
                let x0 = cx + (x as f64 - cx) / (1.0 - k * up);
                let cover = [100.0, 220.0, 420.0, 540.0]
                    .iter()
                    .map(|c: &f64| (10.5 - (x0 - c).abs()).clamp(0.0, 1.0))
                    .fold(0.0, f64::max);
                let g = (200.0 - 140.0 * cover) as f32 / 255.0;
                v.extend([g, g, g]);
            }
        }
        v
    }

    const W: usize = 640;
    const H: usize = 427;

    fn to8(v: &[f32]) -> RgbImage {
        RgbImage {
            width: W,
            height: H,
            data: v.iter().map(|x| (x * 255.0).round() as u8).collect(),
        }
    }

    #[test]
    fn auto_straighten_measures_the_keystone_and_upright_takes_it_out() {
        let mut img = converging(4.0);
        let found = level::measure(&to8(&img), None)
            .keystone
            .expect("a keystone");
        assert!((found - 4.0).abs() <= 0.6, "found {found}");
        apply(&mut img, W, H, found);
        let left = level::measure(&to8(&img), None)
            .keystone
            .expect("still lines");
        assert!(left.abs() <= 0.4, "{left} left after taking out {found}");
    }

    #[test]
    fn it_leaves_no_empty_corner() {
        for k in [6.0, -6.0] {
            let mut img = vec![0.5f32; W * H * 3];
            apply(&mut img, W, H, k);
            assert!(img.iter().all(|&v| (v - 0.5).abs() < 1e-6), "{k}");
        }
    }
}
