//! Develop: from a photo's linear colour to the picture a Recipe asks for.
//!
//! The model is Lightroom's as its help pages and the DNG specification describe it, and its
//! numbers ([`profile`]) are fitted to Greg's own Lightroom edits of the RAWs in
//! `fixtures/bench-raw` (`bench/raw_profile.py`), so a slider moved here lands where it
//! would there. One pixel goes through four steps ([`Row::at`]):
//!
//! 1. white balance and camera colour: gains and one 3x3 matrix ([`white`], [`profile`]);
//! 2. brightness: Highlights and Shadows by the pixel's surroundings, then one curve that
//!    holds the profile's contrast, Contrast, Whites, Blacks and the parametric Tone Curve
//!    ([`tone`]);
//! 3. colour at that brightness: one 3D table that holds the profile's colours, Vibrance,
//!    Saturation, HSL, point curves, Point Color, Grading and last Film ([`film`])
//!    ([`table`]).
//!
//! Brightness is worked out once per pixel, not per channel, so tone never moves a hue.
//!
//! A picture that is already rendered (a JPEG) goes through the same steps with the
//! profile's curve undone first and its colours left out, so an empty Recipe returns it as
//! it was and the sliders feel the same on both.

mod capture;
mod film;
mod lab;
mod profile;
mod switch;
mod table;
mod tone;
pub mod white;

use std::sync::Arc;

use crate::color::{calibration_matrix, parametric, smooth, Color};
use crate::pipeline::{invert33, mul33, srgb_decode, srgb_encode, HslBands, Primaries, SRGB_TO_P3};
use crate::recent::Recent;
use crate::recipe::Adjust;
use profile::{Profile, Range, PROPHOTO_LUMA, SRGB_TO_PROPHOTO};
pub use switch::{Engine, Process};
use table::Table;
pub use tone::{thumb_of_raw, Thumb};
use tone::{Curve, Surround, SurroundRow, FLOOR};
use white::White;

/// The camera behind a linear image: what turns its numbers into colours.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Camera {
    /// As-shot white balance (R, G, B), already applied to the image.
    pub wb: [f32; 3],
    pub xyz_to_cam: [[f32; 3]; 3],
    /// The same matrix for tungsten light, where the camera's maker or Adobe measured one.
    pub tungsten: Option<[[f32; 3]; 3]>,
    /// Stops the file says its camera counts on (a DNG's BaselineExposure).
    pub exposure: Option<f32>,
}

impl Camera {
    /// The light the camera balanced for.
    pub fn as_shot(&self) -> White {
        White::of_gains(self.wb, &self.xyz_to_cam)
    }
}

/// The linear image being developed: who made its numbers and where it sits in the frame.
#[derive(Clone)]
pub struct Scene {
    /// None: the picture was already rendered, and its numbers are linear sRGB.
    pub camera: Option<Camera>,
    /// The whole frame, small.
    pub thumb: Thumb,
    /// The image's place in the frame: x, y, width and height, 0..1.
    pub window: [f32; 4],
}

/// The [`Scene::window`] of an image that is the whole frame.
pub const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

impl Scene {
    /// This scene turned upright, its window with it.
    pub fn oriented(&self, o: crate::Orientation) -> Self {
        let [x, y, w, h] = self.window;
        use crate::Orientation::*;
        Scene {
            camera: self.camera.clone(),
            thumb: self.thumb.oriented(o),
            window: match o {
                Normal => self.window,
                Rotate90 => [1.0 - y - h, x, h, w],
                Rotate180 => [1.0 - x - w, 1.0 - y - h, w, h],
                Rotate270 => [y, 1.0 - x - w, h, w],
            },
        }
    }
}

/// One Recipe's sliders on one Scene, ready to run per pixel.
pub struct Develop {
    input: Input,
    surround: Surround,
    /// Stops added by Highlights and Shadows, by the surroundings' stops.
    lift: Curve,
    /// Extra stops per stop a pixel stands out from its surroundings.
    detail: f32,
    /// Lightness (0..1) by stops.
    curve: Curve,
    colors: Colors,
    window: [f32; 4],
    /// Keep skin tone: its amount (0..1), and the same photo as shot with none of the
    /// colour moves (white balance, calibration, mixer, curves colour, grading, film).
    own: Option<Box<(f32, Input, Colors)>>,
}

