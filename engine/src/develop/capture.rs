//! What every RAW gets before colour and tone: its colour noise out and its fine detail back.
//!
//! Lightroom starts a RAW at Color noise 25 and Sharpening 40, and Greg leaves both alone (19
//! of 20 edits), so they are part of this rendering and Argus's own sliders start from there.
//! Next to his finished pictures ours had 4 times the colour speckle at ISO 3200 and up, and
//! two thirds of the finest detail (docs/research/lightroom-gap.md). Both run once per image,
//! ahead of the sliders, so dragging one costs nothing extra.
//!
//! [`quiet`] leaves brightness as it is and smooths the two colour differences. They are split
//! into sizes, from single pixels to blotches [`LEVELS`] doublings wide, and in each a patch
//! that holds no more colour than noise would is flattened while anything stronger stays, so
//! lips, neon and leaves keep their edges. How much noise there is comes from the picture
//! itself, so a clean ISO 100 frame hardly changes and no camera needs a table.

use crate::effects::Kernel;
use rayon::prelude::*;

/// Sizes the colour differences are split into: speckle one pixel wide to blotches 32 wide.
const LEVELS: usize = 5;
/// Noise shrinks at least this much from one size to the next. Colour that fades slower is
/// the picture's own.
const FALL: [f32; LEVELS] = [1.0, 0.75, 0.55, 0.5, 0.5];
/// Colour is noise up to this many times the noise's width.
const NOISE_WIDTHS: f32 = 1.6;
/// Rows worked on together.
const BAND: usize = 32;
/// Rows and columns either side that decide whether a spot stands out of the noise.
const NEAR: usize = 2;

/// Sharpening: how much, how many pixels wide, and the brightness (a square root) under
/// which it fades so the grain in shadows stays soft.
const AMOUNT: f32 = 0.67;
const WIDTH: f32 = 1.0;
const FADE: f32 = 0.06;

/// Brightness, and red's and blue's distance from it.
struct Plane {
    w: usize,
    h: usize,
    l: Vec<f32>,
    c: [Vec<f32>; 2],
}

/// Brightness and the colour differences of one pixel.
#[inline]
fn split(p: &[f32]) -> (f32, f32, f32) {
    let l = 0.25 * (p[0] + 2.0 * p[1] + p[2]);
    (l, p[0] - l, p[2] - l)
}

#[inline]
fn joined(l: f32, r: f32, b: f32) -> [f32; 3] {
    [l + r, l - 0.5 * (r + b), l + b]
}

/// Take the colour noise out of a linear camera image (`w * h * 3`). `full`: it has a pixel
/// for every one of the sensor's, which sees red and blue at every other one at best, so the
/// finest colour in it was made up between them and goes.
pub fn quiet(rgb: &mut [f32], w: usize, h: usize, full: bool) {
    if w.min(h) < 16 {
        return;
    }
    let at = match full {
        true => Plane::half_of(rgb, w, h),
        false => Plane::of(rgb, w, h),
    };
    let clean = at.cleaned(0, None);
    if !full {
        rgb.par_chunks_mut(w * 3)
            .zip(clean[0].par_chunks(w).zip(clean[1].par_chunks(w)))
            .for_each(|(row, (r, b))| {
                for (p, (r, b)) in row.as_chunks_mut::<3>().0.iter_mut().zip(r.iter().zip(b)) {
                    *p = joined(split(p).0, *r, *b);
                }
            });
        return;
    }
    rgb.par_chunks_mut(w * 3).enumerate().for_each_init(
        || (vec![0.0; w], Spread::new(w)),
        |(l, s), (y, row)| {
            let px = row.as_chunks_mut::<3>().0;
            l.iter_mut().zip(&*px).for_each(|(l, p)| *l = split(p).0);
            s.row(&at, &clean, l, y);
            let [r, b] = &s.clean;
            for ((p, l), (r, b)) in px.iter_mut().zip(&*l).zip(r.iter().zip(b)) {
                *p = joined(*l, *r, *b);
            }
        },
    );
}

