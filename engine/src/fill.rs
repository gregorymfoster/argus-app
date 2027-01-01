//! Remove: fill a region of a Photo from the Photo's own pixels, Photoshop's Content-Aware
//! Fill without the generative model (spec: Remove copies pixels from elsewhere in the same
//! Photo; Greg, 2026-12-30). Also the smooth "membrane" a brushed Heal blends with.
//!
//! The fill is Wexler, Shechtman and Irani's space-time completion (CVPR 2004) with Barnes et
//! al.'s PatchMatch (SIGGRAPH 2009) as the nearest-neighbour search: coarse to fine, every
//! patch that touches the hole finds a patch outside it that matches what's around, and
//! each hole pixel becomes the average of what those patches say it should be. The coarsest
//! level starts from the hole's edge inwards ([`peel`]), as Newson et al. do (IPOL 2017), and
//! each finer level from the matches of the one before, so detail is never averaged away. It works on
//! a crop around the hole, at most [`WORK_EDGE`] pixels on its long side, so its cost
//! follows the hole and not the Photo. A fixed seed makes a render repeatable.

use crate::RgbImage;
use rayon::prelude::*;

/// Long edge the fill works at, at most. A bigger crop is filled at this size and scaled up,
/// which a filled hole (texture taken from around it) doesn't show at a normal view.
pub const WORK_EDGE: usize = 768;
/// Patch side, in pixels at each level.
const PATCH: i32 = 7;
/// How much more a patch's colour counts than its light.
const HUE: f32 = 4.0;
const HALF: i32 = PATCH / 2;
/// How much less a patch counts for each pixel further into the hole (Wexler et al.): what
/// touches the Photo knows more than what touches only the fill.
const NEARER: f32 = 1.3;
/// How much how busy a pixel's surroundings are counts ([`with_busy`]), beside its colour.
const BUSY: f32 = 20.0;

/// A float image, `c` channels interleaved.
#[derive(Clone)]
struct Plane {
    w: usize,
    h: usize,
    c: usize,
    v: Vec<f32>,
}

impl Plane {
    fn new(w: usize, h: usize, c: usize) -> Plane {
        Plane {
            w,
            h,
            c,
            v: vec![0.0; w * h * c],
        }
    }
    fn at(&self, x: usize, y: usize) -> &[f32] {
        let i = (y * self.w + x) * self.c;
        &self.v[i..i + self.c]
    }
    /// Half size, box average (odd edges clamp).
    fn half(&self) -> Plane {
        let (w, h) = (self.w.div_ceil(2).max(1), self.h.div_ceil(2).max(1));
        let mut out = Plane::new(w, h, self.c);
        out.v
            .par_chunks_mut(w * self.c)
            .enumerate()
            .for_each(|(y, row)| {
                for x in 0..w {
                    for k in 0..self.c {
                        let mut s = 0.0;
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let sx = (2 * x + dx).min(self.w - 1);
                            let sy = (2 * y + dy).min(self.h - 1);
                            s += self.v[(sy * self.w + sx) * self.c + k];
                        }
                        row[x * self.c + k] = s / 4.0;
                    }
                }
            });
        out
    }
    /// Bilinear resize to `w` x `h`.
    fn resized(&self, w: usize, h: usize) -> Plane {
        let mut out = Plane::new(w, h, self.c);
        let (sx, sy) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        out.v
            .par_chunks_mut(w * self.c)
            .enumerate()
            .for_each(|(y, row)| {
                let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (self.h - 1) as f32);
                let (y0, ty) = (fy.floor() as usize, fy.fract());
                let y1 = (y0 + 1).min(self.h - 1);
                for x in 0..w {
                    let fx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, (self.w - 1) as f32);
                    let (x0, tx) = (fx.floor() as usize, fx.fract());
                    let x1 = (x0 + 1).min(self.w - 1);
                    for k in 0..self.c {
                        let p = |x: usize, y: usize| self.v[(y * self.w + x) * self.c + k];
                        let top = p(x0, y0) * (1.0 - tx) + p(x1, y0) * tx;
                        let bot = p(x0, y1) * (1.0 - tx) + p(x1, y1) * tx;
                        row[x * self.c + k] = top * (1.0 - ty) + bot * ty;
                    }
                }
            });
        out
    }
}

