//! Is a decoded RAW whole? A card that loses writes hands back a file whose header and
//! first rows are right and whose sensor data turns into something else partway down: old
//! data from another photo, or noise (Greg's 2026-11-06 card: DSC08299's bottom 40% was a
//! December 2025 frame's bytes). Every check before decode passes such a file, so this one
//! reads the mosaic itself.
//!
//! The test: the sensor sees a continuous scene, so a pixel and the same-colour pixel two
//! rows down differ by a little. In damaged rows they differ by a large share of the range,
//! band after band. A run of such bands, against the photo's own
//! typical rows, is damage; a single busy band (foliage, a starburst) is not.

use crate::RawPhoto;
use serde::Serialize;

/// Rows per band the mosaic is judged in.
const BAND: usize = 32;
/// A band is broken when its vertical change is this many times the photo's typical band's...
const RATIO: f32 = 6.0;
/// ...and at least this share of the range between black and white. A photo's busiest bands
/// measure under 0.03 (Greg's boat and Halloween Shoots, 2026-11-07); noise or another
/// photo's compressed bytes read as samples measure 0.3 and up (DSC08299: 1.4). Clipped
/// highlights don't count: a blown window is a photo, not damage.
const FLOOR: f32 = 0.15;
/// Damage is a run of broken bands at least this share of the photo's height.
const MIN_RUN: f32 = 0.03;

/// Where a RAW's sensor data stops being a photo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Damage {
    /// Down the (unrotated) sensor where the first damaged run starts, 0 to 1.
    pub from: f32,
    /// Share of the photo's rows in damaged runs, 0 to 1.
    pub share: f32,
}

/// The damage in a decoded RAW, or None when every band looks like a photo.
pub fn check(raw: &RawPhoto) -> Option<Damage> {
    let (x0, y0, w, h) = raw.crop;
    let black = raw.black.iter().copied().fold(f32::MAX, f32::min);
    let white = raw.white.iter().copied().fold(0.0, f32::max);
    check_mosaic(&raw.mosaic, raw.sensor_width, (x0, y0, w, h), black, white)
}

/// [`check`] on a bare mosaic: `crop` is (x, y, w, h) inside rows `stride` samples long.
pub fn check_mosaic(
    mosaic: &[u16],
    stride: usize,
    crop: (usize, usize, usize, usize),
    black: f32,
    white: f32,
) -> Option<Damage> {
    let (x0, y0, w, h) = crop;
    let range = (white - black).max(1.0);
    let bands = h.saturating_sub(2) / BAND;
    if bands < 4 || w < 8 {
        return None;
    }
    // Per band: mean |p - p two rows down| over every 4th column, as a share of the range.
    let stats: Vec<f32> = (0..bands)
        .map(|b| {
            let (mut diff, mut n) = (0f64, 0usize);
            for y in (y0 + b * BAND..y0 + (b + 1) * BAND).step_by(2) {
                if y + 2 >= y0 + h {
                    break;
                }
                let (row, below) = (y * stride, (y + 2) * stride);
                for x in (x0..x0 + w).step_by(4) {
                    let (Some(&a), Some(&c)) = (mosaic.get(row + x), mosaic.get(below + x)) else {
                        continue;
                    };
                    diff += (a as f64 - c as f64).abs();
                    n += 1;
                }
            }
            (diff / n.max(1) as f64) as f32 / range
        })
        .collect();
    let mut sorted = stats.clone();
    sorted.sort_by(f32::total_cmp);
    let typical = sorted[sorted.len() / 4].max(1e-4); // a quiet quarter, not the median a big
                                                      // damaged tail would drag up
    let broken: Vec<bool> = stats
        .iter()
        .map(|&v| v > typical * RATIO && v > FLOOR)
        .collect();
    let min_run = ((bands as f32 * MIN_RUN).ceil() as usize).max(2);
    let (mut first, mut damaged, mut run) = (None, 0usize, 0usize);
    for (i, &b) in broken.iter().chain([false].iter()).enumerate() {
        if b {
            run += 1;
            continue;
        }
        if run >= min_run {
            first.get_or_insert(i - run);
            damaged += run;
        }
        run = 0;
    }
    let noise = first.map(|f| Damage {
        from: f as f32 / bands as f32,
        share: damaged as f32 / bands as f32,
    });
    noise.or_else(|| seam(mosaic, stride, crop, range))
}

/// A seam is one row pair where most of the width jumps by this many times the rows around it...
const SEAM_RATIO: f32 = 6.0;
/// ...and by at least this share of the range. Greg's sharpest real rows measure under 0.008
/// (a 61 MP A7R V frame); another photo's tail spliced in at 58% measured 0.036.
const SEAM_FLOOR: f32 = 0.02;
/// ...while the row pairs just above and below change less than this share of the jump.
const SEAM_SHARP: f32 = 0.35;

/// The other way a card loses a photo: its tail is another photo's data, which decodes as a
/// picture (often magenta, the colour filter shifted), not noise. Where the data switches, the
/// whole width jumps at a single row, sharper than any focused edge at this resolution.
/// Damage from there to the bottom.
fn seam(
    mosaic: &[u16],
    stride: usize,
    (x0, y0, w, h): (usize, usize, usize, usize),
    range: f32,
) -> Option<Damage> {
    // d[i]: the median over every 8th column of |p(y) - p(y + 2)|, y = y0 + 2i (same colour).
    let pairs = h.saturating_sub(2) / 2;
    let d: Vec<f32> = (0..pairs)
        .map(|i| {
            let y = y0 + 2 * i;
            let (row, below) = (y * stride, (y + 2) * stride);
            let mut v: Vec<u16> = (x0..x0 + w)
                .step_by(8)
                .filter_map(|x| Some(mosaic.get(row + x)?.abs_diff(*mosaic.get(below + x)?)))
                .collect();
            if v.is_empty() {
                return 0.0;
            }
            let mid = v.len() / 2;
            *v.select_nth_unstable(mid).1 as f32 / range
        })
        .collect();
    const AROUND: usize = 32;
    for i in AROUND..pairs.saturating_sub(AROUND) {
        let mut near: Vec<f32> = d[i - AROUND..i - 1]
            .iter()
            .chain(&d[i + 2..i + AROUND])
            .copied()
            .collect();
        let mid = near.len() / 2;
        let local = near.select_nth_unstable_by(mid, f32::total_cmp).1.max(1e-4);
        let jump = d[i];
        if jump > SEAM_FLOOR
            && jump > local * SEAM_RATIO
            && d[i - 1].max(d[i + 1]) < jump * SEAM_SHARP
        {
            let from = (2 * i + 2) as f32 / h as f32;
            return Some(Damage {
                from,
                share: 1.0 - from,
            });
        }
    }
    None
}
