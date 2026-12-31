//! White balance as Lightroom counts it: a colour temperature in Kelvin and a Tint across it.
//!
//! The light's colour comes from Krystek's (1985) formula for the Planckian locus in CIE 1960
//! uv; Tint moves it along the isotherm, 3000 Tint to one unit of uv, the DNG
//! specification's scale. The camera's own XYZ matrix then says which gains turn that light
//! grey. Against the 254 A7R V RAWs whose Temperature and Tint Lightroom wrote down, the
//! change in gain between any two of them is right to 3% (`bench/raw_profile.py wb`), so
//! every camera gets this and none needs a table.

use crate::pipeline::{invert33, SRGB_TO_XYZ};

/// A light: how warm (in mireds, a million over the Kelvin: equal steps look equal) and how
/// far off the black-body colours (Tint, + is magenta).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct White {
    pub mired: f32,
    pub tint: f32,
}

/// Recipe Temp steps per mired. Temp is relative, and this keeps the step it has always had.
pub const TEMP_PER_MIRED: f32 = 0.75;
const TINT_PER_UV: f32 = 3000.0;
/// 25000 K to 1700 K.
const MIREDS: (f32, f32) = (40.0, 588.0);
const TINTS: (f32, f32) = (-150.0, 150.0);

impl White {
    fn clamped(self) -> Self {
        White {
            mired: self.mired.clamp(MIREDS.0, MIREDS.1),
            tint: self.tint.clamp(TINTS.0, TINTS.1),
        }
    }

    /// CIE XYZ of the light, Y = 1.
    fn xyz(self) -> [f32; 3] {
        let (u, v) = planck(1e6 / self.mired);
        let (u1, v1) = planck(1e6 / self.mired * 1.01);
        let n = ((u1 - u).powi(2) + (v1 - v).powi(2)).sqrt();
        // Across the locus, toward green for a light that needs magenta to look grey.
        let (nu, nv) = ((v1 - v) / n, -(u1 - u) / n);
        let side = if nv > 0.0 { 1.0 } else { -1.0 };
        let k = side * self.tint / TINT_PER_UV;
        let (u, v) = (u + k * nu, v + k * nv);
        let d = 2.0 * u - 8.0 * v + 4.0;
        let (x, y) = (3.0 * u / d, 2.0 * v / d);
        [x / y, 1.0, (1.0 - x - y) / y]
    }

    /// The gains (R, G, B; green 1) that make this light grey on a camera.
    pub fn gains(self, xyz_to_cam: &[[f32; 3]; 3]) -> [f32; 3] {
        let w = self.xyz();
        let n: [f32; 3] = std::array::from_fn(|i| {
            let m = xyz_to_cam[i];
            (m[0] * w[0] + m[1] * w[1] + m[2] * w[2]).max(1e-3)
        });
        [n[1] / n[0], 1.0, n[1] / n[2]]
    }

    /// The light a rendered picture is balanced for, and the screen as its camera.
    pub fn of_screen() -> (Self, [[f32; 3]; 3]) {
        let screen = invert33(&SRGB_TO_XYZ);
        (White::of_gains([1.0; 3], &screen), screen)
    }

    /// The light a camera balanced for: the White whose gains are the as-shot ones (Newton on
    /// the two log gains). Daylight when the file has no usable gains.
    pub fn of_gains(wb: [f32; 3], xyz_to_cam: &[[f32; 3]; 3]) -> Self {
        let mut at = White {
            mired: 182.0,
            tint: 0.0,
        };
        if wb.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return at;
        }
        let want = [(wb[0] / wb[1]).ln(), (wb[2] / wb[1]).ln()];
        let logs = |w: White| {
            let g = w.gains(xyz_to_cam);
            [g[0].ln(), g[2].ln()]
        };
        for _ in 0..12 {
            let here = logs(at);
            let (e0, e1) = (want[0] - here[0], want[1] - here[1]);
            if e0.abs().max(e1.abs()) < 1e-4 {
                break;
            }
            let m = logs(White {
                mired: at.mired + 1.0,
                ..at
            });
            let t = logs(White {
                tint: at.tint + 1.0,
                ..at
            });
            let (a, b) = (m[0] - here[0], t[0] - here[0]);
            let (c, d) = (m[1] - here[1], t[1] - here[1]);
            let det = a * d - b * c;
            if det.abs() < 1e-9 {
                break;
            }
            at = White {
                mired: at.mired + ((d * e0 - b * e1) / det).clamp(-80.0, 80.0),
                tint: at.tint + ((a * e1 - c * e0) / det).clamp(-60.0, 60.0),
            }
            .clamped();
        }
        at
    }

    /// The Recipe's Temp and Tint that move this light to `to`: the way
    /// back from [`White::moved`].
    pub fn sliders_to(self, to: White) -> (f64, f64) {
        let temp = (TEMP_PER_MIRED * (self.mired - to.mired)) as f64;
        let tint = (to.tint - self.tint) as f64;
        (temp.clamp(-100.0, 100.0), tint.clamp(-100.0, 100.0))
    }

    /// This light with a Recipe's relative Temp and Tint on top: + is warmer, more magenta.
    pub fn moved(self, temp: f64, tint: f64) -> Self {
        White {
            mired: self.mired - temp as f32 / TEMP_PER_MIRED,
            tint: self.tint + tint as f32,
        }
        .clamped()
    }
}

/// The Planckian locus in CIE 1960 uv (Krystek 1985), 1000 to 15000 K within 1e-4.
fn planck(k: f32) -> (f32, f32) {
    let k = k as f64;
    let u = (0.860117757 + 1.54118254e-4 * k + 1.28641212e-7 * k * k)
        / (1.0 + 8.42420235e-4 * k + 7.08145163e-7 * k * k);
    let v = (0.317398726 + 4.22806245e-5 * k + 4.20481691e-8 * k * k)
        / (1.0 - 2.89741816e-5 * k + 1.61456053e-7 * k * k);
    (u as f32, v as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A7RV: [[f32; 3]; 3] = [
        [0.82, -0.2976, -0.0719],
        [-0.4296, 1.2053, 0.2532],
        [-0.0429, 0.1282, 0.5774],
    ];

    #[test]
    fn a_light_and_its_gains_go_both_ways() {
        for kelvin in [2500.0f32, 3200.0, 5000.0, 6500.0, 9000.0] {
            for tint in [-40.0, 0.0, 30.0] {
                let light = White {
                    mired: 1e6 / kelvin,
                    tint,
                };
                let back = White::of_gains(light.gains(&A7RV), &A7RV);
                assert!(
                    (back.mired - light.mired).abs() < 1.0 && (back.tint - tint).abs() < 1.0,
                    "{light:?} came back {back:?}"
                );
            }
        }
    }

    #[test]
    fn warmer_and_more_magenta_move_the_gains_that_way() {
        let at = White {
            mired: 200.0,
            tint: 0.0,
        };
        let [r0, _, b0] = at.gains(&A7RV);
        let [r, _, b] = at.moved(30.0, 0.0).gains(&A7RV);
        assert!(r > r0 && b < b0);
        let [r, _, b] = at.moved(0.0, 30.0).gains(&A7RV);
        assert!(r > r0 && b > b0);
    }

    #[test]
    fn a_file_without_a_white_balance_counts_as_daylight() {
        assert_eq!(White::of_gains([0.0; 3], &A7RV).tint, 0.0);
        assert!((1e6 / White::of_gains([f32::NAN; 3], &A7RV).mired - 5500.0).abs() < 10.0);
    }
}
