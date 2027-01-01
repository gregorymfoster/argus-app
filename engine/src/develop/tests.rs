use super::*;
use crate::pipeline::to8;
use crate::recipe::HslShift;
use serde_json::Value;

const A7RV: [[f32; 3]; 3] = [
    [0.82, -0.2976, -0.0719],
    [-0.4296, 1.2053, 0.2532],
    [-0.0429, 0.1282, 0.5774],
];

const A7RV_LAMP: [[f32; 3]; 3] = [
    [0.9185, -0.4857, 0.0505],
    [-0.3651, 1.1061, 0.2982],
    [-0.0161, 0.0698, 0.6769],
];

fn camera() -> Camera {
    Camera {
        wb: [2.6, 1.0, 1.7],
        xyz_to_cam: A7RV,
        tungsten: Some(A7RV_LAMP),
        exposure: None,
    }
}

/// A picture with a dark side, a bright side and every hue, `w` x `h`.
fn picture(w: usize, h: usize) -> Vec<f32> {
    (0..w * h)
        .flat_map(|i| {
            let (u, v) = (
                ((i % w) as f32 + 0.5) / w as f32,
                ((i / w) as f32 + 0.5) / h as f32,
            );
            let turn = v * std::f32::consts::TAU;
            [0.0, 2.1, 4.2].map(|k| (0.9 * u * u * (1.0 + 0.5 * (turn + k).cos())).min(1.0))
        })
        .collect()
}

fn scene(camera: Option<Camera>, rgb: &[f32], w: usize, h: usize) -> Scene {
    Scene {
        camera,
        thumb: Thumb::of(rgb, w, h),
        window: WHOLE,
    }
}

