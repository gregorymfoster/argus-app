//! The Mask path of a render: the global finish, then each local adjustment blended in
//! by its Mask, then natural retouching (skin, eyes, teeth, light on faces), then the light fields
//! ([`crate::light`]), then the global
//! neighbourhood effects ([`crate::effects`]). Only taken
//! when a Recipe needs it ([`Recipe::needs_masks`]), so plain renders stay on the fast path
//! and the golden images don't move.
//!
//! Retouching never moves a pixel: no reshaping, no warping, no generative fill (spec).

use crate::develop::{Engine, Scene};
use crate::masks::{refine, Analysis, Canvas, Mask, Shape};
use crate::pipeline::{to8, Look, Primaries, LUMA};
use crate::recipe::{Adjust, Blend, Recipe};
use crate::RgbImage;
use rayon::prelude::*;

/// What every rendering of one image shares: the image and how its colours come out.
#[derive(Clone, Copy)]
pub struct Render<'a> {
    /// Upright, like the image.
    pub scene: &'a Scene,
    pub look: &'a Look,
    pub primaries: Primaries,
}

impl Render<'_> {
    pub fn engine(&self, adjust: &Adjust) -> Engine {
        Engine::new(self.scene, self.look, adjust, self.primaries)
    }
}

/// Finish an upright linear camera-RGB image (`w` x `h`, interleaved) with a Recipe that
/// has Masks. Without an `analysis`, one is made from the base render when an AI Mask or
/// retouch needs it. `scale` is pixels per pixel of the original ([`crate::effects`]).
pub fn finish(
    cam: &[f32],
    (w, h, scale): (usize, usize, f32),
    render: Render,
    recipe: &Recipe,
    analysis: Option<&Analysis>,
) -> Vec<u8> {
    let blurred;
    let cam = match recipe.lens_blur.active() {
        true => {
            blurred = lens_blur(cam, (w, h), render, recipe, analysis);
            blurred.as_deref().unwrap_or(cam)
        }
        false => cam,
    };
    let global = recipe.render_adjust();
    let mut out = cam.to_vec();
    render.engine(&global).image(&mut out, w, h);
    // Each local with its Amount (Lightroom's, 0..2 here): how much of the adjusted render
    // the Mask lets through, so 150% pushes past the sliders the way Lightroom's does.
    let mut locals: Vec<(Mask, Adjust, f32, Layering)> = Vec::new();
    if recipe.correction.face != 0.0 {
        locals.push((
            Mask::new(Shape::Faces { face: None }),
            Adjust {
                exposure: recipe.correction.face,
                ..Default::default()
            },
            1.0,
            Layering::default(),
        ));
    }
    locals.extend(recipe.local.iter().filter(|l| !l.hidden).map(|l| {
        let amount = l.amount.unwrap_or(100.0).clamp(0.0, 200.0) / 100.0;
        let layering = Layering {
            blend: l.blend,
            opacity: (l.opacity.unwrap_or(100.0).clamp(0.0, 100.0) / 100.0) as f32,
        };
        (l.mask.clone(), l.adjust.clone(), amount as f32, layering)
    }));

    let g = &recipe.global;
    let wants_ai = locals.iter().any(|(m, _, _, _)| m.needs_analysis())
        || g.retouches()
        || crate::light::active(g)
        || crate::quiet::active(g)
        || crate::undereye::active(g)
        || locals
            .iter()
            .any(|(_, a, _, _)| a.eyes > 0.0 || a.teeth > 0.0);
    let made;
    let analysis = match analysis {
        Some(a) => Some(a),
        None if wants_ai => {
            let img = RgbImage {
                width: w,
                height: h,
                data: out.iter().map(|&v| to8(v)).collect(),
            };
            made = Analysis::of(&img).map(|mut a| {
                // A depth Mask on a render with no Photo behind it: read depth from the
                // render itself, in colour, as Lens Blur does.
                if locals.iter().any(|(m, _, _, _)| m.needs_depth()) {
                    let small = crate::masks::shrink(&img, crate::analyzers::SMALL_EDGE);
                    a.depth = crate::analyzers::depth::estimate(&small).ok();
                }
                a
            });
            match &made {
                Ok(a) => Some(a),
                Err(e) => {
                    eprintln!("masks: no analysis ({e}); AI Masks render empty");
                    None
                }
            }
        }
        None => None,
    };
    let wants_rgb = locals.iter().any(|(m, _, _, _)| m.needs_colours());
    let wants_guide = wants_ai
        || locals.iter().any(|(m, _, _, _)| {
            m.all()
                .iter()
                .any(|x| matches!(x.shape, Shape::Luminance { .. }))
        });
    let guide: Vec<f32> = if wants_guide {
        out.par_chunks(3)
            .map(|p| (LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2]).clamp(0.0, 1.0))
            .collect()
    } else {
        Vec::new()
    };

    // A Normal Layer adds its own change to what others made, so the picture before any of
    // them stays at hand once there are two.
    let adding = locals
        .iter()
        .skip(1)
        .any(|(_, a, _, l)| l.blend == Blend::Normal && !a.is_tonally_neutral());
    let base_rgb = (wants_rgb || adding).then(|| out.clone());
    let before = base_rgb.as_deref().filter(|_| adding);
    let canvas = Canvas {
        width: w,
        height: h,
        guide: &guide,
        rgb: base_rgb.as_deref().filter(|_| wants_rgb),
        analysis,
    };
    // Hashed once, so each Layer's Mask comes from the cache when only its sliders moved.
    let stamp = crate::masks::cache::Stamp::of(&canvas);

    let n = w * h;
    let plane = |needed| if needed { vec![0f32; n] } else { Vec::new() };
    let mut skin = plane(g.skin > 0.0 || locals.iter().any(|(_, a, _, _)| a.skin > 0.0));
    let mut eyes = plane(g.eyes > 0.0 || locals.iter().any(|(_, a, _, _)| a.eyes > 0.0));
    let mut teeth = plane(g.teeth > 0.0 || locals.iter().any(|(_, a, _, _)| a.teeth > 0.0));
    let mut tone = plane(g.even_tone > 0.0 || locals.iter().any(|(_, a, _, _)| a.even_tone > 0.0));
    let mut patches =
        plane(g.even_light > 0.0 || locals.iter().any(|(_, a, _, _)| a.even_light > 0.0));
    let add = |dst: &mut [f32], src: &[f32], k: f32| {
        dst.par_iter_mut().zip(src).for_each(|(d, s)| *d += s * k);
    };
    let eye_plane =
        (g.eyes > 0.0 || locals.iter().any(|(_, a, _, _)| a.eyes > 0.0)).then(|| canvas.eyes());
    let mouth_plane =
        (g.teeth > 0.0 || locals.iter().any(|(_, a, _, _)| a.teeth > 0.0)).then(|| canvas.mouths());

    for (mask, delta, amount, layering) in &locals {
        let effects = crate::effects::local_part(delta);
        // Retouching needs the whole plane, so only a pure tone change takes the short cut.
        if effects.is_none() && !delta.retouches() {
            if let Some(radial) = crate::masks::Radial::simple(mask) {
                if delta.is_tonally_neutral() || *amount == 0.0 {
                    continue;
                }
                let fin = render.engine(&global.plus(delta).clamped());
                let (xs, ys) = radial.bounds(w, h);
                out[ys.start * w * 3..ys.end * w * 3]
                    .par_chunks_mut(3 * w)
                    .enumerate()
                    .for_each(|(row, pixels)| {
                        let y = row + ys.start;
                        let line = fin.row(y, w, h);
                        for x in xs.clone() {
                            let k = radial.weight(x, y, w, h) * amount * layering.opacity;
                            if k > 1e-3 {
                                let j = (y * w + x) * 3;
                                let t = line.at(x, [cam[j], cam[j + 1], cam[j + 2]]);
                                let o = &mut pixels.as_chunks_mut::<3>().0[x];
                                let was = before.map_or(*o, |b| [b[j], b[j + 1], b[j + 2]]);
                                *o = layering.lay(*o, was, t, k);
                            }
                        }
                    });
                continue;
            }
        }
        let weight: Vec<f32> = match crate::masks::cache::plane(&canvas, &stamp, mask) {
            Ok(p) => {
                let k = amount * layering.opacity;
                p.par_iter().map(|v| v * k).collect()
            }
            Err(e) => {
                eprintln!("masks: skipping a {} Mask: {e}", mask.kind());
                continue;
            }
        };
        if !delta.is_tonally_neutral() {
            let fin = render.engine(&global.plus(delta).clamped());
            out.par_chunks_mut(3 * w)
                .zip(cam.par_chunks(3 * w))
                .zip(weight.par_chunks(w))
                .enumerate()
                .for_each(|(y, ((out, cam), weight))| {
                    let line = fin.row(y, w, h);
                    let before = before.map(|b| b[y * w * 3..][..w * 3].as_chunks::<3>().0);
                    let pixels = out.as_chunks_mut::<3>().0.iter_mut();
                    for (x, ((o, c), &k)) in
                        pixels.zip(cam.as_chunks::<3>().0).zip(weight).enumerate()
                    {
                        if k > 1e-3 {
                            let was = before.map_or(*o, |b| b[x]);
                            *o = layering.lay(*o, was, line.at(x, *c), k);
                        }
                    }
                });
        }
        if let Some(fx) = effects {
            let mut e = out.clone();
            crate::effects::apply(&mut e, w, h, &fx, scale);
            out.par_chunks_mut(3)
                .zip(e.par_chunks(3))
                .zip(&weight)
                .for_each(|((o, t), &k)| {
                    let was = [o[0], o[1], o[2]];
                    let now = layering.lay(was, was, [t[0], t[1], t[2]], k);
                    o.copy_from_slice(&now);
                });
        }
        if delta.skin > 0.0 {
            add(&mut skin, &weight, (delta.skin / 100.0) as f32);
        }
        if delta.even_tone > 0.0 {
            add(&mut tone, &weight, (delta.even_tone / 100.0) as f32);
        }
        if delta.even_light > 0.0 {
            add(&mut patches, &weight, (delta.even_light / 100.0) as f32);
        }
        // Eyes and teeth inside a local follow the Mask loosely: a faces Mask covers the
        // skin around the eyes, not the eyes themselves.
        // The loose Mask is widened before the Amount and opacity scale it, so a Layer at
        // 30% opacity brightens eyes 30% as much.
        let k = amount * layering.opacity;
        if (delta.eyes > 0.0 || delta.teeth > 0.0) && k > 0.0 {
            let r = (w.max(h) / 60).max(1);
            let near: Vec<f32> = refine::box_blur(&weight, w, h, r)
                .into_iter()
                .map(|v| (v / k * 4.0).min(1.0) * k)
                .collect();
            if let (Some(e), true) = (&eye_plane, delta.eyes > 0.0) {
                let gated: Vec<f32> = e.iter().zip(&near).map(|(a, b)| a * b).collect();
                add(&mut eyes, &gated, (delta.eyes / 100.0) as f32);
            }
            if let (Some(m), true) = (&mouth_plane, delta.teeth > 0.0) {
                let gated: Vec<f32> = m.iter().zip(&near).map(|(a, b)| a * b).collect();
                add(&mut teeth, &gated, (delta.teeth / 100.0) as f32);
            }
        }
    }
    if g.skin > 0.0 || g.even_tone > 0.0 || g.even_light > 0.0 {
        if let Ok(p) = canvas.plane(&Mask::new(Shape::Skin)) {
            if g.skin > 0.0 {
                add(&mut skin, &p, (g.skin / 100.0) as f32);
            }
            if g.even_tone > 0.0 {
                add(&mut tone, &p, (g.even_tone / 100.0) as f32);
            }
            if g.even_light > 0.0 {
                add(&mut patches, &p, (g.even_light / 100.0) as f32);
            }
        }
    }
    if let (Some(e), true) = (&eye_plane, g.eyes > 0.0) {
        add(&mut eyes, e, (g.eyes / 100.0) as f32);
    }
    if let (Some(m), true) = (&mouth_plane, g.teeth > 0.0) {
        add(&mut teeth, m, (g.teeth / 100.0) as f32);
    }

    let face_px = analysis
        .and_then(Analysis::face_width)
        .map(|f| f * w as f32)
        .unwrap_or(w.max(h) as f32 / 8.0);
    // Colour first, so smoothing works on skin that is already even.
    if tone.iter().any(|&v| v > 0.0) {
        even_tone(&mut out, w, h, &tone, face_px);
    }
    if patches.iter().any(|&v| v > 0.0) {
        even_light(&mut out, w, h, &patches, face_px);
    }
    if skin.iter().any(|&v| v > 0.0) {
        smooth_skin(&mut out, w, h, &skin, face_px);
    }
    if eyes.iter().any(|&v| v > 0.0) {
        brighten_eyes(&mut out, w, h, &eyes, face_px);
    }
    if let Some(a) = analysis {
        let k = g.more(crate::undereye::SLIDER) / 100.0;
        crate::undereye::apply(&mut out, w, h, &a.faces, k as f32);
    }
    if teeth.iter().any(|&v| v > 0.0) {
        whiten_teeth(&mut out, &teeth);
    }
    if let Some(a) = analysis {
        crate::light::apply(&mut out, w, h, &a.faces, g);
    }
    crate::quiet::apply(&mut out, w, h, analysis, g);
    crate::effects::apply(&mut out, w, h, &global, scale);
    out.into_par_iter().map(to8).collect()
}