impl Plane {
    fn empty(w: usize, h: usize) -> Plane {
        let of = || vec![0.0; w * h];
        Plane {
            w,
            h,
            l: of(),
            c: [of(), of()],
        }
    }

    /// Fill each row: `f(y, brightness, red, blue)`.
    fn fill(mut self, f: impl Fn(usize, &mut [f32], &mut [f32], &mut [f32]) + Sync) -> Plane {
        let [r, b] = &mut self.c;
        self.l
            .par_chunks_mut(self.w)
            .zip(r.par_chunks_mut(self.w).zip(b.par_chunks_mut(self.w)))
            .enumerate()
            .for_each(|(y, (l, (r, b)))| f(y, l, r, b));
        self
    }

    fn of(rgb: &[f32], w: usize, h: usize) -> Plane {
        Plane::empty(w, h).fill(|y, l, r, b| {
            let px = rgb[y * w * 3..][..w * 3].as_chunks::<3>().0;
            for (((p, l), r), b) in px.iter().zip(l).zip(r).zip(b) {
                (*l, *r, *b) = split(p);
            }
        })
    }

    /// The image at half its size.
    fn half_of(rgb: &[f32], w: usize, h: usize) -> Plane {
        Plane::empty(w.div_ceil(2), h.div_ceil(2)).fill(|y, l, r, b| {
            let line = |y: usize| rgb[y.min(h - 1) * w * 3..][..w * 3].as_chunks::<3>().0;
            let (one, two) = (line(2 * y), line(2 * y + 1));
            for (x, ((l, r), b)) in l.iter_mut().zip(r).zip(b).enumerate() {
                let (i, j) = (2 * x, (2 * x + 1).min(w - 1));
                let p: [f32; 3] =
                    std::array::from_fn(|c| 0.25 * (one[i][c] + one[j][c] + two[i][c] + two[j][c]));
                (*l, *r, *b) = split(&p);
            }
        })
    }

    fn halved(&self) -> Plane {
        let (w, h) = (self.w, self.h);
        let mean = |v: &[f32], y: usize, out: &mut [f32]| {
            let line = |y: usize| &v[y.min(h - 1) * w..][..w];
            let (one, two) = (line(2 * y), line(2 * y + 1));
            let pairs = one.as_chunks::<2>().0.iter().zip(two.as_chunks::<2>().0);
            for (o, (a, b)) in out.iter_mut().zip(pairs) {
                *o = 0.25 * (a[0] + a[1] + b[0] + b[1]);
            }
            if w % 2 == 1 {
                out[w / 2] = 0.5 * (one[w - 1] + two[w - 1]);
            }
        };
        Plane::empty(w.div_ceil(2), h.div_ceil(2)).fill(|y, l, r, b| {
            mean(&self.l, y, l);
            mean(&self.c[0], y, r);
            mean(&self.c[1], y, b);
        })
    }

    /// The colour differences without their noise, from this size up. `finer` is the noise
    /// one size down.
    fn cleaned(&self, level: usize, finer: Option<&Noise>) -> [Vec<f32>; 2] {
        let (w, h) = (self.w, self.h);
        if level == LEVELS || w.min(h) < 16 {
            return self.c.clone();
        }
        let half = self.halved();
        let noise = Noise::of(self, &half, finer.map(|n| (n, FALL[level])));
        let clean = half.cleaned(level + 1, Some(&noise));
        let mut out = [vec![0.0; w * h], vec![0.0; w * h]];
        let [r, b] = &mut out;
        r.par_chunks_mut(w * BAND)
            .zip(b.par_chunks_mut(w * BAND))
            .enumerate()
            .for_each(|(k, (r, b))| self.clean_band(k * BAND, &half, &clean, &noise, r, b));
        out
    }

