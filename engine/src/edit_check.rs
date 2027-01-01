//! What an edit did to a Photo besides what it meant to: seams where a Mask's edge shows,
//! halos along edges, people who look cut out of the room, texture smoothed away, noise
//! lifted out of the shadows, highlights newly blown. It compares two aligned renders, so it
//! only points at places to look; it never judges taste.
//!
//! The idea behind seams and halos: a slider that acts on the whole Photo moves pixels of
//! the same colour by the same amount. So each pixel's change in lightness is compared with
//! the change of nearby pixels that had the same colour before. A difference means something
//! local happened there. A soft Mask changes slowly across the neighbourhood and passes; a
//! hard or misplaced edge, or a glow along an outline, does not.

use crate::edit_head::lab;
use crate::masks::refine::box_blur;
use crate::RgbImage;
use rayon::prelude::*;
use serde::Serialize;

/// Long edge the checks run at: enough to see a mask edge, quick enough for every edit.
pub const EDGE: usize = 1536;

/// A local adjustment's weight (0..1) on the compared frame.
pub struct Layer {
    pub id: String,
    pub name: String,
    pub plane: Vec<f32>,
}

/// A face on the compared frame, 0..1: left, top, width, height.
#[derive(Debug, Clone, Copy)]
pub struct FaceBox {
    pub index: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A step in brightness where the Photo was smooth.
    Seam,
    /// A glow or dark line along an outline.
    Halo,
    /// A person lit apart from what is beside them, so they look masked and pasted in.
    CutOut,
    /// Fine detail that is gone from a face.
    LostTexture,
    /// Noise that wasn't visible before.
    LiftedNoise,
    /// Highlights that are now pure white.
    Clipped,
    /// Shadows that are now pure black.
    Crushed,
}

/// Something to look at, with where it is on the compared frame (0..1).
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub kind: Kind,
    pub x: f64,
    pub y: f64,
    /// Steps and noise in L (0..100), texture as the share kept, clipping in percent.
    pub amount: f64,
    /// The local adjustment whose edge or area this is, when one is the likely cause.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_id: Option<String>,
    pub note: String,
}

/// One area before and after: lightness and chroma are CIELAB, clipping in percent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Area {
    pub light: f64,
    pub chroma: f64,
    pub clipped: f64,
}

/// What an area looks like in both renders.
#[derive(Debug, Clone, Serialize)]
pub struct Change {
    /// Share of the frame, percent.
    pub covers: f64,
    pub before: Area,
    pub after: Area,
}

/// The middle (0..1) of the square of a frame with the most going on in it, `side` of the
/// long edge across: where a look at 100% says most when there is no face and no finding.
pub fn busiest(img: &RgbImage, side: f64) -> (f64, f64) {
    let (w, h) = (img.width, img.height);
    let px = img.data.as_chunks::<3>().0;
    let luma = |x: usize, y: usize| px[y * w + x].iter().map(|&c| i64::from(c)).sum::<i64>();
    let cell = ((w.max(h) as f64 * side) as usize).clamp(2, w.min(h));
    let (across, down) = (w / cell, h / cell);
    let stir = |(i, j): (usize, usize)| -> i64 {
        let (x0, y0) = (i * cell, j * cell);
        (y0..y0 + cell - 1)
            .flat_map(|y| (x0..x0 + cell - 1).map(move |x| (x, y)))
            .map(|(x, y)| {
                let here = luma(x, y);
                (luma(x + 1, y) - here).abs() + (luma(x, y + 1) - here).abs()
            })
            .sum()
    };
    let (i, j) = (0..down)
        .flat_map(|j| (0..across).map(move |i| (i, j)))
        .max_by_key(|&at| stir(at))
        .unwrap_or_default();
    let middle = |n: usize, of: usize| ((n * cell) as f64 + cell as f64 / 2.0) / of as f64;
    (middle(i, w), middle(j, h))
}

/// Both renders, prepared once and read by every check.
pub struct Pair {
    width: usize,
    height: usize,
    before: Vec<[f32; 3]>,
    after: Vec<[f32; 3]>,
    /// Smoothed Lab before, and the smoothed change in L.
    smooth: Vec<[f32; 3]>,
    change: Vec<f32>,
    white: Vec<(bool, bool)>,
    black: Vec<(bool, bool)>,
}

