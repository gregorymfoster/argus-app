//! Brightness: what each part of the frame counts as (highlight or shadow), and the curve
//! that turns scene light into lightness.
//!
//! Highlights and Shadows look at the neighbourhood, not the pixel, so a dark hair against
//! the sky isn't lifted like a shadow and texture survives a strong setting. The
//! neighbourhood is a guided filter (He, Sun and Tang 2013) worked out on a small copy of the
//! whole frame and applied at any size (He and Sun 2015), so a drag preview, the export and a
//! zoomed tile of the same Photo all agree.

use crate::masks::refine::box_blur;
use crate::pipeline::resize_area;
use crate::{Orientation, RawPhoto};

/// Long edge of the small copy.
const EDGE: usize = 192;
/// Radius of the neighbourhood on it: a sixteenth of the long edge.
const RADIUS: usize = EDGE / 16;
/// How strong an edge must be to be kept, in stops squared.
const EDGE_STOPS2: f32 = 0.4;
/// Light added everywhere before the logarithm: the darkest step that counts.
pub const FLOOR: f32 = 1.0 / 4096.0;

/// A small copy of the whole frame, in the same linear colour as the image it stands for.
#[derive(Clone, Default)]
pub struct Thumb {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<f32>,
}

impl Thumb {
    pub fn of(rgb: &[f32], w: usize, h: usize) -> Self {
        let (rgb, width, height) = match w.max(h) > EDGE {
            true => resize_area(rgb, w, h, EDGE),
            false => (rgb.to_vec(), w, h),
        };
        Thumb { width, height, rgb }
    }

    /// Of a picture that is already rendered (a JPEG).
    pub fn of_picture(img: &image::DynamicImage) -> Self {
        let small = img.thumbnail(EDGE as u32, EDGE as u32).to_rgb8();
        Thumb {
            width: small.width() as usize,
            height: small.height() as usize,
            rgb: small
                .into_raw()
                .into_iter()
                .map(|v| crate::pipeline::srgb_decode(v as f32 / 255.0))
                .collect(),
        }
    }

    pub fn oriented(&self, o: Orientation) -> Self {
        let (rgb, width, height) =
            crate::pipeline::orient_pixels(self.rgb.clone(), self.width, self.height, o);
        Thumb { width, height, rgb }
    }
}

/// The brightness of each pixel's surroundings, in stops, from the pixel's own.
pub struct Surround {
    width: usize,
    height: usize,
    /// Slope and offset of the guided filter: surroundings = slope * stops + offset.
    lines: Vec<[f32; 2]>,
}

impl Surround {
    /// From the stops of a [`Thumb`]'s pixels.
    pub fn new(stops: &[f32], w: usize, h: usize) -> Self {
        let r = (w.max(h) * RADIUS / EDGE).max(1);
        let mean = box_blur(stops, w, h, r);
        let square: Vec<f32> = stops.iter().map(|v| v * v).collect();
        let square = box_blur(&square, w, h, r);
        let (slope, offset): (Vec<f32>, Vec<f32>) = mean
            .iter()
            .zip(&square)
            .map(|(m, s)| {
                let var = (s - m * m).max(0.0);
                let a = var / (var + EDGE_STOPS2);
                (a, m - a * m)
            })
            .unzip();
        let (slope, offset) = (box_blur(&slope, w, h, r), box_blur(&offset, w, h, r));
        Surround {
            width: w,
            height: h,
            lines: slope.into_iter().zip(offset).map(|(a, b)| [a, b]).collect(),
        }
    }

    /// The filter along one row of an image, `y` in 0..1 of the frame's height.
    pub fn row(&self, y: f32) -> SurroundRow {
        let (y0, y1, f) = between(y, self.height);
        let row = |y: usize| &self.lines[y * self.width..(y + 1) * self.width];
        let mut line = [[0f32; 2]; EDGE + 1];
        for ((o, a), b) in line.iter_mut().zip(row(y0)).zip(row(y1)) {
            *o = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
        }
        line[self.width] = line[self.width - 1];
        SurroundRow {
            line,
            width: self.width,
        }
    }
}

pub struct SurroundRow {
    /// The last one twice, so every pixel has a next.
    line: [[f32; 2]; EDGE + 1],
    width: usize,
}

impl SurroundRow {
    /// Brightness of the surroundings of pixels of `stops` at `x`, 0..1 of the width.
    #[inline]
    pub fn run<const N: usize>(&self, x: [f32; N], stops: &[f32; N]) -> [f32; N] {
        let (at, f) = grid(x.map(|x| x * self.width as f32 - 0.5), self.width + 1);
        std::array::from_fn(|i| {
            let (a, b) = (self.line[at[i]], self.line[at[i] + 1]);
            (a[0] + (b[0] - a[0]) * f[i]) * stops[i] + a[1] + (b[1] - a[1]) * f[i]
        })
    }
}

