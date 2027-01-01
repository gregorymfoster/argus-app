//! Masks and retouching on real people and skies (two of Greg's bench JPEGs, private repo only), at
//! the develop seam and through the tool layer as the Agent calls it.

use argus_engine::masks::refine::box_blur;
use argus_engine::masks::Analysis;
use argus_engine::recipe::Recipe;
use argus_engine::tools::{Part, Tools};
use argus_engine::{develop_rgb8_with, RgbImage};
use serde_json::{json, Value};
use std::path::Path;

/// Two people close up, indoors, white wall behind (no sky).
const PEOPLE: &str = "../fixtures/bench/cull/2024-08-10/photos/DSC05579.jpg";
/// A close-up portrait with some blemishes.
const PORTRAIT: &str = "../fixtures/bench/cull/2023-05-20/photos/DSC01103.jpg";
/// A couple on a lawn under a big sky.
const FIELD: &str = "../fixtures/bench/cull/2024-08-10/photos/DSC05617.jpg";
/// Three people on a porch, the sky behind them blown out to white.
const PORCH: &str = "../fixtures/bench/edit/greg/2024-04-21_DSC04114.jpg";

fn load(p: &str) -> RgbImage {
    let img = image::open(Path::new(env!("CARGO_MANIFEST_DIR")).join(p))
        .unwrap()
        .to_rgb8();
    RgbImage {
        width: img.width() as usize,
        height: img.height() as usize,
        data: img.into_raw(),
    }
}

/// Mean luma over a box given as fractions of the image.
fn luma(img: &RgbImage, x0: f32, y0: f32, x1: f32, y1: f32) -> f64 {
    let (w, h) = (img.width as f32, img.height as f32);
    let (mut s, mut n) = (0f64, 0f64);
    for y in (y0 * h) as usize..(y1 * h) as usize {
        for x in (x0 * w) as usize..(x1 * w) as usize {
            let p = &img.data[(y * img.width + x) * 3..];
            s += 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
            n += 1.0;
        }
    }
    s / n
}

fn recipe(v: Value) -> Recipe {
    Recipe::from_value(&v).unwrap()
}

/// A grey ramp, dark at the left to bright at the right, blue sky above orange ground.
fn ramp() -> RgbImage {
    let (w, h) = (96, 48);
    let data = (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let v = 40.0 + 180.0 * x as f32 / w as f32;
            let c = if y < h / 2 {
                [v * 0.6, v * 0.8, v]
            } else {
                [v, v * 0.6, v * 0.3]
            };
            c.map(|c| c as u8)
        })
        .collect();
    RgbImage {
        width: w,
        height: h,
        data,
    }
}

#[test]
fn a_masks_amount_scales_its_whole_adjustment() {
    let img = ramp();
    let base = develop_rgb8_with(&img, &Recipe::default(), None);
    let at = |amount: Option<f64>| {
        let mut l = json!({ "id": "r", "mask": { "kind": "radial", "x": 0.5, "y": 0.5, "rx": 0.3, "ry": 0.3 },
            "adjust": { "exposure": 0.5 } });
        if let Some(a) = amount {
            l["amount"] = json!(a);
        }
        let out = develop_rgb8_with(&img, &recipe(json!({ "local": [l] })), None);
        luma(&out, 0.45, 0.45, 0.55, 0.55)
    };
    let b = luma(&base, 0.45, 0.45, 0.55, 0.55);
    let (zero, half, full, double) = (at(Some(0.0)), at(Some(50.0)), at(None), at(Some(200.0)));
    assert!(
        (zero - b).abs() < 0.5,
        "0% leaves the Photo alone: {zero} vs {b}"
    );
    assert!(
        b < half && half < full && full < double,
        "{b} {half} {full} {double}"
    );
    assert!(
        ((half - b) - (full - half)).abs() < 3.0,
        "50% is about halfway"
    );
}

/// Mean RGB over a box given as fractions of the image.
fn rgb(img: &RgbImage, x0: f32, y0: f32, x1: f32, y1: f32) -> [f64; 3] {
    let (w, h) = (img.width as f32, img.height as f32);
    let (mut s, mut n) = ([0f64; 3], 0f64);
    for y in (y0 * h) as usize..(y1 * h) as usize {
        for x in (x0 * w) as usize..(x1 * w) as usize {
            let p = &img.data[(y * img.width + x) * 3..];
            for c in 0..3 {
                s[c] += p[c] as f64;
            }
            n += 1.0;
        }
    }
    s.map(|v| v / n)
}

#[test]
fn layers_hide_fade_and_blend_like_photoshop() {
    let img = ramp();
    let base = develop_rgb8_with(&img, &Recipe::default(), None);
    // Two masks, so the full-plane path runs as well as the simple-radial one.
    let masks = [
        json!({ "kind": "radial", "x": 0.5, "y": 0.5, "rx": 0.3, "ry": 0.3 }),
        json!({ "kind": "radial", "x": 0.5, "y": 0.5, "rx": 0.3, "ry": 0.3, "invert": true,
            "components": [{ "op": "add", "kind": "linear", "from": { "x": 0.0, "y": 0.0 }, "to": { "x": 0.01, "y": 0.0 } }] }),
    ];
    for mask in masks {
        let with = |extra: Value| {
            let mut l = json!({ "id": "l", "mask": mask.clone(), "adjust": { "exposure": 0.7, "saturation": 90 } });
            for (k, v) in extra.as_object().unwrap() {
                l[k] = v.clone();
            }
            develop_rgb8_with(&img, &recipe(json!({ "local": [l] })), None)
        };
        let inside = |m: &Value| {
            if m.get("invert").is_some() {
                (0.02, 0.02, 0.12, 0.12)
            } else {
                (0.45, 0.45, 0.55, 0.55)
            }
        };
        let (x0, y0, x1, y1) = inside(&mask);
        let b = luma(&base, x0, y0, x1, y1);
        let full = luma(&with(json!({})), x0, y0, x1, y1);
        let hidden = with(json!({ "hidden": true }));
        assert_eq!(hidden.data, base.data, "a hidden layer renders nothing");
        let half = luma(&with(json!({ "opacity": 50 })), x0, y0, x1, y1);
        assert!(b < half && half < full, "opacity fades: {b} {half} {full}");
        assert!(
            ((half - b) - (full - half)).abs() < 3.0,
            "50% is about halfway"
        );
        // Luminosity: the layer's brightness, the colours underneath.
        let lum = with(json!({ "blend": "luminosity" }));
        assert!(
            (luma(&lum, x0, y0, x1, y1) - full).abs() < 6.0,
            "keeps the tone move"
        );
        let sat = |c: [f64; 3]| {
            let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            (mx - mn) / mx.max(1.0)
        };
        let (s_base, s_full, s_lum) = (
            sat(rgb(&base, x0, y0, x1, y1)),
            sat(rgb(&with(json!({})), x0, y0, x1, y1)),
            sat(rgb(&lum, x0, y0, x1, y1)),
        );
        assert!(
            s_full > s_base + 0.02,
            "the layer adds saturation: {s_base} {s_full}"
        );
        assert!(
            (s_lum - s_base).abs() < (s_full - s_base) / 2.0,
            "luminosity drops it: {s_lum}"
        );
        // Multiply only darkens, screen only lightens.
        assert!(luma(&with(json!({ "blend": "multiply" })), x0, y0, x1, y1) <= b + 0.5);
        assert!(luma(&with(json!({ "blend": "screen" })), x0, y0, x1, y1) >= full - 0.5);
    }
}