fn render(scene: &Scene, adjust: &Adjust, rgb: &[f32], w: usize, h: usize) -> Vec<f32> {
    let dev = Develop::new(scene, adjust, Primaries::Srgb);
    (0..h)
        .flat_map(|y| {
            let row = dev.row(y, w, h);
            (0..w)
                .flat_map(|x| {
                    let i = (y * w + x) * 3;
                    row.at(x, [rgb[i], rgb[i + 1], rgb[i + 2]])
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The fit (bench/raw_profile.py) and the engine are two copies of the same functions: a
/// made-up photo the fit rendered must come out the same here.
#[test]
fn matches_the_fit() {
    let r: Value = serde_json::from_str(include_str!("reference.json")).unwrap();
    let floats = |v: &Value| -> Vec<f32> {
        let all = v.as_array().unwrap().iter();
        all.map(|x| x.as_f64().unwrap() as f32).collect()
    };
    let (w, h) = (
        r["width"].as_u64().unwrap() as usize,
        r["height"].as_u64().unwrap() as usize,
    );
    let matrix =
        |v: &Value| -> [[f32; 3]; 3] { std::array::from_fn(|i| floats(&v[i]).try_into().unwrap()) };
    let camera = Camera {
        wb: floats(&r["wb"]).try_into().unwrap(),
        xyz_to_cam: matrix(&r["xyz_to_cam"]),
        tungsten: Some(matrix(&r["tungsten"])),
        exposure: None,
    };
    let x = floats(&r["x"]);
    let adjust: Adjust = serde_json::from_value(r["sliders"].clone()).unwrap();
    let got = render(&scene(Some(camera), &x, w, h), &adjust, &x, w, h);
    let mut off: Vec<f32> = got
        .iter()
        .zip(floats(&r["srgb"]))
        .map(|(a, b)| (a.clamp(0.0, 1.0) - b).abs())
        .collect();
    off.sort_by(f32::total_cmp);
    let (p95, worst) = (off[off.len() * 95 / 100], off[off.len() - 1]);
    // The table's grid is the only difference: about a level of 255, more where a strong
    // colour's weakest channel is nearly black.
    assert!(p95 < 0.008 && worst < 0.06, "p95 {p95}, worst {worst}");
}

/// Another camera whose filters are any mix of the fitted one's must show the same colours in
/// every light: its own matrices say how to get there. Until 2026-12-31 a camera without a fit
/// of its own used its daylight matrix alone, 8.1 from Greg's pictures where 6.0 was possible.
#[test]
fn another_camera_shows_the_colours_the_fitted_one_does() {
    let mix = [[0.8, 0.15, 0.0], [0.1, 0.9, 0.05], [0.0, 0.2, 0.7]];
    let through = |v: [f32; 3]| mix.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2]);
    for wb in [[2.6f32, 1.0, 1.7], [1.7, 1.0, 2.6], [1.4, 1.0, 3.4]] {
        let a = Camera { wb, ..camera() };
        let grey = through(wb.map(|v| 1.0 / v));
        let b = Camera {
            wb: grey.map(|v| grey[1] / v),
            xyz_to_cam: mul33(&mix, &a.xyz_to_cam),
            tungsten: a.tungsten.map(|m| mul33(&mix, &m)),
            exposure: None,
        };
        let light = picture(48, 32);
        let seen: Vec<f32> = light
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|v| {
                let raw = through(std::array::from_fn(|i| v[i] / a.wb[i]));
                std::array::from_fn::<f32, 3, _>(|i| raw[i] * b.wb[i] / grey[1])
            })
            .collect();
        let (one, other) = (
            render(
                &scene(Some(a), &light, 48, 32),
                &Adjust::default(),
                &light,
                48,
                32,
            ),
            render(
                &scene(Some(b), &seen, 48, 32),
                &Adjust::default(),
                &seen,
                48,
                32,
            ),
        );
        let off = one.iter().zip(&other).map(|(a, b)| (a - b).abs());
        let worst = off.fold(0.0, f32::max);
        assert!(worst < 0.02, "wb {wb:?}: {worst}");
    }
}

#[test]
fn a_rendered_picture_with_no_edits_stays_as_it_was() {
    let rgb = picture(96, 64);
    let out = render(&scene(None, &rgb, 96, 64), &Adjust::default(), &rgb, 96, 64);
    for (a, b) in rgb.iter().zip(&out) {
        let (a, b) = (to8(srgb_encode(*a)), to8(*b));
        assert!(a.abs_diff(b) <= 1, "{a} became {b}");
    }
}

#[test]
fn no_slider_turns_tones_upside_down() {
    // A grey ramp in an evenly lit frame: brighter light must never come out darker.
    let flat = vec![0.18f32; 24 * 16 * 3];
    let ends = [-100.0, 100.0];
    for camera in [Some(camera()), None] {
        for k in ["contrast", "highlights", "shadows", "whites", "blacks"] {
            for v in ends {
                let adjust: Adjust = serde_json::from_value(serde_json::json!({ k: v })).unwrap();
                let dev = Develop::new(
                    &scene(camera.clone(), &flat, 24, 16),
                    &adjust,
                    Primaries::Srgb,
                );
                let row = dev.row(8, 24, 16);
                let mut last = -1.0;
                for i in 0..=400 {
                    let light = 2f32.powf(-12.0 + i as f32 * 0.03);
                    let g = row.at(12, [light; 3])[1];
                    assert!(
                        g.is_finite() && g >= last - 2e-3,
                        "{k} {v} at {light}: {g} < {last}"
                    );
                    last = g;
                }
            }
        }
    }
}

#[test]
fn each_tone_slider_moves_its_own_end() {
    let rgb = picture(96, 64);
    let s = scene(Some(camera()), &rgb, 96, 64);
    let plain = render(&s, &Adjust::default(), &rgb, 96, 64);
    // Mean change of the darkest and brightest quarter of the frame, left to right.
    let moved = |k: &str, v: f64| {
        let adjust: Adjust = serde_json::from_value(serde_json::json!({ k: v })).unwrap();
        let out = render(&s, &adjust, &rgb, 96, 64);
        let side = |from: usize, to: usize| {
            let mut sum = 0.0;
            for y in 0..64 {
                for x in from..to {
                    let i = (y * 96 + x) * 3 + 1;
                    sum += out[i].clamp(0.0, 1.0) - plain[i].clamp(0.0, 1.0);
                }
            }
            sum / (64 * (to - from)) as f32
        };
        (side(0, 24), side(72, 96))
    };
    let (dark, light) = moved("highlights", -80.0);
    assert!(light < -0.02 && light < dark, "highlights {dark} {light}");
    let (dark, light) = moved("shadows", 80.0);
    assert!(dark > 0.02 && dark > light, "shadows {dark} {light}");
    let (dark, light) = moved("exposure", 1.0);
    assert!(dark > 0.02 && light > 0.0, "exposure {dark} {light}");
}

#[test]
fn a_tile_matches_the_same_place_in_the_whole_frame() {
    let (w, h) = (96, 64);
    let rgb = picture(w, h);
    let adjust = Adjust {
        highlights: -70.0,
        shadows: 60.0,
        ..Default::default()
    };
    let mut s = scene(Some(camera()), &rgb, w, h);
    let whole = render(&s, &adjust, &rgb, w, h);
    let (x0, y0, tw, th) = (40, 20, 24, 16);
    let tile: Vec<f32> = (0..th)
        .flat_map(|y| {
            let i = ((y0 + y) * w + x0) * 3;
            rgb[i..i + tw * 3].to_vec()
        })
        .collect();
    let f = |a: usize, b: usize| a as f32 / b as f32;
    s.window = [f(x0, w), f(y0, h), f(tw, w), f(th, h)];
    let out = render(&s, &adjust, &tile, tw, th);
    for y in 0..th {
        for x in 0..tw * 3 {
            let (a, b) = (out[y * tw * 3 + x], whole[((y0 + y) * w + x0) * 3 + x]);
            assert!((a - b).abs() < 1e-3, "{a} {b}");
        }
    }
}

#[test]
fn colour_sliders_do_what_they_say() {
    let rgb = picture(48, 32);
    let chroma = |out: &[f32]| -> f32 {
        let px = out.as_chunks::<3>().0;
        px.iter()
            .map(|p| p.iter().fold(0f32, |m, v| m.max(*v)) - p.iter().fold(1f32, |m, v| m.min(*v)))
            .sum::<f32>()
            / px.len() as f32
    };
    for camera in [Some(camera()), None] {
        let s = scene(camera, &rgb, 48, 32);
        let run = |a: Adjust| render(&s, &a, &rgb, 48, 32);
        let plain = chroma(&run(Adjust::default()));
        let with = |f: fn(&mut Adjust)| {
            let mut a = Adjust::default();
            f(&mut a);
            chroma(&run(a))
        };
        assert!(with(|a| a.saturation = -100.0) < 0.05);
        assert!(with(|a| a.saturation = 40.0) > plain);
        assert!(with(|a| a.vibrance = 60.0) > plain);
        assert!(with(|a| a.vibrance = -60.0) < plain);
        let blue = |a: &mut Adjust| {
            a.hsl.blue = HslShift {
                sat: -100.0,
                ..Default::default()
            }
        };
        assert!(with(blue) < plain);
    }
}

/// Red bulbs used to run past what the screen can show and clip to orange.
#[test]
fn a_bright_strong_colour_keeps_brightening_and_never_clips() {
    let flat = vec![0.18f32; 24 * 16 * 3];
    let s = scene(Some(camera()), &flat, 24, 16);
    let dev = Develop::new(&s, &Adjust::default(), Primaries::Srgb);
    let row = dev.row(8, 24, 16);
    for hue in 0..12 {
        let turn = hue as f32 * std::f32::consts::TAU / 12.0;
        let color = [0.0, 2.1, 4.2].map(|k| 0.52 + 0.48 * (turn + k).cos());
        let mut last = 0.0;
        for i in 0..=200 {
            let light = 2f32.powf(-8.0 + i as f32 * 0.04);
            let out = row.at(12, color.map(|v| v * light));
            let y = (0..3)
                .map(|k| [0.2126, 0.7152, 0.0722][k] * srgb_decode(out[k]))
                .sum::<f32>();
            assert!(y > last - 1e-3, "hue {hue} at {light}: {y} after {last}");
            let (top, low) = out
                .iter()
                .fold((0f32, 1f32), |(t, l), v| (t.max(*v), l.min(*v)));
            assert!(top < 0.9999 || low > 0.97, "hue {hue} at {light}: {out:?}");
            last = y;
        }
    }
}

#[test]
fn a_blown_highlight_stays_white_when_the_photo_is_warmed() {
    let flat = vec![0.3f32; 24 * 16 * 3];
    let warm = Adjust {
        temp: 40.0,
        ..Default::default()
    };
    let dev = Develop::new(
        &scene(Some(camera()), &flat, 24, 16),
        &warm,
        Primaries::Srgb,
    );
    let row = dev.row(8, 24, 16);
    let [r, _, b] = row.at(12, [1.0; 3]).map(|v| v.clamp(0.0, 1.0));
    assert!((r - b).abs() < 0.04, "white turned {r} {b}");
    let [r, _, b] = row.at(12, [0.3; 3]);
    assert!(r > b + 0.05, "grey didn't warm: {r} {b}");
}

/// A rendered picture's white comes back as the light the camera's curve made white of, and
/// warmth takes it just above that. It once came back 4 stops brighter there, out of
/// Highlights' reach, so a blown sky kept hard-edged white patches.
#[test]
fn a_rendered_pictures_blown_sky_stays_smooth_when_warmed_and_darkened() {
    let warm = Adjust {
        temp: 12.0,
        highlights: -80.0,
        ..Default::default()
    };
    // A sky that brightens to white and stays there, over a darker ground.
    let (w, h) = (96, 64);
    let rgb: Vec<f32> = (0..w * h)
        .flat_map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, i / w);
            [if y < h / 2 {
                (0.7 + 0.5 * x).min(1.0)
            } else {
                0.1
            }; 3]
        })
        .collect();
    let out = render(&scene(None, &rgb, w, h), &warm, &rgb, w, h);
    let sky = &out[(8 * w * 3)..(9 * w * 3)];
    for (a, b) in sky
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&sky.as_chunks::<3>().0[1..])
    {
        let step = to8(b[1]).abs_diff(to8(a[1]));
        assert!(step <= 4, "a step of {step} in a smooth sky: {a:?} {b:?}");
    }
}

