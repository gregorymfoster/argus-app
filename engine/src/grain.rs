//! Film grain: the silver and dye a picture on film is made of.
//!
//! On film the grain isn't laid over the picture, it is the picture, so here it changes how
//! dense a pixel is: most in the lower midtones, hardly in clear paper or deep black, and a
//! little differently in each of the three colour layers. Its size is a share of the frame,
//! as on a negative, so a photo looks the same small and large; a pixel bigger than a grain
//! sees many at once, and they even out.

use crate::color::smooth;
use crate::pipeline::LUMA;
use crate::recipe::Adjust;
use rayon::prelude::*;
use std::sync::OnceLock;

/// One tile of grain, joined edge to edge: soft specks [`SPECK`] samples in radius for red,
/// green and blue, `i8` at [`UNIT`] steps to one standard deviation.
type Tile = Vec<[i8; 4]>;
const SIDE: usize = 1024;
const SPECK: f32 = 2.0;
const UNIT: f32 = 32.0;

/// Coarse clumps against the fine specks: how much bigger, and where in the tile they start,
/// so the two never line up.
const CLUMP: f32 = 2.1;
const ELSEWHERE: [f32; 2] = [377.3, 611.7];

pub struct Grain {
    tile: &'static Tile,
    /// Density one standard deviation adds, as a power of an sRGB-encoded value, for the
    /// fine specks and for the clumps.
    fine: f32,
    clumps: f32,
    /// Tile samples a pixel.
    step: f32,
    /// How much shows by how light a pixel is, 0..255.
    shows: [f32; 256],
}

impl Grain {
    /// The grain of a frame whose long edge is `long` pixels; None when the Recipe has none.
    pub fn new(adjust: &Adjust, long: usize) -> Option<Self> {
        let part = |slider| (adjust.more(slider) / 100.0) as f32;
        let amount = part("grain");
        if amount <= 0.0 {
            return None;
        }
        // A speck's radius in pixels: at Size 25 about a 35 mm frame of 400 film.
        let radius = long as f32 * (0.000_12 + 0.000_9 * part("grainSize"));
        // What a pixel, a box as wide as 1, leaves of specks this big.
        let left = |r: f32| r / (r * r + 1.0 / 12.0).sqrt();
        let clumped = 0.2 + 0.5 * part("grainRoughness");
        let strength =
            amount * 0.15 * std::f32::consts::LN_10 / 2.2 / (1.0 + clumped * clumped).sqrt() / UNIT;
        static TILE: OnceLock<Tile> = OnceLock::new();
        Some(Grain {
            tile: crate::get_or_compute(&TILE, tile),
            fine: strength * left(radius),
            clumps: strength * clumped * left(radius * CLUMP),
            step: SPECK / radius,
            shows: std::array::from_fn(|v| {
                let v = v as f32 / 255.0;
                let middle = (-((v - 0.42) / 0.27).powi(2)).exp();
                (0.25 + 0.95 * middle) * (1.0 - 0.75 * smooth(0.80, 1.0, v))
            }),
        })
    }

    /// The sRGB-encoded pixel at column `x`, row `y` of the frame, in grain.
    #[inline]
    pub fn on(&self, x: usize, y: usize, rgb: [f32; 3]) -> [f32; 3] {
        let (x, y) = ((x as f32 + 0.5) * self.step, (y as f32 + 0.5) * self.step);
        let specks = self.specks(x, y);
        let clumps = self.specks(x / CLUMP + ELSEWHERE[0], y / CLUMP + ELSEWHERE[1]);
        let light = LUMA[0] * rgb[0] + LUMA[1] * rgb[1] + LUMA[2] * rgb[2];
        let shows = self.shows[(light.clamp(0.0, 1.0) * 255.0) as usize];
        std::array::from_fn(|c| {
            rgb[c] * (-shows * (self.fine * specks[c] + self.clumps * clumps[c])).exp()
        })
    }

    /// The tile between its samples.
    #[inline]
    fn specks(&self, x: f32, y: f32) -> [f32; 3] {
        let (x0, y0) = (x as usize, y as usize);
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| &self.tile[(y % SIDE) * SIDE + x % SIDE];
        let (a, b) = (at(x0, y0), at(x0 + 1, y0));
        let (c, d) = (at(x0, y0 + 1), at(x0 + 1, y0 + 1));
        std::array::from_fn(|i| {
            let [a, b, c, d] = [a[i], b[i], c[i], d[i]].map(f32::from);
            let (top, bottom) = (a + (b - a) * tx, c + (d - c) * tx);
            top + (bottom - top) * ty
        })
    }
}

/// The colour layers share most of their grain, and each has some of its own: blue, the
/// fastest layer, the most.
fn tile() -> Tile {
    let fields: Vec<Vec<f32>> = (0..4u64).into_par_iter().map(field).collect();
    let own = [0.35f32, 0.30, 0.55];
    (0..SIDE * SIDE)
        .into_par_iter()
        .map(|i| {
            let mut out = [0i8; 4];
            for c in 0..3 {
                let v = 0.9 * fields[0][i] + own[c] * fields[c + 1][i];
                let v = v / (0.81 + own[c] * own[c]).sqrt();
                out[c] = (v * UNIT).round().clamp(-127.0, 127.0) as i8;
            }
            out
        })
        .collect()
}

