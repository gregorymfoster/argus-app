//! Auto: Lightroom's Auto button. The person's own usual look, learned from their finished
//! edits (crate::edit_head), with Exposure following the light and the scene in one small
//! render of the Photo. No model call.
//!
//! It sets the sliders Lightroom's Auto sets: Exposure, Contrast, Highlights, Shadows,
//! Whites, Blacks and Vibrance. White balance stays as shot: every rule tried for it landed
//! further from Greg's edits than the camera did (docs/research/lightroom-gap.md). Every
//! other setting (HSL, Masks, crop, the Look) is kept, so Auto is a starting point the
//! person, Suggestions and an MCP client can build on.

use crate::library::{Library, Photo, PhotoId};
use crate::pipeline::srgb_decode;
use crate::recipe::{Adjust, Recipe};
use crate::white_balance::Balance;
use crate::{Result, RgbImage};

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

/// Long edge of the render Auto measures: small enough to cost less than the RAW decode.
pub const MEASURE_EDGE: usize = 384;

/// How far Auto white balance goes toward grey: camera white balance is usually close, and a
/// sunset should stay warm.
const TOWARD_GREY: f64 = 0.35;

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

/// The white balance menu's Auto (Temp, Tint), for a render made with neither set: the
/// mid-tones' average pulled a third of the way toward grey. None without mid-tones.
pub fn white_balance(img: &RgbImage, balance: &Balance) -> Option<(f64, f64)> {
    let (temp, tint) = balance.toward_grey((0.0, 0.0), Stats::of(img).mid_mean?);
    let part = |v: f64, most: f64| (TOWARD_GREY * v).clamp(-most, most).round();
    Some((part(temp, 12.0), part(tint, 15.0)))
}

/// What Auto reads besides the picture: the Edit head for its kind of file and its Analysis.
pub struct HeadInput {
    pub head: std::sync::Arc<crate::edit_head::Head>,
    pub analysis: Option<std::sync::Arc<crate::masks::Analysis>>,
}

/// The [`HeadInput`] for a Library Photo (its Analysis computed and stored if missing).
pub fn head_input(lib: &Library, photo: &Photo) -> HeadInput {
    use crate::edit_head::Head;
    HeadInput {
        head: if photo.kind == "raw" {
            Head::for_library(lib)
        } else {
            std::sync::Arc::new(Head::jpeg().clone())
        },
        analysis: crate::render::analysis(lib, photo).ok(),
    }
}