/// How one layer sits on the ones under it: its blend mode and opacity.
#[derive(Clone, Copy)]
struct Layering {
    blend: Blend,
    opacity: f32,
}

impl Default for Layering {
    fn default() -> Self {
        Layering {
            blend: Blend::Normal,
            opacity: 1.0,
        }
    }
}

impl Layering {
    /// `on`, the picture so far, with a Layer laid on it: `top` is what its sliders make of
    /// `was`, the picture before any Layer, and `k` is how much of it shows. A Normal Layer
    /// passes on its own change, so two that overlap add up, in either order, as Lightroom's
    /// Masks do. The other blend modes mix with what's below.
    fn lay(&self, on: [f32; 3], was: [f32; 3], top: [f32; 3], k: f32) -> [f32; 3] {
        if self.blend != Blend::Normal {
            let top = self.blend.mix(on, top);
            return std::array::from_fn(|i| on[i] + (top[i] - on[i]) * k);
        }
        std::array::from_fn(|i| {
            let now = was[i] + (top[i] - was[i]) * k;
            if on[i] == was[i] {
                now
            } else {
                add_up(on[i], was[i], now)
            }
        })
    }
}

/// `on` with the change from `was` to `now` on top of its own. What adds up is the odds of
/// white against black, a little beyond both, so changes add in any order and near black or
/// white each does less, as light on a print does: no pile of Layers clips a face.
#[inline]
fn add_up(on: f32, was: f32, now: f32) -> f32 {
    const ROOM: f32 = 0.05;
    let share = |v: f32| ((v + ROOM) / (1.0 + 2.0 * ROOM)).clamp(0.001, 0.999);
    let (on, was, now) = (share(on), share(was), share(now));
    let light = on * now * (1.0 - was);
    let dark = (1.0 - on) * (1.0 - now) * was;
    light / (light + dark) * (1.0 + 2.0 * ROOM) - ROOM
}

