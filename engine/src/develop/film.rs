//! Film: a finished colour as colour negative film, printed on warm paper, would show it.
//!
//! Made of what a negative and its print do to light, and tuned by eye on Greg's indoor
//! photos: three dyes that overlap a little, so no colour is pure; colour that comes from
//! dye, so a rich colour is a deep one and a light one pales toward the paper; reds that lean
//! to gold; a shoulder that eases into white; and paper that is never quite white, ink never
//! quite black. Grey keeps its brightness within a few levels, so Exposure still means what
//! it did.

use crate::color::smooth;
use crate::pipeline::{invert33, srgb_decode, srgb_encode, Primaries, SRGB_TO_P3};
use crate::recipe::Adjust;

/// How much of each dye's layer its neighbours show.
const OVERLAP: f32 = 0.03;
/// How dense a colour looks by its red, green and blue density.
const DENSITY: [f32; 3] = [0.30, 0.59, 0.11];
const PAPER: [f32; 3] = [0.985, 0.962, 0.915];
const INK: [f32; 3] = [0.0068, 0.0060, 0.0056];

pub struct Film {
    amount: f32,
    /// To linear sRGB and back, when the screen's colours aren't sRGB's.
    from_screen: Option<super::lab::Matrix>,
}

impl Film {
    /// None when the Recipe has no Film.
    pub fn new(adjust: &Adjust, primaries: Primaries) -> Option<Self> {
        let amount = (adjust.more("film") / 100.0) as f32;
        (amount > 0.0).then(|| Film {
            amount,
            from_screen: matches!(primaries, Primaries::DisplayP3).then(|| invert33(&SRGB_TO_P3)),
        })
    }

    /// A linear colour on the screen, as the print shows it.
    pub fn print(&self, rgb: [f32; 3]) -> [f32; 3] {
        let out = match &self.from_screen {
            Some(m) => super::lab::apply(&SRGB_TO_P3, on_paper(super::lab::apply(m, rgb))),
            None => on_paper(rgb),
        };
        std::array::from_fn(|i| rgb[i] + (out[i] - rgb[i]) * self.amount)
    }
}

fn on_paper(rgb: [f32; 3]) -> [f32; 3] {
    let light = rgb.map(|v| v.clamp(1e-5, 1.0));
    let all: f32 = light.iter().sum();
    let dye = light.map(|v| -(v * (1.0 - 3.0 * OVERLAP) + OVERLAP * all).log10());
    let depth: f32 = (0..3).map(|i| DENSITY[i] * dye[i]).sum();
    // Thin dye, near the paper's white, carries little colour.
    let body = smooth(0.10, 0.45, depth);
    let [r, g, b] = dye.map(|d| (d - depth) * 1.05 * (0.72 + 0.28 * body));
    let (red, yellow) = ((g - r).max(0.0), (b - g).max(0.0));
    let gold = 0.09 * red * smooth(0.0, 0.25, yellow + 0.5 * red) * body;
    let print = [r, g - gold, b].map(|c| {
        let v = srgb_encode(10f32.powf(-(depth + c)));
        let over = ((v - 0.60) / 0.40).max(0.0);
        let v = v - 0.40 * 0.12 * over * over;
        srgb_decode(v + 0.25 * v * (1.0 - v) * (v - 0.40))
    });
    std::array::from_fn(|i| INK[i] + print[i] * (PAPER[i] - INK[i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(amount: f64, primaries: Primaries) -> Option<Film> {
        let adjust = serde_json::from_value(serde_json::json!({ "film": amount })).unwrap();
        Film::new(&adjust, primaries)
    }

    /// Display-encoded in, display-encoded out, in levels of 255.
    fn on(film: &Film, rgb: [f32; 3]) -> [f32; 3] {
        film.print(rgb.map(|v| srgb_decode(v / 255.0)))
            .map(|v| srgb_encode(v) * 255.0)
    }

    #[test]
    fn no_film_is_no_stage() {
        assert!(film(0.0, Primaries::Srgb).is_none());
    }

    #[test]
    fn grey_keeps_its_brightness_and_order_and_turns_a_little_warm() {
        let film = film(100.0, Primaries::Srgb).unwrap();
        let mut last = -1.0;
        for v in (0..=255).map(|v| v as f32) {
            let [r, g, b] = on(&film, [v; 3]);
            assert!(g > last, "brighter in, brighter out at {v}");
            assert!(r > g && g > b, "warm at {v}: {r} {g} {b}");
            if (60.0..=200.0).contains(&v) {
                assert!((g - v).abs() < 5.0, "{v} became {g}");
            }
            last = g;
        }
        let (ink, paper) = (on(&film, [0.0; 3]), on(&film, [255.0; 3]));
        assert!(ink[1] > 12.0 && ink[1] < 24.0, "black is ink: {ink:?}");
        assert!(
            paper[1] > 235.0 && paper[1] < 246.0,
            "white is paper: {paper:?}"
        );
    }

    /// Skin in warm light, light to deep: lightness and the light and shade on a face stay.
    #[test]
    fn skin_keeps_its_light() {
        let film = film(100.0, Primaries::Srgb).unwrap();
        for skin in [
            [232.0, 176.0, 132.0],
            [205.0, 142.0, 98.0],
            [150.0, 96.0, 62.0],
            [96.0, 58.0, 36.0],
        ] {
            let out = on(&film, skin);
            let luma = |p: [f32; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
            assert!(
                (luma(out) - luma(skin)).abs() < 9.0,
                "{skin:?} became {out:?}"
            );
            assert!(
                out[0] > out[1] && out[1] > out[2],
                "{skin:?} became {out:?}"
            );
            let gold = |p: [f32; 3]| (p[1] - p[2]) / (p[0] - p[2]);
            assert!(
                gold(out) >= gold(skin) - 0.01,
                "not redder: {skin:?} became {out:?}"
            );
        }
    }

    #[test]
    fn half_the_film_is_half_the_way() {
        let (half, full) = (
            film(50.0, Primaries::Srgb).unwrap(),
            film(100.0, Primaries::Srgb).unwrap(),
        );
        let c = [0.4, 0.2, 0.1];
        let (h, f) = (half.print(c), full.print(c));
        for i in 0..3 {
            assert!((h[i] - (c[i] + f[i]) / 2.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_p3_screen_shows_the_same_colour() {
        let (srgb, p3) = (
            film(100.0, Primaries::Srgb).unwrap(),
            film(100.0, Primaries::DisplayP3).unwrap(),
        );
        let c = [0.4, 0.2, 0.1];
        let to_p3 = |c| super::super::lab::apply(&SRGB_TO_P3, c);
        let (a, b) = (to_p3(srgb.print(c)), p3.print(to_p3(c)));
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < 1e-4, "{a:?} {b:?}");
        }
    }
}