/// Neighbours compared with each pixel: two rings, as fractions of the long edge.
const RINGS: [f32; 2] = [0.008, 0.018];
/// How alike two colours must be to have moved alike, in Lab units.
const ALIKE: f32 = 3.5;
/// Lightness above which a render is as good as white.
const BLOWN: f32 = 97.0;
/// A step this many L apart from its neighbours can be seen on a smooth surface.
const STEP: f32 = 2.0;
/// How strong a run of such steps must be, on average, to be worth a look. Good edits with
/// Subject, Background and Sky Masks on nine RAWs reach 2.7; hard Mask edges start at 3.3.
const NOTICEABLE: f32 = 2.8;
/// The eye adapts to what's around a pixel, this share of the long edge across: beside a
/// bright wall, a step in black cloth has to be bigger to be seen. L added to both sides, so
/// a step in a dark frame counts in full.
const AROUND: f32 = 0.025;
const GLARE: f32 = 10.0;

impl Pair {
    /// `before` and `after` show the same framing at the same size.
    pub fn new(before: &RgbImage, after: &RgbImage) -> crate::Result<Pair> {
        if (before.width, before.height) != (after.width, after.height) || before.width < 32 {
            return Err(crate::Error("these renders can't be compared".into()));
        }
        let (width, height) = (before.width, before.height);
        let labs = |img: &RgbImage| -> Vec<[f32; 3]> {
            img.data
                .par_chunks_exact(3)
                .map(|p| lab([p[0] as f32, p[1] as f32, p[2] as f32]))
                .collect()
        };
        let (b, a) = (labs(before), labs(after));
        let r = (width.max(height) / 700).max(1);
        let blur = |f: &(dyn Fn(usize) -> f32 + Sync)| {
            let plane: Vec<f32> = (0..width * height).into_par_iter().map(f).collect();
            box_blur(&plane, width, height, r)
        };
        let planes: Vec<Vec<f32>> = (0..3).map(|c| blur(&|i| b[i][c])).collect();
        let change = blur(&|i| a[i][0] - b[i][0]);
        let both = |f: &(dyn Fn(&[u8]) -> bool + Sync)| {
            before
                .data
                .par_chunks_exact(3)
                .zip(after.data.par_chunks_exact(3))
                .map(|(b, a)| (f(b), f(a)))
                .collect()
        };
        Ok(Pair {
            width,
            height,
            smooth: (0..width * height)
                .map(|i| [planes[0][i], planes[1][i], planes[2][i]])
                .collect(),
            change,
            white: both(&|p| p.iter().any(|&c| c >= 253)),
            black: both(&|p| p.iter().all(|&c| c <= 2)),
            before: b,
            after: a,
        })
    }

    /// Everything found, the most visible first, at most `most` of each kind.
    pub fn findings(&self, layers: &[Layer], most: usize) -> Vec<Finding> {
        let mut out = self.steps(layers, most);
        out.extend(self.noise(layers, most));
        out.extend(self.clipping(layers));
        out
    }

    /// How an area changed. `weight` is 0..1 per pixel; None when it is empty.
    pub fn area(&self, weight: impl Fn(usize) -> f32 + Sync) -> Option<Change> {
        let n = self.before.len();
        let sum = (0..n)
            .into_par_iter()
            .fold(
                || [0f64; 7],
                |mut s, i| {
                    let w = weight(i) as f64;
                    if w > 0.0 {
                        let (b, a) = (self.before[i], self.after[i]);
                        let chroma = |p: [f32; 3]| (p[1] as f64).hypot(p[2] as f64);
                        for (s, v) in s.iter_mut().zip([
                            1.0,
                            b[0] as f64,
                            chroma(b),
                            self.white[i].0 as u8 as f64,
                            a[0] as f64,
                            chroma(a),
                            self.white[i].1 as u8 as f64,
                        ]) {
                            *s += v * w;
                        }
                    }
                    s
                },
            )
            .reduce(|| [0.0; 7], |a, b| std::array::from_fn(|i| a[i] + b[i]));
        if sum[0] < 16.0 {
            return None;
        }
        let r1 = |v: f64| (v * 10.0).round() / 10.0;
        let read = |k: usize| Area {
            light: r1(sum[k] / sum[0]),
            chroma: r1(sum[k + 1] / sum[0]),
            clipped: r1(sum[k + 2] / sum[0] * 100.0),
        };
        Some(Change {
            covers: r1(sum[0] / n as f64 * 100.0),
            before: read(1),
            after: read(4),
        })
    }

    /// How a layer's area changed.
    pub fn layer(&self, l: &Layer) -> Option<Change> {
        self.area(|i| l.plane[i])
    }

