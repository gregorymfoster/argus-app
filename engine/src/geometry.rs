//! Crop and straighten, applied after colour and tone (as in Lightroom, where geometry
//! never changes how a pixel is developed).
//!
//! The crop rectangle is normalised (0..1) to the largest upright rectangle, with the
//! Photo's own aspect ratio, that fits inside the straightened image. So any crop in
//! range is valid and a straightened Photo never shows empty corners: the same promise
//! as Lightroom's "Constrain to image".
//!
//! Rotate (Lightroom's Rotate Left / Right, ⌘[ ⌘]) turns the Photo a quarter at a time
//! before any of that, so the straighten and the crop rectangle are measured on the
//! turned frame. A quarter turn is an exact pixel shuffle, never a resample.

use crate::RgbImage;
use serde::{Deserialize, Serialize};

/// A Recipe's crop and straighten. The default is the whole, unrotated Photo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    /// Rotate: quarter turns clockwise, 0..3, applied first.
    #[serde(skip_serializing_if = "is_zero")]
    pub turns: u8,
    /// Straighten, in degrees, -45..45; positive turns the picture clockwise.
    pub angle: f64,
    /// Left, top, width and height, 0..1 of the straightened frame.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Default for Crop {
    fn default() -> Self {
        Crop {
            turns: 0,
            angle: 0.0,
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }
    }
}

impl Crop {
    pub fn is_identity(&self) -> bool {
        *self == Crop::default()
    }

    /// Clamp into range: angle to ±45°, the rectangle inside 0..1 and at least 5% a side.
    pub fn clamped(self) -> Crop {
        let f = |v: f64, d: f64| if v.is_finite() { v } else { d };
        let angle = f(self.angle, 0.0).clamp(-45.0, 45.0);
        let w = f(self.w, 1.0).clamp(0.05, 1.0);
        let h = f(self.h, 1.0).clamp(0.05, 1.0);
        let x = f(self.x, 0.0).clamp(0.0, 1.0 - w);
        let y = f(self.y, 0.0).clamp(0.0, 1.0 - h);
        Crop {
            turns: self.turns % 4,
            angle,
            x,
            y,
            w,
            h,
        }
    }

    /// True when there is a straighten or a crop; a Rotate alone is neither.
    pub fn is_framed(&self) -> bool {
        Crop { turns: 0, ..*self } != Crop::default()
    }

    /// Rotate by `by` quarter turns (positive clockwise, as Rotate Right). The crop
    /// rectangle turns with the picture, so the same part of the Photo stays in it, and
    /// the straighten is unchanged (turns in the plane commute).
    pub fn rotated(self, by: i32) -> Crop {
        let mut c = self;
        for _ in 0..by.rem_euclid(4) {
            // Clockwise: a point (u, v) moves to (1 - v, u). Rounded, so turning round and
            // back gives the same crop rather than one off by a float's last bit.
            let round = |v: f64| (v * 1e6).round() / 1e6;
            c = Crop {
                turns: (c.turns + 1) % 4,
                x: round(1.0 - (c.y + c.h)),
                y: c.x,
                w: c.h,
                h: c.w,
                ..c
            };
        }
        c
    }

    /// The largest crop `ratio` wide for each 1 high inside this one, around the same centre, on a
    /// `width` x `height` Photo.
    pub fn shaped(self, width: u32, height: u32, ratio: f64) -> Crop {
        let mut frame = width.max(1) as f64 / height.max(1) as f64;
        if self.turns % 2 == 1 {
            frame = 1.0 / frame;
        }
        // The straightened frame keeps the Photo's own shape, so only the sides matter here.
        let (w, h) = (self.w, self.h);
        let (new_w, new_h) = if w * frame > h * ratio {
            (h * ratio / frame, h)
        } else {
            (w, w * frame / ratio)
        };
        Crop {
            x: self.x + (w - new_w) / 2.0,
            y: self.y + (h - new_h) / 2.0,
            w: new_w,
            h: new_h,
            ..self
        }
    }