#[test]
fn range_masks_combine_with_others_in_a_render() {
    let img = ramp();
    let base = develop_rgb8_with(&img, &Recipe::default(), None);
    // The top half, but only its bright tones: a linear Mask intersected with a luminance range.
    let r = recipe(
        json!({ "local": [{ "id": "m", "adjust": { "exposure": -1.0 }, "mask": {
        "kind": "linear", "from": { "x": 0.5, "y": 0.0 }, "to": { "x": 0.5, "y": 0.0001 }, "invert": true,
        "components": [
            { "op": "subtract", "kind": "linear", "from": { "x": 0.5, "y": 1.0 }, "to": { "x": 0.5, "y": 0.5 } },
            { "op": "intersect", "kind": "luminance", "lo": 0.6, "hi": 1.0, "smooth": 0.1 },
        ] } }] }),
    );
    let out = develop_rgb8_with(&img, &r, None);
    let d = |x0, y0, x1, y1| luma(&out, x0, y0, x1, y1) - luma(&base, x0, y0, x1, y1);
    assert!(
        d(0.85, 0.05, 0.95, 0.4) < -20.0,
        "bright sky darkens: {}",
        d(0.85, 0.05, 0.95, 0.4)
    );
    assert!(d(0.05, 0.05, 0.15, 0.4).abs() < 1.0, "dark sky stays");
    assert!(d(0.85, 0.6, 0.95, 0.95).abs() < 1.0, "bright ground stays");

    // A colour picked in the sky takes the sky, at any brightness, and not the ground.
    let r = recipe(
        json!({ "local": [{ "id": "c", "adjust": { "exposure": -1.0 }, "mask": {
        "kind": "color", "points": [{ "x": 0.5, "y": 0.25 }] } }] }),
    );
    let out = develop_rgb8_with(&img, &r, None);
    let d = |x0, y0, x1, y1| luma(&out, x0, y0, x1, y1) - luma(&base, x0, y0, x1, y1);
    assert!(
        d(0.4, 0.1, 0.6, 0.4) < -15.0,
        "sky: {}",
        d(0.4, 0.1, 0.6, 0.4)
    );
    assert!(
        d(0.4, 0.6, 0.6, 0.9).abs() < 1.0,
        "ground: {}",
        d(0.4, 0.6, 0.6, 0.9)
    );
}

#[test]
fn analysis_finds_the_faces_and_the_sky() {
    if !crate::has_bench() {
        return;
    }
    let people = Analysis::of(&load(PEOPLE)).unwrap();
    assert_eq!(people.faces.len(), 2, "{:?}", people.faces);
    assert!(people.faces[0].x < people.faces[1].x, "left to right");
    let mean = |p: &[f32]| p.iter().sum::<f32>() / p.len() as f32;
    assert!(mean(&people.sky) < 0.02, "a white wall is not sky");

    let field = Analysis::of(&load(FIELD)).unwrap();
    assert!(mean(&field.sky) > 0.2, "sky {}", mean(&field.sky));
    let n = field.sky_w;
    let row = |y: usize| mean(&field.sky[y * n..(y + 1) * n]);
    assert!(
        row(n / 10) > 0.8 && row(n * 9 / 10) < 0.05,
        "sky on top, lawn below"
    );
    assert!(field.faces.len() >= 2);

    // The model alone finds 0.03 of it, in tatters (2026-12-31).
    let porch = Analysis::of(&load(PORCH)).unwrap();
    let torn = porch.sky.iter().filter(|v| **v > 0.1 && **v < 0.9).count();
    assert!(mean(&porch.sky) > 0.18, "sky {}", mean(&porch.sky));
    assert!(torn * 50 < porch.sky.len(), "{torn} cells in doubt");
}

#[test]
fn a_sky_mask_darkens_the_sky_and_leaves_the_people() {
    if !crate::has_bench() {
        return;
    }
    let img = load(FIELD);
    let a = Analysis::of(&img).unwrap();
    let base = develop_rgb8_with(&img, &Recipe::default(), Some(&a));
    let r = recipe(
        json!({ "local": [{ "id": "sky", "mask": { "kind": "sky" }, "adjust": { "exposure": -1.0 } }] }),
    );
    let out = develop_rgb8_with(&img, &r, Some(&a));
    let (sky0, sky1) = (
        luma(&base, 0.0, 0.0, 1.0, 0.15),
        luma(&out, 0.0, 0.0, 1.0, 0.15),
    );
    assert!(sky1 < sky0 - 30.0, "sky {sky0} -> {sky1}");
    let (lawn0, lawn1) = (
        luma(&base, 0.0, 0.85, 1.0, 1.0),
        luma(&out, 0.0, 0.85, 1.0, 1.0),
    );
    assert!((lawn0 - lawn1).abs() < 2.0, "lawn {lawn0} -> {lawn1}");
}

#[test]
fn light_on_faces_brightens_faces_more_than_the_room() {
    if !crate::has_bench() {
        return;
    }
    let img = load(PEOPLE);
    let a = Analysis::of(&img).unwrap();
    let base = develop_rgb8_with(&img, &Recipe::default(), Some(&a));
    let r = recipe(json!({ "correction": { "exposure": 0, "wbK": 0, "face": 0.5 } }));
    let out = develop_rgb8_with(&img, &r, Some(&a));
    let f = a.faces[1];
    let (fx0, fy0, fx1, fy1) = (
        f.x + f.w * 0.3,
        f.y + f.h * 0.4,
        f.x + f.w * 0.7,
        f.y + f.h * 0.6,
    );
    let face = luma(&out, fx0, fy0, fx1, fy1) - luma(&base, fx0, fy0, fx1, fy1);
    let wall = luma(&out, 0.0, 0.0, 0.15, 0.15) - luma(&base, 0.0, 0.0, 0.15, 0.15);
    assert!(
        face > 10.0 && wall.abs() < 2.0,
        "face +{face}, wall +{wall}"
    );
}

#[test]
fn skin_smoothing_evens_skin_and_keeps_the_rest() {
    if !crate::has_bench() {
        return;
    }
    let img = load(PORTRAIT);
    let a = Analysis::of(&img).unwrap();
    let base = develop_rgb8_with(&img, &Recipe::default(), Some(&a));
    let out = develop_rgb8_with(&img, &recipe(json!({ "global": { "skin": 80 } })), Some(&a));
    // Blotchiness on a cheek: luma detail between fine texture
    // (pores, kept) and the face's shape (kept), i.e. what smoothing should even out.
    let f = a.faces[0];
    let rough = |im: &RgbImage| {
        let (w, h) = (im.width, im.height);
        let g: Vec<f32> = im.data.chunks(3).map(|p| p[1] as f32).collect();
        let (b2, b8) = (box_blur(&g, w, h, 2), box_blur(&g, w, h, 8));
        let (x0, x1) = ((f.x + f.w * 0.12) * w as f32, (f.x + f.w * 0.4) * w as f32);
        let (y0, y1) = ((f.y + f.h * 0.5) * h as f32, (f.y + f.h * 0.72) * h as f32);
        let (mut s, mut n) = (0.0, 0.0);
        for y in y0 as usize..y1 as usize {
            for x in x0 as usize..x1 as usize {
                s += ((b2[y * w + x] - b8[y * w + x]) as f64).powi(2);
                n += 1.0;
            }
        }
        (s / n).sqrt()
    };
    assert!(
        rough(&out) < rough(&base) * 0.8,
        "{} -> {}",
        rough(&base),
        rough(&out)
    );
    let wall = |im: &RgbImage| luma(im, 0.0, 0.0, 0.1, 0.1);
    assert!((wall(&out) - wall(&base)).abs() < 1.0);
}