/// Auto's sliders for a Photo, from its render with none of them set ([`cleared`]).
pub fn auto_adjust(original: &RgbImage, input: &HeadInput) -> Adjust {
    let mut a = input.head.sliders_for(original, input.analysis.as_deref());
    respect_colored_light(&mut a, &Stats::of(original));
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

/// What a render says about its light.
struct Stats {
    /// Mean linear R, G, B of the unclipped mid-tones, if there are enough of them.
    mid_mean: Option<[f64; 3]>,
    /// The light itself is coloured: a dark frame whose lit parts are nearly all vivid.
    colored_light: bool,
    /// The share of the frame where a channel is about to clip.
    channel_clipping: f64,
}

impl Stats {
    fn of(img: &RgbImage) -> Stats {
        let (mut lit, mut vivid, mut neutral, mut clipped) = (0, 0, 0, 0);
        let (mut sum, mut mid, mut mid_n) = (0.0, [0.0f64; 3], 0u32);
        let px = img.data.as_chunks::<3>().0;
        for p in px {
            let y = (0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64) / 255.0;
            sum += y;
            let (mx, mn) = (p.iter().max().unwrap(), p.iter().min().unwrap());
            // Count blue light even where perceptual luma falls below the mid-tones' gate.
            clipped += usize::from(*mx >= 250);
            if *mx >= 65 {
                lit += 1;
                vivid += usize::from(3 * u16::from(*mn) < u16::from(*mx));
                neutral += usize::from(mx - mn < 20);
            }
            if (0.15..0.85).contains(&y) && *mx < 250 {
                for c in 0..3 {
                    mid[c] += srgb_decode(p[c] as f32 / 255.0) as f64;
                }
                mid_n += 1;
            }
        }
        let n = px.len().max(1) as f64;
        Stats {
            channel_clipping: clipped as f64 / n,
            colored_light: sum / n < 0.34
                && lit * 10 >= px.len()
                && vivid * 2 > lit
                && neutral * 6 < lit,
            mid_mean: (mid_n as f64 > n * 0.05).then(|| mid.map(|v| v / mid_n as f64)),
        }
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
    head: HeadInput,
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
    let scene = head.analysis.clone();
    // The learned head expects whole-frame segmentation. Its training means are a
    // better fallback than sampling regions that have moved outside the crop.
    if !base.crop.is_identity() {
        head.analysis = None;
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
    type Memo = HashMap<(PhotoId, String), (Adjust, Vec<Pick>)>;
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
    let render = |s: &Adjust| {
        let r = Recipe {
            global: input.base.global.plus(s),
            ..input.base.clone()
        };
        crate::render::render_photo(p, &r, Some(MEASURE_EDGE), input.masks.clone())
    };
    let (auto, picks) = match hit {
        Some(a) => a,
        None => {
            let a = auto_adjust(&render(&Adjust::default())?, &input.head);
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
    use crate::edit_head::Head;
    use std::sync::Arc;

    fn auto_with(head: &Head, img: &RgbImage) -> Adjust {
        let input = HeadInput {
            head: Arc::new(head.clone()),
            analysis: None,
        };
        auto_adjust(&develop_rgb8(img, &Recipe::default()), &input)
    }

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
            for head in [Head::shipped(), Head::jpeg()] {
                let a = auto_with(head, &img);
                assert_eq!((a.temp, a.tint), (0., 0.));
                assert!(a.whites <= 30. && a.vibrance <= 5. && a.blacks <= 5.);
                if rgb[0] == 255 {
                    assert!(a.highlights <= -8.);
                }
            }
        }
        let blue = stage([80, 90, 110]);
        assert!(!Stats::of(&blue).colored_light);
        let (temp, _) = white_balance(&blue, &Balance::of_picture()).unwrap();
        assert!(temp > 4., "{temp}");
    }

    /// A soft gradient scene with a colour cast, `gain` darker or brighter than it should be.
    fn scene(gain: f64) -> RgbImage {
        let (w, h) = (96, 64);
        let mut data = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f64 / w as f64, y as f64 / h as f64);
                let base = 0.08 + 0.8 * u * (0.6 + 0.4 * v);
                for hue in [1.0, 0.9 + 0.2 * v, 0.8 + 0.3 * u] {
                    data.push(((base * hue * gain).clamp(0.0, 1.0) * 255.0).round() as u8);
                }
            }
        }
        RgbImage {
            width: w,
            height: h,
            data,
        }
    }

    /// Learned from Greg's own edits (docs/research/lightroom-gap.md): Exposure follows the
    /// light, and white balance stays as shot.
    #[test]
    fn a_dark_photo_is_lifted_and_a_bright_one_keeps_its_key() {
        for head in [Head::shipped(), Head::jpeg()] {
            let [dark, usual, bright] = [0.4, 0.9, 1.3].map(|g| auto_with(head, &scene(g)));
            assert!(dark.exposure > usual.exposure + 0.2, "{dark:?} {usual:?}");
            assert!(usual.exposure >= bright.exposure, "{usual:?} {bright:?}");
            assert!(
                bright.exposure.abs() < 0.5 && bright.highlights < 0.0,
                "{bright:?}"
            );
            for a in [&dark, &usual, &bright] {
                assert_eq!((a.temp, a.tint), (0.0, 0.0));
            }
        }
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
