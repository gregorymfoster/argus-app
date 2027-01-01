//! The **blemish finder** (GLOSSARY): passing marks on a close face that a retoucher heals
//! (a spot, a red bump, a scratch), as Heal Spots to propose, never moles, freckles or
//! scars. It finds small places in the face's skin that are redder and darker than the skin
//! around them. What is only darker, brown rather than red, is a mole or a freckle and part
//! of the person, so it stays: a retoucher removes what will be gone next week.
//!
//! Pure: it reads an upright, uncropped render and the Photo's faces, and returns circles in
//! the Spot coordinates of [`crate::heal`]. The tool layer (find_blemishes) renders and
//! proposes; nothing is healed until the person or the AI adds the Spots.

use crate::masks::models::Face;
use serde::Serialize;

/// A face this wide (share of the frame's width) is close enough to retouch.
pub const CLOSE_FACE: f32 = 0.08;
/// The face width, in pixels, the finder wants to read at: a blemish is then 4 to 20 pixels.
pub const READ_FACE_PX: f32 = 360.0;
/// Most marks proposed on one face.
const MOST: usize = 6;
/// How much redder than the skin around it (R-G, 0..1) a mark must be.
const RED: f32 = 0.035;
/// Score a mark needs: darker (L, 0..1) plus twice redder.
const LOUD: f32 = 0.07;

/// One mark to heal.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Blemish {
    /// Centre, 0..1 of the upright uncropped frame; radius as a share of its long edge.
    pub x: f64,
    pub y: f64,
    pub r: f64,
    /// Which face (index in the Photo's faces).
    pub face: usize,
    /// How much redder and darker than the skin around it.
    pub redder: f64,
    pub darker: f64,
}

/// Marks on each close face of an RGB float image `w`×`h`. `skin(x, y)` is how sure the
/// segmenter is that a point (0..1) is face skin.
pub fn find(
    img: &[f32],
    w: usize,
    h: usize,
    faces: &[Face],
    skin: &dyn Fn(f32, f32) -> f32,
) -> Vec<Blemish> {
    let mut out = Vec::new();
    for (i, f) in faces.iter().enumerate() {
        if f.w < CLOSE_FACE {
            continue;
        }
        out.extend(on_face(img, w, h, i, f, skin));
    }
    out
}

