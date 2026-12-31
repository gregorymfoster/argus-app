//! Auto: Lightroom's Auto button. A fast, deterministic first pass at exposure, tone,
//! white balance and vibrance, worked out from small renders of the Photo itself (no model).
//!
//! It measures the Photo the way it will be seen, through the real pipeline with its Look,
//! Correction and crop, and sets the sliders Lightroom's Auto sets: Exposure, Contrast,
//! Highlights, Shadows, Whites, Blacks and Vibrance, plus white balance (Temp, Tint) the
//! way Lightroom's "Auto" white balance does. Every other setting (HSL, Masks, crop, the
//! Look) is kept, so Auto is a starting point the person, Suggestions and an MCP client
//! can build on.

use crate::library::{Library, Photo, PhotoId};
use crate::recipe::{Adjust, Recipe};
use crate::{Result, RgbImage};
use serde::Deserialize;

/// The sliders Auto owns. Running Auto replaces these and leaves the rest of the Recipe.
pub const AUTO_SLIDERS: &[&str] = &[
    "exposure",
    "contrast",
    "highlights",
    "shadows",
    "whites",
    "blacks",
    "temp",
    "tint",
    "vibrance",
];

/// Long edge of the renders Auto measures. Small enough that the ~12 renders it makes
/// cost less than the RAW decode.
pub const MEASURE_EDGE: usize = 384;

/// Brightness Auto aims for: the mean of the sRGB-encoded luma. Greg's own Lightroom edits
/// in fixtures/bench average 0.48 (0.35 for a moody scene to 0.65 for a bright beach).
const TARGET_MEAN: f64 = 0.47;
/// How much of a dark Photo's own key Auto keeps: it lifts a dark Photo halfway, so a dark
/// scene stays darker than a bright one, as in Greg's edits.
const KEEP_KEY: f64 = 0.5;
// A bright Photo keeps its exposure (Highlights recover clipping; a blown-out one comes down a little): Greg
// rarely darkens, and pulling bright Photos toward mid-grey cost up to 12 L* against his
// edits. Tuned with `python3 bench/score.py --only edit --auto` (2026-10-18) on a cloud
// bench where 11 of the 14 cases were camera JPEGs: dE 8.97 -> 6.74 on those.
// A RAW is different: see `on_the_profile`.

/// Auto's dials. The defaults are the tuned built-in Auto; a harness variant's `auto` field
/// (crate::variant, `ARGUS_VARIANT`) overrides any of them, so Auto can be tuned on the bench
/// without a rebuild (`bench/tune.py`).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Params {
    /// Brightness a non-RAW Photo is lifted toward (mean sRGB luma).
    pub target_mean: f64,
    /// How much of a dark Photo's own key is kept (0 = all the way to the target).
    pub keep_key: f64,
    /// White balance: Temp per stop of blue/red cast, Tint per stop of green cast.
    pub wb_temp: f64,
    pub wb_tint: f64,
    /// Highlights per fraction of the frame above 0.93, and its cap.
    pub highlights_gain: f64,
    pub highlights_max: f64,
    /// Shadows per fraction of the frame below 0.10, and its cap.
    pub shadows_gain: f64,
    pub shadows_max: f64,
    /// Contrast aims the luma spread at `contrast_std`.
    pub contrast_std: f64,
    pub contrast_gain: f64,
    pub whites_gain: f64,
    pub whites_max: f64,
    pub blacks_gain: f64,
    pub blacks_max: f64,
    /// Vibrance lifts mean chroma toward `vibrance_target`.
    pub vibrance_target: f64,
    pub vibrance_gain: f64,
    pub vibrance_max: f64,
    /// RAWs get the person's own usual look (crate::edit_head), learned from their finished
    /// edits. Off, Auto leaves a RAW as it is.
    pub edit_head: bool,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            target_mean: TARGET_MEAN,
            keep_key: KEEP_KEY,
            wb_temp: 35.0,
            wb_tint: 70.0,
            highlights_gain: 500.0,
            highlights_max: 60.0,
            shadows_gain: 250.0,
            shadows_max: 50.0,
            contrast_std: 0.21,
            contrast_gain: 250.0,
            whites_gain: 300.0,
            whites_max: 40.0,
            blacks_gain: 300.0,
            blacks_max: 40.0,
            vibrance_target: 0.22,
            vibrance_gain: 120.0,
            vibrance_max: 25.0,
            edit_head: true,
        }
    }
}