/// Lens Blur ([`crate::lens_blur`]) over the upright camera RGB, before anything else, with
/// the Photo's depth map and subject, or ones found in the image itself when there's no
/// Analysis (a render with no Photo behind it). None when there's no depth to go on.
fn lens_blur(
    cam: &[f32],
    (w, h): (usize, usize),
    render: Render,
    recipe: &Recipe,
    analysis: Option<&Analysis>,
) -> Option<Vec<f32>> {
    use crate::lens_blur as lb;
    use crate::masks::models::{self, SEG_SIZE};
    let blur = &recipe.lens_blur;
    // An edge guide for snapping depth and the subject to the photo. Luma with a rough
    // display gamma is all a guide needs, in one cheap pass: the finished image would cost a
    // whole render of the full-size frame.
    let guide: Vec<f32> = cam
        .par_chunks(3)
        .map(|p| {
            (LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2])
                .max(0.0)
                .sqrt()
                .min(1.0)
        })
        .collect();
    // The image as it will look, small, for the models when there's no Analysis.
    let small = std::sync::OnceLock::new();
    let small = || {
        crate::get_or_compute(&small, || {
            let f = (w.max(h) / (2 * crate::analyzers::SMALL_EDGE)).max(1);
            let (sw, sh) = (w / f, h / f);
            let cam: Vec<f32> = (0..sw * sh)
                .into_par_iter()
                .flat_map_iter(|i| {
                    let (x0, y0) = ((i % sw) * f, (i / sw) * f);
                    let mut a = [0f32; 3];
                    for y in y0..y0 + f {
                        for x in x0..x0 + f {
                            let j = (y * w + x) * 3;
                            a = [a[0] + cam[j], a[1] + cam[j + 1], a[2] + cam[j + 2]];
                        }
                    }
                    let n = (f * f) as f32;
                    a.map(|v| v / n)
                })
                .collect();
            let data = render.engine(&recipe.render_adjust()).image8(&cam, sw, sh);
            let img = RgbImage {
                width: sw,
                height: sh,
                data,
            };
            crate::masks::shrink(&img, crate::analyzers::SMALL_EDGE)
        })
    };
    let depth = match analysis.and_then(|a| a.depth.clone()) {
        Some(d) => d,
        None => match crate::analyzers::depth::estimate(small()) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("lens blur: no depth map ({e}); rendering without it");
                return None;
            }
        },
    };
    // Focus on the subject: the people the segmenter finds, kept sharp edge to edge.
    let subject: Option<Vec<f32>> = if blur.focus.is_none() {
        let bg = match analysis {
            Some(a) => Some(a.class("background").to_vec()),
            None => models::segment(small()).ok().map(|s| s[0].clone()),
        };
        bg.map(|b| b.iter().map(|v| 1.0 - v).collect())
    } else {
        None
    };
    let n = SEG_SIZE;
    let range = lb::focus_range(
        blur,
        &depth,
        subject
            .as_ref()
            .map(|s| refine::resize(s, n, n, depth.width, depth.height))
            .as_deref(),
    );
    let canvas = Canvas {
        width: w,
        height: h,
        guide: &guide,
        rgb: None,
        analysis: None,
    };
    let brush = |dots: &[crate::masks::Dot]| {
        (!dots.is_empty())
            .then(|| {
                canvas
                    .plane(&Mask::new(Shape::Brush {
                        dots: dots.to_vec(),
                        erase: Vec::new(),
                    }))
                    .ok()
            })
            .flatten()
    };
    let mut keep = subject.map(|s| refine::refine(&s, n, n, &guide, w, h, 1.5 / n as f32));
    if let Some(f) = brush(&blur.focus_brush) {
        keep = Some(match keep {
            Some(k) => k.iter().zip(&f).map(|(a, b)| a.max(*b)).collect(),
            None => f,
        });
    }
    let push = brush(&blur.blur_brush);
    let full = lb::depth_at_size(&depth, &guide, w, h);
    let defocus = lb::defocus(&full, range, keep.as_deref(), push.as_deref());
    let out = lb::apply(
        cam,
        w,
        h,
        &lb::Plan {
            blur,
            defocus: &defocus,
        },
    );
    Some(out)
}