/// Fill in `values` (`c` channels) wherever `known` is 0 with a smooth surface through the
/// known values: the push-pull pyramid (Gortler et al., The Lumigraph, 1996), a fast stand-in
/// for solving Laplace's equation with the known pixels as its boundary.
pub fn membrane(values: &mut [f32], known: &[f32], w: usize, h: usize, c: usize) {
    let mut v = Plane {
        w,
        h,
        c: c + 1,
        v: vec![0.0; w * h * (c + 1)],
    };
    for i in 0..w * h {
        let k = known[i].clamp(0.0, 1.0);
        for j in 0..c {
            v.v[i * (c + 1) + j] = values[i * c + j] * k;
        }
        v.v[i * (c + 1) + c] = k;
    }
    let mut levels = vec![v];
    while levels.last().is_some_and(|l| l.w > 1 || l.h > 1) {
        let next = levels.last().unwrap().half();
        levels.push(next);
    }
    // Pull back up: where a level knows little, take the coarser level's estimate.
    for i in (0..levels.len() - 1).rev() {
        let coarse = levels[i + 1].resized(levels[i].w, levels[i].h);
        let l = &mut levels[i];
        l.v.par_chunks_mut(c + 1)
            .zip(coarse.v.par_chunks(c + 1))
            .for_each(|(p, q)| {
                let a = p[c].min(1.0);
                let qn = q[c].max(1e-8);
                for j in 0..c {
                    let mine = if p[c] > 1e-8 { p[j] / p[c] } else { 0.0 };
                    p[j] = mine * a + q[j] / qn * (1.0 - a);
                }
                p[c] = 1.0;
            });
    }
    let top = &levels[0];
    for i in 0..w * h {
        if known[i] < 1.0 {
            let k = known[i].clamp(0.0, 1.0);
            for j in 0..c {
                let fill = top.v[i * (c + 1) + j];
                values[i * c + j] = values[i * c + j] * k + fill * (1.0 - k);
            }
        }
    }
}

/// A small, fast, seeded random source (xorshift), so a fill renders the same every time.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }
}

/// One level of the fill: the image, which pixels are hole, and which patch centres may be
/// copied from (their whole patch is outside the hole and inside the image).
struct Level {
    img: Plane,
    hole: Vec<bool>,
    valid: Vec<bool>,
    /// How many pixels inside the hole's edge each pixel is, 0 outside it.
    depth: Vec<f32>,
}

impl Level {
    fn new(img: Plane, hole: Vec<bool>) -> Level {
        let (w, h) = (img.w as i32, img.h as i32);
        // A source patch may not touch the hole: grow the hole by HALF and invert.
        let mut near = vec![false; (w * h) as usize];
        let rows: Vec<Vec<bool>> = (0..h)
            .into_par_iter()
            .map(|y| {
                (0..w)
                    .map(|x| {
                        for dy in -HALF..=HALF {
                            for dx in -HALF..=HALF {
                                let (sx, sy) = (x + dx, y + dy);
                                if sx < 0 || sy < 0 || sx >= w || sy >= h {
                                    return true;
                                }
                                if hole[(sy * w + sx) as usize] {
                                    return true;
                                }
                            }
                        }
                        false
                    })
                    .collect()
            })
            .collect();
        for (y, r) in rows.into_iter().enumerate() {
            near[y * w as usize..(y + 1) * w as usize].copy_from_slice(&r);
        }
        let depth = depth(&hole, w as usize, h as usize);
        Level {
            img,
            hole,
            valid: near.into_iter().map(|n| !n).collect(),
            depth,
        }
    }

    fn dist(&self, tx: i32, ty: i32, sx: i32, sy: i32, best: f32) -> f32 {
        let (w, h) = (self.img.w as i32, self.img.h as i32);
        let mut d = 0.0;
        for dy in -HALF..=HALF {
            let (ay, by) = (ty + dy, sy + dy);
            if ay < 0 || ay >= h {
                continue;
            }
            for dx in -HALF..=HALF {
                let ax = tx + dx;
                if ax < 0 || ax >= w {
                    continue;
                }
                let a = self.img.at(ax as usize, ay as usize);
                let b = self.img.at((sx + dx) as usize, by as usize);
                d += apart(a, b);
            }
            if d >= best {
                return d;
            }
        }
        d
    }
}

/// How many steps each hole pixel is from the nearest pixel outside it (0 for those).
fn depth(hole: &[bool], w: usize, h: usize) -> Vec<f32> {
    let mut d: Vec<f32> = hole
        .iter()
        .map(|&x| if x { f32::MAX } else { 0.0 })
        .collect();
    let near = |d: &[f32], x: usize, y: usize| {
        let mut m = d[y * w + x];
        for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                m = m.min(d[ny * w + nx] + 1.0);
            }
        }
        m
    };
    for y in 0..h {
        for x in 0..w {
            d[y * w + x] = near(&d, x, y);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            d[y * w + x] = near(&d, x, y);
        }
    }
    d
}