impl Params {
    /// The `auto` of the variant `ARGUS_VARIANT` names, else the built-in dials. Like the
    /// cull, Auto reads the process's variant, so `bench/score.py --auto --variant` tunes it.
    pub fn current() -> Result<Params> {
        Ok(crate::variant::current()?.auto.unwrap_or_default())
    }
}

/// `recipe` with Auto's sliders cleared: what Auto measures from.
pub fn cleared(recipe: &Recipe) -> Recipe {
    let mut r = recipe.clone();
    let g = &mut r.global;
    for v in [
        &mut g.exposure,
        &mut g.contrast,
        &mut g.highlights,
        &mut g.shadows,
        &mut g.whites,
        &mut g.blacks,
        &mut g.temp,
        &mut g.tint,
        &mut g.vibrance,
    ] {
        *v = 0.0;
    }
    // Auto's values are made for today's rendering.
    g.process = None;
    r
}

/// `recipe` with Auto's sliders set to `auto`'s (the rest of the Recipe kept).
pub fn applied(recipe: &Recipe, auto: &Adjust) -> Recipe {
    let mut r = cleared(recipe);
    let g = &mut r.global;
    g.exposure = auto.exposure;
    g.contrast = auto.contrast;
    g.highlights = auto.highlights;
    g.shadows = auto.shadows;
    g.whites = auto.whites;
    g.blacks = auto.blacks;
    g.temp = auto.temp;
    g.tint = auto.tint;
    g.vibrance = auto.vibrance;
    r.global = r.global.clone().clamped();
    r
}

/// Auto white balance (Temp, Tint) for a render made with neither set: the mid-tones'
/// average pulled a third of the way toward grey. None for a Photo without mid-tones.
pub fn white_balance(img: &RgbImage) -> Option<(f64, f64)> {
    white_balance_with(&Stats::of(img), &Params::default())
}

fn white_balance_with(stats: &Stats, k: &Params) -> Option<(f64, f64)> {
    let [r, g, b] = stats.mid_mean?;
    // +1 of temp moves R/B by one stop (pipeline::wb_gains); +1 of tint moves G by half a stop.
    let temp = (k.wb_temp * (b / r).log2()).clamp(-25.0, 25.0).round();
    let m = (r * 2f64.powf(temp / 200.0) + b * 2f64.powf(-temp / 200.0)) / 2.0;
    let tint = (k.wb_tint * (g / m).log2()).clamp(-15.0, 15.0).round();
    Some((temp, tint))
}

/// Work out Auto's sliders. `render` renders the Photo with Auto's sliders set to the
/// given ones (on top of everything else in its Recipe), small. `raw`: the Photo is a RAW,
/// which gets the person's usual look rather than a rescue.
pub fn auto_adjust(render: impl Fn(&Adjust) -> Result<RgbImage>, raw: bool) -> Result<Adjust> {
    auto_adjust_with(render, raw, &Params::current()?)
}

/// What the Edit head needs to know about a Library Photo: the Library's own learned head
/// (crate::edit_head::learn_library) and the Photo's Analysis, so it reads the scene.
pub struct HeadInput {
    pub head: std::sync::Arc<crate::edit_head::Head>,
    pub analysis: Option<std::sync::Arc<crate::masks::Analysis>>,
}

/// [`auto_adjust`] with the Photo's [`HeadInput`], from [`head_input`].
pub fn auto_adjust_for(
    render: impl Fn(&Adjust) -> Result<RgbImage>,
    raw: bool,
    head: Option<&HeadInput>,
) -> Result<Adjust> {
    auto_adjust_in(render, raw, &Params::current()?, head)
}

/// The [`HeadInput`] for a Library Photo (its Analysis computed and stored if missing), or
/// None when the head is off or the Photo isn't a RAW, so plain Auto costs nothing extra.
pub fn head_input(
    lib: &crate::library::Library,
    photo: &crate::library::Photo,
) -> Option<HeadInput> {
    let on = Params::current().map(|k| k.edit_head).unwrap_or(true);
    (photo.kind == "raw" && on).then(|| HeadInput {
        head: crate::edit_head::Head::for_library(lib),
        analysis: crate::render::analysis(lib, photo).ok(),
    })
}

/// `auto_adjust` with these dials.
pub fn auto_adjust_with(
    render: impl Fn(&Adjust) -> Result<RgbImage>,
    raw: bool,
    k: &Params,
) -> Result<Adjust> {
    auto_adjust_in(render, raw, k, None)
}