/// Natural skin smoothing, frequency-separation style: an edge-preserving smooth (guided
/// filter, radius from the face size) evens out blotches and blemishes while edges (eyes,
/// lips, jaw) stay; some of the finest detail (pores) is put back so skin keeps its texture.
/// `amount` is 0..1 per pixel; 1 is the strongest that still looks like skin.
pub fn smooth_skin(img: &mut [f32], w: usize, h: usize, amount: &[f32], face_px: f32) {
    let r = ((face_px / 22.0).round() as usize).clamp(1, 64);
    let fine_r = ((face_px / 220.0).round() as usize).max(1);
    // The guided filter averages twice, so a pixel depends on the ones within two radii.
    let Some(area) = Area::around(amount, w, h, 2 * r + 2) else {
        return;
    };
    area.change(
        img,
        w,
        |ch, aw, ah| {
            let smooth = refine::guided_filter(ch, ch, aw, ah, r, 0.004);
            let fine = refine::box_blur(ch, aw, ah, fine_r);
            ch.iter()
                .zip(smooth)
                .zip(fine)
                .map(|((&v, s), f)| s + 0.55 * (v - f))
                .collect()
        },
        |i, v, smooth| v + (smooth - v) * (amount[i] * 0.9).clamp(0.0, 0.9),
    );
}