    /// [`Plane::cleaned`] for the rows from `top`.
    fn clean_band(
        &self,
        top: usize,
        half: &Plane,
        clean: &[Vec<f32>; 2],
        noise: &Noise,
        r: &mut [f32],
        b: &mut [f32],
    ) {
        let w = self.w;
        // The last rows seen, a ring: the colour this size adds to the next one up, and how
        // far that stands out of the noise, summed along the row.
        const RING: usize = 2 * NEAR + 1;
        let mut ring: [(Spread, Vec<f32>); RING] =
            std::array::from_fn(|_| (Spread::new(w), vec![0.0; w]));
        let mut raw = vec![0.0; w + 2 * NEAR];
        let mut read = |y: usize, (s, stand): &mut (Spread, Vec<f32>)| {
            let l = &self.l[y * w..][..w];
            s.row(half, clean, l, y);
            let [cr, cb] = &mut s.coarse;
            let own = self.c[0][y * w..][..w].iter().zip(&self.c[1][y * w..][..w]);
            let far = l.iter().zip(&s.l);
            let to = raw[NEAR..].iter_mut();
            for ((((cr, cb), (r, b)), (l, c)), o) in cr.iter_mut().zip(cb).zip(own).zip(far).zip(to)
            {
                (*cr, *cb) = (r - *cr, b - *cb);
                // Beside a light, the dark side answers to its own, smaller noise.
                *o = noise.stands(*cr, *cb, l.min(*c));
            }
            for i in 0..NEAR {
                raw[i] = raw[NEAR];
                raw[w + NEAR + i] = raw[w + NEAR - 1];
            }
            for (o, v) in stand.iter_mut().zip(raw.windows(RING)) {
                *o = v.iter().sum();
            }
        };
        let row = |y: isize| y.clamp(0, self.h as isize - 1) as usize;
        let slot = |y: isize| y.rem_euclid(RING as isize) as usize;
        let (first, near) = (top as isize, NEAR as isize);
        for y in first - near..first + near {
            read(row(y), &mut ring[slot(y)]);
        }
        let cut = NOISE_WIDTHS * NOISE_WIDTHS * (RING * RING) as f32;
        for (k, (r, b)) in r.chunks_mut(w).zip(b.chunks_mut(w)).enumerate() {
            let y = first + k as isize;
            read(row(y + near), &mut ring[slot(y + near)]);
            let s = &ring[slot(y)].0;
            for x in 0..w {
                let stand: f32 = ring.iter().map(|(_, v)| v[x]).sum();
                let keep = (1.0 - cut / stand.max(1e-6)).max(0.0);
                r[x] = s.clean[0][x] + keep * s.coarse[0][x];
                b[x] = s.clean[1][x] + keep * s.coarse[1][x];
            }
        }
    }
}

/// One row of a half-size image back at full size. Pixels blend with their neighbours that
/// are as bright as they are, so a lamp's colour doesn't spill into the dark beside it, and
/// the colour follows the pixel's own light: a brighter patch of one colour has more red and
/// blue in it, and that isn't noise.
struct Spread {
    l: Vec<f32>,
    /// The half-size image's colour differences.
    coarse: [Vec<f32>; 2],
    /// The same without their noise.
    clean: [Vec<f32>; 2],
    /// The two half-size rows either side, with a pixel to spare at both ends.
    rows: [[Vec<f32>; 5]; 2],
}

impl Spread {
    fn new(w: usize) -> Self {
        let of = || vec![0.0; w];
        let wide = || vec![0.0; w.div_ceil(2) + 2];
        Spread {
            l: of(),
            coarse: [of(), of()],
            clean: [of(), of()],
            rows: std::array::from_fn(|_| std::array::from_fn(|_| wide())),
        }
    }

    /// Row `y`, whose brightness is `l`.
    fn row(&mut self, half: &Plane, clean: &[Vec<f32>; 2], l: &[f32], y: usize) {
        let (n, own) = (half.w, y / 2);
        let next = match y % 2 {
            0 => own.saturating_sub(1),
            _ => (own + 1).min(half.h - 1),
        };
        for (rows, y) in self.rows.iter_mut().zip([own, next]) {
            let from = [&half.l, &half.c[0], &half.c[1], &clean[0], &clean[1]];
            for (row, v) in rows.iter_mut().zip(from) {
                let v = &v[y * n..][..n];
                row[1..=n].copy_from_slice(v);
                (row[0], row[n + 1]) = (v[0], v[n - 1]);
            }
        }
        self.every_other(l, 0);
        self.every_other(l, 1);
    }

