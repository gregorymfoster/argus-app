//! The numbers of the rendering: fitted, not chosen, by `bench/raw_profile.py` and kept in
//! `profile.json`. Its functions are written once here and once there; the engine test
//! `develop::matches_the_fit` holds them together.

use super::{lab, white::White, Camera};
use crate::pipeline::{invert33, mul33};
use serde::Deserialize;
use std::sync::OnceLock;

/// Luminance of linear ProPhoto (its D50 Y row).
pub const PROPHOTO_LUMA: [f32; 3] = [0.288_040_2, 0.711_874_1, 0.000_085_7];
/// Linear sRGB to linear ProPhoto, white to white.
pub const SRGB_TO_PROPHOTO: [[f32; 3]; 3] = [
    [0.529_346, 0.330_073, 0.140_581],
    [0.098_374, 0.873_461, 0.028_165],
    [0.016_883, 0.117_673, 0.865_444],
];

/// By hue (a Fourier series: constant, then cosine and sine of one to four turns), for
/// shadows, midtones and highlights.
type ByHue = [[f32; 9]; 3];

#[derive(Debug, Clone, Deserialize)]
pub struct Profile {
    camera: Fitted,
    /// L* at evenly spaced stops from `curve_from` to `curve_to`.
    curve: Vec<f32>,
    curve_from: f32,
    curve_to: f32,
    /// Highlights at 100: stops, the surroundings where it is half on, and how gradually.
    highlights: [f32; 3],
    /// Shadows at 100: the same, then where and how gradually it lets go of black.
    shadows: [f32; 5],
    /// Local contrast that Highlights and Shadows bring with them.
    detail: [f32; 2],
    /// Contrast at 100: L* it moves, and the lightness it turns around.
    contrast: [f32; 2],
    /// Whites and Blacks at 100: L* at their own end, and how fast it fades from there.
    whites: [f32; 2],
    blacks: [f32; 2],
    /// Colourfulness and hue of the profile: for weak colours, and what strong ones add.
    chroma: [ByHue; 2],
    hue: [ByHue; 2],
    /// Colourfulness by how colourful it already is: past 40, and past 15.
    richness: [f32; 2],
    /// Vibrance at 100 on a muted colour, and how much more on warm ones.
    vibrance: [f32; 2],
    /// a* and b* added to shadows, midtones and highlights.
    cast: [[f32; 2]; 3],
    /// L* that a strong colour gains or loses.
    light: ByHue,
    /// How far a colour goes toward the brightest the screen can show in its hue before it is
    /// held back, and how much of that is by darkening it (the rest makes it paler).
    reach: [f32; 2],
    /// How the tone bends to the photo ([`Range`]): on top of Highlights, on top of Shadows,
    /// and L* in the shadows, midtones and highlights.
    adapt_highlights: [f32; 4],
    adapt_shadows: [f32; 4],
    adapt_tones: [[f32; 3]; 4],
}

/// How bright a photo is before any slider, against the photos the profile was fitted on:
/// its darkest, middle and brightest stops and their mean, each about -1.5..1.5.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range([f32; 4]);

impl Range {
    /// A picture that is already rendered brings no range of its own.
    pub const NONE: Range = Range([0.0; 4]);
    const LIMIT: f32 = 1.5;

    pub fn of(mut stops: Vec<f32>) -> Self {
        if stops.is_empty() {
            return Self::NONE;
        }
        let mean = stops.iter().sum::<f32>() / stops.len() as f32;
        stops.sort_unstable_by(f32::total_cmp);
        let at = |q: f32| stops[(q * stops.len() as f32) as usize];
        let z = [at(0.02) + 8.0, at(0.5) + 3.5, at(0.98), mean + 3.5];
        Range(z.map(|v| Self::LIMIT * (v / 2.0 / Self::LIMIT).tanh()))
    }

    fn dot(&self, w: &[f32; 4]) -> f32 {
        self.0.iter().zip(w).map(|(a, b)| a * b).sum()
    }
}

/// The camera the profile was fitted on (Greg's A7R V), and what turns its numbers into colours.
#[derive(Debug, Clone, Deserialize)]
struct Fitted {
    /// Its own matrices, as in [`Camera`].
    xyz_to_cam: [[f32; 3]; 3],
    tungsten: [[f32; 3]; 3],
    /// White-balanced camera RGB to linear ProPhoto.
    matrix: [[f32; 3]; 3],
    /// Added per unit of ln(red gain / blue gain) past `warmth_zero`: the camera sees colours
    /// differently under tungsten and daylight.
    warmth: [[f32; 3]; 3],
    warmth_zero: f32,
    /// Stops its files need.
    exposure: f32,
}