fn on_face(
    img: &[f32],
    w: usize,
    h: usize,
    index: usize,
    f: &Face,
    skin: &dyn Fn(f32, f32) -> f32,
) -> Vec<Blemish> {
    let fw = f.w * w as f32;
    let x0 = ((f.x * w as f32) as isize).clamp(0, w as isize - 1) as usize;
    let y0 = ((f.y * h as f32) as isize).clamp(0, h as isize - 1) as usize;
    let x1 = (((f.x + f.w) * w as f32) as usize).min(w);
    let y1 = (((f.y + f.h) * h as f32) as usize).min(h);
    let (cw, ch) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if cw < 24 || ch < 24 {
        return vec![];
    }
    let mut light = vec![0.0f32; cw * ch];
    let mut red = vec![0.0f32; cw * ch];
    for y in 0..ch {
        for x in 0..cw {
            let p = ((y0 + y) * w + x0 + x) * 3;
            let (r, g, b) = (img[p], img[p + 1], img[p + 2]);
            light[y * cw + x] = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            red[y * cw + x] = r - g;
        }
    }
    // Skin around (a twentieth of the face) and the mark itself (finer than pores matter).
    let around = (fw * 0.05).max(3.0) as usize;
    let fine = (fw * 0.006).round().max(1.0) as usize;
    let blur = |v: &[f32], r| box_blur(&box_blur(v, cw, ch, r), cw, ch, r);
    let (light_a, red_a) = (blur(&light, around), blur(&red, around));
    let (light_f, red_f) = (blur(&light, fine), blur(&red, fine));
    // Where a mark may be: face skin all round it, away from eyes, brows, nose and mouth.
    let keep_out = |px: f32, py: f32| -> bool {
        let d =
            |p: [f32; 2]| ((px - p[0] * w as f32).powi(2) + (py - p[1] * h as f32).powi(2)).sqrt();
        let eyes = f.eyes.iter().any(|&e| {
            let (ex, ey) = (e[0] * w as f32, e[1] * h as f32);
            // The eye, and the brow above it.
            d(e) < fw * 0.13 || ((px - ex).abs() < fw * 0.17 && py < ey && ey - py < fw * 0.25)
        });
        let mouth = [
            (f.mouth[0][0] + f.mouth[1][0]) / 2.0,
            (f.mouth[0][1] + f.mouth[1][1]) / 2.0,
        ];
        eyes || d(f.nose) < fw * 0.16 || d(mouth) < fw * 0.2
    };
    let edge = fw * 0.05;
    let on_skin = |px: f32, py: f32| {
        [
            (0.0, 0.0),
            (edge, 0.0),
            (-edge, 0.0),
            (0.0, edge),
            (0.0, -edge),
        ]
        .iter()
        .all(|(dx, dy)| skin((px + dx) / w as f32, (py + dy) / h as f32) > 0.5)
    };
    let score: Vec<(f32, f32, f32)> = (0..cw * ch)
        .map(|i| {
            let redder = red_f[i] - red_a[i];
            let darker = light_a[i] - light_f[i];
            if redder < RED || darker < 0.0 {
                return (0.0, 0.0, 0.0);
            }
            (darker + 2.0 * redder, redder, darker)
        })
        .collect();
    // Peaks a mark's width apart, strongest first.
    let gap = (fw * 0.03).max(2.0) as isize;
    let mut peaks: Vec<usize> = (0..cw * ch)
        .filter(|&i| {
            let s = score[i].0;
            if s < LOUD {
                return false;
            }
            let (x, y) = ((i % cw) as isize, (i / cw) as isize);
            (-gap..=gap).all(|dy| {
                (-gap..=gap).all(|dx| {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= cw as isize || ny >= ch as isize {
                        return true;
                    }
                    let j = ny as usize * cw + nx as usize;
                    score[j].0 < s || (score[j].0 == s && j >= i)
                })
            })
        })
        .filter(|&i| {
            let (px, py) = ((x0 + i % cw) as f32, (y0 + i / cw) as f32);
            on_skin(px, py) && !keep_out(px, py)
        })
        .collect();
    peaks.sort_by(|a, b| score[*b].0.total_cmp(&score[*a].0));
    let long = w.max(h) as f64;
    // Its size: the pixels nearby scoring over half its peak, as a radius in pixels.
    let size = |i: usize| {
        let s = score[i].0;
        let (x, y) = ((i % cw) as isize, (i / cw) as isize);
        let reach = (fw * 0.04).max(3.0) as isize;
        let mut area = 0usize;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && nx < cw as isize && ny < ch as isize {
                    area += (score[ny as usize * cw + nx as usize].0 > s * 0.5) as usize;
                }
            }
        }
        (area as f64 / std::f64::consts::PI).sqrt()
    };
    // A mark is a spot: all round it, a little way out, the skin is plain again. A crease,
    // a smile line, a beard's edge or a glasses frame carries on in some direction.
    let alone = |i: usize, r: f64| {
        let (_, redder, darker) = score[i];
        let (x, y) = ((i % cw) as f64, (i / cw) as f64);
        let ring = (r * 2.2).max(fine as f64 * 3.0).max(3.0);
        (0..16).all(|k| {
            let t = k as f64 * std::f64::consts::TAU / 16.0;
            let (nx, ny) = ((x + ring * t.cos()).round(), (y + ring * t.sin()).round());
            if nx < 0.0 || ny < 0.0 || nx >= cw as f64 || ny >= ch as f64 {
                return false;
            }
            let j = ny as usize * cw + nx as usize;
            let d = light_a[i] - light_f[j];
            let rd = red_f[j] - red_a[i];
            d < darker.max(0.01) * 0.5 && rd < redder * 0.5
        })
    };
    peaks
        .into_iter()
        .map(|i| (i, size(i)))
        .filter(|&(i, r)| alone(i, r))
        .take(MOST)
        .map(|(i, r_mark)| {
            let (_, redder, darker) = score[i];
            let (x, y) = ((i % cw) as isize, (i / cw) as isize);
            // A heal circle a little wider than the mark, so its edge is clean skin.
            let r_px = (r_mark * 1.6).max(fw as f64 * 0.012).min(fw as f64 * 0.06);
            Blemish {
                x: (x0 as f64 + x as f64 + 0.5) / w as f64,
                y: (y0 as f64 + y as f64 + 0.5) / h as f64,
                r: (r_px / long).max(crate::heal::MIN_R),
                face: index,
                redder: (f64::from(redder) * 1000.0).round() / 1000.0,
                darker: (f64::from(darker) * 1000.0).round() / 1000.0,
            }
        })
        .collect()
}

