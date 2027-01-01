//! First pixels for a zoom. Decode the source once for this request, but
//! demosaic, correct and finish only the neighborhood under the pointer.
//! Provisional only. Inspection, exports and the settled frame use render.rs.
use crate::{
    denoise, geometry, lens,
    library::{read_rgb_upright, Photo},
    masks::Shape,
    pipeline,
    recipe::{Adjust, Recipe},
    Demosaiced, Error, Orientation, Result, RgbImage,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Focus {
    x: f64,
    y: f64,
}

#[derive(Serialize)]
pub(crate) struct Tile {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    frame_width: usize,
    frame_height: usize,
}

type Size = (usize, usize);

#[derive(Clone, Copy)]
struct Window {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Window {
    // Convert a sensor window to upright coordinates.
    fn upright(self, (w, h): Size, orientation: Orientation) -> Self {
        let Self { x, y, w: tw, h: th } = self;
        let (x, y, w, h) = match orientation {
            Orientation::Normal => (x, y, tw, th),
            Orientation::Rotate90 => (h - y - th, x, th, tw),
            Orientation::Rotate180 => (w - x - tw, h - y - th, tw, th),
            Orientation::Rotate270 => (y, w - x - tw, th, tw),
        };
        Self { x, y, w, h }
    }
}

struct Plan {
    tile: Tile,
    // Native output pixel centers to the upright original, before crop.
    matrix: [f64; 6],
    source: Window,
}

impl Plan {
    fn new((w, h): Size, recipe: &Recipe, focus: Focus) -> Self {
        let crop = recipe.crop.clamped();
        let (tw, th) = if crop.turns.is_multiple_of(2) {
            (w, h)
        } else {
            (h, w)
        };
        let scale = geometry::inscribed_scale(tw as f64, th as f64, crop.angle);
        let fw = tw as f64 * crop.w * scale;
        let fh = th as f64 * crop.h * scale;
        let axis = |size: f64, center: f64| {
            let n = (size.round() as usize).max(1);
            let len = n.min(640);
            let start = ((center * n as f64).round() as usize)
                .saturating_sub(len / 2)
                .min(n - len);
            (start, len, n)
        };
        let (left, width, frame_width) = axis(fw, focus.x);
        let (top, height, frame_height) = axis(fh, focus.y);
        let tile = Tile {
            left,
            top,
            width,
            height,
            frame_width,
            frame_height,
        };
        let [a, b, c, d, x, y] = geometry::to_original(w as u32, h as u32, &crop);
        let matrix = [
            a * w as f64 / fw,
            b * h as f64 / fw,
            c * w as f64 / fh,
            d * h as f64 / fh,
            x * w as f64 - 0.5,
            y * h as f64 - 0.5,
        ];
        let mut plan = Self {
            tile,
            matrix,
            source: Window { x: w, y: h, w, h },
        };
        let (mut right, mut bottom) = (0, 0);
        for u in [0, width - 1] {
            for v in [0, height - 1] {
                let (x, y) = plan.at(u, v);
                plan.source.x = plan.source.x.min(x as usize);
                plan.source.y = plan.source.y.min(y as usize);
                right = right.max(x as usize + 2);
                bottom = bottom.max(y as usize + 2);
            }
        }
        plan.source.w = right.min(w) - plan.source.x;
        plan.source.h = bottom.min(h) - plan.source.y;
        plan
    }

    fn at(&self, u: usize, v: usize) -> (f64, f64) {
        let [a, b, c, d, x, y] = self.matrix;
        let u = (u + self.tile.left) as f64 + 0.5;
        let v = (v + self.tile.top) as f64 + 0.5;
        (a * u + c * v + x, b * u + d * v + y)
    }

    fn finish(&self, img: &RgbImage, origin: Window, adjust: &Adjust) -> RgbImage {
        let t = &self.tile;
        let mut data = Vec::with_capacity(t.width * t.height * 3);
        for v in 0..t.height {
            for u in 0..t.width {
                let (x, y) = self.at(u, v);
                data.extend_from_slice(&geometry::bilinear(
                    img,
                    x - origin.x as f64,
                    y - origin.y as f64,
                ));
            }
        }
        let mut img = RgbImage {
            width: t.width,
            height: t.height,
            data,
        };
        crate::effects::post_crop_window(
            &mut img,
            adjust,
            (t.frame_width, t.frame_height),
            (t.left, t.top),
        );
        img
    }
}

// Even origin preserves Bayer phase. Leave room for lens displacement plus
// interpolation, local sharpening, chroma noise and the edge-aware blend.
fn padded(r: Window, (w, h): Size, pad: usize) -> Window {
    let x = r.x.saturating_sub(pad) & !1;
    let y = r.y.saturating_sub(pad) & !1;
    Window {
        x,
        y,
        w: (r.x + r.w + pad).min(w) - x,
        h: (r.y + r.h + pad).min(h) - y,
    }
}

fn independent(a: &Adjust) -> bool {
    [
        "distortion",
        "upright",
        "removeCA",
        "lensVignette",
        "dehaze",
        "clarity",
        "texture",
        "halation",
        "glow",
        "quiet",
        "underEye",
    ]
    .iter()
    .all(|k| a.more(k) == 0.)
        && a.skin == 0.
        && a.eyes == 0.
        && a.teeth == 0.
        && a.even_tone == 0.
        && a.even_light == 0.
        && !crate::light::active(a)
}

fn window_recipe(recipe: &Recipe, r: Window, (w, h): Size) -> Recipe {
    let mut local = recipe.clone();
    for l in &mut local.local {
        if let Shape::Radial { x, y, rx, ry, .. } = &mut l.mask.shape {
            *x = (*x * w as f64 - r.x as f64) / r.w as f64;
            *y = (*y * h as f64 - r.y as f64) / r.h as f64;
            *rx *= w as f64 / r.w as f64;
            *ry *= h as f64 / r.h as f64;
        }
    }
    local
}

// Keep face recovery and subject masks aligned with the same whole-Photo
// Analysis used for the settled frame. Individual face gates, eyes, teeth
// and depth still need whole-frame neighborhoods and skip this fast path.
fn window_analysis(
    scene: &crate::masks::Analysis,
    r: Window,
    (w, h): Size,
) -> crate::masks::Analysis {
    use crate::masks::{models::SEG_SIZE as N, refine::resize_in, Analysis};
    let rect = window(r, (w, h));
    let sky_size = (scene.sky_w, scene.sky_h);
    Analysis {
        seg: std::array::from_fn(|i| resize_in(&scene.seg[i], (N, N), (N, N), rect)),
        sky: resize_in(&scene.sky, sky_size, sky_size, rect),
        sky_w: scene.sky_w,
        sky_h: scene.sky_h,
        faces: vec![],
        who: vec![],
        depth: None,
    }
}

/// Where a window sits in its frame, 0..1.
fn window(r: Window, (w, h): Size) -> [f32; 4] {
    let (w, h) = (w as f32, h as f32);
    [
        r.x as f32 / w,
        r.y as f32 / h,
        r.w as f32 / w,
        r.h as f32 / h,
    ]
}

pub(crate) fn render(
    lib: &crate::library::Library,
    p: &Photo,
    recipe: &Recipe,
    focus: Focus,
) -> Result<Option<(RgbImage, Tile)>> {
    if !(0.0..=1.).contains(&focus.x) || !(0.0..=1.).contains(&focus.y) {
        return Err(Error("Zoom point outside Photo".into()));
    }
    // Never run subject detection on an isolated eye, or apply a whole-frame
    // effect relative to the bounds of a tile.
    let adjust = recipe.render_adjust();
    if recipe.lens_blur.active()
        || !recipe.spots.is_empty()
        || !independent(&adjust)
        || recipe.local.iter().any(|l| {
            !l.mask.components.is_empty()
                // Refine edge measures against the whole frame, not a tile.
                || !l.mask.edge.is_none()
                || !match &l.mask.shape {
                    Shape::Radial { .. }
                    | Shape::Faces { face: None }
                    | Shape::Subject
                    | Shape::Background
                    | Shape::Sky
                    | Shape::Skin
                    | Shape::Hair => true,
                    Shape::Person {
                        person: None,
                        parts,
                    } => parts.iter().all(|p| {
                        !matches!(
                            p,
                            crate::masks::PersonPart::Eyes | crate::masks::PersonPart::Teeth
                        )
                    }),
                    _ => false,
                }
                || !independent(&l.adjust)
        })
    {
        return Ok(None);
    }
    let scene =
        if recipe.correction.face != 0. || recipe.local.iter().any(|l| l.mask.needs_analysis()) {
            Some(crate::render::analysis_with(lib, p, recipe.needs_depth())?)
        } else {
            None
        };
    let path = Path::new(&p.path);
    if p.kind != "raw" {
        let src = read_rgb_upright(path)?;
        let frame = (src.width() as usize, src.height() as usize);
        let plan = Plan::new(frame, recipe, focus);
        let r = padded(plan.source, frame, 48);
        let rgb = src
            .crop_imm(r.x as u32, r.y as u32, r.w as u32, r.h as u32)
            .to_rgb8();
        let img = crate::develop_rgb8_in(
            &RgbImage {
                width: r.w,
                height: r.h,
                data: rgb.into_raw(),
            },
            &window_recipe(recipe, r, frame),
            scene
                .as_ref()
                .map(|a| window_analysis(a, r, frame))
                .as_ref(),
            1.,
            Some((crate::develop::Thumb::of_picture(&src), window(r, frame))),
        );
        return Ok(Some((plan.finish(&img, r, &adjust), plan.tile)));
    }
    let mut raw = crate::decode(path)?.made_for(recipe);
    let (w, h) = raw.crop_size();
    let thumb = lens::Lens::new(raw.lens.clone())
        .corrected_thumb(&crate::develop::thumb_of_raw(&raw), &adjust);
    let orientation = raw.orientation;
    let (frame, inverse) = match orientation {
        Orientation::Normal | Orientation::Rotate180 => ((w, h), orientation),
        Orientation::Rotate90 => ((h, w), Orientation::Rotate270),
        Orientation::Rotate270 => ((h, w), Orientation::Rotate90),
    };
    let plan = Plan::new(frame, recipe, focus);
    let warp = raw.lens.as_ref().and_then(|p| {
        let which = lens::which(p, &adjust);
        which.any().then(|| lens::Warp::new(w, h, p, which))
    });
    let r = padded(
        plan.source.upright(frame, inverse),
        (w, h),
        if warp.is_some() { 192 } else { 48 },
    );
    let origin = r.upright((w, h), orientation);
    raw.crop = (raw.crop.0 + r.x, raw.crop.1 + r.y, r.w, r.h);
    let mut rgb =
        pipeline::demosaic_bilinear(&pipeline::normalize_white_balance(&raw), r.w, r.h, raw.cfa);
    raw.process.quiet(&mut rgb, r.w, r.h, true);
    let camera = raw.camera();
    drop(raw);
    let amount = denoise::amount(recipe);
    if amount > 0. {
        if let Some(file) = denoise::ready_for(p, Some(denoise::VIEW_EDGE)) {
            let clean = if let Some(view) = crate::render::warm_denoised(&file)? {
                denoise::upscale_window(
                    &view.rgb,
                    (view.width, view.height),
                    (w, h),
                    (r.x, r.y),
                    (r.w, r.h),
                )
            } else if Some(&file) == denoise::view_file(p).as_ref() {
                denoise::view_window(&file, (w, h), (r.x, r.y), (r.w, r.h))?
            } else {
                return Ok(None);
            };
            denoise::blend_detail(&mut rgb, &clean, r.w, amount);
        }
    }
    if let Some(warp) = warp {
        use rayon::prelude::*;
        let mut corrected = vec![0.; rgb.len()];
        if !corrected
            .par_chunks_mut(r.w * 3)
            .enumerate()
            .all(|(y, row)| warp.window_row(&rgb, y, row, (r.x, r.y), (r.w, r.h)))
        {
            return Ok(None);
        }
        rgb = corrected;
    }
    let d = Demosaiced {
        width: r.w,
        height: r.h,
        rgb,
        camera,
        thumb: thumb.into(),
        window: window(r, (w, h)),
        orientation,
        scale: 1.,
        lens: lens::Lens::new(None),
    };
    let img = d.finish(
        &pipeline::Look::DEFAULT,
        &window_recipe(recipe, origin, frame),
        scene
            .as_ref()
            .map(|a| window_analysis(a, origin, frame))
            .as_ref(),
    );
    Ok(Some((plan.finish(&img, origin, &adjust), plan.tile)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detail_matches_rotated_straightened_crop_at_edges() {
        let frame = (1237, 891);
        let src = RgbImage {
            width: frame.0,
            height: frame.1,
            data: (0..frame.0 * frame.1 * 3)
                .map(|i| (i % 237) as u8)
                .collect(),
        };
        for turns in 0..4 {
            for angle in [0., 12.5] {
                let recipe = Recipe {
                    crop: geometry::Crop {
                        turns,
                        angle,
                        x: 0.03,
                        y: 0.08,
                        w: 0.96,
                        h: 0.88,
                    },
                    ..Default::default()
                };
                let plan = Plan::new(frame, &recipe, Focus { x: 0.96, y: 0.07 });
                let img = plan.finish(
                    &src,
                    Window {
                        x: 0,
                        y: 0,
                        w: frame.0,
                        h: frame.1,
                    },
                    &recipe.global,
                );
                let full = geometry::apply(src.clone(), &recipe.crop);
                let t = plan.tile;
                assert_eq!((t.frame_width, t.frame_height), (full.width, full.height));
                for (v, row) in img.data.chunks_exact(img.width * 3).enumerate() {
                    let i = ((t.top + v) * full.width + t.left) * 3;
                    assert!(row
                        .iter()
                        .zip(&full.data[i..])
                        .all(|(a, b)| a.abs_diff(*b) <= 1));
                }
            }
        }
    }
}