    /// How a face's middle (its skin more than its hair) changed.
    pub fn face(&self, f: &FaceBox) -> Option<Change> {
        let (w, h) = (self.width as f64, self.height as f64);
        self.area(|i| {
            let x = ((i % self.width) as f64 / w - f.x - f.w / 2.0) / (f.w * 0.35);
            let y = ((i / self.width) as f64 / h - f.y - f.h / 2.0) / (f.h * 0.35);
            (x * x + y * y <= 1.0) as u8 as f32
        })
    }

    /// Each pixel's change in L beyond what its neighbours of about the same colour explain:
    /// their average change, and how that change grows with lightness (which is all a tone
    /// slider does). Zero where too few neighbours match to tell, or in blown highlights,
    /// where the same white hides different light.
    fn unexplained(&self) -> Vec<f32> {
        let long = self.width.max(self.height) as f32;
        let ring: Vec<(isize, isize)> = RINGS
            .iter()
            .flat_map(|r| {
                (0..12).map(move |k| {
                    let (s, c) = (k as f32 * std::f32::consts::TAU / 12.0).sin_cos();
                    (
                        (c * r * long).round() as isize,
                        (s * r * long).round() as isize,
                    )
                })
            })
            .collect();
        let (w, h) = (self.width as isize, self.height as isize);
        let blown = |i: usize| self.white[i].0 || self.smooth[i][0] > BLOWN;
        (0..self.smooth.len())
            .into_par_iter()
            .map(|i| {
                let (x, y) = ((i as isize) % w, (i as isize) / w);
                let here = self.smooth[i];
                if blown(i) {
                    return 0.0;
                }
                // Weighted sums of the neighbours' lightness offset, their change, and both.
                let (mut n, mut l, mut c, mut ll, mut lc) = (0f32, 0f32, 0f32, 0f32, 0f32);
                for (dx, dy) in &ring {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let j = (ny * w + nx) as usize;
                    if blown(j) {
                        continue;
                    }
                    let there = self.smooth[j];
                    let d2: f32 = (0..3).map(|k| (there[k] - here[k]).powi(2)).sum();
                    let k = (-d2 / (2.0 * ALIKE * ALIKE)).exp();
                    let (dl, dc) = (there[0] - here[0], self.change[j]);
                    n += k;
                    l += k * dl;
                    c += k * dc;
                    ll += k * dl * dl;
                    lc += k * dl * dc;
                }
                if n < 5.0 {
                    return 0.0;
                }
                let (ml, mc) = (l / n, c / n);
                let slope = (lc / n - ml * mc) / (ll / n - ml * ml + 1.0);
                self.change[i] - (mc - slope * ml)
            })
            .collect()
    }

    /// [`Self::unexplained`] as far as the eye can tell: less on the dark side of a bright
    /// outline. Black clothes against a lit wall had a "halo" on nearly every frame
    /// (2027-01-01) where a Mask's soft edge met the cloth, and nothing to see there.
    fn visible(&self) -> Vec<f32> {
        let (w, h) = (self.width, self.height);
        let light: Vec<f32> = self.smooth.par_iter().map(|p| p[0]).collect();
        let around = box_blur(&light, w, h, (w.max(h) as f32 * AROUND) as usize);
        let mut odd = self.unexplained();
        odd.par_iter_mut()
            .zip(light.par_iter().zip(&around))
            .for_each(|(v, (here, around))| {
                *v *= ((here + GLARE) / (around + GLARE)).clamp(0.0, 1.0)
            });
        odd
    }