/// A box blur of radius `r`, edges clamped.
fn box_blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let pass = |src: &[f32], n: usize, stride: usize, count: usize, step: usize| {
        let mut out = vec![0.0f32; src.len()];
        for line in 0..count {
            let at = |k: isize| src[line * stride + (k.clamp(0, n as isize - 1) as usize) * step];
            let mut sum: f32 = (-(r as isize)..=r as isize).map(at).sum();
            for k in 0..n as isize {
                out[line * stride + k as usize * step] = sum / (2 * r + 1) as f32;
                sum += at(k + r as isize + 1) - at(k - r as isize);
            }
        }
        out
    };
    let rows = pass(v, w, w, h, 1);
    pass(&rows, h, 1, w, w)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 800;
    const H: usize = 800;

    /// A close face filling the middle of the frame: eyes, nose and mouth where a face's are.
    fn face() -> Face {
        Face {
            x: 0.3,
            y: 0.25,
            w: 0.4,
            h: 0.5,
            score: 0.9,
            eyes: [[0.42, 0.4], [0.58, 0.4]],
            nose: [0.5, 0.5],
            mouth: [[0.45, 0.6], [0.55, 0.6]],
        }
    }

    /// Even skin with marks: (x, y, radius in px, rgb added).
    fn skin(marks: &[(f32, f32, f32, [f32; 3])]) -> Vec<f32> {
        let mut v = Vec::with_capacity(W * H * 3);
        for y in 0..H {
            for x in 0..W {
                let mut p = [0.78f32, 0.6, 0.5];
                for &(mx, my, r, d) in marks {
                    let dist = ((x as f32 - mx * W as f32).powi(2)
                        + (y as f32 - my * H as f32).powi(2))
                    .sqrt();
                    let k = (1.0 - dist / r).clamp(0.0, 1.0);
                    for c in 0..3 {
                        p[c] += d[c] * k;
                    }
                }
                v.extend(p);
            }
        }
        v
    }

    fn all_skin(_: f32, _: f32) -> f32 {
        1.0
    }

    #[test]
    fn a_red_spot_is_found_and_a_brown_mole_is_left() {
        let red_spot = [0.02, -0.12, -0.1];
        let mole = [-0.3, -0.3, -0.25];
        let img = skin(&[(0.4, 0.58, 6.0, red_spot), (0.62, 0.55, 6.0, mole)]);
        let found = find(&img, W, H, &[face()], &all_skin);
        assert_eq!(found.len(), 1, "{found:?}");
        let b = &found[0];
        assert!(
            (b.x - 0.4).abs() < 0.01 && (b.y - 0.58).abs() < 0.01,
            "{b:?}"
        );
        assert!(
            b.r * 800.0 >= 5.0 && b.r * 800.0 <= 20.0,
            "radius {} px",
            b.r * 800.0
        );
    }

    #[test]
    fn nothing_on_lips_eyes_or_a_far_face() {
        let red = [0.02, -0.12, -0.1];
        let img = skin(&[(0.5, 0.6, 6.0, red), (0.42, 0.4, 6.0, red)]);
        assert!(find(&img, W, H, &[face()], &all_skin).is_empty());
        let img = skin(&[(0.4, 0.58, 6.0, red)]);
        let far = Face { w: 0.05, ..face() };
        assert!(find(&img, W, H, &[far], &all_skin).is_empty());
        assert!(
            find(&img, W, H, &[face()], &|_, _| 0.0).is_empty(),
            "not skin"
        );
    }
}