fn part_json(p: &Part) -> &Value {
    match p {
        Part::Json(v) => v,
        p => panic!("expected JSON, got {p:?}"),
    }
}

#[test]
fn the_agent_adds_checks_edits_and_removes_a_mask() {
    if !crate::has_bench() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("2024-08-10_party");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(PEOPLE),
        src.join("DSC05579.jpg"),
    )
    .unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    tools
        .call("import_folder", json!({ "folder": src }))
        .unwrap();
    let call = |name: &str, a: Value| {
        tools
            .call(name, a)
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    };

    let seen = call("analyze_photo", json!({ "photo_id": 1 }));
    assert_eq!(part_json(&seen[0])["faces"].as_array().unwrap().len(), 2);

    let added = call(
        "add_mask",
        json!({ "photo_ids": [1], "mask": { "kind": "faces", "face": 1 }, "adjust": { "exposure": 0.4, "skin": 30 } }),
    );
    let local = part_json(&added[0])["photos"]["1"]["local_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(local, "faces");
    let bad = tools.call(
        "add_mask",
        json!({ "photo_ids": [1], "mask": { "kind": "faces", "face": 7 }, "adjust": {} }),
    );
    assert!(bad.unwrap_err().0.contains("2 face(s)"));
    let bad = tools.call(
        "add_mask",
        json!({ "photo_ids": [1], "mask": { "kind": "moon" }, "adjust": {} }),
    );
    assert!(bad.unwrap_err().0.contains("Mask kinds"));

    let view = call(
        "view_mask",
        json!({ "photo_id": 1, "local_id": local, "long_edge": 256 }),
    );
    let cover = part_json(&view[0])["coverage"].as_f64().unwrap();
    assert!(cover > 0.03 && cover < 0.3, "one face covers {cover}");
    assert!(matches!(view[1], Part::Jpeg(_)));

    let edited = call(
        "edit_mask",
        json!({ "photo_id": 1, "local_id": local, "set": { "exposure": 0.2 }, "relative": true }),
    );
    let exp = part_json(&edited[0])["local"]["adjust"]["exposure"]
        .as_f64()
        .unwrap();
    assert!((exp - 0.6).abs() < 1e-6);
    let amount = |a: f64| {
        let e = call(
            "edit_mask",
            json!({ "photo_id": 1, "local_id": local, "amount": a }),
        );
        part_json(&e[0])["local"]["amount"].clone()
    };
    assert_eq!(amount(150.0), json!(150.0));
    assert_eq!(amount(900.0), json!(200.0), "clamped to Lightroom's 200");
    assert_eq!(amount(100.0), Value::Null, "the default is left out");

    let recipe = call("read_recipe", json!({ "photo_id": 1 }));
    assert_eq!(
        part_json(&recipe[0])["recipe"]["local"][0]["name"],
        "Face 2"
    );
    call("render_photo", json!({ "photo_id": 1, "long_edge": 256 }));

    call("remove_mask", json!({ "photo_id": 1, "local_id": local }));
    let recipe = call("read_recipe", json!({ "photo_id": 1 }));
    assert!(part_json(&recipe[0])["recipe"]["local"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn a_person_mask_selects_parts_of_one_person() {
    if !crate::has_bench() {
        return;
    }
    let img = load(PEOPLE);
    let a = Analysis::of(&img).unwrap();
    let base = develop_rgb8_with(&img, &Recipe::default(), Some(&a));
    let plane = |mask: Value| {
        let r = recipe(
            json!({ "local": [{ "id": "p", "mask": mask, "adjust": { "exposure": 1.0 } }] }),
        );
        develop_rgb8_with(&img, &r, Some(&a))
    };
    let lift = |im: &RgbImage, f: &argus_engine::masks::Face| {
        luma(
            im,
            f.x + f.w * 0.3,
            f.y + f.h * 0.4,
            f.x + f.w * 0.7,
            f.y + f.h * 0.6,
        ) - luma(
            &base,
            f.x + f.w * 0.3,
            f.y + f.h * 0.4,
            f.x + f.w * 0.7,
            f.y + f.h * 0.6,
        )
    };
    let (f0, f1) = (a.faces[0], a.faces[1]);
    let second = plane(json!({ "kind": "person", "person": 1, "parts": ["face_skin"] }));
    assert!(
        lift(&second, &f1) > 10.0 && lift(&second, &f0) < 2.0,
        "only the second face: {} {}",
        lift(&second, &f1),
        lift(&second, &f0)
    );
    let wall = |im: &RgbImage| luma(im, 0.0, 0.0, 0.1, 0.1) - luma(&base, 0.0, 0.0, 0.1, 0.1);
    let whole = plane(json!({ "kind": "person", "parts": ["whole"] }));
    assert!(lift(&whole, &f0) > 10.0 && lift(&whole, &f1) > 10.0 && wall(&whole).abs() < 2.0);
    // Eyes alone: the eyes change, the cheeks don't.
    let eyes = plane(json!({ "kind": "person", "person": 0, "parts": ["eyes"] }));
    let e = f0.eyes[0];
    let at = |im: &RgbImage, c: [f32; 2]| {
        luma(im, c[0] - 0.004, c[1] - 0.003, c[0] + 0.004, c[1] + 0.003)
    };
    assert!(
        at(&eyes, e) - at(&base, e) > 5.0,
        "eye +{}",
        at(&eyes, e) - at(&base, e)
    );
    let cheek = [f0.x + f0.w * 0.5, f0.y + f0.h * 0.75];
    assert!((at(&eyes, cheek) - at(&base, cheek)).abs() < 2.0);
}

/// Two Masks over one face: each used to replace the one below it, so a face lifted and then
/// warmed came out warm and dark again.
#[test]
fn normal_layers_that_overlap_add_up() {
    let img = ramp();
    let base = develop_rgb8_with(&img, &Recipe::default(), None);
    let circle = |x: f64| json!({ "kind": "radial", "x": x, "y": 0.5, "rx": 0.25, "ry": 0.3, "feather": 0.1 });
    // The same circle as a whole plane: added to itself.
    let plane = |x: f64| {
        let mut m = circle(x);
        let mut copy = m.clone();
        copy["op"] = json!("add");
        m["components"] = json!([copy]);
        m
    };
    for mask in [&circle as &dyn Fn(f64) -> Value, &plane] {
        let render = |layers: &[(f64, Value)]| {
            let local: Vec<Value> = layers
                .iter()
                .enumerate()
                .map(|(i, (x, a))| json!({ "id": format!("l{i}"), "mask": mask(*x), "adjust": a }))
                .collect();
            develop_rgb8_with(&img, &recipe(json!({ "local": local })), None)
        };
        let (lift, warm) = (json!({ "exposure": 0.5 }), json!({ "temp": 40 }));
        // The left circle reaches 0.6, the right one starts at 0.4.
        let (a, b) = ((0.35, lift.clone()), (0.65, warm.clone()));
        let (both, other) = (render(&[a.clone(), b.clone()]), render(&[b, a]));
        let worst = both
            .data
            .iter()
            .zip(&other.data)
            .map(|(a, b)| a.abs_diff(*b))
            .max();
        assert!(worst <= Some(1), "the order doesn't matter: {worst:?}");
        let warmth = |p: [f64; 3]| p[0] - p[2];
        let at = |img: &RgbImage| rgb(img, 0.47, 0.45, 0.53, 0.55);
        let (alone, warmed) = (render(&[(0.35, lift.clone())]), render(&[(0.65, warm)]));
        let [was, lit, hot, sum] = [&base, &alone, &warmed, &both].map(at);
        assert!(lit[1] > was[1] + 8.0 && warmth(hot) > warmth(was) + 8.0);
        assert!(
            sum[1] > lit[1] - 4.0,
            "the light stays: {was:?} {lit:?} {sum:?}"
        );
        assert!(
            warmth(sum) > warmth(hot) - 4.0,
            "and the warmth: {hot:?} {sum:?}"
        );
        // Nor does one over a blend or over an effect take those away.
        for below in [
            json!({ "id": "b", "mask": mask(0.5), "adjust": { "exposure": 0.1 }, "blend": "multiply" }),
            json!({ "id": "b", "mask": mask(0.5), "adjust": { "dehaze": 80 } }),
        ] {
            let top = json!({ "id": "t", "mask": mask(0.5), "adjust": { "temp": 1 } });
            let with = |l: Value| {
                luma(
                    &develop_rgb8_with(&img, &recipe(json!({ "local": l })), None),
                    0.47,
                    0.45,
                    0.53,
                    0.55,
                )
            };
            let (one, two) = (with(json!([below])), with(json!([below, top])));
            assert!(
                (one - luma(&base, 0.47, 0.45, 0.53, 0.55)).abs() > 8.0,
                "{one}"
            );
            assert!((one - two).abs() < 3.0, "{one} then {two}");
        }
        // Where one Layer is alone nothing changed, and the same one twice is twice as much.
        let left = |img: &RgbImage| rgb(img, 0.2, 0.45, 0.3, 0.55);
        assert_eq!(left(&both), left(&alone));
        let twice = left(&render(&[(0.35, lift.clone()), (0.35, lift)]))[1];
        let whole = left(&render(&[(0.35, json!({ "exposure": 1.0 }))]))[1];
        assert!(
            (twice - whole).abs() < 6.0,
            "{twice}, and {whole} from one slider"
        );
    }
}

#[test]
fn simple_radials_match_full_plane_for_overlaps_and_edges() {
    let img = ramp();
    // Adding the same Mask is max(w, w). It forces evaluation on the full
    // Canvas, so it is an independent reference for the bounded blend.
    let mut layers = Vec::new();
    for i in 0..26 {
        let mask = json!({"kind":"radial","x":(i%5) as f64/4.0,"y":(i%3) as f64/2.0,
            "rx": if i==5 {0.00001} else {0.24}, "ry":0.37, "feather": (i%5) as f64/4.0});
        layers.push(json!({"id":format!("r{i}"),"mask":mask,"amount":(i*17)%201,
            "adjust":{"exposure":if i%2==0 { 0.6 } else { -0.45 }}}));
    }
    let render = |v: &Vec<Value>| develop_rgb8_with(&img, &recipe(json!({"local":v})), None).data;
    let fast = render(&layers);
    for l in &mut layers {
        let mut copy = l["mask"].clone();
        copy["op"] = json!("add");
        l["mask"]["components"] = json!([copy]);
    }
    assert_eq!(fast, render(&layers));
}

#[test]
fn layer_stats_measures_each_layer_under_its_mask() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("card");
    std::fs::create_dir_all(&src).unwrap();
    image::RgbImage::from_fn(300, 200, |x, _| {
        let v = (60 + x / 3) as u8;
        image::Rgb([v, v, v])
    })
    .save(src.join("DSC00001.jpg"))
    .unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    tools
        .call("import_folder", json!({ "folder": src }))
        .unwrap();
    let call = |name: &str, a: Value| {
        part_json(
            &tools
                .call(name, a)
                .unwrap_or_else(|e| panic!("{name}: {e}"))[0],
        )
        .clone()
    };
    let radial =
        json!({ "kind": "radial", "x": 0.5, "y": 0.5, "rx": 0.2, "ry": 0.2, "feather": 0.2 });
    call(
        "add_mask",
        json!({ "photo_ids": [1], "mask": radial, "adjust": { "exposure": 1.0, "temp": 30 } }),
    );
    call(
        "add_mask",
        json!({ "photo_ids": [1], "mask": { "kind": "linear", "from": { "x": 0, "y": 0 }, "to": { "x": 0, "y": 0.3 } }, "adjust": { "exposure": -1.0 } }),
    );
    let recipe = call("read_recipe", json!({ "photo_id": 1 }));
    let top = recipe["recipe"]["local"][1]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        "edit_mask",
        json!({ "photo_id": 1, "local_id": top, "hidden": true }),
    );

    let s = call("layer_stats", json!({ "photo_id": 1 }));
    let layers = s["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 2);
    assert_eq!(
        layers[0]["hidden"], true,
        "top of the stack first, hidden not measured"
    );
    let l = &layers[1];
    let cover = l["covers_pct"].as_f64().unwrap();
    assert!(cover > 3.0 && cover < 30.0, "the radial covers {cover}%");
    let (b, a) = (&l["before"], &l["after"]);
    assert!(
        a["lightness"].as_f64().unwrap() > b["lightness"].as_f64().unwrap() + 10.0,
        "brighter under its Mask: {l}"
    );
    assert!(
        a["warmth"].as_f64().unwrap() > b["warmth"].as_f64().unwrap(),
        "warmer under its Mask: {l}"
    );
    let f = &s["frame"];
    assert!(
        f["after"]["lightness"].as_f64().unwrap() - f["before"]["lightness"].as_f64().unwrap()
            < a["lightness"].as_f64().unwrap() - b["lightness"].as_f64().unwrap(),
        "the whole frame moves less than the Layer"
    );
}

#[test]
fn match_layer_carries_a_layer_so_it_lands_the_same() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("card");
    std::fs::create_dir_all(&src).unwrap();
    // The same scene, the second frame darker and cooler, as light changes through a Shoot.
    for (name, v, blue) in [("DSC00001.jpg", 150u8, 0u8), ("DSC00002.jpg", 90, 10)] {
        image::RgbImage::from_fn(300, 200, |x, _| {
            let g = v.saturating_add((x / 20) as u8);
            image::Rgb([g, g, g.saturating_add(blue)])
        })
        .save(src.join(name))
        .unwrap();
    }
    let tools = Tools::new(tmp.path().join("Argus.library"));
    tools
        .call("import_folder", json!({ "folder": src }))
        .unwrap();
    let call = |name: &str, a: Value| {
        part_json(
            &tools
                .call(name, a)
                .unwrap_or_else(|e| panic!("{name}: {e}"))[0],
        )
        .clone()
    };
    // Import order isn't file order: the Layer starts on the brighter frame.
    let light = |id: u64| {
        call("layer_stats", json!({ "photo_id": id }))["frame"]["before"]["lightness"]
            .as_f64()
            .unwrap()
    };
    let (bright, dark) = if light(1) > light(2) { (1, 2) } else { (2, 1) };
    let added = call(
        "add_mask",
        json!({ "photo_ids": [bright], "mask": { "kind": "radial", "x": 0.5, "y": 0.5, "rx": 0.25, "ry": 0.25 }, "adjust": { "exposure": 0.5, "temp": 10 } }),
    );
    let local = added["photos"][bright.to_string()]["local_id"]
        .as_str()
        .unwrap()
        .to_string();
    let after = |id: u64| {
        let s = call("layer_stats", json!({ "photo_id": id, "long_edge": 256 }));
        s["layers"][0]["after"].clone()
    };
    let goal = after(bright);

    let dry = call(
        "match_layer",
        json!({ "from_photo": bright, "local_id": local, "photo_ids": [dark], "dry_run": true }),
    );
    assert!(
        dry["recipes"][dark.to_string()]["local"][0]["adjust"]["exposure"]
            .as_f64()
            .unwrap()
            > 1.0
    );
    assert!(
        call("layer_stats", json!({ "photo_id": dark }))["layers"]
            .as_array()
            .unwrap()
            .is_empty(),
        "a dry run saves nothing"
    );
    let m = call(
        "match_layer",
        json!({ "from_photo": bright, "local_id": local, "photo_ids": [dark] }),
    );
    let set = &m["photos"][dark.to_string()];
    assert!(
        set["exposure"].as_f64().unwrap() > 1.0,
        "the darker frame needs more Exposure: {m}"
    );
    assert!(
        set["temp"].as_f64().unwrap() > 10.0,
        "the cooler frame needs more warmth: {m}"
    );
    let got = after(dark);
    for k in ["lightness", "warmth"] {
        let (g, w) = (got[k].as_f64().unwrap(), goal[k].as_f64().unwrap());
        assert!(
            (g - w).abs() < 2.0,
            "{k} lands within 2 of the source: {g} vs {w}"
        );
    }
}

#[test]
fn match_layer_leaves_an_unlike_photo_at_the_layers_own_sliders() {
    // A dim grey frame and an unrelated one that is nearly white and blue: matching the
    // Layer's lightness there would take Exposure near -4 (seen 2026-12-31).
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("card");
    std::fs::create_dir_all(&src).unwrap();
    for (name, c) in [
        ("DSC00001.jpg", [70u8, 70, 70]),
        ("DSC00002.jpg", [225, 240, 255]),
    ] {
        image::RgbImage::from_fn(300, 200, |x, _| {
            image::Rgb(c.map(|v| v.saturating_sub((x / 30) as u8)))
        })
        .save(src.join(name))
        .unwrap();
    }
    let tools = Tools::new(tmp.path().join("Argus.library"));
    tools
        .call("import_folder", json!({ "folder": src }))
        .unwrap();
    let call = |name: &str, a: Value| {
        part_json(
            &tools
                .call(name, a)
                .unwrap_or_else(|e| panic!("{name}: {e}"))[0],
        )
        .clone()
    };
    let light = |id: u64| {
        call("layer_stats", json!({ "photo_id": id }))["frame"]["before"]["lightness"]
            .as_f64()
            .unwrap()
    };
    let (bright, dim) = if light(1) > light(2) { (1, 2) } else { (2, 1) };
    let added = call(
        "add_mask",
        json!({ "photo_ids": [dim], "mask": { "kind": "radial", "x": 0.5, "y": 0.5, "rx": 0.25, "ry": 0.25 }, "adjust": { "exposure": 0.5, "temp": 10 } }),
    );
    let local = added["photos"][dim.to_string()]["local_id"]
        .as_str()
        .unwrap()
        .to_string();
    let m = call(
        "match_layer",
        json!({ "from_photo": dim, "local_id": local, "photo_ids": [bright], "dry_run": true }),
    );
    let set = &m["photos"][bright.to_string()];
    assert_eq!(set["unlike"], json!(true), "{m}");
    assert_eq!(
        set["exposure"].as_f64(),
        Some(0.5),
        "kept the Layer's own: {m}"
    );
    assert!(
        set["off_by"]["lightness"].as_f64().unwrap() > 10.0,
        "and says how far off that leaves it: {m}"
    );
    let layer = &m["recipes"][bright.to_string()]["local"][0]["adjust"];
    assert_eq!(layer["exposure"].as_f64(), Some(0.5), "{m}");
}

/// A grey backdrop with a red disc on the left and a blue square on the right.
fn objects() -> (Vec<f32>, Vec<f32>, usize, usize) {
    let (w, h) = (320usize, 200usize);
    let mut rgb = vec![0f32; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let n = (((x * 7919 + y * 104_729) % 7) as f32 - 3.0) * 0.004;
            let disc = (x as f32 - 90.0).hypot(y as f32 - 100.0) < 45.0;
            let square = (200..280).contains(&x) && (60..140).contains(&y);
            let c = if disc {
                [0.8, 0.15, 0.1]
            } else if square {
                [0.1, 0.2, 0.8]
            } else {
                [0.5, 0.5, 0.5]
            };
            for k in 0..3 {
                rgb[(y * w + x) * 3 + k] = c[k] + n;
            }
        }
    }
    let guide = rgb
        .chunks(3)
        .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
        .collect();
    (rgb, guide, w, h)
}