#[test]
fn log2_is_close_and_smooth_across_octaves() {
    for i in 0..4000 {
        let v = 2f32.powf(-14.0 + i as f32 * 0.005);
        assert!((tone::log2(v) - v.log2()).abs() < 4e-5, "{v}");
    }
}

/// The table is most of a small render, so a drag on a light slider must not make it again,
/// and a drag on a colour slider must.
#[test]
fn light_sliders_keep_the_colour_table() {
    let table = |v: Value| {
        let adjust: Adjust = serde_json::from_value(v).unwrap();
        Colors::new(Profile::fitted(), true, &adjust, Primaries::Srgb)
            .table
            .unwrap()
    };
    let at_rest = table(serde_json::json!({ "vibrance": 3 }));
    for light in [
        "exposure",
        "contrast",
        "highlights",
        "shadows",
        "whites",
        "blacks",
        "temp",
        "tint",
        "clarity",
    ] {
        let moved = table(serde_json::json!({ "vibrance": 3, light: 20 }));
        assert!(Arc::ptr_eq(&at_rest, &moved), "{light}");
    }
    for colour in [
        serde_json::json!({ "vibrance": 4 }),
        serde_json::json!({ "vibrance": 3, "saturation": 5 }),
        serde_json::json!({ "vibrance": 3, "hsl": { "orange": { "hue": 5 } } }),
    ] {
        assert!(!Arc::ptr_eq(&at_rest, &table(colour)));
    }
}

