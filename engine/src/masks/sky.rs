//! Finishing the scene model's sky. It is sure of blue sky and calls blank white sky a wall
//! and thick cloud a hill, so its plane comes out torn there, and an adjustment through it
//! leaves smudges (DSC07903, 2026-12-31). [`complete`] grows from the cells it is sure of
//! into the white and the cloud they touch, and drops the haze of doubt everywhere else.
//! It is also sure of a white wall in shade, below a roof or vines (DSC05699, 2027-01-01),
//! so sure sky under something solid and darker than the sky over it is dropped first.

/// At least this probability is sky the model is sure of.
const SURE: f32 = 0.6;
/// Doubt worth hearing: with it, a cell as bright as the sure sky is cloud.
const DOUBT: f32 = 0.08;
/// Every channel above this is blank white, where the model sees nothing to go by.
const BLANK: f32 = 0.86;
/// Most a channel may change from one cell of blank white to the next.
const SMOOTH: f32 = 0.035;
/// Fewer sure cells than this share of the frame say too little to grow from.
const ENOUGH: f32 = 0.0018;
/// A run of this share of the frame's height that isn't sky, under sky, is something solid.
const GAP: f32 = 0.05;
/// Sky under something solid that is darker than the sky over it by more than this is a
/// wall in shade.
const DARKER: f32 = 0.06;
/// Cells around the finished sky that keep the model's own soft edge.
const EDGE: usize = 2;