/// [`auto_adjust_with`] for a Library Photo, whose Edit head may be the Library's own and
/// can read the scene (faces, people, sky) as well as the light.
pub fn auto_adjust_in(
    render: impl Fn(&Adjust) -> Result<RgbImage>,
    raw: bool,
    k: &Params,
    input: Option<&HeadInput>,
) -> Result<Adjust> {
    let mut a = Adjust::default();
    if raw {
        return Ok(on_the_profile(&render(&a)?, k, input));
    }

    // White balance: pull the average of the mid-tones a third of the way toward grey, as
    // camera white balance is usually close and a sunset should stay warm (on Greg's bench
    // Photos, going halfway overshot his own white balance).
    let original = render(&a)?;
    let light = Stats::of(&original);
    if let Some((temp, tint)) = white_balance_with(&light, k).filter(|_| !light.colored_light) {
        (a.temp, a.tint) = (temp, tint);
    }

    // Tone, from where the light sits once the brightness is about right.
    let start = Stats::of(&render(&a)?).mean;
    // A bright Photo keeps its brightness, blown-out sky included: on the bench Greg kept
    // even a quarter of a frame clipped rather than darken it.
    let target = if start <= k.target_mean {
        k.target_mean + k.keep_key * (start - k.target_mean)
    } else {
        start
    };
    let solve = |a: &Adjust| solve_exposure(&render, a, target);
    a.exposure = solve(&a)?;
    let s = Stats::of(&render(&a)?);
    a.highlights = -(s.above(0.93) * k.highlights_gain)
        .clamp(0.0, k.highlights_max)
        .round();
    a.shadows = (s.below(0.10) * k.shadows_gain)
        .clamp(0.0, k.shadows_max)
        .round();
    a.contrast = ((k.contrast_std - s.std) * k.contrast_gain)
        .clamp(-25.0, 30.0)
        .round();

    // White and black points: stretch toward the ends without clipping.
    a.exposure = solve(&a)?;
    let s = Stats::of(&render(&a)?);
    let (lo, hi) = (s.pct(0.005), s.pct(0.995));
    a.whites = if hi < 0.93 {
        ((0.96 - hi) * k.whites_gain)
            .clamp(0.0, k.whites_max)
            .round()
    } else {
        0.0
    };
    a.blacks = if lo > 0.04 {
        -((lo - 0.02) * k.blacks_gain)
            .clamp(0.0, k.blacks_max)
            .round()
    } else if s.below(0.01) > 0.02 {
        (s.below(0.01) * 300.0).clamp(0.0, 25.0).round()
    } else {
        0.0
    };
    a.vibrance = ((k.vibrance_target - s.chroma) * k.vibrance_gain)
        .clamp(0.0, k.vibrance_max)
        .round();

    a.exposure = solve(&a)?;
    respect_colored_light(&mut a, &light);
    Ok(a)
}

/// Auto for a RAW drawn through the profile (crate::develop), from its unedited render: the
/// person's usual look, with Exposure following the light and the scene, and the white
/// balance as shot. There a slider means what it means in Lightroom, so the Edit head is
/// their own settings and there is nothing to measure or correct first. Greg's bench RAWs
/// land 9.3 dE from his edits this way (docs/research/lightroom-gap.md). Without the head,
/// plain Auto leaves a RAW as it is.
fn on_the_profile(original: &RgbImage, k: &Params, input: Option<&HeadInput>) -> Adjust {
    let mut a = Adjust::default();
    if k.edit_head {
        let head = input.map_or(crate::edit_head::Head::shipped(), |i| &i.head);
        let analysis = input.and_then(|i| i.analysis.as_deref());
        a = head.offset(original, &a, analysis);
        respect_colored_light(&mut a, &Stats::of(original));
    }
    a
}

/// Under gels and LEDs the dominant color is the light itself. Leave the camera
/// balance and Look in charge, including after the learned offsets.
fn respect_colored_light(a: &mut Adjust, light: &Stats) {
    if light.colored_light {
        a.temp = 0.;
        a.tint = 0.;
        // Saturated red and blue channels can clip while luma still reads as
        // deep shadow. Don't stretch their whites as if the room were gray.
        a.whites = a.whites.min(30.);
        if light.channel_clipping > 0.005 {
            a.highlights = a.highlights.min(-8.);
        }
        a.vibrance = a.vibrance.min(5.);
        a.blacks = a.blacks.min(5.);
    }
}