/// Step 1: the image's numbers to linear ProPhoto and stops of light.
struct Input {
    /// White balance on top of the image's own; None as shot.
    gains: Option<[f32; 3]>,
    /// To linear ProPhoto; for a RAW with its exposure folded in.
    matrix: [[f32; 3]; 3],
    /// A rendered picture's scene light by its display light, and the exposure on top.
    undo: Option<(Curve, f32)>,
    /// Light added to each channel. In a RAW it fades the colour of noise near black; a
    /// rendered picture's darkest colours are its own, and only need to stay above zero.
    floor: f32,
}

impl Input {
    fn new(profile: &Profile, camera: Option<&Camera>, adjust: &Adjust) -> Self {
        let ev = adjust.exposure as f32;
        let gains = |as_shot: White, xyz_to_cam: &[[f32; 3]; 3]| -> [f32; 3] {
            let was = as_shot.gains(xyz_to_cam);
            let now = as_shot.moved(adjust.temp, adjust.tint).gains(xyz_to_cam);
            std::array::from_fn(|i| now[i] / was[i])
        };
        let (matrix, gains, ev, undo) = match camera {
            Some(c) => {
                let gains = gains(c.as_shot(), &c.xyz_to_cam);
                let total = std::array::from_fn(|i| c.wb[i] * gains[i]);
                let ev = ev + profile.exposure(c);
                (profile.camera_matrix(c, total), gains, ev, None)
            }
            None => {
                let (white, screen) = White::of_screen();
                let g = gains(white, &screen);
                // Grey keeps its brightness.
                let y = 0.2126 * g[0] + 0.7152 * g[1] + 0.0722 * g[2];
                let base = Curve::rising(|s| profile.base(s));
                // Warmth takes white just above 1, where the curve has no answer: from white
                // on, light counts stop for stop.
                let white = tone::log2(1.0 + FLOOR);
                let undo = Curve::new(|s| {
                    let light = s.min(white).exp2() - FLOOR;
                    base.stops_at(lab::lightness(light) / 100.0) + (s - white).max(0.0)
                });
                (SRGB_TO_PROPHOTO, g.map(|v| v / y), 0.0, Some((undo, ev)))
            }
        };
        // Calibration works on linear sRGB, where its three primaries are.
        let matrix = match calibration_matrix(&adjust.calibration) {
            Some(c) => {
                let to_srgb = invert33(&SRGB_TO_PROPHOTO);
                mul33(&SRGB_TO_PROPHOTO, &mul33(&c, &mul33(&to_srgb, &matrix)))
            }
            None => matrix,
        };
        Input {
            gains: (adjust.temp != 0.0 || adjust.tint != 0.0).then_some(gains),
            matrix: matrix.map(|row| row.map(|v| v * ev.exp2())),
            floor: if undo.is_some() { 1e-6 } else { FLOOR },
            undo,
        }
    }

    /// Linear ProPhoto (each above zero) by channel, and stops of light.
    #[inline]
    fn run<const N: usize>(&self, px: &[[f32; 3]; N]) -> ([[f32; N]; 3], [f32; N]) {
        let mut c: [[f32; N]; 3] = std::array::from_fn(|k| std::array::from_fn(|i| px[i][k]));
        if let Some(g) = self.gains {
            // Where the sensor clipped there's no colour to balance: white stays white.
            let clips = if self.undo.is_none() { 1.0 } else { 0.0 };
            let clipped: [f32; N] = std::array::from_fn(|i| {
                clips * smooth(0.85, 1.0, c[0][i].min(c[1][i]).min(c[2][i]))
            });
            for (c, g) in c.iter_mut().zip(g) {
                *c = std::array::from_fn(|i| c[i] * (g + (1.0 - g) * clipped[i]));
            }
        }
        let rgb: [[f32; N]; 3] = self.matrix.map(|m| {
            std::array::from_fn(|i| {
                (m[0] * c[0][i] + m[1] * c[1][i] + m[2] * c[2][i]).max(0.0) + self.floor
            })
        });
        let l = PROPHOTO_LUMA;
        let mut stops = std::array::from_fn(|i| {
            let y = l[0] * rgb[0][i] + l[1] * rgb[1][i] + l[2] * rgb[2][i];
            tone::log2(y + (FLOOR - self.floor))
        });
        if let Some((undo, ev)) = &self.undo {
            stops = undo.run(stops).map(|s| s + ev);
        }
        (rgb, stops)
    }
}