/// The sky as one solid region, from the model's probability per cell (`w` cells a row), the
/// cells' colours (0..1) and which cells are people. Without enough sure sky, `sky` as it was.
pub fn complete(sky: &[f32], colours: &[[f32; 3]], people: &[bool], w: usize) -> Vec<f32> {
    let h = sky.len() / w.max(1);
    let light = |i: usize| {
        let [r, g, b] = colours[i];
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let walls = walls(sky, &light, w);
    let mut open: Vec<usize> = (0..sky.len())
        .filter(|&i| sky[i] > SURE && !walls[i])
        .collect();
    if (open.len() as f32) < ENOUGH * sky.len() as f32 {
        return sky.to_vec();
    }
    let mut lights: Vec<f32> = open.iter().map(|&i| light(i)).collect();
    lights.sort_by(f32::total_cmp);
    let cloud = lights[lights.len() / 5] - 0.02;
    // Nothing grows below the lowest sure sky: white water and snow lie under the horizon.
    let low = open.iter().map(|i| i / w).max().unwrap_or(0);

    let mut found = vec![false; sky.len()];
    open.iter().for_each(|&i| found[i] = true);
    while let Some(i) = open.pop() {
        for j in around(i, w, h) {
            if found[j] || people[j] || walls[j] || j / w > low {
                continue;
            }
            let (a, b) = (colours[i], colours[j]);
            let blank =
                b.iter().all(|&v| v > BLANK) && (0..3).all(|c| (a[c] - b[c]).abs() < SMOOTH);
            if blank || (sky[j] > DOUBT && light(j) > cloud) {
                found[j] = true;
                open.push(j);
            }
        }
    }

    let mut near = found.clone();
    for _ in 0..EDGE {
        let last = near.clone();
        for i in (0..near.len()).filter(|&i| last[i]) {
            around(i, w, h).for_each(|j| near[j] = true);
        }
    }
    (0..sky.len())
        .map(|i| match (found[i], near[i]) {
            (true, _) => 1.0,
            (false, true) if !walls[i] => sky[i],
            _ => 0.0,
        })
        .collect()
}

/// Cells the model calls sky that lie under something solid and are darker than the sky
/// above it: a shaded white wall below a roof or vines (DSC05699). Open sky seen under
/// branches is as bright as the sky over them, or brighter near the horizon.
fn walls(sky: &[f32], light: &impl Fn(usize) -> f32, w: usize) -> Vec<bool> {
    let h = sky.len() / w.max(1);
    let gap = ((h as f32 * GAP) as usize).max(1);
    let mut out = vec![false; sky.len()];
    for x in 0..w {
        // The first run of sky from the top: its mean light, and then whether a solid band
        // has ended it.
        let (mut sum, mut n, mut solid, mut under) = (0f32, 0usize, 0usize, false);
        for i in (0..h).map(|y| y * w + x) {
            if sky[i] > SURE {
                if !under {
                    sum += light(i);
                    n += 1;
                    solid = 0;
                } else if light(i) < sum / n as f32 - DARKER {
                    out[i] = true;
                }
            } else if sky[i] < DOUBT {
                solid += 1;
                under |= n > 0 && solid >= gap;
            }
        }
    }
    out
}

/// The cells beside, above and below cell `i`.
fn around(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [
        (x > 0).then(|| i - 1),
        (x + 1 < w).then_some(i + 1),
        (y > 0).then(|| i - w),
        (y + 1 < h).then_some(i + w),
    ]
    .into_iter()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 40;
    const WHITE: [f32; 3] = [0.98, 0.98, 1.0];
    const BLUE: [f32; 3] = [0.35, 0.55, 0.85];

    /// A 40 x 40 frame: `cell(x, y)` gives (the model's sky, colour, person).
    fn frame(cell: impl Fn(usize, usize) -> (f32, [f32; 3], bool)) -> impl Fn(usize, usize) -> f32 {
        let cells: Vec<_> = (0..W * W).map(|i| cell(i % W, i / W)).collect();
        let sky: Vec<f32> = cells.iter().map(|c| c.0).collect();
        let colours: Vec<[f32; 3]> = cells.iter().map(|c| c.1).collect();
        let people: Vec<bool> = cells.iter().map(|c| c.2).collect();
        let out = complete(&sky, &colours, &people, W);
        move |x, y| out[y * W + x]
    }

    #[test]
    fn a_blank_white_sky_is_filled_from_the_strip_the_model_was_sure_of() {
        // Sure only just above the skyline, as on a backlit deck; white water below it.
        let at = frame(|x, y| match y {
            _ if (15..25).contains(&x) && y > 5 => (0.0, [0.95; 3], true),
            0..=16 => (0.02, WHITE, false),
            17..=19 => (0.9, WHITE, false),
            20..=21 => (0.0, [0.4; 3], false),
            _ => (0.0, WHITE, false),
        });
        assert_eq!((at(2, 0), at(38, 0), at(20, 2)), (1.0, 1.0, 1.0));
        assert_eq!(at(20, 12), 0.0, "a person in white isn't sky");
        assert_eq!(at(5, 30), 0.0, "white water isn't sky");
    }

    #[test]
    fn cloud_joins_the_sky_and_a_dark_wall_the_model_doubts_does_not() {
        let at = frame(|x, y| match (x, y) {
            (0..=9, _) => (0.25, [0.1, 0.2, 0.3], false), // the side of a train
            (20..=30, 8..=12) => (0.15, [0.8; 3], false), // thick cloud
            (_, 0..=25) => (0.95, BLUE, false),
            _ => (0.0, [0.3, 0.4, 0.2], false),
        });
        assert_eq!(at(25, 10), 1.0);
        assert_eq!(
            (at(3, 10), at(3, 35)),
            (0.0, 0.0),
            "no haze left on the train"
        );
        assert_eq!(at(9, 10), 0.25, "the edge stays the model's");
    }

    #[test]
    fn a_shaded_white_wall_under_vines_is_not_sky_but_sky_under_branches_is() {
        // DSC05699: blue sky, a band of vines, then a white wall in shade the model is sure
        // of. On the right the sky goes on under the branches, as bright as above them.
        let at = frame(|x, y| match (x, y) {
            (_, 0..=7) => (0.99, [0.85, 0.97, 1.0], false),
            (_, 8..=13) => (0.0, [0.2, 0.35, 0.15], false), // vines and branches
            (0..=24, 14..=24) => (0.99, [0.70, 0.82, 0.92], false), // the wall
            (25.., 14..=24) => (0.99, [0.88, 0.98, 1.0], false), // sky near the horizon
            _ => (0.0, [0.3, 0.4, 0.2], false),
        });
        assert_eq!(at(3, 3), 1.0);
        assert_eq!((at(5, 18), at(20, 20)), (0.0, 0.0), "the wall isn't sky");
        assert_eq!(at(32, 18), 1.0, "sky under the branches stays");
    }

    #[test]
    fn a_white_wall_with_no_sure_sky_stays_as_the_model_left_it() {
        let at = frame(|x, _| (if x == 0 { 0.5 } else { 0.05 }, WHITE, false));
        assert_eq!((at(0, 3), at(20, 3)), (0.5, 0.05));
    }
}