/// The first fill, at the coarsest level: from the hole's edge inwards, one ring of pixels at
/// a time, each pixel is copied from the patch that best matches what is already there around
/// it. A smooth start instead settles on whatever is flat and of the average colour (a wall
/// between string lights, for the lights).
fn peel(l: &mut Level) {
    let (w, h) = (l.img.w as i32, l.img.h as i32);
    let src = sources(l);
    let deepest = l.depth.iter().fold(0f32, |m, &d| m.max(d)) as i32;
    for ring in 1..=deepest {
        let here: Vec<(i32, i32)> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| l.depth[(y * w + x) as usize] == ring as f32)
            .collect();
        let filled: Vec<Vec<f32>> = here
            .par_iter()
            .map(|&(x, y)| {
                let known: Vec<(i32, i32)> = (-HALF..=HALF)
                    .flat_map(|dy| (-HALF..=HALF).map(move |dx| (dx, dy)))
                    .filter(|&(dx, dy)| {
                        let (ax, ay) = (x + dx, y + dy);
                        ax >= 0
                            && ay >= 0
                            && ax < w
                            && ay < h
                            && l.depth[(ay * w + ax) as usize] < ring as f32
                    })
                    .collect();
                let mut best = (f32::MAX, (x, y));
                for &(sx, sy) in &src {
                    let mut d = 0.0;
                    for &(dx, dy) in &known {
                        d += apart(
                            l.img.at((x + dx) as usize, (y + dy) as usize),
                            l.img.at((sx + dx) as usize, (sy + dy) as usize),
                        );
                        if d >= best.0 {
                            break;
                        }
                    }
                    if d < best.0 {
                        best = (d, (sx, sy));
                    }
                }
                l.img.at(best.1 .0 as usize, best.1 .1 as usize).to_vec()
            })
            .collect();
        for (&(x, y), c) in here.iter().zip(&filled) {
            let i = (y * w + x) as usize * c.len();
            l.img.v[i..i + c.len()].copy_from_slice(c);
        }
    }
}

/// How unlike two colours are. Colour counts more than light: the edge of a chin is dark
/// above and light below, like a black shirt over a grey sweater, but it isn't grey.
#[inline]
fn apart(a: &[f32], b: &[f32]) -> f32 {
    let (Some(a), Some(b)) = (a.first_chunk::<5>(), b.first_chunk::<5>()) else {
        return f32::MAX;
    };
    let e = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let l = (e[0] + e[1] + e[2]) / 3.0;
    3.0 * l * l
        + HUE * ((e[0] - l).powi(2) + (e[1] - l).powi(2) + (e[2] - l).powi(2))
        + BUSY * ((a[3] - b[3]).powi(2) + (a[4] - b[4]).powi(2))
}

/// Patch centres that touch the hole: the ones whose matches decide the fill.
fn targets(l: &Level) -> Vec<(i32, i32)> {
    let (w, h) = (l.img.w as i32, l.img.h as i32);
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            for dy in -HALF..=HALF {
                for dx in -HALF..=HALF {
                    let (sx, sy) = (x + dx, y + dy);
                    if sx >= 0 && sy >= 0 && sx < w && sy < h && l.hole[(sy * w + sx) as usize] {
                        return true;
                    }
                }
            }
            false
        })
        .collect()
}

/// Valid source centres, for random starts.
fn sources(l: &Level) -> Vec<(i32, i32)> {
    let w = l.img.w as i32;
    l.valid
        .iter()
        .enumerate()
        .filter(|(_, &v)| v)
        .map(|(i, _)| (i as i32 % w, i as i32 / w))
        .collect()
}

/// PatchMatch over `tg` targets, `iters` rounds of propagation and random search.
fn patch_match(
    l: &Level,
    tg: &[(i32, i32)],
    nnf: &mut [(i32, i32)],
    seed: u64,
    iters: usize,
) -> Vec<f32> {
    let w = l.img.w as i32;
    let index: std::collections::HashMap<(i32, i32), usize> =
        tg.iter().enumerate().map(|(i, &p)| (p, i)).collect();
    let ok = |s: (i32, i32)| {
        s.0 >= 0 && s.1 >= 0 && s.0 < w && s.1 < l.img.h as i32 && l.valid[(s.1 * w + s.0) as usize]
    };
    let mut cost: Vec<f32> = tg
        .iter()
        .zip(nnf.iter())
        .map(|(&(x, y), &(sx, sy))| l.dist(x, y, sx, sy, f32::MAX))
        .collect();
    let mut rng = Rng(seed | 1);
    let max_r = l.img.w.max(l.img.h) as i32;
    for it in 0..iters {
        let order: Box<dyn Iterator<Item = usize>> = if it % 2 == 0 {
            Box::new(0..tg.len())
        } else {
            Box::new((0..tg.len()).rev())
        };
        let step = if it % 2 == 0 { -1 } else { 1 };
        for i in order {
            let (x, y) = tg[i];
            // Propagation: a neighbour's match, shifted by one.
            for (nx, ny) in [(x + step, y), (x, y + step)] {
                if let Some(&j) = index.get(&(nx, ny)) {
                    let (sx, sy) = nnf[j];
                    let cand = (sx - (nx - x), sy - (ny - y));
                    if ok(cand) {
                        let d = l.dist(x, y, cand.0, cand.1, cost[i]);
                        if d < cost[i] {
                            cost[i] = d;
                            nnf[i] = cand;
                        }
                    }
                }
            }
            // Random search in shrinking windows around the current match.
            let mut r = max_r;
            while r >= 1 {
                let (sx, sy) = nnf[i];
                let cand = (sx + rng.range(-r, r), sy + rng.range(-r, r));
                if ok(cand) {
                    let d = l.dist(x, y, cand.0, cand.1, cost[i]);
                    if d < cost[i] {
                        cost[i] = d;
                        nnf[i] = cand;
                    }
                }
                r /= 2;
            }
        }
    }
    cost
}