/// White noise softened to specks, wrapped round at the edges, mean 0 and deviation 1.
fn field(seed: u64) -> Vec<f32> {
    let noise: Vec<f32> = (0..(SIDE * SIDE) as u64)
        .map(|i| (random(i ^ (seed << 40)) >> 40) as f32 / (1u32 << 23) as f32 - 1.0)
        .collect();
    let reach = (3.0 * SPECK).ceil() as usize;
    let weights: Vec<f32> = (0..=2 * reach)
        .map(|i| (-((i as f32 - reach as f32) / SPECK).powi(2) / 2.0).exp())
        .collect();
    let blur = |src: &[f32], at: fn(usize, usize) -> usize| -> Vec<f32> {
        let one = |i: usize| {
            let (line, along) = (i / SIDE, i % SIDE);
            let near = weights.iter().enumerate();
            near.map(|(d, w)| w * src[at(line, (along + SIDE + d - reach) % SIDE)])
                .sum()
        };
        (0..SIDE * SIDE).into_par_iter().map(one).collect()
    };
    // Each pass also turns the tile on its side, so the second goes the other way.
    let once = blur(&noise, |line, along| line * SIDE + along);
    let out = blur(&once, |line, along| along * SIDE + line);
    let n = out.len() as f32;
    let mean = out.iter().sum::<f32>() / n;
    let spread = (out.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n).sqrt();
    out.into_iter().map(|v| (v - mean) / spread).collect()
}

/// SplitMix64: the same grain in every render.
fn random(i: u64) -> u64 {
    let z = i.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn grain(v: serde_json::Value, long: usize) -> Grain {
        Grain::new(&serde_json::from_value(v).unwrap(), long).unwrap()
    }

    /// A patch `n` x `n` of one grey, in grain.
    fn patch(g: &Grain, n: usize, grey: f32) -> Vec<[f32; 3]> {
        (0..n * n).map(|i| g.on(i % n, i / n, [grey; 3])).collect()
    }

    fn mean(v: impl ExactSizeIterator<Item = f32>) -> f32 {
        let n = v.len() as f32;
        v.sum::<f32>() / n
    }

    fn spread(p: &[[f32; 3]]) -> f32 {
        let m = mean(p.iter().map(|p| p[1]));
        mean(p.iter().map(|p| (p[1] - m).powi(2))).sqrt()
    }

    #[test]
    fn grain_is_strongest_in_the_midtones_and_leaves_the_brightness_alone() {
        let g = grain(json!({ "grain": 40 }), 6000);
        let at = |grey| spread(&patch(&g, 300, grey));
        let (black, mid, light, paper) = (at(0.04), at(0.42), at(0.75), at(0.95));
        assert!(mid > 1.3 * light && light > 2.0 * paper && mid > 8.0 * black);
        assert!((0.01..0.04).contains(&mid), "{mid}");
        let m = mean(patch(&g, 300, 0.42).iter().map(|p| p[1]));
        assert!((m - 0.42).abs() < 0.003, "{m}");
    }

    /// The same frame at 9,504 px averaged down, and at 1,584 px: as rough to the eye.
    #[test]
    fn a_small_picture_has_the_grain_of_the_large_one_seen_from_afar() {
        let v = json!({ "grain": 40 });
        let (large, small) = (grain(v.clone(), 9504), grain(v, 1584));
        let (n, k) = (200, 6);
        let big = patch(&large, n * k, 0.42);
        let shrunk: Vec<[f32; 3]> = (0..n * n)
            .map(|i| {
                let (x, y) = (i % n * k, i / n * k);
                let box_ = (0..k * k).map(|j| big[(y + j / k) * n * k + x + j % k]);
                std::array::from_fn(|c| box_.clone().map(|p| p[c]).sum::<f32>() / (k * k) as f32)
            })
            .collect();
        let (a, b) = (spread(&shrunk), spread(&patch(&small, n, 0.42)));
        assert!((a / b - 1.0).abs() < 0.12, "shrunk {a}, drawn small {b}");
    }

    #[test]
    fn bigger_grain_is_rougher_from_afar() {
        let at = |size| {
            let g = grain(json!({ "grain": 40, "grainSize": size }), 1584);
            spread(&patch(&g, 200, 0.42))
        };
        assert!(at(0) < at(25) && at(25) < at(100));
    }

    #[test]
    fn the_layers_differ_a_little_so_grain_is_nearly_grey() {
        let p = patch(&grain(json!({ "grain": 40 }), 6000), 300, 0.42);
        let m: [f32; 3] = std::array::from_fn(|c| mean(p.iter().map(|p| p[c])));
        let with = |a: usize, b: usize| {
            let both = mean(p.iter().map(|p| (p[a] - m[a]) * (p[b] - m[b])));
            let one = |c: usize| mean(p.iter().map(|p| (p[c] - m[c]).powi(2))).sqrt();
            both / (one(a) * one(b))
        };
        assert!((0.8..0.97).contains(&with(0, 1)), "{}", with(0, 1));
        assert!((0.7..0.97).contains(&with(1, 2)), "{}", with(1, 2));
    }

    /// The tile repeats across a frame; nothing in the picture says so.
    #[test]
    fn the_tile_joins_up() {
        let g = grain(json!({ "grain": 40 }), 6000);
        let seam = SIDE as f32 - 0.5;
        let (before, after) = (g.specks(seam - 0.25, 9.0), g.specks(seam + 0.25, 9.0));
        assert!((before[1] - after[1]).abs() < UNIT, "no jump at the join");
        assert_eq!(g.specks(3.25, 9.0), g.specks(SIDE as f32 + 3.25, 9.0));
    }
}