fn mean_in(p: &[f32], w: usize, x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let mut s = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            s += p[y * w + x];
        }
    }
    s / ((x1 - x0) * (y1 - y0)) as f32
}

#[test]
fn select_finds_what_was_clicked_or_boxed() {
    use argus_engine::masks::{Canvas, Mask};
    let (rgb, guide, w, h) = objects();
    let canvas = Canvas {
        width: w,
        height: h,
        guide: &guide,
        rgb: Some(&rgb),
        analysis: None,
    };
    let plane = |m: Value| {
        canvas
            .plane(&serde_json::from_value::<Mask>(m).unwrap())
            .unwrap()
    };
    let disc = (75, 85, 105, 115);
    let square = (215, 75, 265, 125);
    let back = (5, 5, 40, 40);
    let at = |p: &[f32], r: (usize, usize, usize, usize)| mean_in(p, w, r.0, r.1, r.2, r.3);

    let click = plane(json!({ "kind": "select", "points": [{ "x": 90.0 / 320.0, "y": 0.5 }] }));
    assert!(
        at(&click, disc) > 0.9,
        "the clicked disc: {}",
        at(&click, disc)
    );
    assert!(
        at(&click, square) < 0.1 && at(&click, back) < 0.1,
        "nothing else"
    );

    let boxed = plane(
        json!({ "kind": "select", "box": { "x0": 0.58, "y0": 0.22, "x1": 0.92, "y1": 0.78 } }),
    );
    assert!(
        at(&boxed, square) > 0.9,
        "the boxed square: {}",
        at(&boxed, square)
    );
    assert!(at(&boxed, disc) < 0.05, "outside the box is never selected");

    // Both objects, then the square taken back out with a minus click.
    let both = plane(
        json!({ "kind": "select", "points": [{ "x": 0.28, "y": 0.5 }, { "x": 0.75, "y": 0.5 }] }),
    );
    assert!(at(&both, disc) > 0.9 && at(&both, square) > 0.9);
    let less = plane(
        json!({ "kind": "select", "points": [{ "x": 0.28, "y": 0.5 }, { "x": 0.75, "y": 0.5, "keep": false }] }),
    );
    assert!(at(&less, disc) > 0.9 && at(&less, square) < 0.1);

    assert!(argus_engine::masks::select::from_words("the bride").is_ok());
    let err = argus_engine::masks::select::from_words("the red bicycle").unwrap_err();
    assert!(err.0.contains("sharper selection"), "{}", err.0);
}