/// Even tone: blotchy colour in skin (redness, patches) evens out toward the skin's own
/// colour around it, and light and texture stay as they are. Colour is each channel's ratio
/// to the pixel's luma, so shade doesn't count as colour; a pixel's ratios move toward the
/// average of the retouched skin within a few blemish widths, weighted by `amount` so
/// what lies outside it doesn't bleed in. Colours far from that average (lips, irises,
/// teeth, a coloured shadow) are mostly kept: only blotch-sized differences even out.
/// `amount` is 0..1 per pixel; 1 takes away about 80% of a blotch's colour.
pub fn even_tone(img: &mut [f32], w: usize, h: usize, amount: &[f32], face_px: f32) {
    const EPS: f32 = 0.02;
    let r = ((face_px / 14.0).round() as usize).clamp(2, 160);
    let Some(a) = Area::around(amount, w, h, 2 * r + 2) else {
        return;
    };
    let n = a.w * a.h;
    let at = |k: usize| (a.y + k / a.w) * w + a.x + k % a.w;
    let luma = |p: &[f32]| LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2];
    let weight: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|k| amount[at(k)].clamp(0.0, 1.0))
        .collect();
    let tent = |p: &[f32]| refine::box_blur(&refine::box_blur(p, a.w, a.h, r), a.w, a.h, r);
    let wsum = tent(&weight);
    let mut mean = [Vec::new(), Vec::new(), Vec::new()];
    for (c, m) in mean.iter_mut().enumerate() {
        let weighted: Vec<f32> = (0..n)
            .into_par_iter()
            .map(|k| {
                let p = &img[3 * at(k)..3 * at(k) + 3];
                p[c] / luma(p).max(EPS) * weight[k]
            })
            .collect();
        *m = tent(&weighted);
    }
    img.par_chunks_mut(3).enumerate().for_each(|(i, p)| {
        let (x, y) = (i % w, i / w);
        if x < a.x || x >= a.x + a.w || y < a.y || y >= a.y + a.h {
            return;
        }
        let k = (y - a.y) * a.w + (x - a.x);
        if weight[k] * 0.8 <= TRACE || wsum[k] <= 1e-4 {
            return;
        }
        let l = luma(p);
        if l <= EPS {
            return;
        }
        let want: [f32; 3] = std::array::from_fn(|c| mean[c][k] / wsum[k]);
        // How far this colour is from the skin around it, in ratio units: a red blotch is
        // about 0.1 to 0.25 away, lips and a blue iris 0.5 or more.
        let far = (0..3)
            .map(|c| (p[c] / l - want[c]).abs())
            .fold(0f32, f32::max);
        let t = weight[k].min(1.0) * 0.8 * (-(far / 0.3).powi(2)).exp();
        // Keep the luma exactly: the ratios' own luma is 1 for any colour.
        let want_l = luma(&want).max(EPS);
        for c in 0..3 {
            p[c] += (l * want[c] / want_l - p[c]) * t;
        }
    });
}

