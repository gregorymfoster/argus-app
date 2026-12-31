//! The Basic sliders that bring a Photo's render closest to a given picture: a search that
//! moves one slider at a time, up and down by ever smaller steps, and keeps what helps. It
//! moves edits onto today's rendering ([`crate::convert`]) and finds the best sliders there
//! are for the edit bench (`argus edit-fit`).

use crate::edit_head::lab;
use crate::recipe::Adjust;
use crate::RgbImage;

/// Sliders the search moves: name, first step, and how far it goes either way.
pub const SLIDERS: [(&str, f64, f64); 10] = [
    ("exposure", 0.3, 5.0),
    ("contrast", 15.0, 100.0),
    ("highlights", 20.0, 100.0),
    ("shadows", 20.0, 100.0),
    ("whites", 20.0, 100.0),
    ("blacks", 20.0, 100.0),
    ("temp", 8.0, 100.0),
    ("tint", 6.0, 100.0),
    ("vibrance", 15.0, 100.0),
    ("saturation", 15.0, 100.0),
];

/// One of [`SLIDERS`] in an Adjust.
pub fn slot<'a>(a: &'a mut Adjust, name: &str) -> &'a mut f64 {
    match name {
        "exposure" => &mut a.exposure,
        "contrast" => &mut a.contrast,
        "highlights" => &mut a.highlights,
        "shadows" => &mut a.shadows,
        "whites" => &mut a.whites,
        "blacks" => &mut a.blacks,
        "temp" => &mut a.temp,
        "tint" => &mut a.tint,
        "vibrance" => &mut a.vibrance,
        "saturation" => &mut a.saturation,
        _ => unreachable!("{name}"),
    }
}

/// The settings `score` likes best (lowest) near `from`, and their score.
pub fn nearest(from: &Adjust, mut score: impl FnMut(&Adjust) -> f64) -> (Adjust, f64) {
    let mut best = (from.clone(), score(from));
    for round in 0..5 {
        for (name, step, limit) in SLIDERS {
            for step in [step, -step] {
                loop {
                    let mut next = best.0.clone();
                    let v = slot(&mut next, name);
                    let to = (*v + step * 0.5f64.powi(round)).clamp(-limit, limit);
                    if to == *v {
                        break;
                    }
                    *v = to;
                    let s = score(&next);
                    if s >= best.1 - 0.005 {
                        break;
                    }
                    best = (next, s);
                }
            }
        }
    }
    best
}

/// Side of the blocks two pictures are compared by, in pixels.
pub const BLOCK: usize = 8;

/// The picture as [`BLOCK`]-sized means in CIELAB, row by row (a rest at the right and bottom
/// edges is left out): colour and light without the grain, as `bench/score.py` compares.
pub fn blocks(img: &RgbImage) -> Vec<[f32; 3]> {
    let (w, h) = (img.width / BLOCK, img.height / BLOCK);
    let n = (BLOCK * BLOCK) as f32;
    let mut out = Vec::with_capacity(w * h);
    for by in 0..h {
        for bx in 0..w {
            let mut sum = [0u32; 3];
            for y in by * BLOCK..(by + 1) * BLOCK {
                let from = (y * img.width + bx * BLOCK) * 3;
                for px in img.data[from..from + BLOCK * 3].as_chunks::<3>().0 {
                    (0..3).for_each(|c| sum[c] += px[c] as u32);
                }
            }
            out.push(lab(sum.map(|v| v as f32 / n)));
        }
    }
    out
}

/// Mean CIELAB distance (dE76) between two pictures' [`blocks`].
pub fn distance(a: &[[f32; 3]], b: &[[f32; 3]]) -> f64 {
    let apart = |(x, y): (&[f32; 3], &[f32; 3])| {
        let d: f32 = (0..3).map(|c| (x[c] - y[c]).powi(2)).sum();
        d.sqrt() as f64
    };
    a.iter().zip(b).map(apart).sum::<f64>() / a.len().max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_settings_a_score_was_made_for() {
        let want = Adjust {
            exposure: 0.8,
            shadows: 45.0,
            temp: -12.0,
            ..Adjust::default()
        };
        let apart = |a: &Adjust| {
            let one = |(name, step, _): (&str, f64, f64)| {
                let d = *slot(&mut a.clone(), name) - *slot(&mut want.clone(), name);
                (d / step).powi(2)
            };
            SLIDERS.into_iter().map(one).sum::<f64>().sqrt()
        };
        let (got, left) = nearest(&Adjust::default(), apart);
        assert!(left < 0.1, "{left}: {got:?}");
    }

    #[test]
    fn a_picture_is_no_distance_from_itself_and_some_from_a_brighter_one() {
        let flat = |v: u8| RgbImage {
            width: 20,
            height: 17,
            data: vec![v; 20 * 17 * 3],
        };
        let (dark, light) = (blocks(&flat(100)), blocks(&flat(140)));
        assert_eq!(dark.len(), 4);
        assert_eq!(distance(&dark, &dark), 0.0);
        assert!(distance(&dark, &light) > 10.0);
    }
}