    /// Seams and halos.
    fn steps(&self, layers: &[Layer], most: usize) -> Vec<Finding> {
        let odd = self.visible();
        let (w, h) = (self.width, self.height);
        let long = w.max(h);
        // A strong outline close by makes it a halo rather than a seam.
        let edge: Vec<f32> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let l = |x: usize, y: usize| self.smooth[y * w + x][0];
                if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                    return 0.0;
                }
                ((l(x + 1, y) - l(x - 1, y)).hypot(l(x, y + 1) - l(x, y - 1)) > 10.0) as u8 as f32
            })
            .collect();
        let near_edge = box_blur(&edge, w, h, (long / 100).max(2));
        let tile = (long / 32).max(8);
        let mut tiles: Vec<(f32, usize, usize, bool)> = Vec::new();
        for ty in 0..h.div_ceil(tile) {
            for tx in 0..w.div_ceil(tile) {
                let mut hits = 0usize;
                let (mut sum, mut at, mut edges) = (0f32, [0usize; 2], 0f32);
                let mut signs = [0usize; 2];
                for y in ty * tile..((ty + 1) * tile).min(h) {
                    for x in tx * tile..((tx + 1) * tile).min(w) {
                        let v = odd[y * w + x];
                        if v.abs() >= STEP {
                            hits += 1;
                            sum += v.abs();
                            at[0] += x;
                            at[1] += y;
                            edges += (near_edge[y * w + x] > 0.0) as u8 as f32;
                            signs[(v > 0.0) as usize] += 1;
                        }
                    }
                }
                // A line across the tile, not a few stray pixels.
                if hits >= tile * 2 && sum / hits as f32 >= NOTICEABLE {
                    let halo = edges / hits as f32 > 0.5;
                    tiles.push((sum / hits as f32, at[0] / hits, at[1] / hits, halo));
                }
            }
        }
        tiles.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<Finding> = Vec::new();
        for (amount, x, y, halo) in tiles {
            let kind = if halo { Kind::Halo } else { Kind::Seam };
            let (fx, fy) = (x as f64 / w as f64, y as f64 / h as f64);
            let same = |f: &&Finding| f.kind == kind;
            if out.iter().filter(same).count() >= most
                || out.iter().any(|f| (f.x - fx).hypot(f.y - fy) < 0.12)
            {
                continue;
            }
            let layer = self.edge_owner(layers, x, y);
            let what = match kind {
                Kind::Halo => "a glow or dark line along an outline",
                _ => "a visible step where the Photo was smooth",
            };
            out.push(Finding {
                kind,
                x: r3(fx),
                y: r3(fy),
                amount: r3(amount as f64),
                note: match layer {
                    Some(l) => format!("{what}, at the edge of {}", l.name),
                    None => what.into(),
                },
                local_id: layer.map(|l| l.id.clone()),
            });
        }
        out
    }

    /// The layer whose weight changes most around a point.
    fn edge_owner<'a>(&self, layers: &'a [Layer], x: usize, y: usize) -> Option<&'a Layer> {
        let r = (self.width.max(self.height) / 48).max(4);
        layers
            .iter()
            .filter_map(|l| {
                let (mut lo, mut hi) = (1f32, 0f32);
                for ny in (y.saturating_sub(r)..(y + r).min(self.height)).step_by(2) {
                    for nx in (x.saturating_sub(r)..(x + r).min(self.width)).step_by(2) {
                        let v = l.plane[ny * self.width + nx];
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                (hi - lo > 0.25).then_some((hi - lo, l))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, l)| l)
    }

    /// The layer that covers a point most.
    fn area_owner<'a>(&self, layers: &'a [Layer], x: usize, y: usize) -> Option<&'a Layer> {
        layers
            .iter()
            .map(|l| (l.plane[y * self.width + x], l))
            .filter(|(v, _)| *v > 0.5)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, l)| l)
    }

    /// Smooth, dark areas that got grainier.
    fn noise(&self, layers: &[Layer], most: usize) -> Vec<Finding> {
        let tile = (self.width.max(self.height) / 48).max(8);
        let mut found: Vec<(f64, usize, usize)> = Vec::new();
        for y in (0..self.height.saturating_sub(tile)).step_by(tile) {
            for x in (0..self.width.saturating_sub(tile)).step_by(tile) {
                let (b, light) = self.grain(&self.before, x, y, tile);
                let (a, _) = self.grain(&self.after, x, y, tile);
                if light < 35.0 && b < 1.2 && a > 1.6 && a > b * 1.8 {
                    found.push((a, x + tile / 2, y + tile / 2));
                }
            }
        }
        // One grainy tile is texture; a patch of them is noise.
        if found.len() < 6 {
            return Vec::new();
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<Finding> = Vec::new();
        for (amount, x, y) in found {
            let (fx, fy) = (x as f64 / self.width as f64, y as f64 / self.height as f64);
            if out.len() >= most || out.iter().any(|f| (f.x - fx).hypot(f.y - fy) < 0.2) {
                continue;
            }
            let layer = self.area_owner(layers, x, y);
            out.push(Finding {
                kind: Kind::LiftedNoise,
                x: r3(fx),
                y: r3(fy),
                amount: r3(amount),
                local_id: layer.map(|l| l.id.clone()),
                note: "noise showing in lifted shadows".into(),
            });
        }
        out
    }

    /// Fine-scale spread of L in a tile (robust to one edge crossing it), and its lightness.
    fn grain(&self, px: &[[f32; 3]], x0: usize, y0: usize, tile: usize) -> (f64, f64) {
        let mut d = Vec::with_capacity(tile * tile);
        let mut sum = 0f64;
        for y in y0..y0 + tile - 1 {
            for x in x0..x0 + tile - 1 {
                let l = |x: usize, y: usize| px[y * self.width + x][0];
                // The diagonal difference cancels any smooth gradient.
                let v = l(x, y) - l(x + 1, y) - l(x, y + 1) + l(x + 1, y + 1);
                d.push(v.abs());
                sum += l(x, y) as f64;
            }
        }
        let n = d.len();
        let (_, median, _) = d.select_nth_unstable_by(n / 2, |a, b| a.total_cmp(b));
        (*median as f64 / 0.6745 / 2.0, sum / n as f64)
    }

    /// Pixels newly blown or crushed, where most of them are.
    fn clipping(&self, layers: &[Layer]) -> Vec<Finding> {
        [
            (
                Kind::Clipped,
                &self.white,
                1.0,
                "highlights newly blown to white",
            ),
            (
                Kind::Crushed,
                &self.black,
                3.0,
                "shadows newly crushed to black",
            ),
        ]
        .into_iter()
        .filter_map(|(kind, plane, limit, note)| {
            let new = |i: usize| (plane[i].1 && !plane[i].0) as u8 as f32;
            let map: Vec<f32> = (0..plane.len()).into_par_iter().map(new).collect();
            let pct = map.iter().sum::<f32>() as f64 / map.len() as f64 * 100.0;
            if pct < limit {
                return None;
            }
            let dense = box_blur(
                &map,
                self.width,
                self.height,
                (self.width.max(self.height) / 40).max(4),
            );
            let at = (0..dense.len()).max_by(|&a, &b| dense[a].total_cmp(&dense[b]))?;
            let (x, y) = (at % self.width, at / self.width);
            Some(Finding {
                kind,
                x: r3(x as f64 / self.width as f64),
                y: r3(y as f64 / self.height as f64),
                amount: (pct * 10.0).round() / 10.0,
                local_id: self.area_owner(layers, x, y).map(|l| l.id.clone()),
                note: format!("{pct:.1}% of the frame: {note}"),
            })
        })
        .collect()
    }
}