/// The two samples around `v` (0..1 along `n` pixels) and how far past the first it is.
fn between(v: f32, n: usize) -> (usize, usize, f32) {
    let v = (v * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
    let i = v as usize;
    (i, (i + 1).min(n - 1), v - i as f32)
}

/// Where values fall on a grid of `n` points (2 or more): the point before each, which always
/// has one after it, and how far past it.
#[inline]
pub fn grid<const N: usize>(v: [f32; N], n: usize) -> ([usize; N], [f32; N]) {
    let v = v.map(|v| v.clamp(0.0, (n - 1) as f32));
    let i = v.map(|v| (v as i32).min(n as i32 - 2));
    (
        i.map(|i| i as usize),
        std::array::from_fn(|k| v[k] - i[k] as f32),
    )
}

/// log2 of a number above zero, right to 0.00002, without the call that keeps the compiler
/// from working out several pixels at once.
#[inline]
pub fn log2(v: f32) -> f32 {
    let bits = v.to_bits();
    let octave = ((bits >> 23) as i32 - 127) as f32;
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    // Exact at 1 and 2, so one octave joins the next.
    let bend = ((0.044_004_69 * m - 0.278_328_41) * m + 0.690_672_62) * m - 0.898_089_2;
    octave + (m - 1.0) * (1.0 + (m - 2.0) * bend)
}

/// A function of stops as a lookup table.
pub struct Curve {
    /// Its value at each step, and the way to the next.
    steps: Box<[[f32; 2]; Curve::STEPS]>,
}

impl Curve {
    const LO: f32 = -12.0;
    const HI: f32 = 4.0;
    const STEPS: usize = 1024;

    pub fn new(f: impl Fn(f32) -> f32) -> Self {
        Self::through(&Self::sample(f))
    }

    fn sample(f: impl Fn(f32) -> f32) -> Vec<f32> {
        let step = (Self::HI - Self::LO) / Self::STEPS as f32;
        (0..=Self::STEPS)
            .map(|i| f(Self::LO + i as f32 * step))
            .collect()
    }

    fn through(values: &[f32]) -> Self {
        let mut steps = Box::new([[0.0; 2]; Self::STEPS]);
        for (s, v) in steps.iter_mut().zip(values.windows(2)) {
            *s = [v[0], v[1] - v[0]];
        }
        Curve { steps }
    }

    /// The same, but never falling, so no slider can turn tones upside down.
    pub fn rising(f: impl Fn(f32) -> f32) -> Self {
        let mut values = Self::sample(f);
        crate::color::monotone(&mut values);
        Self::through(&values)
    }

    #[inline]
    pub fn run<const N: usize>(&self, stops: [f32; N]) -> [f32; N] {
        let scale = Self::STEPS as f32 / (Self::HI - Self::LO);
        let (at, f) = grid(stops.map(|s| (s - Self::LO) * scale), Self::STEPS + 1);
        std::array::from_fn(|i| {
            let [v, d] = self.steps[at[i] % Self::STEPS];
            v + d * f[i]
        })
    }

    /// The stops at which a rising curve reaches `value`, or comes closest to it.
    pub fn stops_at(&self, value: f32) -> f32 {
        let [last, rise] = self.steps[Self::STEPS - 1];
        let value = value.min(last + rise);
        let i = self.steps.partition_point(|s| s[0] < value).max(1) - 1;
        let [v, d] = self.steps[i];
        let f = if d > 0.0 {
            ((value - v) / d).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self::LO + (i as f32 + f) * (Self::HI - Self::LO) / Self::STEPS as f32
    }
}

/// A [`Thumb`] straight from the RAW's samples (a few hundred of the ones each of its pixels
/// covers), white-balanced as shot: every size and tile of a Photo then shares one.
pub fn thumb_of_raw(raw: &RawPhoto) -> Thumb {
    let (cx, cy, cw, ch) = raw.crop;
    let s = (cw.max(ch) as f32 / EDGE as f32).max(2.0);
    let (w, h) = (
        ((cw as f32 / s).round() as usize).max(1),
        ((ch as f32 / s).round() as usize).max(1),
    );
    let g = if raw.wb[1] > 0.0 { raw.wb[1] } else { 1.0 };
    let gain = raw.wb.map(|v| v / g);
    let scale: [f32; 4] = std::array::from_fn(|i| 1.0 / (raw.white[i] - raw.black[i]).max(1.0));
    // Every `step`th 2x2 quad, so a 61 MP frame reads about 1 in 9 of its samples.
    let step = ((s / 2.0 / 8.0) as usize).max(1);
    let mut rgb = vec![0f32; w * h * 3];
    use rayon::prelude::*;
    rgb.par_chunks_mut(w * 3).enumerate().for_each(|(ty, row)| {
        let span = |t: usize, n: usize, full: usize| {
            (t * (full / 2) / n)..((t + 1) * (full / 2) / n).max(t * (full / 2) / n + 1)
        };
        for (tx, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let (mut sum, mut n) = ([0f32; 3], [0f32; 3]);
            for qy in span(ty, h, ch).step_by(step) {
                for qx in span(tx, w, cw).step_by(step) {
                    for (k, (black, scale)) in raw.black.iter().zip(&scale).enumerate() {
                        let (dy, dx) = (k >> 1, k & 1);
                        let i = (cy + qy * 2 + dy) * raw.sensor_width + cx + qx * 2 + dx;
                        let c = (raw.cfa[dy][dx] as usize).min(2);
                        let v = (raw.mosaic[i] as f32 - black) * scale;
                        sum[c] += (v * gain[c]).min(1.0);
                        n[c] += 1.0;
                    }
                }
            }
            for c in 0..3 {
                out[c] = sum[c] / n[c].max(1.0);
            }
        }
    });
    Thumb {
        width: w,
        height: h,
        rgb,
    }
}