/// `img` with two more channels: how much its light changes from one pixel to the next,
/// across and down, on average within `r` pixels and outside the hole. Busy things look alike
/// by it where no two patches do pixel by pixel; by colour alone, the nearest thing to random
/// specks is a flat patch of their average (Newson et al.'s texture features).
fn with_busy(img: &Plane, hole: &[bool], r: usize) -> Plane {
    let (w, h) = (img.w, img.h);
    let light = |x: usize, y: usize| img.at(x, y).iter().sum::<f32>() / 3.0;
    // Running sums of both changes and of the pixels they come from.
    let mut sums = vec![[0f64; 3]; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = [0f64; 3];
        for x in 0..w {
            let (x1, y1) = ((x + 1).min(w - 1), (y + 1).min(h - 1));
            if !(hole[y * w + x] || hole[y * w + x1] || hole[y1 * w + x]) {
                row[0] += (light(x1, y) - light(x, y)).abs() as f64;
                row[1] += (light(x, y1) - light(x, y)).abs() as f64;
                row[2] += 1.0;
            }
            for k in 0..3 {
                sums[(y + 1) * (w + 1) + x + 1][k] = sums[y * (w + 1) + x + 1][k] + row[k];
            }
        }
    }
    let mut out = Plane::new(w, h, 5);
    for y in 0..h {
        for x in 0..w {
            let (x0, y0) = (x.saturating_sub(r), y.saturating_sub(r));
            let (x1, y1) = ((x + r + 1).min(w), (y + r + 1).min(h));
            let within = |k: usize| {
                let at = |x: usize, y: usize| sums[y * (w + 1) + x][k];
                at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0)
            };
            let n = within(2).max(1.0);
            let i = (y * w + x) * 5;
            out.v[i..i + 3].copy_from_slice(img.at(x, y));
            out.v[i + 3] = (within(0) / n) as f32;
            out.v[i + 4] = (within(1) / n) as f32;
        }
    }
    out
}

/// Every hole pixel becomes the weighted mean of what the patches covering it copy there.
fn vote(l: &mut Level, tg: &[(i32, i32)], nnf: &[(i32, i32)], cost: &[f32]) {
    let (w, h) = (l.img.w as i32, l.img.h as i32);
    let c = l.img.c;
    let mut acc = vec![0f32; (w * h) as usize * (c + 1)];
    // Good matches count for more (Wexler et al.'s similarity weights): sigma from the
    // 75th percentile of the match costs, so the weighting adapts to the texture.
    let mut sorted: Vec<f32> = cost.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let sigma2 = sorted
        .get(sorted.len() * 3 / 4)
        .copied()
        .unwrap_or(1.0)
        .max(1e-6);
    for ((&(x, y), &(sx, sy)), &off) in tg.iter().zip(nnf).zip(cost) {
        let wt =
            (-off / (2.0 * sigma2)).exp().max(1e-6) * NEARER.powf(-l.depth[(y * w + x) as usize]);
        for dy in -HALF..=HALF {
            for dx in -HALF..=HALF {
                let (ax, ay) = (x + dx, y + dy);
                if ax < 0 || ay < 0 || ax >= w || ay >= h || !l.hole[(ay * w + ax) as usize] {
                    continue;
                }
                let s = l.img.at((sx + dx) as usize, (sy + dy) as usize);
                let i = (ay * w + ax) as usize * (c + 1);
                for k in 0..c {
                    acc[i + k] += s[k] * wt;
                }
                acc[i + c] += wt;
            }
        }
    }
    for i in 0..(w * h) as usize {
        let sum = &acc[i * (c + 1)..(i + 1) * (c + 1)];
        if l.hole[i] && sum[c] > 0.0 {
            for k in 0..c {
                l.img.v[i * c + k] = sum[k] / sum[c];
            }
        }
    }
}