    /// The even or the odd pixels: the neighbour in the half-size row is on their own side.
    fn every_other(&mut self, l: &[f32], odd: usize) {
        const N: usize = 8;
        let count = (l.len() + 1 - odd) / 2;
        let mut i = 0;
        while i < count {
            // The last block may overlap the one before, and a tiny row is padded.
            let at = i.min(count.saturating_sub(N));
            let have = N.min(count);
            let mut here = [0.0; N];
            for (k, v) in here[..have].iter_mut().enumerate() {
                *v = l[2 * (at + k) + odd];
            }
            let mut all = [0.0f32; N];
            let mut sum = [[0.0f32; N]; 5];
            for (row, ky) in self.rows.iter().zip([0.75, 0.25]) {
                for (side, kx) in [(1, 0.75), (2 * odd, 0.25)] {
                    let from = at + side;
                    let mut v = [[0.0f32; N]; 5];
                    for (v, row) in v.iter_mut().zip(row) {
                        v[..have].copy_from_slice(&row[from..from + have]);
                    }
                    let mut weight = [0.0f32; N];
                    for k in 0..N {
                        let (a, b) = (here[k], v[0][k]);
                        let both = a.abs() + b.abs() + 1e-3;
                        let (both, gap) = (both * both, (a - b) * (a - b));
                        weight[k] = kx * ky * both / (0.03 * both + gap);
                        all[k] += weight[k];
                    }
                    for (sum, v) in sum.iter_mut().zip(&v) {
                        for k in 0..N {
                            sum[k] += weight[k] * v[k];
                        }
                    }
                }
            }
            let mut shade = [0.0f32; N];
            for k in 0..N {
                let c = sum[0][k] / all[k];
                sum[0][k] = c;
                shade[k] = (here[k] / c.max(1e-4)).clamp(0.0, 2.0) / all[k];
            }
            let [_, colours @ ..] = &mut sum;
            for c in colours {
                for k in 0..N {
                    c[k] *= shade[k];
                }
            }
            let [coarse, clean] = [&mut self.coarse, &mut self.clean];
            let [r, b] = coarse;
            let [cr, cb] = clean;
            for (to, from) in [&mut self.l, r, b, cr, cb].into_iter().zip(&sum) {
                for (k, v) in from[..have].iter().enumerate() {
                    to[2 * (at + k) + odd] = *v;
                }
            }
            i += N;
        }
    }
}

/// The colour noise at one size: its variance in red and blue is `still + light * brightness`,
/// what the sensor adds in the dark and what the light itself brings.
#[derive(Clone, Copy, Debug)]
struct Noise {
    still: [f32; 2],
    light: [f32; 2],
}

/// Brightness steps the noise is read in.
const TONES: usize = 12;
/// Shares of the rows read at the same time. Fixed, so every machine adds up alike.
const PARTS: usize = 16;