#[test]
fn a_select_layer_changes_the_render_under_what_was_clicked() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("card");
    std::fs::create_dir_all(&src).unwrap();
    let (rgb, _, w, h) = objects();
    image::RgbImage::from_fn(w as u32, h as u32, |x, y| {
        let i = (y as usize * w + x as usize) * 3;
        image::Rgb([0, 1, 2].map(|k| (rgb[i + k].clamp(0.0, 1.0) * 255.0) as u8))
    })
    .save(src.join("DSC00001.jpg"))
    .unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    tools
        .call("import_folder", json!({ "folder": src }))
        .unwrap();
    let render = || {
        let out = tools
            .call("render_photo", json!({ "photo_id": 1, "long_edge": 320 }))
            .unwrap();
        let jpeg = out
            .iter()
            .find_map(|p| match p {
                Part::Jpeg(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap();
        let img = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        let luma: Vec<f32> = img
            .pixels()
            .map(|p| (p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0)
            .collect();
        (luma, img.width() as usize)
    };
    let (before, bw) = render();
    tools
        .call(
            "add_mask",
            json!({ "photo_ids": [1], "mask": { "kind": "select", "points": [{ "x": 90.0 / 320.0, "y": 0.5 }] }, "adjust": { "exposure": 1.0 } }),
        )
        .unwrap();
    let (after, _) = render();
    let disc = mean_in(&after, bw, 75, 85, 105, 115) - mean_in(&before, bw, 75, 85, 105, 115);
    let square = mean_in(&after, bw, 215, 75, 265, 125) - mean_in(&before, bw, 215, 75, 265, 125);
    assert!(disc > 20.0, "the clicked disc got brighter: {disc}");
    assert!(square.abs() < 4.0, "the square stayed: {square}");
}

/// SAM, when it is in the models folder (ARGUS_MODELS): a click on the front person's face
/// takes that person and not the one behind, a box around him does the same, and a second
/// click on the stand-in's weak spot (his shirt) is inside too.
#[test]
fn sam_selects_the_person_clicked_on_a_real_photo() {
    use argus_engine::masks::{sam, Canvas, Mask};
    if !sam::available() {
        eprintln!("skipped: needs SAM 2.1 in ARGUS_MODELS");
        return;
    }
    let img = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fixtures/bench/cull/2024-08-10/photos/DSC05579.jpg"
    ))
    .unwrap()
    .resize(768, 768, image::imageops::FilterType::Triangle)
    .to_rgb8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rgb: Vec<f32> = img.into_raw().iter().map(|&v| v as f32 / 255.0).collect();
    let guide: Vec<f32> = rgb
        .chunks(3)
        .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
        .collect();
    let canvas = Canvas {
        width: w,
        height: h,
        guide: &guide,
        rgb: Some(&rgb),
        analysis: None,
    };
    let mean = |p: &[f32], x0: f64, y0: f64, x1: f64, y1: f64| {
        let (x0, x1) = ((x0 * w as f64) as usize, (x1 * w as f64) as usize);
        let (y0, y1) = ((y0 * h as f64) as usize, (y1 * h as f64) as usize);
        mean_in(p, w, x0, y0, x1, y1)
    };
    let front_face = (0.5, 0.3, 0.65, 0.6);
    let back_face = (0.2, 0.35, 0.3, 0.55);
    for m in [
        json!({"kind":"select","points":[{"x":0.56,"y":0.6}]}),
        json!({"kind":"select","box":{"x0":0.36,"y0":0.05,"x1":0.85,"y1":1.0}}),
    ] {
        let p = canvas
            .plane(&serde_json::from_value::<Mask>(m.clone()).unwrap())
            .unwrap();
        let (a, b, c, d) = front_face;
        let (e, f, g, i) = back_face;
        let (front, back) = (mean(&p, a, b, c, d), mean(&p, e, f, g, i));
        assert!(
            front > 0.85 && back < 0.1,
            "{m}: front {front:.2}, back {back:.2}"
        );
    }
}

/// OWLv2 and SAM, when both are in the models folder: CLIP's tokens match the reference
/// tokenizer, "glasses" finds the man in the back's glasses and not the front man's face,
/// and words for something absent give an empty Mask.
#[test]
fn words_find_what_was_named_on_a_real_photo() {
    use argus_engine::masks::{owl, sam, Canvas, Mask};
    if !(owl::available() && sam::available()) {
        eprintln!("skipped: needs OWLv2 and SAM 2.1 in ARGUS_MODELS");
        return;
    }
    let d = argus_engine::meaning::dir();
    let bpe = owl::Bpe::new(
        &std::fs::read_to_string(d.join(owl::VOCAB_FILE)).unwrap(),
        &std::fs::read_to_string(d.join(owl::MERGES_FILE)).unwrap(),
    )
    .unwrap();
    // From the reference (Python port of CLIP's tokenizer, 2026-12-31).
    let (ids, mask) = bpe.encode("a photo of a cat");
    assert_eq!(
        ids,
        [49406, 320, 1125, 539, 320, 2368, 49407, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(mask.iter().sum::<i64>(), 7);

    let img = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fixtures/bench/cull/2024-08-10/photos/DSC05579.jpg"
    ))
    .unwrap()
    .resize(768, 768, image::imageops::FilterType::Triangle)
    .to_rgb8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rgb: Vec<f32> = img.into_raw().iter().map(|&v| v as f32 / 255.0).collect();
    let guide: Vec<f32> = rgb
        .chunks(3)
        .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
        .collect();
    let canvas = Canvas {
        width: w,
        height: h,
        guide: &guide,
        rgb: Some(&rgb),
        analysis: None,
    };
    let at = |p: &[f32], x0: f64, y0: f64, x1: f64, y1: f64| {
        let (x0, x1) = ((x0 * w as f64) as usize, (x1 * w as f64) as usize);
        let (y0, y1) = ((y0 * h as f64) as usize, (y1 * h as f64) as usize);
        mean_in(p, w, x0, y0, x1, y1)
    };
    let plane = |text: &str| {
        canvas
            .plane(&serde_json::from_value::<Mask>(json!({"kind":"words","text":text})).unwrap())
            .unwrap()
    };
    let glasses = plane("glasses");
    let (on, off) = (
        at(&glasses, 0.22, 0.58, 0.36, 0.66),
        at(&glasses, 0.5, 0.3, 0.65, 0.6),
    );
    assert!(
        on > 0.3 && off < 0.05,
        "glasses: on {on:.2}, front face {off:.2}"
    );
    let dog = plane("a dog");
    assert!(dog.iter().all(|&v| v < 0.01), "nothing for a dog");
}

/// Refine edge: shift moves the edge out or in by up to 1% of the long edge, feather softens
/// it without moving it, smooth rounds a jagged edge off, and none of them is a no-op.
#[test]
fn refine_edge_shifts_feathers_and_smooths() {
    use argus_engine::masks::{Canvas, Mask};
    let (w, h) = (400usize, 400usize);
    let guide = vec![0.5f32; w * h];
    let c = Canvas {
        width: w,
        height: h,
        guide: &guide,
        rgb: None,
        analysis: None,
    };
    let plane = |edge: Value| {
        let m: Mask = serde_json::from_value(
            json!({"kind":"radial","x":0.5,"y":0.5,"rx":0.25,"ry":0.25,"feather":0,"edge":edge}),
        )
        .unwrap();
        c.plane(&m).unwrap()
    };
    let area = |p: &[f32]| p.iter().sum::<f32>() / (w * h) as f32;
    let soft = |p: &[f32]| p.iter().filter(|&&v| v > 0.05 && v < 0.95).count();
    let hard = plane(json!({}));
    let out = plane(json!({"shift": 100}));
    let inn = plane(json!({"shift": -100}));
    // r = 100 px; 1% of 400 is 4 px, so the radius moves by about 4 px either way.
    let r = |p: &[f32]| (area(p) * (w * h) as f32 / std::f32::consts::PI).sqrt();
    assert!(
        (r(&out) - r(&hard) - 4.0).abs() < 1.5,
        "out {} vs {}",
        r(&out),
        r(&hard)
    );
    assert!(
        (r(&hard) - r(&inn) - 4.0).abs() < 1.5,
        "in {} vs {}",
        r(&inn),
        r(&hard)
    );
    // Soft weights (hair, a person's matte at 0.3..0.6) move in a little; a threshold
    // dropped them all (the Mac check of 0.1.45: shift -20 took 42% off a person).
    let mut soft_disc = hard.iter().map(|v| v * 0.45).collect::<Vec<_>>();
    let before = area(&soft_disc);
    argus_engine::masks::Edge {
        shift: -20.0,
        ..Default::default()
    }
    .apply(&mut soft_disc, w, h);
    assert!(
        area(&soft_disc) > 0.9 * before,
        "a small shift in keeps soft weights: {} of {before}",
        area(&soft_disc)
    );
    let feathered = plane(json!({"feather": 100}));
    assert!(
        soft(&feathered) > 4 * soft(&hard).max(1),
        "feather softens the edge"
    );
    assert!(
        (area(&feathered) - area(&hard)).abs() < 0.01,
        "and keeps it in place"
    );

    // A square with a saw-toothed side: smooth takes the teeth off and keeps the area.
    let saw: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let tooth = if y % 2 == 0 { 2 } else { 0 };
            ((100..300).contains(&y) && x >= 100 && x < 300 + tooth) as u8 as f32
        })
        .collect();
    let mut s = saw.clone();
    serde_json::from_value::<argus_engine::masks::Edge>(json!({"smooth": 100}))
        .unwrap()
        .apply(&mut s, w, h);
    let row = |p: &[f32], y: usize| p[y * w + 301];
    assert!(
        row(&saw, 150) != row(&saw, 151),
        "the teeth are there before"
    );
    assert!(
        (row(&s, 150) - row(&s, 151)).abs() < 0.1,
        "and gone after: {} {}",
        row(&s, 150),
        row(&s, 151)
    );
    assert!((area(&s) - area(&saw)).abs() < 0.005);
}

