//! Lightroom's white balance menu and eyedropper, as values of the relative Temp and Tint
//! sliders (see [`crate::pipeline::wb_gains`]).
//!
//! Named presets (Daylight, Cloudy, ...) are colour temperatures in Kelvin, so they need
//! the temperature the camera chose: the camera's own neutral (the inverse of its as-shot
//! white balance multipliers) taken through its colour matrix to CIE xy, then McCamy's
//! (1992) formula for the correlated colour temperature. A preset then moves Temp by the
//! difference in mireds, the unit in which equal steps look equally warmer.

use crate::develop::white::White;
use crate::pipeline::{invert33, srgb_decode};
use crate::{Error, Result, RgbImage};

/// The menu, in Lightroom's order, with each preset's Kelvin and Tint.
pub const PRESETS: &[(&str, f64, f64)] = &[
    ("daylight", 5500.0, 0.0),
    ("cloudy", 6500.0, 0.0),
    ("shade", 7500.0, 0.0),
    ("tungsten", 2850.0, 0.0),
    ("fluorescent", 3800.0, 15.0),
    ("flash", 5500.0, 0.0),
];

/// Temp steps per mired: +1 Temp moves red against blue by 1/100 stop, and a mired
/// between 2850 K and 6500 K moves them by about 0.0075 stop in sRGB.
const TEMP_PER_MIRED: f64 = 0.75;

/// The colour temperature the camera balanced for, in Kelvin, from its as-shot white
/// balance multipliers (R, G, B) and XYZ -> camera matrix. None if it doesn't make sense.
pub fn as_shot_kelvin(wb: [f32; 3], xyz_to_cam: [[f32; 3]; 3]) -> Option<f64> {
    if wb.iter().any(|&v| v <= 0.0 || !v.is_finite()) {
        return None;
    }
    let neutral = wb.map(|v| wb[1] / v);
    let m = invert33(&xyz_to_cam);
    let xyz: [f64; 3] =
        std::array::from_fn(|i| (0..3).map(|j| (m[i][j] * neutral[j]) as f64).sum());
    let s: f64 = xyz.iter().sum();
    if s <= 0.0 {
        return None;
    }
    let (x, y) = (xyz[0] / s, xyz[1] / s);
    let n = (x - 0.3320) / (0.1858 - y);
    let k = 449.0 * n.powi(3) + 3525.0 * n.powi(2) + 6823.3 * n + 5520.33;
    (1500.0..=25000.0).contains(&k).then_some(k)
}

/// Temp and Tint for a named preset on a Photo the camera balanced at `as_shot` Kelvin.
pub fn preset(name: &str, as_shot: f64) -> Result<(f64, f64)> {
    let &(_, k, tint) = PRESETS.iter().find(|p| p.0 == name).ok_or_else(|| {
        Error(format!(
            "unknown white balance {name:?}; use as_shot, auto, {}",
            PRESETS.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")
        ))
    })?;
    let temp = TEMP_PER_MIRED * (1e6 / as_shot - 1e6 / k);
    Ok((temp.clamp(-100.0, 100.0).round(), tint))
}

/// Lightroom's own menu for a RAW: each preset's Kelvin and Tint, both absolute.
const LIGHTS: &[(&str, f32, f32)] = &[
    ("daylight", 5500.0, 10.0),
    ("cloudy", 6500.0, 10.0),
    ("shade", 7500.0, 10.0),
    ("tungsten", 2850.0, 0.0),
    ("fluorescent", 3800.0, 21.0),
    ("flash", 5500.0, 0.0),
];

/// How a Photo's Temp and Tint move its colours.
pub enum Balance {
    /// The sliders move the light the picture was balanced for ([`crate::develop`]).
    Light {
        as_shot: White,
        xyz_to_cam: [[f32; 3]; 3],
    },
    /// The rendering before today's: a flat push on the channels ([`crate::pipeline::wb_gains`]).
    Flat,
}

impl Balance {
    pub fn of_raw(raw: &crate::RawPhoto) -> Self {
        Balance::Light {
            as_shot: raw.camera().as_shot(),
            xyz_to_cam: raw.xyz_to_cam,
        }
    }

    /// A picture that is already rendered, such as a JPEG: balanced for the screen's white.
    pub fn of_picture() -> Self {
        let (as_shot, xyz_to_cam) = White::of_screen();
        Balance::Light {
            as_shot,
            xyz_to_cam,
        }
    }

    /// Temp and Tint for a named preset, as near as the sliders reach (100 Temp is 133
    /// mireds: daylight to 3200 K). A JPEG has none: what the camera balanced for is gone.
    pub fn preset(&self, name: &str) -> Option<(f64, f64)> {
        let Balance::Light { as_shot, .. } = self else {
            return None;
        };
        let &(_, kelvin, tint) = LIGHTS.iter().find(|p| p.0 == name)?;
        let to = White {
            mired: 1e6 / kelvin,
            tint,
        };
        Some(as_shot.sliders_to(to))
    }