/// The exposure (stops, to 0.05) that puts the mean luma on `target`, the other sliders
/// as in `a`.
fn solve_exposure(
    render: &impl Fn(&Adjust) -> Result<RgbImage>,
    a: &Adjust,
    target: f64,
) -> Result<f64> {
    let mean = |ev: f64| -> Result<f64> {
        Ok(Stats::of(&render(&Adjust {
            exposure: ev,
            ..a.clone()
        })?)
        .mean)
    };
    let (mut lo, mut hi) = (-3.0, 3.0);
    for _ in 0..7 {
        let mid = (lo + hi) / 2.0;
        if mean(mid)? < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok((((lo + hi) / 2.0) * 20.0).round() / 20.0)
}

/// What Auto reads from a render: the luma histogram (sRGB-encoded) and colour.
struct Stats {
    hist: [u32; 256],
    n: u32,
    mean: f64,
    std: f64,
    /// Mean chroma (max - min channel), encoded.
    chroma: f64,
    /// Mean linear R, G, B of the unclipped mid-tones, if there are enough of them.
    mid_mean: Option<[f64; 3]>,
    colored_light: bool,
    channel_clipping: f64,
}

impl Stats {
    fn of(img: &RgbImage) -> Stats {
        let lin = |v: u8| {
            let c = v as f64 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let mut hist = [0u32; 256];
        let (mut lit, mut vivid, mut neutral) = (0, 0, 0);
        let mut clipped = 0;
        let (mut sum, mut sq, mut chroma) = (0.0, 0.0, 0.0);
        let (mut mid, mut mid_n) = ([0.0f64; 3], 0u32);
        let px = img.data.as_chunks::<3>().0;
        let n = px.len() as u32;
        for p in px {
            let y = (0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64) / 255.0;
            hist[(y * 255.0).round() as usize] += 1;
            sum += y;
            sq += y * y;
            let (mx, mn) = (p.iter().max().unwrap(), p.iter().min().unwrap());
            chroma += (mx - mn) as f64 / 255.0;
            // Count blue light even where perceptual luma falls below the WB gate.
            clipped += usize::from(*mx >= 250);
            if *mx >= 65 {
                lit += 1;
                vivid += usize::from(3 * u16::from(*mn) < u16::from(*mx));
                neutral += usize::from(mx - mn < 20);
            }
            if (0.15..0.85).contains(&y) && *mx < 250 {
                for c in 0..3 {
                    mid[c] += lin(p[c]);
                }
                mid_n += 1;
            }
        }
        let nf = n.max(1) as f64;
        let mean = sum / nf;
        Stats {
            hist,
            n,
            mean,
            std: (sq / nf - mean * mean).max(0.0).sqrt(),
            chroma: chroma / nf,
            channel_clipping: clipped as f64 / nf,
            colored_light: mean < 0.34
                && lit * 10 >= px.len()
                && vivid * 2 > lit
                && neutral * 6 < lit,
            mid_mean: (mid_n as f64 > nf * 0.05).then(|| mid.map(|v| v / mid_n as f64)),
        }
    }

    /// Fraction of pixels with luma above `t`.
    fn above(&self, t: f64) -> f64 {
        let from = (t * 255.0).ceil() as usize;
        self.hist[from.min(255)..].iter().sum::<u32>() as f64 / self.n.max(1) as f64
    }

    /// Fraction of pixels with luma below `t`.
    fn below(&self, t: f64) -> f64 {
        let to = (t * 255.0).floor() as usize;
        self.hist[..to.min(256)].iter().sum::<u32>() as f64 / self.n.max(1) as f64
    }

    /// The luma at percentile `p` (0..1).
    fn pct(&self, p: f64) -> f64 {
        let want = (p * self.n as f64) as u32;
        let mut acc = 0;
        for (i, &c) in self.hist.iter().enumerate() {
            acc += c;
            if acc > want {
                return i as f64 / 255.0;
            }
        }
        1.0
    }
}

/// What Auto needs to measure a Photo, read from the Library: its Recipe over its Look with
/// Auto's sliders and Quick fixes cleared, its Masks and the Edit head's input.
pub(crate) struct AutoInput {
    /// The Photo's Recipe without its Quick fixes, and those fixes ([`crate::quick_fixes`]).
    own: Recipe,
    kept: Vec<(String, f64)>,
    base: Recipe,
    masks: Option<std::sync::Arc<crate::masks::Analysis>>,
    head: Option<HeadInput>,
    /// Faces and sky, for choosing Quick fixes.
    scene: Option<std::sync::Arc<crate::masks::Analysis>>,
    /// Add the Quick fixes the Photo needs (Greg, 2026-11-02). On by default.
    pub fixes: bool,
}

pub(crate) fn auto_input(lib: &Library, p: &Photo, own: &Recipe) -> Result<AutoInput> {
    let (own, kept) = crate::quick_fixes::strip(own)?;
    let base = lib.with_look(p, &cleared(&own))?;
    let masks = crate::render::masks_for(lib, p, &base);
    let mut head = head_input(lib, p);
    let scene = match head.as_ref().and_then(|h| h.analysis.clone()) {
        Some(a) => Some(a),
        None => crate::render::analysis(lib, p).ok(),
    };
    // The learned head expects whole-frame segmentation. Its training means are a
    // better fallback than sampling regions that have moved outside the crop.
    if let Some(h) = head.as_mut().filter(|_| !base.crop.is_identity()) {
        h.analysis = None;
    }
    Ok(AutoInput {
        own,
        kept,
        base,
        masks,
        head,
        scene,
        fixes: true,
    })
}

/// Auto for a Photo: its sliders and the Quick fixes it needs on its Recipe, the sliders
/// and fixes remembered per Photo and Recipe so the Apply popover's preview and the Apply
/// after it measure each Photo once.
pub(crate) fn auto_from(p: &Photo, input: &AutoInput) -> Result<Recipe> {
    use crate::quick_fixes::Pick;
    use std::collections::HashMap;
    use std::sync::Mutex;
    type Memo = HashMap<(PhotoId, String), (crate::recipe::Adjust, Vec<Pick>)>;
    static MEMO: std::sync::OnceLock<Mutex<Memo>> = std::sync::OnceLock::new();
    let memo = MEMO.get_or_init(Default::default);
    // The preview path tells two Libraries' Photo 1 apart (the app can switch Libraries, and
    // tests run many in one process).
    let key = (
        p.id,
        format!("{}|{}", p.preview.display(), input.base.to_value()),
    );
    let hit = memo.lock().unwrap().get(&key).cloned();
    // The Look's sliders sit under Auto's, as they do under the person's.
    let render = |s: &crate::recipe::Adjust| {
        let r = Recipe {
            global: input.base.global.plus(s),
            ..input.base.clone()
        };
        crate::render::render_photo(p, &r, Some(MEASURE_EDGE), input.masks.clone())
    };
    let (auto, picks) = match hit {
        Some(a) => a,
        None => {
            let a = auto_adjust_for(render, p.kind == "raw", input.head.as_ref())?;
            // What the Photo needs, read off it as Auto left it.
            let noisy =
                p.exposure.iso.unwrap_or(0) >= 3200 || input.base.global.more("denoise") > 0.;
            let transform = crate::geometry::to_original(p.width, p.height, &input.base.crop);
            let f = crate::quick_fixes::meter(&render(&a)?, input.scene.as_deref(), transform);
            let picks = crate::quick_fixes::choose_in(&f, &a, noisy);
            let mut m = memo.lock().unwrap();
            if m.len() > 4096 {
                m.clear();
            }
            m.insert(key, (a.clone(), picks.clone()));
            (a, picks)
        }
    };
    let r = applied(&input.own, &auto);
    let picks: &[Pick] = if input.fixes { &picks } else { &[] };
    crate::quick_fixes::add(r, &input.kept, picks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::develop_rgb8;

    #[test]
    fn preserve_stage_color_but_still_correct_an_ordinary_cast() {
        let stage = |rgb: [u8; 3]| {
            let mut data = [4, 3, 2].repeat(2048);
            data.extend(rgb.repeat(2048));
            RgbImage {
                width: 64,
                height: 64,
                data,
            }
        };
        for rgb in [[190, 25, 38], [25, 30, 219], [255, 22, 32]] {
            let img = stage(rgb);
            assert!(Stats::of(&img).colored_light);
            let a = auto_adjust_with(|_| Ok(stage(rgb)), true, &Params::default()).unwrap();
            assert_eq!((a.temp, a.tint), (0., 0.));
            assert!(a.whites <= 30.);
            if rgb[0] == 255 {
                assert!(a.highlights <= -8.);
            }
            assert!(a.vibrance <= 5. && a.blacks <= 5.);
        }
        let blue = stage([80, 90, 110]);
        assert!(!Stats::of(&blue).colored_light);
        assert!(white_balance(&blue).unwrap().0 > 6.);
    }

    /// A soft gradient scene with a colour cast, `gain` darker or brighter than it should be.
    fn scene(gain: f64, cast: [f64; 3]) -> RgbImage {
        let (w, h) = (96, 64);
        let mut data = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let base = 0.08 + 0.8 * (x as f64 / w as f64) * (0.6 + 0.4 * (y as f64 / h as f64));
                let hue = [
                    1.0,
                    0.9 + 0.2 * (y as f64 / h as f64),
                    0.8 + 0.3 * (x as f64 / w as f64),
                ];
                for c in 0..3 {
                    let v = (base * hue[c] * cast[c] * gain).clamp(0.0, 1.0);
                    data.push((v * 255.0).round() as u8);
                }
            }
        }
        RgbImage {
            width: w,
            height: h,
            data,
        }
    }

    fn auto_on(img: &RgbImage) -> (Adjust, Stats) {
        auto_with(img, false)
    }

    /// Plain Auto, without the Edit head (its own test below).
    fn auto_with(img: &RgbImage, raw: bool) -> (Adjust, Stats) {
        let render = |a: &Adjust| Ok(develop_rgb8(img, &applied(&Recipe::default(), a)));
        let plain = Params {
            edit_head: false,
            ..Params::default()
        };
        let a = auto_adjust_with(render, raw, &plain).unwrap();
        let s = Stats::of(&render(&a).unwrap());
        (a, s)
    }

    #[test]
    fn dark_photo_is_lifted_and_bright_one_keeps_its_key() {
        let img = scene(0.55, [1.0; 3]);
        let before = Stats::of(&develop_rgb8(&img, &Recipe::default())).mean;
        let (dark, s) = auto_on(&img);
        assert!(dark.exposure > 0.5, "{dark:?}");
        // Halfway to the target, to a step of Exposure: a dark scene stays the darker one.
        let halfway = before + (1.0 - KEEP_KEY) * (TARGET_MEAN - before);
        assert!(
            (s.mean - halfway).abs() < 0.01,
            "{before} -> {} {dark:?}",
            s.mean
        );
        // A bright Photo keeps its brightness; Highlights pull back what's near clipping.
        let (bright, _) = auto_on(&scene(1.3, [1.0; 3]));
        assert!(bright.highlights < 0.0, "{bright:?}");
        assert!(bright.exposure.abs() <= 0.3, "{bright:?}");
    }

    /// On a RAW Auto is the person's usual look, brighter where the light was low, and
    /// nothing is measured or corrected first.
    #[test]
    fn auto_on_a_raw_is_the_edit_head_alone() {
        let auto = |light: f64, edit_head: bool| {
            let img = scene(light, [1.0; 3]);
            let render = |a: &Adjust| Ok(develop_rgb8(&img, &applied(&Recipe::default(), a)));
            let k = Params {
                edit_head,
                ..Params::default()
            };
            let head = crate::edit_head::Head::shipped().offset(
                &render(&Adjust::default()).unwrap(),
                &Adjust::default(),
                None,
            );
            let jpeg = auto_adjust_with(render, false, &k).unwrap();
            (auto_adjust_with(render, true, &k).unwrap(), head, jpeg)
        };
        let (dim, head, jpeg) = auto(0.2, true);
        assert_eq!(dim, head);
        // Greg's own settings (docs/research/lightroom-gap.md), white balance as shot.
        assert!(dim.highlights < -40.0 && dim.shadows > 30.0, "{dim:?}");
        assert_eq!((dim.temp, dim.tint), (0.0, 0.0));
        let (bright, ..) = auto(0.9, true);
        assert!(dim.exposure > bright.exposure, "{dim:?} {bright:?}");
        let (plain, _, plain_jpeg) = auto(0.2, false);
        assert_eq!(plain, Adjust::default());
        assert_eq!(jpeg, plain_jpeg, "a JPEG is not what it learned from");
    }

    #[test]
    fn blue_cast_is_warmed() {
        let (a, _) = auto_on(&scene(1.0, [0.8, 0.95, 1.25]));
        assert!(a.temp > 5.0, "{a:?}");
    }

    #[test]
    fn auto_keeps_the_rest_of_the_recipe() {
        let mut r = Recipe::default();
        r.global.saturation = 12.0;
        r.global.exposure = 1.5;
        let out = applied(
            &r,
            &Adjust {
                exposure: 0.4,
                shadows: 20.0,
                ..Default::default()
            },
        );
        assert_eq!(out.global.saturation, 12.0);
        assert_eq!(out.global.exposure, 0.4);
        assert_eq!(out.global.shadows, 20.0);
    }
}