/// The Deep mode download fetches every file its status counts. 0.1.43 fetched SAM only,
/// reported installed, and select-by-words never turned on: with SAM already on disk and
/// nothing to download from, the download must still go after the OWLv2 files.
#[test]
fn deep_download_fetches_the_words_model_too() {
    use argus_engine::masks::sam;
    let tmp = tempfile::tempdir().unwrap();
    for f in sam::files().iter().filter(|f| f.file.starts_with("sam")) {
        std::fs::write(tmp.path().join(&f.file), b"").unwrap();
    }
    let err = sam::download_into(tmp.path(), "http://127.0.0.1:1", &|_, _| {}).unwrap_err();
    assert!(err.to_string().contains("owl"), "{err}");
}

/// With Deep mode's selection installed, one person's whole Mask is cut from the person
/// beside them by SAM: on DSC05579 the two men's Masks barely overlap, where the face gate
/// alone gives the front man the back man's hair.
#[test]
fn one_whole_person_is_cut_from_the_next_with_sam() {
    use argus_engine::masks::{sam, Canvas, Mask};
    if !crate::has_bench() || !sam::available() {
        eprintln!("skipped: needs the bench photos and SAM 2.1 in ARGUS_MODELS");
        return;
    }
    let img = load(PEOPLE);
    let a = Analysis::of(&img).unwrap();
    let (w, h) = (img.width, img.height);
    let rgb: Vec<f32> = img.data.iter().map(|&v| v as f32 / 255.0).collect();
    let guide: Vec<f32> = rgb
        .chunks(3)
        .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
        .collect();
    let c = Canvas {
        width: w,
        height: h,
        guide: &guide,
        rgb: Some(&rgb),
        analysis: Some(&a),
    };
    let person = |i: usize| {
        let m: Mask =
            serde_json::from_value(json!({"kind":"person","person":i,"parts":["whole"]})).unwrap();
        c.plane(&m).unwrap()
    };
    let (p0, p1) = (person(0), person(1));
    let share = |f: &dyn Fn(usize) -> f32| (0..w * h).map(f).sum::<f32>() / (w * h) as f32;
    // Refine edge's Shift moves this matte's edge a little and keeps its soft hair.
    let mut moved = p1.clone();
    argus_engine::masks::Edge {
        shift: -20.0,
        feather: 40.0,
        ..Default::default()
    }
    .apply(&mut moved, w, h);
    let moved = share(&|k| moved[k]);
    let both = share(&|k| p0[k].min(p1[k]));
    let (s0, s1) = (share(&|k| p0[k]), share(&|k| p1[k]));
    assert!(s0 > 0.08 && s1 > 0.15, "each is someone: {s0} {s1}");
    assert!(
        moved > 0.85 * s1 && moved < s1,
        "shift -20 takes a sliver: {moved} of {s1}"
    );
    eprintln!("overlap {both} s0 {s0} s1 {s1}");
    assert!(both < 0.01, "overlap {both} of the frame");
}