impl Noise {
    /// Read off the picture: some of any frame is plain, so the smallest quarter of the colour
    /// at this size is noise. `finer` caps it at a share of the size before.
    fn of(at: &Plane, half: &Plane, finer: Option<(&Noise, f32)>) -> Self {
        let rows = (200_000 / at.w).clamp(16, at.h);
        // On every core: on one, this held the others up for 19 ms each time a photo opened.
        let parts: Vec<_> = (0..PARTS)
            .into_par_iter()
            .map(|part| {
                let mut seen: [[Vec<f32>; 2]; TONES] = Default::default();
                let mut light = [0.0f32; TONES];
                let mut s = Spread::new(at.w);
                for k in (part..rows).step_by(PARTS) {
                    let y = k * at.h / rows;
                    s.row(half, &half.c, &at.l[y * at.w..][..at.w], y);
                    for x in 0..at.w {
                        let l = s.l[x].clamp(0.0, 1.0);
                        let i = (l.sqrt() * TONES as f32).min(TONES as f32 - 1.0) as usize;
                        light[i] += l;
                        let off = |c: usize| (at.c[c][y * at.w + x] - s.coarse[c][x]).abs();
                        seen[i][0].push(off(0));
                        seen[i][1].push(off(1));
                    }
                }
                (seen, light)
            })
            .collect();
        // (brightness, variance in red and blue, how many): a quarter of a bell curve lies
        // within 0.3186 of its width. The brightest are blown out: no noise, no colour.
        let read: Vec<(f32, [f32; 2], f32)> = (0..TONES - 1)
            .into_par_iter()
            .filter_map(|i| {
                let n: usize = parts.iter().map(|(seen, _)| seen[i][0].len()).sum();
                if n < 200 {
                    return None;
                }
                let light: f32 = parts.iter().map(|(_, light)| light[i]).sum();
                let var = [0, 1].map(|c| {
                    let all: Vec<&[f32]> = parts.iter().map(|(seen, _)| &seen[i][c][..]).collect();
                    let mut all = all.concat();
                    let q = *all.select_nth_unstable_by(n / 4, f32::total_cmp).1 / 0.3186;
                    (q * q).max(1e-12)
                });
                (var[0].min(var[1]) > 1e-12).then_some((light / n as f32, var, n as f32))
            })
            .collect();
        match finer {
            None => Noise::through(&read),
            Some((finer, fall)) => {
                // The same noise, only smaller: by the middle of what the tones say.
                let share = |c: usize| {
                    let mut s: Vec<f32> = read
                        .iter()
                        .map(|(l, var, _)| var[c] / finer.variance(c, *l))
                        .collect();
                    s.sort_by(f32::total_cmp);
                    let middle = s.get(s.len() / 2).copied().unwrap_or(0.0);
                    middle.min(fall * fall)
                };
                let k = [share(0), share(1)];
                Noise {
                    still: std::array::from_fn(|c| finer.still[c] * k[c]),
                    light: std::array::from_fn(|c| finer.light[c] * k[c]),
                }
            }
        }
    }

    /// The straight lines nearest the variances read, by their share of each.
    fn through(read: &[(f32, [f32; 2], f32)]) -> Self {
        let mut noise = Noise {
            still: [1e-12; 2],
            light: [0.0; 2],
        };
        for c in 0..2 {
            let [mut uu, mut uv, mut vv, mut u1, mut v1] = [0.0f64; 5];
            for (l, var, n) in read {
                let (u, v, n) = (1.0 / var[c] as f64, *l as f64 / var[c] as f64, *n as f64);
                uu += n * u * u;
                uv += n * u * v;
                vv += n * v * v;
                u1 += n * u;
                v1 += n * v;
            }
            let det = uu * vv - uv * uv;
            let (still, light) = match det > 1e-9 * uu * vv {
                true => ((u1 * vv - v1 * uv) / det, (v1 * uu - u1 * uv) / det),
                false => (u1 / uu.max(1e-30), 0.0),
            };
            let (still, light) = match (still < 0.0, light < 0.0) {
                (true, _) => (0.0, v1 / vv.max(1e-30)),
                (_, true) => (u1 / uu.max(1e-30), 0.0),
                _ => (still, light),
            };
            noise.still[c] = (still as f32).max(1e-12);
            noise.light[c] = light as f32;
        }
        noise
    }

    #[inline]
    fn variance(&self, c: usize, l: f32) -> f32 {
        self.still[c] + self.light[c] * l.max(0.0)
    }

    /// How far a colour difference stands out of the noise, squared: 1 is what noise does.
    #[inline]
    fn stands(&self, r: f32, b: f32, l: f32) -> f32 {
        0.5 * (r * r / self.variance(0, l) + b * b / self.variance(1, l))
    }
}

