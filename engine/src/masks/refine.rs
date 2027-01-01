//! Plane operations Masks are made of: resize, box blur and an edge-aware guided filter.
//! A plane is one f32 per pixel, row-major.

use rayon::prelude::*;

/// Bilinear resize of a plane, sampling at pixel centres.
pub fn resize(src: &[f32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<f32> {
    if (sw, sh) == (dw, dh) {
        return src.to_vec();
    }
    resize_in(src, (sw, sh), (dw, dh), [0., 0., 1., 1.])
}

/// As resize, sampling a normalized subrectangle of the original map.
pub(crate) fn resize_in(
    src: &[f32],
    (sw, sh): (usize, usize),
    (dw, dh): (usize, usize),
    [left, top, w, h]: [f32; 4],
) -> Vec<f32> {
    let mut out = vec![0f32; dw * dh];
    let sx = sw as f32 * w / dw as f32;
    let sy = sh as f32 * h / dh as f32;
    out.par_chunks_mut(dw).enumerate().for_each(|(y, row)| {
        let fy = (top * sh as f32 + (y as f32 + 0.5) * sy - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = fy as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let ty = fy - y0 as f32;
        let (r0, r1) = (&src[y0 * sw..(y0 + 1) * sw], &src[y1 * sw..(y1 + 1) * sw]);
        for (x, o) in row.iter_mut().enumerate() {
            let fx = (left * sw as f32 + (x as f32 + 0.5) * sx - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = fx as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let tx = fx - x0 as f32;
            let a = r0[x0] + (r0[x1] - r0[x0]) * tx;
            let b = r1[x0] + (r1[x1] - r1[x0]) * tx;
            *o = a + (b - a) * ty;
        }
    });
    out
}

/// Mean over a (2r+1)² box, clamped at the borders (each output divides by the pixels
/// actually covered). Separable running sums: O(pixels) whatever the radius.
/// Each pixel of `src` (w x h) set to the largest (`grow`) or smallest value within `r`
/// pixels across and down: grey dilation or erosion by a square. Outside the frame counts
/// as nothing, so a Mask touching the border keeps touching it. O(1) a pixel (van Herk).
pub fn spread(src: &[f32], w: usize, h: usize, r: usize, grow: bool) -> Vec<f32> {
    if r == 0 {
        return src.to_vec();
    }
    let pick = if grow { f32::max } else { f32::min };
    let none = if grow {
        f32::NEG_INFINITY
    } else {
        f32::INFINITY
    };
    let line = |get: &dyn Fn(usize) -> f32, n: usize, out: &mut dyn FnMut(usize, f32)| {
        // Running picks forward and back within blocks of 2r+1; any window of that size
        // is the back run of one block and the forward run of the next.
        let k = 2 * r + 1;
        let m = n + 2 * r;
        let at = |i: usize| {
            if i < r || i >= n + r {
                none
            } else {
                get(i - r)
            }
        };
        let mut fwd = vec![none; m];
        let mut back = vec![none; m];
        for i in 0..m {
            fwd[i] = if i % k == 0 {
                at(i)
            } else {
                pick(fwd[i - 1], at(i))
            };
        }
        for i in (0..m).rev() {
            back[i] = if i % k == k - 1 || i == m - 1 {
                at(i)
            } else {
                pick(back[i + 1], at(i))
            };
        }
        for i in 0..n {
            out(i, pick(back[i], fwd[i + 2 * r]));
        }
    };
    let mut across = vec![0f32; w * h];
    across
        .par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each(|(o, row)| {
            line(&|i| row[i], w, &mut |i, v| o[i] = v);
        });
    let mut down = vec![0f32; w * h];
    let cols: Vec<Vec<f32>> = (0..w)
        .into_par_iter()
        .map(|x| {
            let mut col = vec![0f32; h];
            line(&|y| across[y * w + x], h, &mut |y, v| col[y] = v);
            col
        })
        .collect();
    for (x, col) in cols.iter().enumerate() {
        for (y, v) in col.iter().enumerate() {
            down[y * w + x] = *v;
        }
    }
    down
}

pub fn box_blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 {
        return src.to_vec();
    }
    let mut across = vec![0f32; w * h];
    across
        .par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each_init(Vec::new, |prefix, (out, row)| {
            blur_line(row, out, r, prefix)
        });
    // Down the image a whole row at a time, which a CPU does several pixels at once.
    let row = |y: usize| &across[y * w..][..w];
    let strip = (4 * r).max(32);
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w * strip)
        .enumerate()
        .for_each(|(i, rows)| {
            let top = i * strip;
            let mut sum = vec![0f64; w];
            for y in top.saturating_sub(r)..(top + r).min(h) {
                add(&mut sum, row(y), 1.0);
            }
            for (y, out) in (top..).zip(rows.chunks_mut(w)) {
                if y + r < h {
                    add(&mut sum, row(y + r), 1.0);
                }
                if y > top && y > r {
                    add(&mut sum, row(y - r - 1), -1.0);
                }
                let size = ((y + r + 1).min(h) - y.saturating_sub(r)) as f64;
                for (o, s) in out.iter_mut().zip(&sum) {
                    *o = (s / size) as f32;
                }
            }
        });
    out
}

fn add(sum: &mut [f64], row: &[f32], sign: f64) {
    for (s, v) in sum.iter_mut().zip(row) {
        *s += *v as f64 * sign;
    }
}

fn blur_line(src: &[f32], out: &mut [f32], r: usize, prefix: &mut Vec<f64>) {
    let n = src.len();
    prefix.clear();
    prefix.push(0.0);
    prefix.extend(src.iter().scan(0f64, |acc, &v| {
        *acc += v as f64;
        Some(*acc)
    }));
    let mean = |a: usize, b: usize| ((prefix[b] - prefix[a]) / (b - a) as f64) as f32;
    // Most of a line has its whole box inside.
    let whole = r.min(n)..n.saturating_sub(r).max(r.min(n));
    let size = (2 * r + 1) as f64;
    let ends = prefix.get(2 * r + 1..).unwrap_or(&[]);
    for ((o, a), b) in out[whole.clone()].iter_mut().zip(prefix.iter()).zip(ends) {
        *o = ((b - a) / size) as f32;
    }
    for i in (0..whole.start).chain(whole.end..n) {
        out[i] = mean(i.saturating_sub(r), (i + r + 1).min(n));
    }
}

/// He et al.'s guided filter: smooths `p` while snapping its edges to the edges of
/// `guide` (both w x h). `eps` sets how strong a guide edge must be to be kept.
pub fn guided_filter(guide: &[f32], p: &[f32], w: usize, h: usize, r: usize, eps: f32) -> Vec<f32> {
    let blur = |v: &[f32]| box_blur(v, w, h, r);
    let mul = |a: &[f32], b: &[f32]| blur(&each(w, [a, b], |[x, y]| x * y));
    let (mean_i, corr_ii) = (blur(guide), mul(guide, guide));
    // An image that guides itself (Clarity, Noise reduction) has the other two already.
    let other = (!std::ptr::eq(guide, p)).then(|| (blur(p), mul(guide, p)));
    let (mean_p, corr_ip) = other.as_ref().map_or((&mean_i, &corr_ii), |(m, c)| (m, c));
    let slope = each(w, [&mean_i, &corr_ii, mean_p, corr_ip], |[i, ii, p, ip]| {
        (ip - i * p) / (ii - i * i + eps)
    });
    let offset = each(w, [&slope, &mean_i, mean_p], |[a, i, p]| p - a * i);
    each(w, [&blur(&slope), guide, &blur(&offset)], |[a, i, b]| {
        a * i + b
    })
}

/// `f` of each pixel's values in several planes, a row at a time on every core.
pub(crate) fn each<const N: usize>(
    w: usize,
    planes: [&[f32]; N],
    f: impl Fn([f32; N]) -> f32 + Sync,
) -> Vec<f32> {
    let mut out = vec![0f32; planes[0].len()];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let rows = planes.map(|p| &p[y * w..][..row.len()]);
        for (x, o) in row.iter_mut().enumerate() {
            *o = f(rows.map(|r| r[x]));
        }
    });
    out
}