/// A click selection carried to another Photo finds the same thing there, wherever it
/// stands, and finds nothing on a frame without it, instead of taking whatever is at the
/// clicked spot. The brown shirt from DSC05583, carried around the same Shoot.
#[test]
fn a_carried_click_finds_the_same_thing_or_nothing() {
    use argus_engine::masks::{select::Like, Canvas, Mask};
    if !crate::has_bench() {
        return;
    }
    let dir = "../fixtures/bench/cull/2024-08-10/photos/";
    let resolve = |file: &str, mask: &Mask| {
        let img = load(&format!("{dir}{file}"));
        let a = Analysis::of(&img).unwrap();
        let rgb: Vec<f32> = img.data.iter().map(|&v| v as f32 / 255.0).collect();
        let guide: Vec<f32> = rgb
            .chunks(3)
            .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
            .collect();
        let c = Canvas {
            width: img.width,
            height: img.height,
            guide: &guide,
            rgb: Some(&rgb),
            analysis: Some(&a),
        };
        let p = c.plane(mask).unwrap();
        (Like::of(&p, &rgb, img.width), p)
    };
    let click: Mask =
        serde_json::from_value(json!({"kind":"select","points":[{"x":0.27,"y":0.6}]})).unwrap();
    let (took, _) = resolve("DSC05583.jpg", &click);
    let mut took = took.expect("the click took something");
    // carry::anchor marks it as a person and reads whose face is inside it.
    took.person = true;
    let img = load(&format!("{dir}DSC05583.jpg"));
    let a = Analysis::of(&img).unwrap();
    let rgb: Vec<f32> = img.data.iter().map(|&v| v as f32 / 255.0).collect();
    let face = a
        .faces
        .iter()
        .min_by(|p, q| {
            let d = |f: &argus_engine::masks::Face| (f.x + f.w / 2.0 - 0.27).abs();
            d(p).total_cmp(&d(q))
        })
        .unwrap();
    took.who = argus_engine::masks::face_vector(&rgb, img.width, img.height, face);
    assert!(took.who.is_some(), "his face is big enough to read");
    assert!(took.rgb[0] > took.rgb[2] + 0.1, "a brown shirt: {took:?}");
    let mut carried = serde_json::to_value(&click).unwrap();
    carried["like"] = serde_json::to_value(&took).unwrap();
    let carried: Mask = serde_json::from_value(carried).unwrap();
    for file in ["DSC05593.jpg", "DSC05602.jpg", "DSC05606.jpg"] {
        let (found, _) = resolve(file, &carried);
        let found = found.unwrap_or_else(|| panic!("{file}: found nothing"));
        eprintln!("{file}: {found:?} distance {}", took.distance(&found));
        // He stands on the left in all three, the man in white on the right; and his
        // shirt's reds (the source's largest colour bins, and their neighbours) show.
        let shirt: u32 = [25, 26, 30, 31]
            .iter()
            .map(|&i| u32::from(found.colours[i]))
            .sum();
        assert!(
            found.x < 0.45 && shirt >= 20,
            "{file}: not the brown shirt: {found:?}"
        );
    }
    for file in ["DSC05576.jpg", "DSC05579.jpg"] {
        let (found, p) = resolve(file, &carried);
        let cover = p.iter().sum::<f32>() / p.len() as f32;
        eprintln!(
            "{file}: {found:?} cover {cover} d {:?}",
            found.as_ref().map(|f| took.distance(f))
        );
        assert!(
            cover < 0.003,
            "{file} has no brown shirt, yet took {cover} of it: {found:?}"
        );
    }
}