    /// This crop measured on the frame turned by `turns` instead of on the upright one: how
    /// a proposal made on the unturned Photo lands on a Photo that has been rotated.
    pub fn on_turned(self, turns: u8) -> Crop {
        Crop { turns: 0, ..self }.rotated(turns as i32)
    }
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// Turn `img` by `turns` quarter turns clockwise.
pub fn turn(img: RgbImage, turns: u8) -> RgbImage {
    use crate::Orientation::*;
    let o = match turns % 4 {
        0 => return img,
        1 => Rotate90,
        2 => Rotate180,
        _ => Rotate270,
    };
    crate::pipeline::orient(img.data, img.width, img.height, o)
}

/// Scale of the largest upright rectangle with the image's aspect ratio that fits inside
/// the image turned by `angle` degrees.
pub fn inscribed_scale(w: f64, h: f64, angle: f64) -> f64 {
    let (s, c) = angle.to_radians().abs().sin_cos();
    (w / (w * c + h * s)).min(h / (w * s + h * c))
}

/// Normalized visible coordinates -> original upright coordinates, in DOMMatrix
/// order. This uses the same inscribed rectangle and rotation as the pixel loop.
pub fn to_original(width: u32, height: u32, crop: &Crop) -> [f64; 6] {
    let c = crop.clamped();
    let (mut w, mut h) = (width.max(1) as f64, height.max(1) as f64);
    if c.turns % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    let k = inscribed_scale(w, h, c.angle);
    let (s, co) = (-c.angle).to_radians().sin_cos();
    let point = |u: f64, v: f64| {
        let x = (c.x + c.w * u - 0.5) * k * w;
        let y = (c.y + c.h * v - 0.5) * k * h;
        let (x, y) = (0.5 + (x * co - y * s) / w, 0.5 + (x * s + y * co) / h);
        match c.turns {
            1 => (y, 1.0 - x),
            2 => (1.0 - x, 1.0 - y),
            3 => (1.0 - y, x),
            _ => (x, y),
        }
    };
    let (x, y) = point(0., 0.);
    let (a, b) = point(1., 0.);
    let (d, e) = point(0., 1.);
    [a - x, b - y, d - x, e - y, x, y]
}

/// Where a point of the upright original (0..1) lands on the visible image: the inverse of
/// [`to_original`]. Outside 0..1 when the crop leaves it out.
pub fn to_visible([a, b, c, d, tx, ty]: [f64; 6], (x, y): (f64, f64)) -> (f64, f64) {
    let (u, v) = (x - tx, y - ty);
    let det = a * d - b * c;
    ((d * u - c * v) / det, (a * v - b * u) / det)
}

/// Rotate, straighten and crop `img`. The identity Crop returns it unchanged.
pub fn apply(img: RgbImage, crop: &Crop) -> RgbImage {
    let crop = crop.clamped();
    let img = turn(img, crop.turns);
    if !crop.is_framed() {
        return img;
    }
    let (w, h) = (img.width as f64, img.height as f64);
    let k = inscribed_scale(w, h, crop.angle);
    let (iw, ih) = (w * k, h * k); // the valid frame, centred on the image
    let (ox, oy) = ((w - iw) / 2.0 + crop.x * iw, (h - ih) / 2.0 + crop.y * ih);
    let out_w = ((crop.w * iw).round() as usize).max(1);
    let out_h = ((crop.h * ih).round() as usize).max(1);
    let (sin, cos) = (-crop.angle).to_radians().sin_cos();
    let (cx, cy) = (w / 2.0, h / 2.0);
    let mut data = vec![0u8; out_w * out_h * 3];
    use rayon::prelude::*;
    data.par_chunks_mut(out_w * 3)
        .enumerate()
        .for_each(|(v, row)| {
            for u in 0..out_w {
                // Point in the straightened frame, turned back into the original.
                let (px, py) = (ox + u as f64 + 0.5 - cx, oy + v as f64 + 0.5 - cy);
                let sx = px * cos - py * sin + cx - 0.5;
                let sy = px * sin + py * cos + cy - 0.5;
                let rgb = bilinear(&img, sx, sy);
                row[u * 3..u * 3 + 3].copy_from_slice(&rgb);
            }
        });
    RgbImage {
        width: out_w,
        height: out_h,
        data,
    }
}

pub(crate) fn bilinear(img: &RgbImage, x: f64, y: f64) -> [u8; 3] {
    let x = x.clamp(0.0, (img.width - 1) as f64);
    let y = y.clamp(0.0, (img.height - 1) as f64);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(img.width - 1), (y0 + 1).min(img.height - 1));
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let px = |x: usize, y: usize, c: usize| img.data[(y * img.width + x) * 3 + c] as f64;
    let mut out = [0u8; 3];
    for (c, o) in out.iter_mut().enumerate() {
        let top = px(x0, y0, c) * (1.0 - fx) + px(x1, y0, c) * fx;
        let bot = px(x0, y1, c) * (1.0 - fx) + px(x1, y1, c) * fx;
        *o = (top * (1.0 - fy) + bot * fy).round() as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: usize, h: usize) -> RgbImage {
        let mut data = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                data.extend([(x * 255 / (w - 1)) as u8, (y * 255 / (h - 1)) as u8, 128]);
            }
        }
        RgbImage {
            width: w,
            height: h,
            data,
        }
    }

    #[test]
    fn identity_is_untouched_and_a_crop_takes_that_part() {
        let img = gradient(200, 100);
        let same = apply(img.clone(), &Crop::default());
        assert_eq!(same.data, img.data);
        let right = apply(
            img,
            &Crop {
                x: 0.5,
                w: 0.5,
                ..Default::default()
            },
        );
        assert_eq!((right.width, right.height), (100, 100));
        assert!(
            right.data[0] >= 126,
            "starts at the middle: red {}",
            right.data[0]
        );
    }

    #[test]
    fn straightening_never_shows_empty_corners() {
        let mut img = gradient(300, 200);
        for p in img.data.chunks_mut(3) {
            p[2] = 200; // blue everywhere, so a corner sampled from outside would differ
        }
        let out = apply(
            img,
            &Crop {
                angle: 10.0,
                ..Default::default()
            },
        );
        assert!(out.width < 300 && out.width > 200, "{}", out.width);
        assert!(
            (out.width as f64 / out.height as f64 - 1.5).abs() < 0.02,
            "keeps the aspect ratio"
        );
        for (x, y) in [
            (0, 0),
            (out.width - 1, 0),
            (0, out.height - 1),
            (out.width - 1, out.height - 1),
        ] {
            assert_eq!(out.data[(y * out.width + x) * 3 + 2], 200);
        }
    }

    #[test]
    fn clamping_keeps_crops_in_range() {
        let c = Crop {
            turns: 5,
            angle: 90.0,
            x: 0.9,
            y: -1.0,
            w: 0.5,
            h: 2.0,
        }
        .clamped();
        assert_eq!(
            c,
            Crop {
                turns: 1,
                angle: 45.0,
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0
            }
        );
    }

    #[test]
    fn a_quarter_turn_is_exact_and_the_crop_turns_with_it() {
        let img = gradient(4, 2);
        let right = apply(
            img.clone(),
            &Crop {
                turns: 1,
                ..Default::default()
            },
        );
        assert_eq!((right.width, right.height), (2, 4));
        // The top-left pixel ends at the top right after a turn clockwise.
        assert_eq!(&right.data[3..6], &img.data[0..3]);
        let c = Crop {
            x: 0.1,
            y: 0.2,
            w: 0.3,
            h: 0.4,
            ..Default::default()
        };
        let r = c.rotated(1);
        assert_eq!((r.turns, r.w, r.h), (1, 0.4, 0.3));
        assert!(
            (r.x - 0.4).abs() < 1e-9 && (r.y - 0.1).abs() < 1e-9,
            "{r:?}"
        );
        assert_eq!(c.rotated(-1).rotated(1), c);
        let back = c.rotated(4);
        assert!((back.x - c.x).abs() < 1e-9 && back.turns == 0);
        assert!(!Crop {
            turns: 3,
            ..Default::default()
        }
        .is_framed());
        // The same part of the picture stays in the crop.
        let img = gradient(40, 20);
        let a = apply(
            apply(img.clone(), &c),
            &Crop {
                turns: 1,
                ..Default::default()
            },
        );
        let b = apply(img, &r);
        assert_eq!((a.width, a.height), (b.width, b.height));
        assert_eq!(a.data, b.data);
    }
}