/// How far to either side of a Layer's edge the two sides are compared, as a share of the
/// long edge: past the softness of a feathered edge, and short enough to stay beside it.
const BESIDE: f32 = 0.015;
/// How much of that must be Layer on one side and not on the other for it to be an edge. A
/// clean one reaches 0.125; a gradient across the frame stays near 0.
const AN_EDGE: f32 = 0.03;
/// How far apart (L and color together) the Layers may push a person and what is beside them.
/// Of Greg's New Year's Eve edits (2027-01-01), the nine called "masked and then brightened"
/// measure 12.9 to 39, and the same nine in the edits Greg liked 11.2 and down.
const CUT_OUT: f64 = 12.0;

/// People the Layers cut out of their surroundings: a wall darkened up to their outline, or a
/// face lifted off its neck. Light in a room falls on a person and the wall beside them alike,
/// so a big difference between the two that the Photo never had looks like a cut-out, however
/// clean the Mask's edge is. [`Pair::findings`] sees a halo beside the edge at most: at
/// the outline itself the two sides never had the same color.
///
/// `plain` is `after` without its Layers, and `people` how much of a person each pixel is.
/// At most one Finding per Layer, the strongest first.
pub fn cut_outs(
    plain: &RgbImage,
    after: &RgbImage,
    people: &[f32],
    layers: &[Layer],
) -> Vec<Finding> {
    let (w, h) = (after.width, after.height);
    if (plain.width, plain.height) != (w, h) || people.len() != w * h {
        return Vec::new();
    }
    let long = w.max(h);
    let r = ((long as f32 * BESIDE) as usize).max(2);
    let blur = |f: &(dyn Fn(usize) -> f32 + Sync)| {
        let plane: Vec<f32> = (0..w * h).into_par_iter().map(f).collect();
        box_blur(&plane, w, h, r)
    };
    let px = |img: &RgbImage, i: usize| {
        let p = &img.data[i * 3..i * 3 + 3];
        lab([p[0] as f32, p[1] as f32, p[2] as f32])
    };
    let change: Vec<[f32; 3]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (a, b) = (px(after, i), px(plain, i));
            std::array::from_fn(|c| a[c] - b[c])
        })
        .collect();
    let near = blur(&|i| people[i]);
    let mut out: Vec<Finding> = layers
        .iter()
        .filter_map(|l| {
            let mean = box_blur(&l.plane, w, h, r);
            // How much more, and less, of the Layer each pixel has than its surroundings.
            let on = |i: usize| (l.plane[i] - mean[i]).max(0.0);
            let off = |i: usize| (mean[i] - l.plane[i]).max(0.0);
            let (ons, offs) = (blur(&on), blur(&off));
            let sides: Vec<(Vec<f32>, Vec<f32>)> = (0..3)
                .map(|c| {
                    (
                        blur(&|i| change[i][c] * on(i)),
                        blur(&|i| change[i][c] * off(i)),
                    )
                })
                .collect();
            let mut steps: Vec<(f32, usize)> = (0..w * h)
                .into_par_iter()
                .filter(|&i| near[i] > 0.1 && ons[i] > AN_EDGE && offs[i] > AN_EDGE)
                .map(|i| {
                    let step = sides
                        .iter()
                        .map(|(a, b)| (a[i] / ons[i] - b[i] / offs[i]).powi(2));
                    (step.sum::<f32>().sqrt(), i)
                })
                .collect();
            // A line as long as a face, not a speck.
            if steps.len() < r * long / 8 {
                return None;
            }
            steps.par_sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let (amount, _) = steps[steps.len() * 9 / 10];
            if (amount as f64) < CUT_OUT {
                return None;
            }
            let (_, at) = steps[steps.len() * 19 / 20];
            Some(Finding {
                kind: Kind::CutOut,
                x: r3((at % w) as f64 / w as f64),
                y: r3((at / w) as f64 / h as f64),
                amount: r3(amount as f64),
                local_id: Some(l.id.clone()),
                note: format!(
                    "{} stops at a person's outline, so they look cut out: make it weaker, or \
                     let the light fade across them and the room with a linear or radial Mask",
                    l.name
                ),
            })
        })
        .collect();
    out.sort_by(|a, b| b.amount.total_cmp(&a.amount));
    out
}