/// A clicked thing (no people in it) carried to a frame where it moved is found where it
/// went, and on a frame without it the Layer takes nothing.
#[test]
fn a_carried_click_on_a_thing_follows_it() {
    use argus_engine::masks::{select::Like, Canvas, Mask};
    let (w, h) = (240usize, 160usize);
    // A grey wall with a red box at (x0, y0), 40 px square; None: no box.
    let frame = |at: Option<(usize, usize)>| -> Vec<f32> {
        (0..w * h)
            .flat_map(|k| {
                let (x, y) = (k % w, k / w);
                let red = at.is_some_and(|(x0, y0)| {
                    (x0..x0 + 40).contains(&x) && (y0..y0 + 40).contains(&y)
                });
                if red {
                    [0.8, 0.15, 0.1]
                } else {
                    [0.5, 0.5, 0.48]
                }
            })
            .collect()
    };
    let plane = |rgb: &[f32], m: &Mask| {
        let guide: Vec<f32> = rgb
            .chunks(3)
            .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
            .collect();
        Canvas {
            width: w,
            height: h,
            guide: &guide,
            rgb: Some(rgb),
            analysis: None,
        }
        .plane(m)
        .unwrap()
    };
    let click: Mask =
        serde_json::from_value(json!({"kind":"select","points":[{"x":0.2,"y":0.4}]})).unwrap();
    let src = frame(Some((28, 44)));
    let took = Like::of(&plane(&src, &click), &src, w).unwrap();
    let mut carried = serde_json::to_value(&click).unwrap();
    carried["like"] = serde_json::to_value(&took).unwrap();
    let carried: Mask = serde_json::from_value(carried).unwrap();
    // Moved to the right: the old spot is wall now.
    let moved = frame(Some((170, 90)));
    let p = plane(&moved, &carried);
    let red_share = p
        .iter()
        .enumerate()
        .filter(|(k, &v)| v > 0.5 && moved[3 * k] > 0.7)
        .count() as f32
        / p.iter().filter(|&&v| v > 0.5).count().max(1) as f32;
    assert!(
        p.iter().filter(|&&v| v > 0.5).count() > 1000 && red_share > 0.9,
        "found the box: {red_share}"
    );
    let gone = frame(None);
    let q = plane(&gone, &carried);
    assert!(
        q.iter().sum::<f32>() / ((w * h) as f32) < 0.003,
        "took the wall"
    );
}

#[test]
fn retouching_in_a_radial_layer_matches_the_full_plane_path() {
    if !crate::has_bench() {
        return;
    }
    let img = load(PORTRAIT);
    let base = develop_rgb8_with(&img, &Recipe::default(), None).data;
    let radial = json!({ "kind": "radial", "x": 0.5, "y": 0.4, "rx": 0.35, "ry": 0.35 });
    for adjust in [
        json!({ "evenTone": 80 }),
        json!({ "evenTone": 80, "exposure": 0.3 }),
        json!({ "skin": 60, "exposure": -0.2 }),
    ] {
        let render = |mask: Value| {
            let l = json!({ "id": "r", "mask": mask, "adjust": adjust.clone() });
            develop_rgb8_with(&img, &recipe(json!({ "local": [l] })), None).data
        };
        let fast = render(radial.clone());
        let mut full = radial.clone();
        let mut copy = radial.clone();
        copy["op"] = json!("add");
        full["components"] = json!([copy]);
        assert_ne!(fast, base, "{adjust} changes the Photo");
        assert_eq!(
            fast,
            render(full),
            "{adjust}: radial fast path skipped a retouch"
        );
    }
}

#[test]
fn a_layers_opacity_scales_its_eye_brightening() {
    if !crate::has_bench() {
        return;
    }
    let img = load(PEOPLE);
    let a = Analysis::of(&img).unwrap();
    let base = develop_rgb8_with(&img, &Recipe::default(), Some(&a));
    let e = a.faces[0].eyes[0];
    let eye = |opacity: f64| {
        let l = json!({ "id": "f", "mask": { "kind": "faces" }, "opacity": opacity, "adjust": { "eyes": 100 } });
        let out = develop_rgb8_with(&img, &recipe(json!({ "local": [l] })), Some(&a));
        let at = |im: &RgbImage| luma(im, e[0] - 0.004, e[1] - 0.003, e[0] + 0.004, e[1] + 0.003);
        // Brightening also deepens the pupil, so measure how much the eye changed.
        (at(&out) - at(&base)).abs()
    };
    let (third, full) = (eye(30.0), eye(100.0));
    assert!(full > 3.0, "the eyes change: {full}");
    assert!(
        third < 0.6 * full,
        "30% opacity changes them less: {third} vs {full}"
    );
}