/// Keep skin tone under a dusk grade (Austin Rupp's look, 2027-01-01): skin colours go back
/// to what they were as shot, blue ones stay as the grade made them.
#[test]
fn keep_skin_tone_holds_skin_under_a_blue_grade() {
    use crate::pipeline::rgb_to_hsl;
    let rgb = picture(48, 32);
    let s = scene(Some(camera()), &rgb, 48, 32);
    let graded = |keep: f64| {
        let mut a = Adjust {
            temp: -70.0,
            ..Default::default()
        };
        a.other.insert("keepSkin".into(), keep.into());
        render(&s, &a, &rgb, 48, 32)
    };
    let (plain, blue, kept) = (
        render(&s, &Adjust::default(), &rgb, 48, 32),
        graded(0.0),
        graded(100.0),
    );
    let px = |v: &[f32], i: usize| [v[3 * i], v[3 * i + 1], v[3 * i + 2]];
    let away = |a: [f32; 3], b: [f32; 3]| {
        let ((ha, sa, _), (hb, sb, _)) = (rgb_to_hsl(a), rgb_to_hsl(b));
        ((ha - hb + 540.0).rem_euclid(360.0) - 180.0).abs() / 30.0 + (sa - sb).abs()
    };
    let (mut skin, mut other) = (0, 0);
    for i in 0..48 * 32 {
        let (h, s, _) = rgb_to_hsl(px(&plain, i));
        if (16.0..44.0).contains(&h) && (0.2..0.7).contains(&s) {
            skin += 1;
            assert!(
                away(px(&kept, i), px(&plain, i)) < 0.5 * away(px(&blue, i), px(&plain, i)),
                "pixel {i}: {:?} as shot, {:?} graded, {:?} kept",
                px(&plain, i),
                px(&blue, i),
                px(&kept, i)
            );
        } else if (190.0..260.0).contains(&h) && s > 0.2 {
            other += 1;
            assert_eq!(px(&kept, i), px(&blue, i), "pixel {i} isn't skin");
        }
    }
    assert!(
        skin > 20 && other > 20,
        "{skin} skin and {other} blue pixels"
    );
}