/// The hole at `crop`'s full size from the work-size fill (`fill`, `ww` x `wh`): the fill
/// scaled up gives the tone, and each pixel adds the fine detail (grain, a net's mesh) of
/// the pixel its patch was matched to: that pixel minus what work size keeps of it. Voting
/// at work size alone averaged such detail to a soft grey disc; copying whole pixels brought
/// the source's tone too, so a match on a chin put a patch of beard on a shirt that the
/// preview, drawn from the fill, never showed. Pixels with no usable match get the fill.
fn full_size(
    crop: &Plane,
    hole: &[f32],
    fill: &Plane,
    tg: &[(i32, i32)],
    nnf: &[(i32, i32)],
) -> Plane {
    let (cw, ch, ww, wh) = (crop.w, crop.h, fill.w, fill.h);
    let (fx, fy) = (cw as f32 / ww as f32, ch as f32 / wh as f32);
    // What work size keeps of each pixel; the crop minus it is the detail.
    let low = crop.resized(ww, wh).resized(cw, ch);
    let mut offset = vec![None; ww * wh];
    for (&(x, y), &(sx, sy)) in tg.iter().zip(nnf) {
        offset[y as usize * ww + x as usize] = Some((sx - x, sy - y));
    }
    let mut out = fill.resized(cw, ch);
    out.v
        .par_chunks_mut(cw * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let wy = ((y as f32 / fy) as usize).min(wh - 1);
            for x in 0..cw {
                if hole[y * cw + x] <= 0.0 {
                    continue;
                }
                let wx = ((x as f32 / fx) as usize).min(ww - 1);
                let Some((dx, dy)) = offset[wy * ww + wx] else {
                    continue;
                };
                let sx = x as i64 + (dx as f32 * fx).round() as i64;
                let sy = y as i64 + (dy as f32 * fy).round() as i64;
                if sx < 0 || sy < 0 || sx >= cw as i64 || sy >= ch as i64 {
                    continue;
                }
                let j = sy as usize * cw + sx as usize;
                if hole[j] > 0.01 {
                    continue;
                }
                for k in 0..3 {
                    row[x * 3 + k] += crop.v[j * 3 + k] - low.v[j * 3 + k];
                }
            }
        });
    out
}

/// A level's patch matches kept for the next level: targets, their matches and the level width.
type Field = (Vec<(i32, i32)>, Vec<(i32, i32)>, usize);

/// Where to fill: a 0..1 coverage over a box of the image (`alpha` is `w * h`, row-major,
/// its top-left at `x0`, `y0`). Kept to a box so a small hole in a 60 MP frame stays small.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub x0: usize,
    pub y0: usize,
    pub w: usize,
    pub h: usize,
    pub alpha: Vec<f32>,
}

impl Region {
    /// Coverage at an image pixel (0 outside the box).
    pub fn at(&self, x: usize, y: usize) -> f32 {
        if x < self.x0 || y < self.y0 || x >= self.x0 + self.w || y >= self.y0 + self.h {
            return 0.0;
        }
        self.alpha[(y - self.y0) * self.w + x - self.x0]
    }
}