impl Develop {
    pub fn new(scene: &Scene, adjust: &Adjust, primaries: Primaries) -> Self {
        let profile = Profile::fitted();
        let f = |v: f64| (v / 100.0) as f32;
        let input = Input::new(profile, scene.camera.as_ref(), adjust);
        let thumb = &scene.thumb;
        let stops = |input: &Input| -> Vec<f32> {
            let pixels = thumb.rgb.as_chunks::<3>().0;
            pixels.iter().map(|p| input.run(&[*p]).1[0]).collect()
        };
        // From the photo as shot, so no slider moves the ground under another.
        let range = match &scene.camera {
            Some(c) => Range::of(stops(&Input::new(profile, Some(c), &Adjust::default()))),
            None => Range::NONE,
        };
        let stops = stops(&input);
        let (highlights, shadows) = (f(adjust.highlights), f(adjust.shadows));
        let (contrast, whites, blacks) = (f(adjust.contrast), f(adjust.whites), f(adjust.blacks));
        Develop {
            input,
            surround: Surround::new(&stops, thumb.width, thumb.height),
            lift: Curve::new(|s| profile.lift(range, s, highlights, shadows)),
            detail: profile.detail(highlights, shadows),
            curve: Curve::rising(|s| {
                let t = profile.sliders(range, profile.base(s), contrast, whites, blacks);
                parametric(t.clamp(0.0, 1.0), &adjust.curve)
            }),
            colors: Colors::new(profile, scene.camera.is_some(), adjust, primaries),
            window: scene.window,
            own: (adjust.more("keepSkin") > 0.0).then(|| {
                let own = Adjust {
                    exposure: adjust.exposure,
                    vibrance: adjust.vibrance,
                    saturation: adjust.saturation,
                    ..Adjust::default()
                };
                Box::new((
                    f(adjust.more("keepSkin")).min(1.0),
                    Input::new(profile, scene.camera.as_ref(), &own),
                    Colors::new(profile, scene.camera.is_some(), &own, primaries),
                ))
            }),
        }
    }

    /// Row `y` of an image `w` x `h` that fills the Scene's window.
    pub fn row(&self, y: usize, w: usize, h: usize) -> Row<'_> {
        let [x0, y0, ww, wh] = self.window;
        Row {
            dev: self,
            surround: self.surround.row(y0 + wh * (y as f32 + 0.5) / h as f32),
            x0: x0 + ww * 0.5 / w as f32,
            dx: ww / w as f32,
        }
    }
}

/// Step 3: a colour at its new lightness, on the screen.
struct Colors {
    /// Linear ProPhoto to the screen's linear colour.
    to_screen: lab::Matrix,
    /// The same with the profile's colours and the Recipe's colour panels;
    /// None when they leave every colour alone.
    table: Option<Arc<Table>>,
}

/// The settings a [`Table`] is made of: everything else at rest.
#[derive(PartialEq)]
struct Made {
    raw: bool,
    primaries: Primaries,
    adjust: Adjust,
}

impl Made {
    fn of(raw: bool, primaries: Primaries, a: &Adjust) -> Self {
        let film = a.other.get_key_value("film");
        let adjust = Adjust {
            vibrance: a.vibrance,
            saturation: a.saturation,
            hsl: a.hsl,
            curve: a.curve.clone(),
            grading: a.grading,
            calibration: a.calibration,
            point_color: a.point_color.clone(),
            other: film
                .map(|(k, v)| (k.clone(), v.clone()))
                .into_iter()
                .collect(),
            ..Adjust::default()
        };
        Made {
            raw,
            primaries,
            adjust,
        }
    }
}

/// A table takes most of a Drag preview's time, and light and white balance sliders leave it
/// as it is. The Photo's own and a few Masks', at 2.4 MB each.
static TABLES: Recent<Made, Table> = Recent::new(8);

impl Colors {
    fn new(profile: &Profile, raw: bool, adjust: &Adjust, primaries: Primaries) -> Self {
        let made = Made::of(raw, primaries, adjust);
        let table = (raw || made.adjust != Adjust::default()).then(|| {
            // One Profile runs at a time; a test's own is a different place in memory.
            if std::ptr::eq(profile, Profile::fitted()) {
                let table = |m: &Made| Ok::<_, std::convert::Infallible>(Self::table(profile, m));
                match TABLES.get_or(made, table) {
                    Ok(t) => t,
                    Err(never) => match never {},
                }
            } else {
                Arc::new(Self::table(profile, &made))
            }
        });
        Colors {
            to_screen: Self::to_screen(primaries),
            table,
        }
    }