    /// Temp and Tint a step closer to turning `rgb`, seen (linear) at `temp` and `tint`, grey.
    pub(crate) fn toward_grey(&self, (temp, tint): (f64, f64), [r, g, b]: [f64; 3]) -> (f64, f64) {
        match self {
            Balance::Light {
                as_shot,
                xyz_to_cam,
            } => {
                let now = as_shot.moved(temp, tint).gains(xyz_to_cam);
                // The screen shows a cast stronger than the camera saw it, so the gains
                // make up most of it at a time; the next render shows what is left.
                let to = |from: f64| (g / from).powf(0.7) as f32;
                let gains = [now[0] * to(r), 1.0, now[2] * to(b)];
                as_shot.sliders_to(White::of_gains(gains, xyz_to_cam))
            }
            // wb_gains: Temp t/100 moves R/B by t/100 stops, Tint moves G by half that.
            Balance::Flat => (
                temp + 100.0 * (b / r).log2(),
                tint + 200.0 * (g / (r * b).sqrt()).log2(),
            ),
        }
    }
}

/// The eyedropper: Temp and Tint that make the area around (x, y) (0..1 of the frame)
/// grey. `render` renders the Photo with the given Temp and Tint; a few renders refine it,
/// because the tone curve bends each channel a little differently.
pub fn neutral_at(
    x: f64,
    y: f64,
    start: (f64, f64),
    balance: &Balance,
    render: impl Fn(f64, f64) -> Result<RgbImage>,
) -> Result<(f64, f64)> {
    let mut at = start;
    for _ in 0..6 {
        let seen = mean_around(&render(at.0, at.1)?, x, y);
        if seen.iter().any(|&v| v <= 1e-4) {
            return Err(Error(
                "that spot is black; pick something grey or white".into(),
            ));
        }
        let (temp, tint) = balance.toward_grey(at, seen);
        let next = (temp.clamp(-100.0, 100.0), tint.clamp(-100.0, 100.0));
        let moved = (next.0 - at.0).abs().max((next.1 - at.1).abs());
        at = next;
        if moved < 0.5 {
            break;
        }
    }
    Ok((at.0.round(), at.1.round()))
}