/// Even light: the light and dark patches in skin (side light raking across it, uneven
/// skin) even out, as a retoucher's dodge and burn does, and pores, stubble, fine lines and
/// grain stay exactly as they are. Works on log luma in one band: finer than about 1.5% of a
/// face's width is texture and is kept; wider than about 5% is the face's own shape and
/// light and is kept. Between them, differences are pulled towards zero. A big difference
/// in that band is an edge (brow, lash line, lips, a nostril), not a patch, so it is kept.
/// Colour is untouched, each pixel scaled as a whole. `amount` is 0..1 per pixel; 1 takes
/// away about 80% of a patch.
pub fn even_light(img: &mut [f32], w: usize, h: usize, amount: &[f32], face_px: f32) {
    const EPS: f32 = 1e-4;
    let fine = ((face_px * 0.015).round() as usize).clamp(1, 40);
    let wide = ((face_px * 0.06).round() as usize).clamp(2, 160);
    let Some(a) = Area::around(amount, w, h, 2 * wide + 2) else {
        return;
    };
    let n = a.w * a.h;
    let at = |k: usize| (a.y + k / a.w) * w + a.x + k % a.w;
    let luma = |p: &[f32]| LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2];
    let log: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|k| luma(&img[3 * at(k)..3 * at(k) + 3]).max(EPS).log2())
        .collect();
    // Two box passes make a tent, close enough to a Gaussian of about the same width.
    let tent = |p: &[f32], r| refine::box_blur(&refine::box_blur(p, a.w, a.h, r), a.w, a.h, r);
    let f = tent(&log, fine);
    // The face's own shape: an edge-keeping smooth, so a brow or a lip line bends it and
    // the skin beside them gets no halo. Patches (a tenth of a stop) fall under `eps`.
    let s = refine::guided_filter(&f, &f, a.w, a.h, wide, 0.15 * 0.15);
    img.par_chunks_mut(3).enumerate().for_each(|(i, p)| {
        let (x, y) = (i % w, i / w);
        if x < a.x || x >= a.x + a.w || y < a.y || y >= a.y + a.h {
            return;
        }
        let k = (y - a.y) * a.w + (x - a.x);
        let t = amount[i].clamp(0.0, 1.0) * 0.8;
        if t <= TRACE {
            return;
        }
        // Patches are a tenth to a fifth of a stop; shading, brows and lips are more.
        let band = f[k] - s[k];
        let keep_edge = (-(band / 0.3).powi(2)).exp();
        let gain = (-t * keep_edge * band).exp2();
        for v in p.iter_mut() {
            *v *= gain;
        }
    });
}

/// A retouch weaker than this changes nothing anyone could see (an AI Mask is rarely exactly
/// zero anywhere).
const TRACE: f32 = 2e-3;

/// The part of the frame a retouch reaches, with a margin for what its filters read, so
/// smoothing one face in a 60 MP frame doesn't filter all of it.
struct Area {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Area {
    /// The box around every pixel `amount` retouches, grown by `margin`; None when it
    /// retouches nothing.
    fn around(amount: &[f32], w: usize, h: usize, margin: usize) -> Option<Self> {
        let rows: Vec<Option<(usize, usize)>> = amount
            .par_chunks(w)
            .map(|row| {
                let x0 = row.iter().position(|&k| k > TRACE)?;
                Some((x0, row.iter().rposition(|&k| k > TRACE)?))
            })
            .collect();
        let y0 = rows.iter().position(Option::is_some)?;
        let y1 = rows.iter().rposition(Option::is_some)?;
        let (x0, x1) = rows
            .iter()
            .flatten()
            .fold((w, 0), |(a, b), &(c, d)| (a.min(c), b.max(d)));
        let (x, y) = (x0.saturating_sub(margin), y0.saturating_sub(margin));
        Some(Area {
            x,
            y,
            w: (x1 + 1 + margin).min(w) - x,
            h: (y1 + 1 + margin).min(h) - y,
        })
    }