/// Largest edge refinement runs at; bigger renders refine at this size and upsample, which
/// keeps a 42 MP export fast and loses nothing a mask edge needs.
pub const REFINE_EDGE: usize = 2048;

/// Refine a coarse mask (any size) against a full-size guide: upsample, guided filter,
/// clamp to 0..1. `r_frac` is the filter radius as a fraction of the long edge.
pub fn refine(
    coarse: &[f32],
    cw: usize,
    ch: usize,
    guide: &[f32],
    w: usize,
    h: usize,
    r_frac: f32,
) -> Vec<f32> {
    let s = (REFINE_EDGE as f32 / w.max(h) as f32).min(1.0);
    let (rw, rh) = (
        ((w as f32 * s).round() as usize).max(1),
        ((h as f32 * s).round() as usize).max(1),
    );
    let g = if (rw, rh) == (w, h) {
        guide.to_vec()
    } else {
        resize(guide, w, h, rw, rh)
    };
    let p = resize(coarse, cw, ch, rw, rh);
    let r = ((rw.max(rh) as f32 * r_frac).round() as usize).max(1);
    let mut q = guided_filter(&g, &p, rw, rh, r, 1e-3);
    q.par_iter_mut().for_each(|v| *v = v.clamp(0.0, 1.0));
    if (rw, rh) == (w, h) {
        return q;
    }
    // Upsampled, the edge is as soft as a pixel at REFINE_EDGE: several pixels of a full-size
    // export, a glow round hair and jaws. Snap it again at full size, only where it is soft.
    let up = resize(&q, rw, rh, w, h);
    let r = ((w as f32 / rw as f32).ceil() as usize * 3).max(2);
    sharpen_edges(guide, &up, w, h, r)
}