/// A camera's XYZ matrix in this light: the DNG specification's mix of its daylight (D65) and
/// tungsten (illuminant A) matrices, in mireds.
fn mixed(
    daylight: &[[f32; 3]; 3],
    tungsten: Option<&[[f32; 3]; 3]>,
    light: White,
) -> [[f32; 3]; 3] {
    let t = ((light.mired - 153.75) / (350.14 - 153.75)).clamp(0.0, 1.0);
    let lamp = tungsten.unwrap_or(daylight);
    std::array::from_fn(|i| {
        std::array::from_fn(|j| daylight[i][j] + (lamp[i][j] - daylight[i][j]) * t)
    })
}

/// `m` with each row summing to 1, so grey stays grey.
fn grey_to_grey(m: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    m.map(|row| {
        let s: f32 = row.iter().sum();
        if s.abs() > 1e-6 {
            row.map(|v| v / s)
        } else {
            row
        }
    })
}

/// BaselineExposure of the fitted camera as its curve has it: from shadows to highlights the
/// fitted curve is the DNG SDK's default one moved by 0.13 to 0.22 stops, 0.2 at most points.
const BASELINE: f32 = 0.2;

fn sigmoid(v: f32) -> f32 {
    1.0 / (1.0 + (-v).exp())
}

impl Profile {
    /// The profile that ships, or the file `ARGUS_PROFILE` names: how the bench renders
    /// photos with a profile that never saw them (`bench/raw_profile.py check`).
    pub fn fitted() -> &'static Profile {
        static PROFILE: OnceLock<Profile> = OnceLock::new();
        PROFILE.get_or_init(|| {
            let other = std::env::var_os("ARGUS_PROFILE").map(|path| {
                std::fs::read_to_string(&path).expect("ARGUS_PROFILE names a readable file")
            });
            let text = other.as_deref().unwrap_or(include_str!("profile.json"));
            serde_json::from_str(text).expect("the profile is valid JSON")
        })
    }

    /// White-balanced camera RGB to linear ProPhoto, grey to grey, for a camera whose total
    /// gains (as shot and the Recipe's) are `gains`: first to what the fitted camera would
    /// have seen in the same light, by both cameras' own matrices, then as that camera's.
    ///
    /// Fitted colours carry over: Greg's settings on 8 A7R II RAWs land 6.0 from his pictures
    /// this way, 6.5 with a matrix fitted on those few, 8.1 with the camera's daylight matrix
    /// alone (docs/research/lightroom-gap.md).
    pub fn camera_matrix(&self, camera: &Camera, gains: [f32; 3]) -> [[f32; 3]; 3] {
        let c = &self.camera;
        let light = White::of_gains(gains, &camera.xyz_to_cam);
        let as_fitted = light.gains(&c.xyz_to_cam);
        let w = (as_fitted[0] / as_fitted[2]).ln() - c.warmth_zero;
        let fitted = grey_to_grey(std::array::from_fn(|i| {
            std::array::from_fn(|j| c.matrix[i][j] + c.warmth[i][j] * w)
        }));
        // A camera with a daylight matrix alone is compared by daylight matrices.
        let lamp = camera.tungsten.is_some().then_some(&c.tungsten);
        let from = invert33(&mixed(&camera.xyz_to_cam, camera.tungsten.as_ref(), light));
        let seen = mul33(&mixed(&c.xyz_to_cam, lamp, light), &from);
        let same =
            std::array::from_fn(|i| std::array::from_fn(|j| seen[i][j] * as_fitted[i] / gains[j]));
        grey_to_grey(mul33(&fitted, &same))
    }

    /// Stops a RAW needs before any slider. A file that says so gets its own number, counted
    /// from the fitted camera's.
    pub fn exposure(&self, camera: &Camera) -> f32 {
        self.camera.exposure + camera.exposure.map_or(0.0, |stops| stops - BASELINE)
    }

    /// Lightness (0..1 of L*) the profile gives a brightness in stops, no slider set.
    pub fn base(&self, stops: f32) -> f32 {
        let n = self.curve.len() - 1;
        let v = ((stops - self.curve_from) / (self.curve_to - self.curve_from) * n as f32)
            .clamp(0.0, n as f32);
        let i = (v as usize).min(n - 1);
        let l = self.curve[i] + (self.curve[i + 1] - self.curve[i]) * (v - i as f32);
        (l / 100.0).clamp(0.0, 1.0)
    }

    /// Stops that Highlights and Shadows (-1..1) add where the surroundings are at `stops`.
    pub fn lift(&self, range: Range, stops: f32, highlights: f32, shadows: f32) -> f32 {
        let highlights = highlights + range.dot(&self.adapt_highlights);
        let shadows = shadows + range.dot(&self.adapt_shadows);
        let h = self.highlights;
        let s = self.shadows;
        highlights * h[0] * sigmoid((stops - h[1]) / h[2])
            + shadows * s[0] * sigmoid((s[1] - stops) / s[2]) * sigmoid((stops - s[3]) / s[4])
    }

    /// Extra stops per stop a pixel stands out from its surroundings.
    pub fn detail(&self, highlights: f32, shadows: f32) -> f32 {
        self.detail[0] * highlights + self.detail[1] * shadows
    }

    /// Contrast, Whites and Blacks (-1..1) on a lightness in 0..1, then the photo's range.
    pub fn sliders(&self, range: Range, t: f32, contrast: f32, whites: f32, blacks: f32) -> f32 {
        let l = t.clamp(1e-3, 1.0 - 1e-3);
        let t = t
            + (contrast
                * self.contrast[0]
                * 4.0
                * l
                * (1.0 - l)
                * ((l - self.contrast[1]) * 3.0).tanh()
                + whites * self.whites[0] * l.powf(self.whites[1])
                + blacks * self.blacks[0] * (1.0 - l).powf(self.blacks[1]) * (l * 20.0).min(1.0))
                / 100.0;
        let (u, v) = (t.clamp(0.0, 1.0), 1.0 - t.clamp(0.0, 1.0));
        // Bumps that peak near 1 in the shadows, the middle and the highlights.
        let bumps = [
            9.5 * u * v * v * v,
            16.0 * u * u * v * v,
            9.5 * u * u * u * v,
        ];
        let bend = |k: usize| range.dot(&std::array::from_fn(|i| self.adapt_tones[i][k]));
        t + (0..3).map(|k| bumps[k] * bend(k)).sum::<f32>() / 100.0
    }

    /// The profile's own colours, then Vibrance and Saturation (-1..1). `own` is off for a
    /// picture that is already rendered.
    pub fn color(
        &self,
        [l, a, b]: lab::Lab,
        own: bool,
        vibrance: f32,
        saturation: f32,
    ) -> lab::Lab {
        let c = (a * a + b * b).sqrt();
        let hue = b.atan2(a);
        let mut gain = 1.0 + saturation;
        // Muted colours most, so a Vibrance of -1 leaves the strong ones.
        gain *= (1.0
            + vibrance
                * self.vibrance[0]
                * (-c / 40.0).exp()
                * (1.0 + self.vibrance[1] * (hue - 0.9).cos()))
        .max(0.0);
        if !own {
            return [l, a * gain, b * gain];
        }
        let t = (l / 100.0).clamp(0.0, 1.0);
        let zones = [(1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t];
        let turns: [f32; 9] = std::array::from_fn(|k| match k {
            0 => 1.0,
            k if k % 2 == 1 => (hue * (k / 2 + 1) as f32).cos(),
            k => (hue * (k / 2) as f32).sin(),
        });
        let strong = (c / 60.0).tanh();
        let one = |p: &ByHue| -> f32 {
            zones
                .iter()
                .zip(p)
                .map(|(z, row)| z * row.iter().zip(&turns).map(|(x, y)| x * y).sum::<f32>())
                .sum()
        };
        let series = |p: &[ByHue; 2]| -> f32 { one(&p[0]) + strong * one(&p[1]) };
        gain *= series(&self.chroma).exp()
            * (1.0 + self.richness[0] * (c / 40.0).tanh() + self.richness[1] * (c / 15.0).tanh());
        let (sin, cos) = series(&self.hue).sin_cos();
        let cast: [f32; 2] =
            std::array::from_fn(|k| zones.iter().zip(&self.cast).map(|(z, v)| z * v[k]).sum());
        // Strong colours only, and none in black.
        let lighter = (c / 60.0).powi(2).tanh() * (4.0 * t).min(1.0) * one(&self.light);
        [
            (l + lighter).clamp(0.0, 100.0),
            (a * cos - b * sin) * gain + cast[0],
            (a * sin + b * cos) * gain + cast[1],
        ]
    }

    /// A linear screen colour of luminance `y`, held back as it nears the brightest the screen
    /// goes in its hue, instead of clipping to another hue.
    pub fn on_screen(&self, rgb: [f32; 3], y: f32) -> [f32; 3] {
        let [knee, darker] = self.reach;
        let rise = rgb.into_iter().fold(y, f32::max) - y;
        let r = rise / (1.0 - y).max(1e-3); // 1 where the colour just fits
        if r <= knee {
            return rgb;
        }
        let over = r - knee;
        let limit = knee + (1.0 - knee) * over / (over + 1.0 - knee);
        let d = (limit / (rise + y * limit)).powf(darker);
        let pale = limit * (1.0 - y * d) / (rise * d);
        rgb.map(|v| y * d + (v - y) * d * pale)
    }
}
