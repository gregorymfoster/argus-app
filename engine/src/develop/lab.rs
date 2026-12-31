//! CIELAB on D50, the white ProPhoto and the DNG specification use.

pub type Lab = [f32; 3];
type Rgb = [f32; 3];
pub type Matrix = [[f32; 3]; 3];

const WHITE: [f32; 3] = [0.9642, 1.0, 0.8249];
pub const PROPHOTO_TO_XYZ: Matrix = [
    [0.797_674_9, 0.135_191_7, 0.031_353_4],
    [0.288_040_2, 0.711_874_1, 0.000_085_7],
    [0.0, 0.0, 0.825_21],
];
const D: f32 = 6.0 / 29.0;

pub fn apply(m: &Matrix, v: Rgb) -> Rgb {
    std::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn f(t: f32) -> f32 {
    if t > D * D * D {
        t.cbrt()
    } else {
        t / (3.0 * D * D) + 4.0 / 29.0
    }
}

fn f_inv(t: f32) -> f32 {
    if t > D {
        t * t * t
    } else {
        3.0 * D * D * (t - 4.0 / 29.0)
    }
}

/// L* (0..100) of a luminance (0..1).
pub fn lightness(y: f32) -> f32 {
    116.0 * f(y.max(0.0)) - 16.0
}

/// The luminance of an L*.
pub fn luminance(l: f32) -> f32 {
    f_inv((l + 16.0) / 116.0)
}

pub fn from_prophoto(rgb: Rgb) -> Lab {
    let xyz = apply(&PROPHOTO_TO_XYZ, rgb);
    let [x, y, z]: [f32; 3] = std::array::from_fn(|i| f(xyz[i] / WHITE[i]));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// XYZ on D50.
pub fn to_xyz([l, a, b]: Lab) -> Rgb {
    let y = (l + 16.0) / 116.0;
    [
        f_inv(y + a / 500.0) * WHITE[0],
        f_inv(y) * WHITE[1],
        f_inv(y - b / 200.0) * WHITE[2],
    ]
}

/// Display encoding of linear light, clipped to 0..1: the sRGB curve to a tenth of an 8-bit
/// level, from square roots, which run on several pixels at once.
#[inline]
pub fn encode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    let root = v.sqrt();
    let bent = 0.833_700_7 * root + 0.298_169_25 * root.sqrt() - 0.055_313_89 * v - 0.076_919_99;
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        bent
    }
}