    /// Filter the area's three channels, one at a time (each filter runs in parallel and
    /// needs several planes of its own), and `mix` the result in: `mix(index, value,
    /// filtered)` is the new value of a pixel of the whole frame.
    fn change(
        &self,
        img: &mut [f32],
        w: usize,
        filter: impl Fn(&[f32], usize, usize) -> Vec<f32>,
        mix: impl Fn(usize, f32, f32) -> f32 + Sync,
    ) {
        for c in 0..3 {
            let rows = self.y * w * 3..(self.y + self.h) * w * 3;
            let mut ch = vec![0f32; self.w * self.h];
            ch.par_chunks_mut(self.w)
                .zip(img[rows.clone()].par_chunks(3 * w))
                .for_each(|(out, row)| {
                    for (k, v) in out.iter_mut().enumerate() {
                        *v = row[3 * (self.x + k) + c];
                    }
                });
            let done = filter(&ch, self.w, self.h);
            img[rows]
                .par_chunks_mut(3 * w)
                .zip(done.par_chunks(self.w))
                .enumerate()
                .for_each(|(j, (row, done))| {
                    for (k, &d) in done.iter().enumerate() {
                        let x = self.x + k;
                        let v = &mut row[3 * x + c];
                        *v = mix((self.y + j) * w + x, *v, d);
                    }
                });
        }
    }
}

/// Brighter, crisper eyes: a little lift on the whites and irises plus local contrast
/// (unsharp mask at a radius from the face size). `amount` is 0..1 per pixel.
pub fn brighten_eyes(img: &mut [f32], w: usize, h: usize, amount: &[f32], face_px: f32) {
    let r = ((face_px / 60.0).round() as usize).max(1);
    let Some(area) = Area::around(amount, w, h, r + 1) else {
        return;
    };
    area.change(
        img,
        w,
        |ch, aw, ah| refine::box_blur(ch, aw, ah, r),
        |i, v, blurred| {
            let k = amount[i].clamp(0.0, 1.0);
            v + 0.08 * k * (1.0 - v) + 0.9 * k * (v - blurred)
        },
    );
}

/// Whiter teeth: inside the mouth, bright low-saturation pixels (teeth, not lips or
/// shadow) lose their yellow and lift a little. `amount` is 0..1 per pixel.
pub fn whiten_teeth(img: &mut [f32], amount: &[f32]) {
    img.par_chunks_mut(3).enumerate().for_each(|(i, p)| {
        let k = amount[i].clamp(0.0, 1.0);
        if k <= 0.0 {
            return;
        }
        let l = LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2];
        let (mx, mn) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        // Teeth: bright and fairly neutral; lips are saturated red, the mouth's inside dark.
        let tooth = crate::masks::smoothstep(0.35, 0.55, l)
            * (1.0 - crate::masks::smoothstep(0.16, 0.3, sat));
        let t = k * tooth;
        if t > 0.0 {
            for v in p.iter_mut() {
                let desat = l + (*v - l) * (1.0 - 0.7 * t);
                *v = desat + 0.07 * t * (1.0 - desat);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A face 300 px wide: pores are a 2 px checker, patches a 48 px wave, and a dark
    /// brow sits on the right.
    fn skin_with_patches_pores_and_a_brow() -> (usize, usize, Vec<f32>) {
        let (w, h) = (240, 120);
        let mut img = vec![0f32; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let pore = if (x + y) % 2 == 0 { 1.03 } else { 0.97 };
                let patch = 1.0 + 0.12 * (x as f32 * std::f32::consts::TAU / 48.0).sin();
                let v = if x < 190 { 0.5 * pore * patch } else { 0.08 };
                img[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[v, v * 0.78, v * 0.65]);
            }
        }
        (w, h, img)
    }

    #[test]
    fn even_light_calms_patches_and_keeps_pores_and_edges() {
        let (w, h, img) = skin_with_patches_pores_and_a_brow();
        // Patches: the mean over each 2x2 pore cell along a row; pores: each pixel against it.
        let split = |img: &[f32]| {
            let (mut patch, mut pore) = (Vec::new(), Vec::new());
            for x in (40..150).step_by(2) {
                let at = |x: usize, y: usize| img[(y * w + x) * 3];
                let cell = (at(x, 60) + at(x + 1, 60) + at(x, 61) + at(x + 1, 61)) / 4.0;
                patch.push(cell);
                pore.push((at(x, 60) / cell - 1.0).abs());
            }
            let m = patch.iter().sum::<f32>() / patch.len() as f32;
            let spread =
                patch.iter().map(|v| (v / m - 1.0).abs()).sum::<f32>() / patch.len() as f32;
            (spread, pore.iter().sum::<f32>() / pore.len() as f32)
        };
        let (patch0, pore0) = split(&img);
        let mut out = img.clone();
        even_light(&mut out, w, h, &vec![1.0; w * h], 300.0);
        let (patch1, pore1) = split(&out);
        assert!(patch1 < patch0 * 0.6, "patches {patch0} -> {patch1}");
        assert!(pore1 > pore0 * 0.9, "pores {pore0} -> {pore1}");
        // The brow stays dark and the skin beside it stays skin: no glow at the edge.
        assert!(
            out[(60 * w + 200) * 3] < 0.1,
            "brow {}",
            out[(60 * w + 200) * 3]
        );
        // Colour is untouched: each pixel keeps its ratios.
        let p = &out[(60 * w + 100) * 3..][..3];
        assert!((p[1] / p[0] - 0.78).abs() < 1e-3 && (p[2] / p[0] - 0.65).abs() < 1e-3);
        let mut same = img.clone();
        even_light(&mut same, w, h, &vec![0.0; w * h], 300.0);
        assert_eq!(same, img);
    }

    #[test]
    fn skin_smoothing_evens_blotches_and_keeps_strong_edges() {
        let (w, h) = (80, 40);
        // Left: skin tone with blotches; right: a dark edge (eyelash line).
        let mut img = vec![0f32; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let blotch = if (x / 3 + y / 3) % 2 == 0 {
                    0.03
                } else {
                    -0.03
                };
                let v = if x < 60 { 0.7 + blotch } else { 0.15 };
                img[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[v, v * 0.8, v * 0.7]);
            }
        }
        let var = |img: &[f32]| {
            let vals: Vec<f32> = (10..30)
                .flat_map(|y| (5..50).map(move |x| (y, x)))
                .map(|(y, x)| img[(y * w + x) * 3])
                .collect();
            let m = vals.iter().sum::<f32>() / vals.len() as f32;
            vals.iter().map(|v| (v - m).powi(2)).sum::<f32>() / vals.len() as f32
        };
        let before = var(&img);
        let mut out = img.clone();
        smooth_skin(&mut out, w, h, &vec![1.0; w * h], 120.0);
        assert!(var(&out) < before * 0.5, "{} -> {}", before, var(&out));
        // The edge stays put: one pixel either side keeps its side's tone.
        assert!(out[(20 * w + 58) * 3] > 0.55 && out[(20 * w + 62) * 3] < 0.3);
        // No amount, no change.
        let mut same = img.clone();
        smooth_skin(&mut same, w, h, &vec![0.0; w * h], 120.0);
        assert_eq!(same, img);
    }

    #[test]
    fn even_tone_takes_the_red_out_of_blotches_and_keeps_light_and_lips() {
        let (w, h) = (120, 60);
        // Skin with red blotches on the left 90 px; lips (red, not retouched) on the right.
        let mut img = vec![0f32; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let red = x < 90 && (x / 6 + y / 6) % 3 == 0;
                let p = if x >= 90 {
                    [0.6, 0.25, 0.25]
                } else if red {
                    [0.75, 0.45, 0.4]
                } else {
                    [0.7, 0.52, 0.44]
                };
                img[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&p);
            }
        }
        let amount: Vec<f32> = (0..w * h).map(|i| (i % w < 90) as u8 as f32).collect();
        let mut out = img.clone();
        even_tone(&mut out, w, h, &amount, 120.0);
        let px = |img: &[f32], x: usize, y: usize| {
            let i = (y * w + x) * 3;
            [img[i], img[i + 1], img[i + 2]]
        };
        let luma = |p: [f32; 3]| LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2];
        let redness = |p: [f32; 3]| p[0] - p[1];
        // In row 30 a blotch covers x 6..12 and clear skin x 0..6.
        let (b0, c0) = (px(&img, 8, 30), px(&img, 2, 30));
        let (b1, c1) = (px(&out, 8, 30), px(&out, 2, 30));
        let gap = |b, c| (redness(b) - redness(c)).abs();
        assert!(
            gap(b1, c1) < 0.25 * gap(b0, c0),
            "{} -> {}",
            gap(b0, c0),
            gap(b1, c1)
        );
        assert!((luma(b1) - luma(b0)).abs() < 1e-4, "light stays");
        assert_eq!(px(&out, 110, 30), px(&img, 110, 30), "lips untouched");
        // Skin next to the lips doesn't turn lip-red.
        assert!(redness(px(&out, 88, 30)) < redness(b0));
        let mut same = img.clone();
        even_tone(&mut same, w, h, &vec![0.0; w * h], 120.0);
        assert_eq!(same, img);
    }