/// Linear RGB mean of a small patch (1% of the long edge) around (x, y).
fn mean_around(img: &RgbImage, x: f64, y: f64) -> [f64; 3] {
    let (w, h) = (img.width, img.height);
    let cx = (x.clamp(0.0, 1.0) * (w - 1) as f64).round() as usize;
    let cy = (y.clamp(0.0, 1.0) * (h - 1) as f64).round() as usize;
    let r = (w.max(h) / 100).max(1);
    let mut sum = [0f64; 3];
    let mut n = 0.0;
    for yy in cy.saturating_sub(r)..(cy + r + 1).min(h) {
        for xx in cx.saturating_sub(r)..(cx + r + 1).min(w) {
            let i = (yy * w + xx) * 3;
            for (c, v) in sum.iter_mut().enumerate() {
                *v += srgb_decode(img.data[i + c] as f32 / 255.0) as f64;
            }
            n += 1.0;
        }
    }
    sum.map(|v| v / n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{srgb_encode, to8, wb_gains};

    #[test]
    fn presets_warm_with_kelvin_and_daylight_on_daylight_is_as_shot() {
        assert_eq!(preset("daylight", 5500.0).unwrap(), (0.0, 0.0));
        assert!(preset("shade", 5500.0).unwrap().0 > preset("cloudy", 5500.0).unwrap().0);
        // A tungsten-lit frame shot on daylight balance cools a lot under Tungsten.
        assert!(preset("tungsten", 5500.0).unwrap().0 < -60.0);
        assert!(preset("candle", 5500.0).is_err());
    }

    #[test]
    fn as_shot_kelvin_reads_a_daylight_camera_balance() {
        // A camera whose matrix is the identity (camera = XYZ) balanced for D65's xy.
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let d65 = [0.9505f32, 1.0, 1.089];
        let k = as_shot_kelvin(d65.map(|v| 1.0 / v), id).unwrap();
        assert!((k - 6504.0).abs() < 150.0, "{k}");
    }

    #[test]
    fn eyedropper_makes_a_tinted_grey_grey() {
        // A flat grey card lit warm and a little green, rendered through wb_gains.
        let lit = [0.30f32, 0.24, 0.16];
        let render = |t: f64, n: f64| {
            let g = wb_gains((t / 100.0) as f32, (n / 100.0) as f32);
            let px: Vec<u8> = (0..3).map(|c| to8(srgb_encode(lit[c] * g[c]))).collect();
            Ok(RgbImage {
                width: 8,
                height: 8,
                data: px.repeat(64),
            })
        };
        let (t, n) = neutral_at(0.5, 0.5, (0.0, 0.0), &Balance::Flat, render).unwrap();
        assert!(t < -50.0, "cools the warm light: {t}");
        let [r, g, b] = mean_around(&render(t, n).unwrap(), 0.5, 0.5);
        assert!(
            (r / b - 1.0).abs() < 0.03 && (g / r - 1.0).abs() < 0.03,
            "{r} {g} {b}"
        );
    }

    const A7RV: [[f32; 3]; 3] = [
        [0.82, -0.2976, -0.0719],
        [-0.4296, 1.2053, 0.2532],
        [-0.0429, 0.1282, 0.5774],
    ];
    const DAYLIGHT: White = White {
        mired: 182.0,
        tint: 4.0,
    };

    fn raw_balance(as_shot: White) -> Balance {
        Balance::Light {
            as_shot,
            xyz_to_cam: A7RV,
        }
    }

    #[test]
    fn a_raws_presets_are_lightrooms_whatever_the_camera_chose() {
        for as_shot in [
            DAYLIGHT,
            White {
                mired: 260.0,
                tint: -8.0,
            },
        ] {
            let b = raw_balance(as_shot);
            let light = |name| {
                let (t, n) = b.preset(name).unwrap();
                as_shot.moved(t, n)
            };
            for (name, kelvin, tint) in [("cloudy", 6500.0, 10.0), ("fluorescent", 3800.0, 21.0)] {
                let to = light(name);
                assert!((1e6 / to.mired - kelvin).abs() < 1.0, "{name} {to:?}");
                assert!((to.tint - tint).abs() < 0.1, "{name} {to:?}");
            }
        }
        assert_eq!(raw_balance(DAYLIGHT).preset("candle"), None);
        assert_eq!(Balance::Flat.preset("cloudy"), None);
    }

    /// The same card in a JPEG, as it is drawn now: the click lands on grey instead of swinging
    /// past it, and Auto goes a third of the way.
    #[test]
    fn a_jpegs_grey_is_found_on_todays_rendering() {
        let card = |rgb: [u8; 3]| RgbImage {
            width: 32,
            height: 32,
            data: rgb.repeat(32 * 32),
        };
        let cast = |img: &RgbImage| {
            let [r, _, b] = mean_around(img, 0.5, 0.5);
            (r / b).log2()
        };
        for lit in [[150, 128, 96], [104, 124, 150], [128, 140, 118]] {
            let render = |temp: f64, tint: f64| {
                let mut r = crate::recipe::Recipe::default();
                (r.global.temp, r.global.tint) = (temp, tint);
                Ok(crate::develop_rgb8(&card(lit), &r))
            };
            let (t, n) = neutral_at(0.5, 0.5, (0.0, 0.0), &Balance::of_picture(), render).unwrap();
            let px = render(t, n).unwrap().data;
            let spread = px[..3].iter().max().unwrap() - px[..3].iter().min().unwrap();
            assert!(spread <= 4, "{lit:?} at {t} {n}: {:?}", &px[..3]);
        }
        // Auto on a cast too mild for its limits.
        let render = |temp: f64, tint: f64| {
            let mut r = crate::recipe::Recipe::default();
            (r.global.temp, r.global.tint) = (temp, tint);
            crate::develop_rgb8(&card([136, 128, 120]), &r)
        };
        let shot = render(0.0, 0.0);
        let (t, n) = crate::auto::white_balance(&shot, &Balance::of_picture()).unwrap();
        let left = cast(&render(t, n)) / cast(&shot);
        assert!((0.5..0.8).contains(&left), "at {t} {n}: {left} left");
    }

    /// A grey card under lamps, on a camera balanced for daylight, drawn by the RAW engine:
    /// one click finds the lamps.
    #[test]
    fn the_eyedropper_finds_a_raws_light() {
        use crate::develop::{Camera, Develop, Scene, Thumb, WHOLE};
        use crate::pipeline::Primaries;
        let (shot, wb) = (DAYLIGHT, DAYLIGHT.gains(&A7RV));
        for lamp in [
            White {
                mired: 290.0,
                tint: 15.0,
            },
            White {
                mired: 140.0,
                tint: -10.0,
            },
        ] {
            let grey = lamp.gains(&A7RV);
            let card: [f32; 3] = std::array::from_fn(|c| 0.2 * wb[c] / grey[c]);
            let scene = Scene {
                camera: Some(Camera {
                    wb,
                    xyz_to_cam: A7RV,
                    tungsten: None,
                    exposure: None,
                }),
                thumb: Thumb::of(&card.repeat(64), 8, 8),
                window: WHOLE,
            };
            let render = |temp: f64, tint: f64| {
                let adjust = crate::recipe::Adjust {
                    temp,
                    tint,
                    ..Default::default()
                };
                let px = Develop::new(&scene, &adjust, Primaries::Srgb)
                    .row(0, 8, 8)
                    .at(0, card);
                Ok(RgbImage {
                    width: 8,
                    height: 8,
                    data: px.map(to8).repeat(64),
                })
            };
            let (t, n) = neutral_at(0.5, 0.5, (0.0, 0.0), &raw_balance(shot), render).unwrap();
            let px = render(t, n).unwrap().data;
            let spread = px[..3].iter().max().unwrap() - px[..3].iter().min().unwrap();
            assert!(spread <= 4, "{:?}", &px[..3]);
            let found = shot.moved(t, n);
            assert!(
                (found.mired - lamp.mired).abs() < 6.0 && (found.tint - lamp.tint).abs() < 4.0,
                "{lamp:?} found {found:?}"
            );
        }
    }
}