    fn to_screen(primaries: Primaries) -> lab::Matrix {
        let to_srgb = invert33(&SRGB_TO_PROPHOTO);
        match primaries {
            Primaries::DisplayP3 => mul33(&SRGB_TO_P3, &to_srgb),
            _ => to_srgb,
        }
    }

    fn table(profile: &Profile, made: &Made) -> Table {
        let Made {
            raw,
            primaries,
            adjust,
        } = made;
        let xyz_to_screen = mul33(
            &Self::to_screen(*primaries),
            &invert33(&lab::PROPHOTO_TO_XYZ),
        );
        let f = |v: f64| (v / 100.0) as f32;
        let (vibrance, saturation) = (f(adjust.vibrance), f(adjust.saturation));
        let hsl = HslBands::from_recipe(&adjust.hsl);
        let panels = Color::new(adjust);
        let film = film::Film::new(adjust, *primaries);
        let printed = |out| film.as_ref().map_or(out, |f| f.print(out));
        Table::build(|tone, rgb| {
            let y: f32 = (0..3).map(|i| PROPHOTO_LUMA[i] * rgb[i]).sum();
            let rgb = rgb.map(|v| v * lab::luminance(tone * 100.0) / y);
            let color = profile.color(lab::from_prophoto(rgb), *raw, vibrance, saturation);
            let xyz = lab::to_xyz(color);
            let mut out = lab::apply(&xyz_to_screen, xyz);
            if *raw {
                out = profile.on_screen(out, xyz[1]);
            }
            if hsl.is_none() && panels.is_none() {
                return printed(out);
            }
            let mut out = out.map(srgb_encode);
            if let Some(p) = &panels {
                out = p.curves(out);
            }
            if let Some(h) = &hsl {
                out = h.apply(out);
            }
            if let Some(p) = &panels {
                out = p.grade(out);
            }
            printed(out.map(srgb_decode))
        })
    }

    /// The display-encoded pixels for lightnesses (0..1 of L*) and linear ProPhoto by channel.
    #[inline]
    fn run<const N: usize>(&self, tones: [f32; N], rgb: &[[f32; N]; 3]) -> [[f32; 3]; N] {
        if let Some(table) = &self.table {
            return table.run(&tones, rgb).map(|c| c.map(lab::encode));
        }
        let l = PROPHOTO_LUMA;
        let gain: [f32; N] = std::array::from_fn(|i| {
            let y = l[0] * rgb[0][i] + l[1] * rgb[1][i] + l[2] * rgb[2][i];
            lab::luminance(tones[i] * 100.0) / y
        });
        let out: [[f32; N]; 3] = self.to_screen.map(|m| {
            std::array::from_fn(|i| {
                lab::encode((m[0] * rgb[0][i] + m[1] * rgb[1][i] + m[2] * rgb[2][i]) * gain[i])
            })
        });
        std::array::from_fn(|i| [out[0][i], out[1][i], out[2][i]])
    }
}

/// One row of the image, so what the row shares is worked out once.
pub struct Row<'a> {
    dev: &'a Develop,
    surround: SurroundRow,
    x0: f32,
    dx: f32,
}

impl Row<'_> {
    /// The display-encoded pixels (0..1) from column `x` for their linear colours.
    /// Worked out a few at a time, which the compiler turns into vector instructions.
    #[inline]
    pub fn run<const N: usize>(&self, x: usize, px: &[[f32; 3]; N]) -> [[f32; 3]; N] {
        let d = self.dev;
        let (rgb, stops) = d.input.run(px);
        let at = std::array::from_fn(|i| self.x0 + self.dx * (x + i) as f32);
        let around = self.surround.run(at, &stops);
        let lift = d.lift.run(around);
        let stops = std::array::from_fn(|i| stops[i] + lift[i] + d.detail * (stops[i] - around[i]));
        let tones = d.curve.run(stops);
        let out = d.colors.run(tones, &rgb);
        let Some(own) = &d.own else {
            return out;
        };
        let (k, input, colors) = own.as_ref();
        // Only its hue and saturation are kept, so the grade's lightness stands.
        let own = colors.run(tones, &input.run(px).0);
        std::array::from_fn(|i| crate::pipeline::keep_skin(out[i], own[i], *k))
    }

    /// The pixel at column `x`.
    #[inline]
    pub fn at(&self, x: usize, px: [f32; 3]) -> [f32; 3] {
        self.run(x, &[px])[0]
    }
}

#[cfg(test)]
mod tests;
