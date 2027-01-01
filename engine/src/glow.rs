//! **Glow** (GLOSSARY): light that spreads softly from the bright parts of a picture into
//! what is around them, as a diffusion filter (a Pro-Mist) does in front of the lens or an
//! Orton print does in the darkroom. Low, it takes the digital edge off backlight, window
//! light and skin; high, it is the dreamy look of weddings and golden hour.
//!
//! Made in linear light: the bright share of the picture (a soft knee, so nothing has a
//! threshold edge) is blurred at two sizes and laid back over the picture with Screen, which
//! can't clip. A little of the picture's own detail is kept on top, so edges stay where they
//! are and only the light blooms. Colour comes from what glows, so a warm sunset blooms warm.
//!
//! Runs with the neighbourhood effects ([`crate::effects::apply`]), before the crop, on
//! sRGB-encoded floats.

use crate::effects::gauss;
use crate::masks::refine::{box_blur, resize};
use crate::pipeline::{srgb_decode, srgb_encode, LUMA};
use rayon::prelude::*;

/// The slider, 0..100, in Effects and in the AI tools.
pub const SLIDER: &str = "glow";

/// The working size's long edge: a bloom is smooth, so it is made small and sampled up.
const WORK: usize = 512;
/// The two bloom sizes as a share of the long edge, and how they mix.
const NEAR: f32 = 0.012;
const FAR: f32 = 0.05;
/// At 100: how much of the bloom is screened back.
const STRENGTH: f32 = 0.55;

/// Glow, `k` 0..1.
pub fn apply(img: &mut [f32], w: usize, h: usize, k: f32) {
    if k <= 0.0 || w < 4 || h < 4 {
        return;
    }
    let lin: Vec<f32> = img.par_iter().map(|&v| srgb_decode(v)).collect();
    // The knee sits at the picture's own bright end, so a dark room still glows from its lamps
    // and a bright beach doesn't turn to milk.
    let mut lum: Vec<f32> = lin
        .par_chunks(3)
        .map(|p| LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2])
        .collect();
    let knee = {
        let mut sample: Vec<f32> = lum.iter().step_by(17).copied().collect();
        sample.sort_by(f32::total_cmp);
        let p = |q: f32| sample[((sample.len() - 1) as f32 * q) as usize];
        (p(0.75) * 0.9).clamp(0.08, 0.5)
    };
    lum.par_iter_mut()
        .for_each(|l| *l = smooth(knee * 0.5, knee * 2.0, *l));
    let f = (w.max(h) as f32 / WORK as f32).max(1.0);
    let (sw, sh) = (
        ((w as f32 / f) as usize).max(2),
        ((h as f32 / f) as usize).max(2),
    );
    let shrink = |plane: &[f32]| match f > 1.0 {
        true => resize(
            &box_blur(plane, w, h, (f / 2.0).ceil() as usize),
            w,
            h,
            sw,
            sh,
        ),
        false => plane.to_vec(),
    };
    let long = sw.max(sh) as f32;
    let bloom: Vec<Vec<f32>> = (0..3)
        .into_par_iter()
        .map(|c| {
            let bright: Vec<f32> = lin.chunks(3).zip(&lum).map(|(p, k)| p[c] * k).collect();
            let small = shrink(&bright);
            let near = gauss(&small, sw, sh, (long * NEAR).max(0.5));
            let far = gauss(&small, sw, sh, (long * FAR).max(0.5));
            let mix: Vec<f32> = near
                .iter()
                .zip(&far)
                .map(|(n, f)| 0.55 * n + 0.45 * f)
                .collect();
            resize(&mix, sw, sh, w, h)
        })
        .collect();
    let s = k * STRENGTH;
    img.par_chunks_mut(3).enumerate().for_each(|(i, px)| {
        for (c, v) in px.iter_mut().enumerate() {
            let x = lin[i * 3 + c];
            let b = (bloom[c][i] * s).min(1.0);
            // Screen: 1 - (1 - x)(1 - b). Never brighter than white.
            *v = srgb_encode(1.0 - (1.0 - x) * (1.0 - b));
        }
    });
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dark frame with a bright lamp in the middle.
    fn lamp(w: usize, h: usize) -> Vec<f32> {
        let mut img = vec![0.15f32; w * h * 3];
        for y in h / 2 - 4..h / 2 + 4 {
            for x in w / 2 - 4..w / 2 + 4 {
                let j = (y * w + x) * 3;
                img[j..j + 3].copy_from_slice(&[1.0, 0.85, 0.6]);
            }
        }
        img
    }

    #[test]
    fn light_spreads_from_the_bright_parts_and_fades_with_distance() {
        let (w, h) = (160, 120);
        let before = lamp(w, h);
        let mut img = before.clone();
        apply(&mut img, w, h, 1.0);
        let at = |v: &[f32], x: usize, y: usize| v[(y * w + x) * 3];
        let near = at(&img, w / 2 + 8, h / 2) - at(&before, w / 2 + 8, h / 2);
        let far = at(&img, 10, 10) - at(&before, 10, 10);
        assert!(near > 0.03, "next to the lamp it glows: {near}");
        assert!(far < near / 3.0, "far away much less: {far} vs {near}");
        // Warm light blooms warm.
        let j = (h / 2 * w + w / 2 + 8) * 3;
        assert!(
            img[j] - before[j] > img[j + 2] - before[j + 2],
            "red gains more than blue"
        );
        // Nothing goes past white, nothing gets darker.
        assert!(img.iter().all(|v| *v <= 1.0));
        assert!(img.iter().zip(&before).all(|(a, b)| a + 1e-5 >= *b));
    }

    #[test]
    fn zero_is_no_change() {
        let (w, h) = (40, 30);
        let before = lamp(w, h);
        let mut img = before.clone();
        apply(&mut img, w, h, 0.0);
        assert_eq!(img, before);
    }
}