    #[test]
    fn retouching_one_corner_matches_filtering_the_whole_frame() {
        let (w, h) = (300, 200);
        let img: Vec<f32> = (0..w * h * 3)
            .map(|i| 0.5 + 0.2 * ((i / 3) as f32 * 0.37).sin() + 0.1 * (i as f32 * 1.9).cos())
            .collect();
        // Skin in one corner; the same plus a speck far away, so the area is the whole frame.
        let corner: Vec<f32> = (0..w * h)
            .map(|i| ((i % w) < 40 && (i / w) < 30) as u8 as f32)
            .collect();
        let mut both = corner.clone();
        both[w * h - 1] = 1.0;
        for f in [smooth_skin, brighten_eyes] {
            let (mut a, mut b) = (img.clone(), img.clone());
            f(&mut a, w, h, &corner, 160.0);
            f(&mut b, w, h, &both, 160.0);
            assert_ne!(a, img, "the corner is retouched");
            for i in 0..w * h - 1 {
                let d = (0..3).map(|c| (a[3 * i + c] - b[3 * i + c]).abs());
                assert!(d.fold(0.0, f32::max) < 1e-5, "pixel {i}");
            }
        }
    }

    #[test]
    fn teeth_whitening_leaves_lips_and_skin_alone() {
        let mut px = vec![
            0.85, 0.80, 0.68, /* lips */ 0.70, 0.25, 0.25, /* skin */ 0.85, 0.65, 0.55,
        ];
        whiten_teeth(&mut px, &[1.0, 1.0, 1.0]);
        let sat = |p: &[f32]| {
            let (mx, mn) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
            (mx - mn) / mx
        };
        assert!(sat(&px[0..3]) < 0.12, "tooth desaturated: {:?}", &px[0..3]);
        assert!(
            (px[3] - 0.70).abs() < 1e-6 && (px[4] - 0.25).abs() < 1e-6,
            "lips untouched"
        );
        assert!(
            (px[7] - 0.65).abs() < 1e-6,
            "skin untouched: {:?}",
            &px[6..9]
        );
    }
}