/// Sharpen a linear camera image: brightness is pushed away from its surroundings about a
/// pixel wide, as the eye counts it (a square root), all channels together so colours hold.
/// In place, a band of rows at a time: a full-size frame is 700 MB, and this was a second one.
pub fn crisp(rgb: &mut [f32], w: usize, h: usize) {
    let mut light = vec![0.0f32; w * h];
    light
        .par_chunks_mut(w)
        .zip(rgb.par_chunks(w * 3))
        .for_each(|(l, px)| {
            for (l, p) in l.iter_mut().zip(px.as_chunks::<3>().0) {
                *l = split(p).0.max(0.0).sqrt();
            }
        });
    let kernel = Kernel::new(WIDTH);
    let reach = kernel.reach();
    rgb.par_chunks_mut(w * 3 * BAND).enumerate().for_each_init(
        || (vec![0.0; (BAND + 2 * reach) * w], vec![0.0; w]),
        |(along, around), (band, rows)| {
            let top = band * BAND;
            let line = |y: usize| &light[y * w..][..w];
            for (i, out) in along.chunks_mut(w).enumerate() {
                kernel.along(line((top + i).saturating_sub(reach).min(h - 1)), out);
            }
            for (i, px) in rows.chunks_mut(w * 3).enumerate() {
                let near = |d: isize| &along[(i + reach).strict_add_signed(d) * w..][..w];
                kernel.across(near, around);
                let light = line(top + i).iter().zip(&*around);
                for (p, (l, a)) in px.as_chunks_mut::<3>().0.iter_mut().zip(light) {
                    let k = (1.0 + 2.0 * AMOUNT * (l - a) / (l + FADE)).clamp(0.25, 3.0);
                    *p = p.map(|v| v * k);
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 160;
    const H: usize = 120;

    /// An image from a colour per pixel, with sensor noise: more of it where it's bright.
    fn scene(noise: f32, at: impl Fn(usize, usize) -> [f32; 3]) -> Vec<f32> {
        let mut seed = 7u32;
        let mut bell = || {
            let mut sum = 0.0;
            for _ in 0..12 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                sum += (seed >> 8) as f32 / (1 << 24) as f32;
            }
            sum - 6.0
        };
        let px = (0..W * H).flat_map(|i| at(i % W, i / W));
        px.map(|v| v + noise * (0.02 + v).sqrt() * bell()).collect()
    }

    fn quieted(rgb: &[f32], full: bool) -> Vec<f32> {
        let mut out = rgb.to_vec();
        quiet(&mut out, W, H, full);
        out
    }

    /// How far red and blue are from `like`'s, on average, where `on` says so.
    fn colour_off(rgb: &[f32], like: &[f32], on: impl Fn(usize, usize) -> bool) -> f32 {
        let (mut sum, mut n) = (0.0, 0.0);
        for (i, (p, q)) in rgb.chunks(3).zip(like.chunks(3)).enumerate() {
            if on(i % W, i / W) {
                let ((_, r, b), (_, r0, b0)) = (split(p), split(q));
                sum += (r - r0).powi(2) + (b - b0).powi(2);
                n += 2.0;
            }
        }
        (sum / n as f32).sqrt()
    }

    #[test]
    fn colour_noise_goes_and_brightness_stays() {
        let grey = |_, _| [0.2, 0.2, 0.2];
        let (noisy, truth) = (scene(0.05, grey), scene(0.0, grey));
        for full in [false, true] {
            let out = quieted(&noisy, full);
            let [before, after] = [&noisy, &out].map(|v| colour_off(v, &truth, |_, _| true));
            assert!(after < 0.2 * before, "full {full}: {before} to {after}");
            for (p, q) in out.chunks(3).zip(noisy.chunks(3)) {
                assert!((split(p).0 - split(q).0).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn colour_edges_hold_through_the_noise() {
        // Lips on skin, two pixels off the line and as bright: only colour tells them apart.
        let lips = |x, _| match x < W / 2 {
            true => [0.40, 0.18, 0.16],
            false => [0.25, 0.23, 0.21],
        };
        let (noisy, truth) = (scene(0.03, lips), scene(0.0, lips));
        for full in [false, true] {
            let near = |x: usize, _| (2..5).contains(&x.abs_diff(W / 2));
            let off = colour_off(&quieted(&noisy, full), &truth, near);
            assert!(off < 0.012, "full {full}: {off}, the step is 0.1");
        }
    }

    #[test]
    fn a_clean_picture_is_left_alone() {
        // A striped shirt against a wall: detail, and hardly any noise to take out. (A frame
        // with nothing plain in it reads as noise, so the finest colour in one softens.)
        let shirt = |x: usize, y: usize| {
            let l = 0.1 + 0.4 * y as f32 / H as f32;
            match (x > 100, x / 3 % 2) {
                (true, 0) => [l * 1.3, l, l * 0.7],
                (true, _) => [l * 0.8, l, l * 1.2],
                _ => [l, l, l],
            }
        };
        let clean = scene(0.002, shirt);
        let on = |x: usize, _| x > 102;
        let off = colour_off(&quieted(&clean, false), &clean, on);
        assert!(off < 0.01, "{off}, the stripes are 0.15 apart");
    }

    #[test]
    fn a_light_does_not_glow_into_the_dark() {
        let lamp = |x: usize, _| match x < 40 {
            true => [1.0, 0.6, 0.2],
            false => [0.01, 0.01, 0.01],
        };
        let (noisy, truth) = (scene(0.03, lamp), scene(0.0, lamp));
        for full in [false, true] {
            let off = colour_off(&quieted(&noisy, full), &truth, |x, _| (42..60).contains(&x));
            assert!(off < 0.004, "full {full}: {off}, the lamp's is 0.4");
        }
    }

    #[test]
    fn a_blown_out_sky_does_not_hide_the_noise() {
        // Clipped pixels have no noise at all, which once passed for the whole picture's.
        let window = |x: usize, _| [if x < 50 { 1.0 } else { 0.05 }; 3];
        let mut noisy = scene(0.05, window);
        noisy
            .iter_mut()
            .for_each(|v| *v = if *v > 0.6 { 1.0 } else { *v });
        let truth = scene(0.0, window);
        let dark = |x: usize, _| x > 60;
        let before = colour_off(&noisy, &truth, dark);
        let after = colour_off(&quieted(&noisy, false), &truth, dark);
        assert!(after < 0.25 * before, "{before} to {after}");
    }

    #[test]
    fn sharpening_lifts_edges_and_keeps_flats_and_hues() {
        let step = |x: usize, _| match x < 80 {
            true => [0.1, 0.2, 0.05],
            false => [0.2, 0.4, 0.1],
        };
        let mut sharp = scene(0.0, step);
        crisp(&mut sharp, W, H);
        let at = |x: usize| &sharp[(60 * W + x) * 3..][..3];
        for (x, green) in [(20, 0.2), (140, 0.4)] {
            assert!((at(x)[1] - green).abs() < 1e-4);
        }
        assert!(
            at(79)[1] < 0.19 && at(80)[1] > 0.42,
            "{:?} {:?}",
            at(79),
            at(80)
        );
        for p in sharp.chunks(3) {
            assert!((p[0] / p[1] - 0.5).abs() < 1e-4 && (p[2] / p[1] - 0.25).abs() < 1e-4);
        }
    }

    #[test]
    fn small_and_odd_sizes_work() {
        for (w, h) in [(1, 1), (7, 40), (16, 16), (17, 33), (31, 16)] {
            for full in [false, true] {
                let mut rgb = vec![0.3; w * h * 3];
                quiet(&mut rgb, w, h, full);
                crisp(&mut rgb, w, h);
                assert!(rgb.iter().all(|v| (v - 0.3).abs() < 1e-4), "{w} x {h}");
            }
        }
    }
}