fn smoothstep(lo: f32, hi: f32, v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Local variance of the guide (0..1 units) at which [`sharpen_edges`] trusts it half: about
/// the step between a face and a wall a stop darker, well above a dim room's noise.
const EDGE_VARIANCE: f32 = 0.004;

/// Side of the square tiles [`sharpen_edges`] works in.
const TILE: usize = 128;

/// A second guided filter pass of radius `r` over `mask`'s soft band only: the tiles holding
/// a value between 0 and 1, each with a margin so no seam shows. Costs what the edge is long,
/// not what the frame is big.
fn sharpen_edges(guide: &[f32], mask: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let (tx, ty) = (w.div_ceil(TILE), h.div_ceil(TILE));
    let soft = |v: f32| v > 0.02 && v < 0.98;
    let tiles: Vec<(usize, usize)> = (0..ty)
        .flat_map(|j| (0..tx).map(move |i| (i, j)))
        .collect::<Vec<_>>()
        .into_par_iter()
        .filter(|&(i, j)| {
            (j * TILE..((j + 1) * TILE).min(h)).any(|y| {
                mask[y * w + i * TILE..y * w + ((i + 1) * TILE).min(w)]
                    .iter()
                    .any(|&v| soft(v))
            })
        })
        .collect();
    let m = 3 * r;
    let done: Vec<((usize, usize), Vec<f32>)> = tiles
        .into_par_iter()
        .map(|(i, j)| {
            let (x0, y0) = ((i * TILE).saturating_sub(m), (j * TILE).saturating_sub(m));
            let (x1, y1) = (((i + 1) * TILE + m).min(w), ((j + 1) * TILE + m).min(h));
            let (cw, ch) = (x1 - x0, y1 - y0);
            let cut = |src: &[f32]| -> Vec<f32> {
                (y0..y1)
                    .flat_map(|y| src[y * w + x0..y * w + x1].iter().copied())
                    .collect()
            };
            let g = cut(guide);
            // The soft mask only says which side a pixel is on; the guide says where the
            // side changes. Snap, decide each pixel's side, then filter again so the edge is
            // as soft as the guide's own: crisp on a sharp jaw, gradual on an out of focus
            // shoulder, where a hard Mask edge would show as an outline.
            // Only where the guide has an edge to snap to: on flat cloth or a shadow, where the
            // Mask is unsure, deciding a side would draw a line that isn't in the picture.
            let snapped = guided_filter(&g, &cut(mask), cw, ch, r, 1e-3);
            let mean = box_blur(&g, cw, ch, r);
            let sq = box_blur(&each(cw, [&g], |[v]| v * v), cw, ch, r);
            let sided = each(cw, [&snapped, &mean, &sq], |[v, m, s]| {
                let edge = ((s - m * m) / (s - m * m + EDGE_VARIANCE)).clamp(0.0, 1.0);
                v + (smoothstep(0.35, 0.65, v) - v) * edge
            });
            let q = guided_filter(&g, &sided, cw, ch, r, 1e-3);
            (
                (i, j),
                q.into_iter().map(|v| v.clamp(0.0, 1.0)).collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut out = mask.to_vec();
    for ((i, j), q) in done {
        let (x0, y0) = ((i * TILE).saturating_sub(m), (j * TILE).saturating_sub(m));
        let cw = (((i + 1) * TILE + m).min(w)) - x0;
        for y in j * TILE..((j + 1) * TILE).min(h) {
            for x in i * TILE..((i + 1) * TILE).min(w) {
                out[y * w + x] = q[(y - y0) * cw + (x - x0)];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_blur_keeps_constants_and_averages_steps() {
        let (w, h) = (9, 5);
        let flat = vec![0.5f32; w * h];
        assert!(box_blur(&flat, w, h, 3)
            .iter()
            .all(|v| (v - 0.5).abs() < 1e-6));
        let step: Vec<f32> = (0..w * h)
            .map(|i| if i % w < 4 { 0.0 } else { 1.0 })
            .collect();
        let b = box_blur(&step, w, h, 1);
        assert!((b[3] - 1.0 / 3.0).abs() < 1e-6 && (b[4] - 2.0 / 3.0).abs() < 1e-6);
    }

    /// Against a plain sum, with boxes smaller and larger than the image and than a strip.
    #[test]
    fn box_blur_is_the_mean_of_the_box() {
        let (w, h) = (90, 70);
        let src: Vec<f32> = (0..w * h).map(|i| (i * 7919 % 1000) as f32 / 1e3).collect();
        for r in [1, 4, 20, 40, 69, 200] {
            let b = box_blur(&src, w, h, r);
            for (x, y) in [(0, 0), (89, 69), (45, 31), (45, 32), (3, 64), (70, 5)] {
                let (xs, ys) = (box_range(x, r, w), box_range(y, r, h));
                let n = (xs.len() * ys.len()) as f64;
                let sum: f64 = ys
                    .flat_map(|y| xs.clone().map(move |x| (x, y)))
                    .map(|(x, y)| src[y * w + x] as f64)
                    .sum();
                let off = (b[y * w + x] as f64 - sum / n).abs();
                assert!(off < 1e-6, "r {r} at {x}, {y}: off by {off}");
            }
        }
    }

    fn box_range(at: usize, r: usize, n: usize) -> std::ops::Range<usize> {
        at.saturating_sub(r)..(at + r + 1).min(n)
    }

    #[test]
    fn an_image_that_guides_itself_takes_the_short_way_to_the_same_result() {
        let (w, h) = (40, 30);
        let l: Vec<f32> = (0..w * h).map(|i| (i * 7919 % 1000) as f32 / 1e3).collect();
        let long = guided_filter(&l, &l.clone(), w, h, 3, 0.02);
        assert_eq!(guided_filter(&l, &l, w, h, 3, 0.02), long);
    }

    #[test]
    fn guided_filter_snaps_a_blurry_mask_to_the_guide_edge() {
        let (w, h) = (64, 8);
        let guide: Vec<f32> = (0..w * h)
            .map(|i| if i % w < 32 { 0.1 } else { 0.9 })
            .collect();
        // A soft ramp centred on the edge.
        let p: Vec<f32> = (0..w * h)
            .map(|i| ((i % w) as f32 - 24.0) / 16.0)
            .map(|v| v.clamp(0.0, 1.0))
            .collect();
        let q = guided_filter(&guide, &p, w, h, 4, 1e-4);
        assert!(q[28] < 0.3 && q[36] > 0.7, "{} {}", q[28], q[36]);
    }

    /// What `refine` gave before [`sharpen_edges`]: the REFINE_EDGE result upsampled.
    fn upsampled(
        coarse: &[f32],
        (cw, ch): (usize, usize),
        guide: &[f32],
        w: usize,
        h: usize,
    ) -> Vec<f32> {
        let s = REFINE_EDGE as f32 / w.max(h) as f32;
        let (rw, rh) = (
            (w as f32 * s).round() as usize,
            (h as f32 * s).round() as usize,
        );
        let p = resize(coarse, cw, ch, rw, rh);
        let r = ((rw.max(rh) as f32 * 1.5 / 256.0).round() as usize).max(1);
        let q = guided_filter(&resize(guide, w, h, rw, rh), &p, rw, rh, r, 1e-3);
        let q: Vec<f32> = q.iter().map(|v| v.clamp(0.0, 1.0)).collect();
        resize(&q, rw, rh, w, h)
    }

    /// Mean error within 20 px of the outline, new and before.
    fn band_error(truth: &[f32], w: usize, h: usize) -> (f32, f32) {
        let guide: Vec<f32> = truth.iter().map(|t| 0.25 + 0.5 * t).collect();
        let (cw, ch) = (256, 16);
        let coarse = resize(&box_blur(truth, w, h, 18), w, h, cw, ch);
        let now = refine(&coarse, cw, ch, &guide, w, h, 1.5 / 256.0);
        let before = upsampled(&coarse, (cw, ch), &guide, w, h);
        let err = |m: &[f32]| {
            let band = (0..w * h).filter(|i| ((i % w) as f32 - 4750.0).abs() < 20.0);
            let (n, sum) = band.fold((0, 0.0), |(n, s), i| (n + 1, s + (m[i] - truth[i]).abs()));
            sum / n as f32
        };
        assert!(
            now[10] > 0.99 && now[w - 10] < 0.01,
            "away from the outline nothing changes"
        );
        (err(&now), err(&before))
    }

    /// An outline that wiggles finer than a pixel at REFINE_EDGE, like hair against a wall,
    /// at the size of Greg's A7R V files: upsampled alone it stayed several pixels soft.
    #[test]
    fn a_full_size_outline_follows_detail_finer_than_the_refine_size() {
        let (w, h) = (9504usize, 600usize);
        let edge = |y: usize| 4750.0 + 5.0 * (y as f32 / 3.0).sin();
        let truth: Vec<f32> = (0..w * h)
            .map(|i| {
                if ((i % w) as f32) < edge(i / w) {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        let (now, before) = band_error(&truth, w, h);
        assert!(
            now < before * 0.35,
            "band error {now} against {before} upsampled"
        );
    }

    /// An out of focus edge stays as soft as it is: a crisp Mask on a blurred shoulder would
    /// show as an outline, the thing Greg asked never to see (2027-01-01).
    #[test]
    fn a_soft_outline_stays_soft() {
        let (w, h) = (9504usize, 200usize);
        let truth: Vec<f32> = (0..w * h)
            .map(|i| (((4750.0 - (i % w) as f32) / 24.0) + 0.5).clamp(0.0, 1.0))
            .collect();
        let (now, before) = band_error(&truth, w, h);
        assert!(
            now <= before * 1.1,
            "band error {now} against {before} upsampled"
        );
    }

    /// Where the Mask is unsure over something flat (a shadowed skirt on a dim floor), the
    /// sharper pass leaves it unsure instead of flipping the patch to one side: on a real
    /// photo (2027-01-01) a flip darkened a 400 px patch by a stop.
    #[test]
    fn an_unsure_mask_over_flat_ground_is_left_alone() {
        let (w, h) = (9504usize, 300usize);
        let guide: Vec<f32> = (0..w * h)
            .map(|i| 0.3 + (i * 7919 % 100) as f32 / 2000.0)
            .collect();
        let (cw, ch) = (256, 8);
        let coarse: Vec<f32> = (0..cw * ch)
            .map(|i| 0.5 + 0.15 * ((i % cw) as f32 / cw as f32 - 0.5))
            .collect();
        let now = refine(&coarse, cw, ch, &guide, w, h, 1.5 / 256.0);
        let before = upsampled(&coarse, (cw, ch), &guide, w, h);
        let worst = now
            .iter()
            .zip(&before)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(worst < 0.05, "moved by {worst}");
    }

    #[test]
    fn resize_is_identity_at_same_size_and_keeps_ramps() {
        let src: Vec<f32> = (0..16).map(|v| v as f32).collect();
        assert_eq!(resize(&src, 4, 4, 4, 4), src);
        let up = resize(&[0.0, 1.0], 2, 1, 4, 1);
        assert!(up.windows(2).all(|p| p[0] <= p[1]));
    }
}