/// Fill the pixels of `img` that `region` covers from the rest of the image, then blend the
/// fill in by the coverage so its edge is as soft as the region's.
pub fn remove(img: &mut RgbImage, region: &Region, seed: u64) {
    let (w, h) = (img.width, img.height);
    if w < 2 * PATCH as usize || h < 2 * PATCH as usize {
        return;
    }
    // The hole's bounding box, then a crop around it with room for sources.
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for ry in 0..region.h {
        for rx in 0..region.w {
            let (x, y) = (rx + region.x0, ry + region.y0);
            if x < w && y < h && region.alpha[ry * region.w + rx] > 0.0 {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x0 > x1 {
        return;
    }
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let m = (bw.max(bh) * 3 / 2).max(4 * PATCH as usize);
    let (cx0, cy0) = (x0.saturating_sub(m), y0.saturating_sub(m));
    let (cx1, cy1) = ((x1 + m).min(w - 1), (y1 + m).min(h - 1));
    let (cw, ch) = (cx1 - cx0 + 1, cy1 - cy0 + 1);
    let mut crop = Plane::new(cw, ch, 3);
    let mut chole = vec![0f32; cw * ch];
    for y in 0..ch {
        for x in 0..cw {
            let (sx, sy) = (x + cx0, y + cy0);
            for k in 0..3 {
                crop.v[(y * cw + x) * 3 + k] = img.data[(sy * w + sx) * 3 + k] as f32 / 255.0;
            }
            chole[y * cw + x] = region.at(sx, sy);
        }
    }
    // Work size.
    let s = (WORK_EDGE as f32 / cw.max(ch) as f32).min(1.0);
    let (ww, wh) = (
        ((cw as f32 * s).round() as usize).max(2),
        ((ch as f32 * s).round() as usize).max(2),
    );
    let work = if s < 1.0 {
        crop.resized(ww, wh)
    } else {
        crop.clone()
    };
    let work_hole: Vec<f32> = if s < 1.0 {
        Plane {
            w: cw,
            h: ch,
            c: 1,
            v: chole.clone(),
        }
        .resized(ww, wh)
        .v
    } else {
        chole.clone()
    };
    // Pyramid: coarsest about 32 px on the hole's long side (at least the patch).
    let hole_edge = |l: &Plane| (bw.max(bh) as f32 * s * l.w as f32 / ww as f32) as usize;
    let hole: Vec<bool> = work_hole.iter().map(|&v| v > 0.01).collect();
    let mut imgs = vec![with_busy(
        &work,
        &hole,
        (hole_edge(&work) as f32 / 24.0).max(1.0) as usize,
    )];
    let mut holes = vec![hole];
    while hole_edge(imgs.last().unwrap()) > 24
        && imgs.last().unwrap().w.min(imgs.last().unwrap().h) > 4 * PATCH as usize
    {
        let l = imgs.last().unwrap();
        let hl = holes.last().unwrap();
        let (nw, nh) = (l.w.div_ceil(2), l.h.div_ceil(2));
        let mut nhole = vec![false; nw * nh];
        for y in 0..l.h {
            for x in 0..l.w {
                if hl[y * l.w + x] {
                    nhole[(y / 2) * nw + x / 2] = true;
                }
            }
        }
        let half = l.half();
        imgs.push(half);
        holes.push(nhole);
    }
    let n = imgs.len();
    let mut prev: Option<Field> = None;
    let mut filled = imgs[n - 1].clone();
    for li in (0..n).rev() {
        let mut img_l = imgs[li].clone();
        if li < n - 1 {
            // Upsample the coarser fill into this level's hole.
            let up = filled.resized(img_l.w, img_l.h);
            for (i, _) in holes[li].iter().enumerate().filter(|(_, h)| **h) {
                let at = i * up.c..(i + 1) * up.c;
                img_l.v[at.clone()].copy_from_slice(&up.v[at]);
            }
        }
        let mut level = Level::new(img_l, holes[li].clone());
        if li == n - 1 {
            peel(&mut level);
        }
        let tg = targets(&level);
        let src = sources(&level);
        if tg.is_empty() || src.is_empty() {
            filled = level.img;
            continue;
        }
        let mut rng = Rng(seed ^ ((li as u64 + 1) * 0x9E37_79B9_7F4A_7C15));
        let mut nnf: Vec<(i32, i32)> = match &prev {
            Some((ptg, pnnf, pw)) => {
                let map: std::collections::HashMap<(i32, i32), (i32, i32)> =
                    ptg.iter().copied().zip(pnnf.iter().copied()).collect();
                let scale = level.img.w as f32 / *pw as f32;
                tg.iter()
                    .map(|&(x, y)| {
                        let q = ((x as f32 / scale) as i32, (y as f32 / scale) as i32);
                        match map.get(&q) {
                            Some(&(sx, sy)) => {
                                let c = (
                                    (sx as f32 * scale) as i32 + (x - (q.0 as f32 * scale) as i32),
                                    (sy as f32 * scale) as i32 + (y - (q.1 as f32 * scale) as i32),
                                );
                                let w = level.img.w as i32;
                                if c.0 >= 0
                                    && c.1 >= 0
                                    && c.0 < w
                                    && c.1 < level.img.h as i32
                                    && level.valid[(c.1 * w + c.0) as usize]
                                {
                                    c
                                } else {
                                    src[rng.next() as usize % src.len()]
                                }
                            }
                            None => src[rng.next() as usize % src.len()],
                        }
                    })
                    .collect()
            }
            None => tg
                .iter()
                .map(|_| src[rng.next() as usize % src.len()])
                .collect(),
        };
        if prev.is_some() {
            // The coarser level's matches, copied at this level's own detail. Matching
            // against the scaled-up fill instead finds sources as soft as it is.
            vote(&mut level, &tg, &nnf, &vec![0.0; tg.len()]);
        }
        let em = if li == 0 { 3 } else { 5 };
        for e in 0..em {
            let cost = patch_match(
                &level,
                &tg,
                &mut nnf,
                seed.wrapping_add((li * 31 + e) as u64),
                4,
            );
            vote(&mut level, &tg, &nnf, &cost);
        }
        prev = Some((tg, nnf, level.img.w));
        filled = level.img;
    }
    // Back to crop size, then into the Photo, blended by the region's own softness.
    let filled = Plane {
        c: 3,
        v: filled.v.chunks(5).flat_map(|p| &p[..3]).copied().collect(),
        ..filled
    };
    let filled = match (s < 1.0, &prev) {
        (true, Some((tg, nnf, pw))) if *pw == ww => full_size(&crop, &chole, &filled, tg, nnf),
        (true, _) => filled.resized(cw, ch),
        _ => filled,
    };
    for y in 0..ch {
        for x in 0..cw {
            let a = chole[y * cw + x].clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let i = ((y + cy0) * w + x + cx0) * 3;
            for k in 0..3 {
                let was = img.data[i + k] as f32;
                let v = filled.v[(y * cw + x) * 3 + k] * 255.0;
                img.data[i + k] = (was + (v - was) * a).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vertical stripes with a dark blob on them: removing the blob should continue the
    /// stripes, not leave a grey smear.
    #[test]
    fn remove_continues_the_texture_around_the_hole() {
        let (w, h) = (160, 120);
        let stripe = |x: usize| {
            if (x / 6).is_multiple_of(2) {
                200u8
            } else {
                60u8
            }
        };
        let mut img = RgbImage {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    let blob =
                        (x as f32 - 80.0).powi(2) + (y as f32 - 60.0).powi(2) < 15.0f32.powi(2);
                    let v = if blob { 0 } else { stripe(x) };
                    [v, v, v]
                })
                .collect(),
        };
        let hole: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let d = ((x - 80.0).powi(2) + (y - 60.0).powi(2)).sqrt();
                if d < 18.0 {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        let region = Region {
            x0: 0,
            y0: 0,
            w,
            h,
            alpha: hole.clone(),
        };
        let before = img.clone();
        remove(&mut img, &region, 7);
        // No dark blob left, and pixels inside follow the stripes closely.
        let mut err = 0f32;
        let mut n = 0f32;
        for y in 50..70 {
            for x in 70..90 {
                let v = img.data[(y * w + x) * 3] as f32;
                err += (v - stripe(x) as f32).abs();
                n += 1.0;
                assert!(v > 30.0, "blob left at {x},{y}: {v}");
            }
        }
        assert!(err / n < 40.0, "mean error from the stripes {}", err / n);
        // Outside the hole, nothing changed.
        for y in 0..h {
            for x in 0..w {
                if hole[y * w + x] == 0.0 {
                    assert_eq!(img.data[(y * w + x) * 3], before.data[(y * w + x) * 3]);
                }
            }
        }
        // Repeatable.
        let mut again = before.clone();
        remove(&mut again, &region, 7);
        assert_eq!(again.data, img.data);
    }

    /// A thing on a dark, busy background beside a plain wall of the background's average
    /// colour: the fill is as busy as what's around it. It used to settle on the wall, a flat
    /// patch of the right average (28 dark spots on test RAWs kept 18% of their detail).
    #[test]
    fn a_dark_busy_background_is_filled_as_busy_as_it_was() {
        let (w, h) = (240, 160);
        let mut rng = Rng(11);
        let specks: Vec<u8> = (0..(w / 4 + 1) * (h / 4 + 1))
            .map(|_| rng.range(4, 56) as u8)
            .collect();
        let back = |x: usize, y: usize| {
            if x >= 190 {
                30
            } else {
                specks[y / 4 * (w / 4 + 1) + x / 4]
            }
        };
        let from = |x: usize, y: usize| (x as f32 - 110.0).hypot(y as f32 - 80.0);
        let mut img = RgbImage {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    [if from(x, y) < 27.0 { 220 } else { back(x, y) }; 3]
                })
                .collect(),
        };
        let region = Region {
            x0: 0,
            y0: 0,
            w,
            h,
            alpha: (0..w * h)
                .map(|i| f32::from(u8::from(from(i % w, i / w) < 30.0)))
                .collect(),
        };
        remove(&mut img, &region, 7);
        // How much a pixel differs from the one a speck to its right, on average.
        let busy = |near: f32, far: f32| {
            let steps: Vec<f32> = (0..w * h)
                .filter(|i| i % w < 180 && (near..far).contains(&from(i % w, i / w)))
                .map(|i| (img.data[i * 3] as f32 - img.data[(i + 4) * 3] as f32).abs())
                .collect();
            steps.iter().sum::<f32>() / steps.len() as f32
        };
        let (inside, around) = (busy(0.0, 24.0), busy(36.0, 66.0));
        assert!(inside > around * 0.5, "{inside} inside, {around} around");
    }

    /// A hole bigger than the work size: the fill keeps the grain and fine pattern around it
    /// instead of a soft patch (the 0.1.45 report: a soft grey disc on a net on a RAW).
    #[test]
    fn a_big_hole_keeps_the_fine_detail_around_it() {
        let (w, h) = (1600usize, 1100usize);
        let mut rng = Rng(3);
        let mut img = RgbImage {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    // A 3 px mesh with grain on it.
                    let mesh = if x % 3 == 0 || y % 3 == 0 {
                        70.0
                    } else {
                        150.0
                    };
                    let v = (mesh + rng.range(-20, 20) as f32).clamp(0.0, 255.0) as u8;
                    [v, v, v]
                })
                .collect(),
        };
        let (cx, cy, r) = (800.0f32, 550.0f32, 260.0f32);
        let hole: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                f32::from(((x - cx).powi(2) + (y - cy).powi(2)).sqrt() < r)
            })
            .collect();
        for (i, &a) in hole.iter().enumerate() {
            if a > 0.0 {
                img.data[i * 3..i * 3 + 3].copy_from_slice(&[128, 128, 128]);
            }
        }
        remove(
            &mut img,
            &Region {
                x0: 0,
                y0: 0,
                w,
                h,
                alpha: hole.clone(),
            },
            5,
        );
        // Neighbour differences: the mesh and grain, inside the filled hole and outside it.
        let busy = |inside: bool| {
            let (mut sum, mut n) = (0f32, 0f32);
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                    if (inside && d < r - 20.0) || (!inside && d > r + 20.0 && d < r + 200.0) {
                        let v = |x: usize, y: usize| f32::from(img.data[(y * w + x) * 3]);
                        sum += (v(x, y) - v(x + 1, y)).abs() + (v(x, y) - v(x, y + 1)).abs();
                        n += 1.0;
                    }
                }
            }
            sum / n
        };
        let (inside, outside) = (busy(true), busy(false));
        assert!(
            inside > 0.8 * outside && inside < 1.25 * outside,
            "detail inside {inside} vs around {outside}"
        );
    }

    /// A hole where a black shirt meets a grey sweater, a chin above them (the 2026-12-31
    /// report): a chin's edge is dark over light like the shirt over the sweater, and a
    /// smooth start between them is skin-toned, so the fill took the chin. It mustn't.
    #[test]
    fn a_fill_keeps_to_colours_around_the_hole() {
        let (w, h) = (300usize, 300usize);
        let mut rng = Rng(11);
        let picture = RgbImage {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    let n = rng.range(-8, 8) as f32;
                    let c = match y {
                        0..40 => [30.0, 26.0, 24.0],
                        40..80 => [180.0, 135.0, 112.0],
                        80..150 => [20.0, 20.0, 22.0],
                        _ if (x + y / 3) % 8 < 3 => [150.0, 146.0, 142.0],
                        _ => [175.0, 170.0, 165.0],
                    };
                    c.map(|v: f32| (v + n).clamp(0.0, 255.0) as u8)
                })
                .collect(),
        };
        let (cx, cy, r) = (150.0f32, 150.0f32, 45.0f32);
        let alpha: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                f32::from(((x - cx).powi(2) + (y - cy).powi(2)).sqrt() < r)
            })
            .collect();
        for seed in 1..=4 {
            let mut img = picture.clone();
            remove(
                &mut img,
                &Region {
                    x0: 0,
                    y0: 0,
                    w,
                    h,
                    alpha: alpha.clone(),
                },
                seed,
            );
            // Skin is red over blue by 68, the shirt and sweater by 10 at most.
            let (mut warm, mut n) = (0f32, 0f32);
            for (i, &a) in alpha.iter().enumerate() {
                if a > 0.0 {
                    warm += f32::from(img.data[i * 3]) - f32::from(img.data[i * 3 + 2]);
                    n += 1.0;
                }
            }
            assert!(
                warm / n < 15.0,
                "seed {seed}: the hole is skin-toned: red over blue {}",
                warm / n
            );
        }
    }

    #[test]
    fn membrane_interpolates_between_known_edges() {
        let (w, h) = (32, 8);
        let mut v = vec![0f32; w * h];
        let mut known = vec![0f32; w * h];
        for y in 0..h {
            v[y * w] = 0.0;
            known[y * w] = 1.0;
            v[y * w + w - 1] = 1.0;
            known[y * w + w - 1] = 1.0;
        }
        membrane(&mut v, &known, w, h, 1);
        let mid = v[4 * w + w / 2];
        assert!((mid - 0.5).abs() < 0.2, "mid {mid}");
        assert!(v[4 * w + 3] < v[4 * w + w - 4], "rises left to right");
    }
}