/// Fine detail kept in a 1:1 crop, as a share of what was there (1 = all of it): pores and
/// fine lines, a few pixels across, so neither grain nor the shape of the face counts.
/// Measured against how much the edit moved the crop's overall contrast, so a brighter or
/// flatter edit isn't called smoother. None when the crop had no fine detail to lose.
pub fn detail_kept(before: &RgbImage, after: &RgbImage) -> Option<f64> {
    if before.width < 32 || before.height < 32 || before.data.len() != after.data.len() {
        return None;
    }
    let (w, h) = (before.width, before.height);
    let read = |img: &RgbImage| -> (f64, Vec<f32>) {
        let l: Vec<f32> = img
            .data
            .par_chunks_exact(3)
            .map(|p| lab([p[0] as f32, p[1] as f32, p[2] as f32])[0])
            .collect();
        let (near, far) = (box_blur(&l, w, h, 1), box_blur(&l, w, h, 6));
        let mut fine: Vec<f32> = near.iter().zip(&far).map(|(a, b)| (a - b).abs()).collect();
        // The median: skin is most of a face crop, lashes and hair are the rest.
        let mid = fine.len() / 2;
        let kept = *fine.select_nth_unstable_by(mid, |a, b| a.total_cmp(b)).1 as f64;
        (kept, box_blur(&l, w, h, 16))
    };
    let ((fine_b, form_b), (fine_a, form_a)) = (read(before), read(after));
    if fine_b < 0.12 {
        return None;
    }
    // How the edit scaled the crop's broad light and shade: the slope of after on before,
    // held near 1 where the crop is too flat to tell.
    let n = form_b.len() as f64;
    let mean = |v: &[f32]| v.iter().map(|&x| x as f64).sum::<f64>() / n;
    let (mb, ma) = (mean(&form_b), mean(&form_a));
    let (mut both, mut var) = (0f64, 0f64);
    for (&b, &a) in form_b.iter().zip(&form_a) {
        let d = b as f64 - mb;
        both += d * (a as f64 - ma);
        var += d * d;
    }
    let slope = ((both / n + 4.0) / (var / n + 4.0)).clamp(0.5, 2.0);
    Some(r3(fine_a / (fine_b * slope)))
}

/// The share of fine detail below which a face reads as smoothed over. On real faces Auto,
/// a film look and Skin at 60 keep 0.93 or more, Texture at -40 keeps 0.67, and Skin at 100
/// with Texture at -60 keeps 0.33 to 0.5.
pub const SMOOTHED: f64 = 0.6;

fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 480;
    const H: usize = 320;

    #[test]
    fn the_busiest_spot_is_where_the_detail_is() {
        let mut img = RgbImage {
            width: 400,
            height: 300,
            data: vec![180; 400 * 300 * 3],
        };
        for y in 210..250 {
            for x in 60..100 {
                img.data[(y * 400 + x) * 3] = if (x + y) % 2 == 0 { 0 } else { 255 };
            }
        }
        let (x, y) = busiest(&img, 0.1);
        assert!(
            (0.1..0.3).contains(&x) && (0.7..0.84).contains(&y),
            "{x} {y}"
        );
    }

    /// A plain wall lit from the left with a dark door, and a little sensor noise.
    fn scene() -> RgbImage {
        let mut s = 11u32;
        let mut data = Vec::new();
        for y in 0..H {
            for x in 0..W {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (s >> 24) as f32 / 255.0 * 3.0 - 1.5;
                let door = (330..420).contains(&x) && y > 90;
                let v = if door {
                    40.0
                } else {
                    170.0 - x as f32 * 0.1 - y as f32 * 0.05
                };
                for tint in [4.0, 0.0, -6.0] {
                    data.push((v + tint + noise).clamp(0.0, 255.0) as u8);
                }
            }
        }
        RgbImage {
            width: W,
            height: H,
            data,
        }
    }

    fn map(img: &RgbImage, f: impl Fn(usize, usize, f32) -> f32) -> RgbImage {
        let data = img
            .data
            .iter()
            .enumerate()
            .map(|(i, &v)| f(i / 3 % W, i / 3 / W, v as f32).clamp(0.0, 255.0) as u8)
            .collect();
        RgbImage { data, ..*img }
    }

    /// A round Mask centred on the wall, its edge `soft` pixels wide.
    fn round(soft: f32) -> Layer {
        let plane = (0..W * H)
            .map(|i| {
                let d = ((i % W) as f32 - 160.0).hypot((i / W) as f32 - 160.0);
                ((80.0 + soft / 2.0 - d) / soft).clamp(0.0, 1.0)
            })
            .collect();
        Layer {
            id: "face-lift".into(),
            name: "Face lift".into(),
            plane,
        }
    }

    fn lift(l: &Layer, by: f32) -> RgbImage {
        map(&scene(), |x, y, v| v + by * l.plane[y * W + x])
    }

    fn kinds(after: &RgbImage, layers: &[Layer]) -> Vec<Kind> {
        let pair = Pair::new(&scene(), after).unwrap();
        pair.findings(layers, 3)
            .into_iter()
            .map(|f| f.kind)
            .collect()
    }

    #[test]
    fn an_edit_to_the_whole_photo_is_not_a_seam() {
        assert!(kinds(&scene(), &[]).is_empty(), "no change");
        let brighter = map(&scene(), |_, _, v| 255.0 * (v / 255.0).powf(0.7));
        assert!(
            kinds(&brighter, &[]).is_empty(),
            "{:?}",
            kinds(&brighter, &[])
        );
        let contrast = map(&scene(), |_, _, v| (v - 128.0) * 1.35 + 128.0);
        assert!(
            kinds(&contrast, &[]).is_empty(),
            "{:?}",
            kinds(&contrast, &[])
        );
    }

    #[test]
    fn a_hard_mask_edge_is_a_seam_and_names_its_layer() {
        let l = round(3.0);
        let after = lift(&l, 32.0); // half a stop
        let pair = Pair::new(&scene(), &after).unwrap();
        let found = pair.findings(std::slice::from_ref(&l), 3);
        let seam = found.iter().find(|f| f.kind == Kind::Seam).expect("a seam");
        assert_eq!(seam.local_id.as_deref(), Some("face-lift"));
        let d = ((seam.x * W as f64) - 160.0).hypot(seam.y * H as f64 - 160.0);
        assert!((60.0..100.0).contains(&d), "on the Mask's edge, {d} px out");
    }

    #[test]
    fn a_soft_mask_and_a_gentle_one_pass() {
        let soft = round(130.0);
        assert!(kinds(&lift(&soft, 25.0), &[soft]).is_empty());
        let gentle = round(3.0);
        assert!(kinds(&lift(&gentle, 3.0), &[gentle]).is_empty());
    }

    #[test]
    fn a_glow_along_an_outline_is_a_halo() {
        // Brighter wall within 6 px of the door.
        let after = map(&scene(), |x, y, v| {
            let near = (324..330).contains(&x) && y > 90;
            v + if near { 30.0 } else { 0.0 }
        });
        assert!(
            kinds(&after, &[]).contains(&Kind::Halo),
            "{:?}",
            kinds(&after, &[])
        );
    }

    #[test]
    fn a_faint_rim_counts_on_the_lit_wall_and_not_in_the_black_beside_it() {
        // About 6 L brighter in both, in the 6 px on either side of the door's edge.
        let rim = |from: usize, by: f32| {
            let after = map(&scene(), |x, y, v| {
                let here = (from..from + 6).contains(&x) && y > 90;
                v + if here { by } else { 0.0 }
            });
            kinds(&after, &[])
        };
        assert!(rim(324, 17.0).contains(&Kind::Halo), "on the wall");
        assert_eq!(rim(330, 14.0), [], "in the dark door");
        assert!(rim(330, 45.0).contains(&Kind::Halo), "a rim anyone sees");
    }

    /// The edit Greg called "masked and then brightened" (2027-01-01): a clean Mask edge at a
    /// person, and the wall behind them two stops darker.
    #[test]
    fn a_person_kept_bright_against_a_darkened_wall_is_a_cut_out() {
        let person = round(3.0);
        let wall = |soft: f32| Layer {
            id: "walls".into(),
            name: "Walls".into(),
            plane: round(soft).plane.iter().map(|p| 1.0 - p).collect(),
        };
        let found = |l: Layer, keeps: f32| {
            let after = map(&scene(), |x, y, v| {
                v * (1.0 - (1.0 - keeps) * l.plane[y * W + x])
            });
            cut_outs(&scene(), &after, &person.plane, &[l])
        };
        let cut = found(wall(3.0), 0.5);
        assert_eq!(cut.len(), 1, "{cut:?}");
        assert_eq!(cut[0].kind, Kind::CutOut);
        assert_eq!(cut[0].local_id.as_deref(), Some("walls"));
        let d = (cut[0].x * W as f64 - 160.0).hypot(cut[0].y * H as f64 - 160.0);
        assert!((65.0..95.0).contains(&d), "at their outline, {d} px out");
        // A third of a stop (sRGB 0.9) is what a printer would burn in.
        assert!(found(wall(3.0), 0.9).is_empty());
        // The same two stops falling off across the person and the wall alike.
        let fall = Layer {
            plane: (0..W * H).map(|i| (i % W) as f32 / W as f32).collect(),
            ..wall(3.0)
        };
        assert!(found(fall, 0.5).is_empty());
        // And a door darkened with nobody near it is an ordinary local edit.
        let door = Layer {
            plane: (0..W * H)
                .map(|i| ((330..420).contains(&(i % W)) && i / W > 90) as u8 as f32)
                .collect(),
            ..wall(3.0)
        };
        assert!(found(door, 0.5).is_empty());
    }

    #[test]
    fn blown_highlights_and_lifted_noise_are_found() {
        let blown = map(&scene(), |_, _, v| if v > 140.0 { 255.0 } else { v });
        assert!(kinds(&blown, &[]).contains(&Kind::Clipped));
        // The door's noise, three times over, as a big shadow lift brings up.
        let lifted = map(&scene(), |x, y, v| {
            let door = (330..420).contains(&x) && y > 90;
            if door {
                (v - 40.0) * 4.0 + 60.0
            } else {
                v
            }
        });
        assert!(
            kinds(&lifted, &[]).contains(&Kind::LiftedNoise),
            "{:?}",
            kinds(&lifted, &[])
        );
    }

    #[test]
    fn smoothing_loses_detail_and_brightening_does_not() {
        // Pores: detail about six pixels across.
        let img = map(&scene(), |x, y, v| {
            v + 6.0 * (x as f32 * 1.05).sin() * (y as f32 * 1.05).sin()
        });
        let smooth = {
            let plane = |c: usize| -> Vec<f32> {
                let p: Vec<f32> = img
                    .data
                    .iter()
                    .skip(c)
                    .step_by(3)
                    .map(|&v| v as f32)
                    .collect();
                box_blur(&p, W, H, 3)
            };
            let (r, g, b) = (plane(0), plane(1), plane(2));
            RgbImage {
                width: W,
                height: H,
                data: (0..W * H)
                    .flat_map(|i| [r[i] as u8, g[i] as u8, b[i] as u8])
                    .collect(),
            }
        };
        assert!(detail_kept(&img, &smooth).unwrap() < SMOOTHED);
        assert!(detail_kept(&img, &img).unwrap() > 0.99);
        let bright = map(&img, |_, _, v| v * 1.15);
        assert!(detail_kept(&img, &bright).unwrap() > 0.8);
    }

    #[test]
    fn an_area_reports_what_changed_inside_it() {
        let l = round(3.0);
        let pair = Pair::new(&scene(), &lift(&l, 25.0)).unwrap();
        let c = pair.layer(&l).unwrap();
        assert!(c.after.light - c.before.light > 6.0, "{c:?}");
        assert!((c.covers - 13.0).abs() < 1.0, "{c:?}");
        assert!(pair.area(|_| 0.0).is_none());
    }
}
