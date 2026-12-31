//! One table for everything that happens to a colour once its brightness is known.
//!
//! A pixel's colour here is red's and blue's share of its three channels, which exposure and
//! tone don't change, plus the lightness the tone stage gave it. So the profile's colours,
//! Vibrance, Saturation, HSL, Point Color, Grading and curves are worked out once per render
//! on a grid, and each pixel is one lookup however many of them the Recipe uses.
//!
//! The shares are of square roots, close to how the eye steps, and every colour a camera can
//! see has a place, a stage light's pure blue on the grid's edge. The grid holds the finished
//! colour ([`squash`]ed), so it stays small however far outside the screen's range the camera's
//! own colour was.

use super::tone::grid;
use rayon::prelude::*;

/// Grid points along lightness and along each share. A third of the way along the shares is
/// on the grid, so grey is.
const TONES: usize = 33;
const SHARES: usize = 67;
const _: () = assert!((SHARES - 1).is_multiple_of(3));

/// Light a channel is lifted by before its root is taken: straight through 0, where a channel
/// runs out, and even steps for the eye above it.
const LIFT: f32 = 0.03;
const LIFT_ROOT: f32 = 0.173_205_08;

/// Linear light as the grid holds it; below 0 where the screen can't show it.
fn squash(v: f32) -> f32 {
    ((v.abs() + LIFT).sqrt() - LIFT_ROOT).copysign(v)
}

#[inline]
fn unsquash(v: f32) -> f32 {
    let root = v.max(0.0) + LIFT_ROOT;
    root * root - LIFT
}

pub struct Table {
    cells: Vec<[f32; 4]>,
}

impl Table {
    /// `color` gives the finished linear colour of a lightness (0..1 of L*) and a linear
    /// colour of any brightness.
    pub fn build(color: impl Fn(f32, [f32; 3]) -> [f32; 3] + Sync) -> Self {
        let mut cells = vec![[0f32; 4]; TONES * SHARES * SHARES];
        cells
            .par_chunks_mut(SHARES * SHARES)
            .enumerate()
            .for_each(|(t, plane)| {
                let tone = t as f32 / (TONES - 1) as f32;
                for (i, cell) in plane.iter_mut().enumerate() {
                    let (r, b) = (i / SHARES, i % SHARES);
                    // Past green's 0 only the corners of the cells it runs through are read.
                    if r + b > SHARES + 1 {
                        continue;
                    }
                    let green = (SHARES - 1).saturating_sub(r + b);
                    let light = [r, green, b].map(|v| (v as f32 / (SHARES - 1) as f32).powi(2));
                    let [r, g, b] = color(tone, light).map(squash);
                    *cell = [r, g, b, 0.0];
                }
            });
        Table { cells }
    }

    /// The finished linear colours of lightnesses (0..1) and linear colours by channel (each
    /// above zero).
    #[inline]
    pub fn run<const N: usize>(&self, tones: &[f32; N], rgb: &[[f32; N]; 3]) -> [[f32; 3]; N] {
        let [r, g, b]: [[f32; N]; 3] = rgb.map(|c| c.map(f32::sqrt));
        let share = |c: [f32; N]| -> [f32; N] {
            std::array::from_fn(|i| c[i] * ((SHARES - 1) as f32 / (r[i] + g[i] + b[i])))
        };
        let ((t, ft), (r, fr), (b, fb)) = (
            grid(tones.map(|v| v * (TONES - 1) as f32), TONES),
            grid(share(r), SHARES),
            grid(share(b), SHARES),
        );
        std::array::from_fn(|i| {
            let [r, g, b, _] = self.mix(
                (t[i] * SHARES + r[i]) * SHARES + b[i],
                [ft[i], fr[i], fb[i]],
            );
            [r, g, b].map(unsquash)
        })
    }

    /// The cell that starts at grid point `at`, mixed by how far into it a colour falls.
    #[inline]
    fn mix(&self, at: usize, [ft, fr, fb]: [f32; 3]) -> [f32; 4] {
        // One bounds check for the eight corners.
        let c = &self.cells[at..at + SHARES * SHARES + SHARES + 2];
        let mix = |a: [f32; 4], b: [f32; 4], f: f32| -> [f32; 4] {
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f)
        };
        let face = |o: usize| {
            mix(
                mix(c[o], c[o + 1], fb),
                mix(c[o + SHARES], c[o + SHARES + 1], fb),
                fr,
            )
        };
        mix(face(0), face(SHARES * SHARES), ft)
    }
}
