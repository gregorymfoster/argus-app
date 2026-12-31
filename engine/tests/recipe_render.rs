//! Recipes change renders the way their sliders say (tested at the develop seam).
//! Synthetic images run everywhere; the RAW cases skip when fixtures/raw is empty.

use argus_engine::recipe::Recipe;
use argus_engine::{decode, develop, develop_rgb8, DevelopOptions, RgbImage};
use serde_json::json;
use std::path::Path;

fn recipe(global: serde_json::Value) -> Recipe {
    Recipe::from_value(&json!({ "global": global })).unwrap()
}

/// A gradient with colour: R ramps across, G ramps down, B constant.
fn chart() -> RgbImage {
    let (w, h) = (64, 32);
    let mut data = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            data.extend([(x * 4) as u8, (y * 8) as u8, 120]);
        }
    }
    RgbImage {
        width: w,
        height: h,
        data,
    }
}

fn mean(img: &RgbImage) -> [f64; 3] {
    let mut s = [0f64; 3];
    for p in img.data.chunks(3) {
        for c in 0..3 {
            s[c] += p[c] as f64;
        }
    }
    s.map(|v| v / (img.data.len() / 3) as f64)
}

fn luma(m: [f64; 3]) -> f64 {
    0.2126 * m[0] + 0.7152 * m[1] + 0.0722 * m[2]
}

#[test]
fn empty_recipe_leaves_a_jpeg_photo_unchanged() {
    let img = chart();
    let out = develop_rgb8(&img, &Recipe::default());
    let max = img
        .data
        .iter()
        .zip(&out.data)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(max <= 1, "max diff {max}");
}

#[test]
fn sliders_move_a_jpeg_photo_in_their_direction() {
    let img = chart();
    let base = mean(&img);
    let at = |g| mean(&develop_rgb8(&img, &recipe(g)));
    assert!(luma(at(json!({ "exposure": 1.0 }))) > luma(base) + 20.0);
    assert!(luma(at(json!({ "exposure": -1.0 }))) < luma(base) - 20.0);
    let warm = at(json!({ "temp": 50.0 }));
    assert!(warm[0] - warm[2] > base[0] - base[2] + 10.0);
    let magenta = at(json!({ "tint": 50.0 }));
    let pink = |m: [f64; 3]| (m[0] + m[2]) / 2.0 - m[1];
    assert!(pink(magenta) > pink(base) + 6.0, "{base:?} -> {magenta:?}");
    assert!(luma(at(json!({ "shadows": 100.0 }))) > luma(base));
    assert!(luma(at(json!({ "highlights": -100.0 }))) < luma(base));
    let grey = at(json!({ "saturation": -100.0 }));
    assert!((grey[0] - grey[2]).abs() < (base[0] - base[2]).abs() * 0.2 + 1.0);
}

#[test]
fn recipe_exposure_brightens_a_raw_render() {
    let raw_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw/DSC04949.ARW");
    if !raw_path.exists() {
        eprintln!("recipe_render: {} missing, skipping", raw_path.display());
        return;
    }
    let raw = decode(&raw_path).unwrap();
    let render = |r: Recipe| {
        mean(&develop(
            &raw,
            &DevelopOptions {
                long_edge: Some(256),
                recipe: r,
                ..Default::default()
            },
        ))
    };
    let base = render(Recipe::default());
    let bright = render(recipe(json!({ "exposure": 1.0 })));
    let cool = render(recipe(json!({ "temp": -40.0 })));
    assert!(luma(bright) > luma(base) + 15.0, "{base:?} -> {bright:?}");
    assert!(cool[2] - cool[0] > base[2] - base[0] + 5.0);
}

/// A Recipe's values only mean something on the rendering they were made for, so a mark for
/// the old one draws it as it was, and the two never share a cached image.
#[test]
fn a_recipe_made_on_the_old_rendering_keeps_it() {
    let raw_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw/DSC04949.ARW");
    if !raw_path.exists() {
        eprintln!("recipe_render: {} missing, skipping", raw_path.display());
        return;
    }
    let old = recipe(json!({ "process": 1, "shadows": 40.0 }));
    let new = recipe(json!({ "shadows": 40.0 }));
    assert_eq!(old.to_value()["global"]["process"], 1, "the mark is saved");
    let draw = |r: &Recipe| {
        develop(
            &decode(&raw_path).unwrap().made_for(r),
            &DevelopOptions {
                long_edge: Some(256),
                recipe: r.clone(),
                ..Default::default()
            },
        )
        .data
    };
    assert!(draw(&old) != draw(&new));
    // A Look or a move on top of old values leaves them old.
    let more = Recipe::default().global.plus(&old.global).plus(&new.global);
    assert_eq!(more.process, Some(1));
}

/// The Edit screen's Drag preview shrinks the cached 1536 px image instead of decoding the
/// RAW again: it must look like a 768 px render made from the RAW, with effects sized alike.
#[test]
fn drag_preview_matches_a_render_made_at_its_size() {
    use argus_engine::Demosaiced;
    let raw_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw/DSC04949.ARW");
    if !raw_path.exists() {
        eprintln!("drag preview: {} missing, skipping", raw_path.display());
        return;
    }
    let raw = decode(&raw_path).unwrap();
    let big = Demosaiced::new(&raw, 1536).unwrap();
    let small = big.downsized(768).unwrap();
    let direct = Demosaiced::new(&raw, 768).unwrap();
    // Rounding can leave one row or column more or less than a render made at 768 px.
    assert_eq!(small.width.max(small.height), 768);
    assert!(small.width.abs_diff(direct.width) <= 1 && small.height.abs_diff(direct.height) <= 1);
    assert!(
        (small.scale - direct.scale).abs() < 1e-3,
        "{} vs {}",
        small.scale,
        direct.scale
    );
    assert!(big.downsized(4000).is_none(), "never upsizes");
    let look = argus_engine::pipeline::Look::DEFAULT;
    let r = recipe(
        json!({ "exposure": 0.3, "clarity": 30, "texture": 20, "sharpen": 40, "hsl": { "orange": { "hue": -55 } } }),
    );
    let (a, b) = (
        small.finish(&look, &r, None),
        direct.finish(&look, &r, None),
    );
    // Compared as a 16 x 16 grid of block means, so a one-pixel size difference doesn't count.
    let grid = |img: &RgbImage| {
        let mut out = vec![[0f64; 3]; 256];
        for gy in 0..16 {
            for gx in 0..16 {
                let (x0, x1) = (gx * img.width / 16, (gx + 1) * img.width / 16);
                let (y0, y1) = (gy * img.height / 16, (gy + 1) * img.height / 16);
                let n = ((x1 - x0) * (y1 - y0)) as f64;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let px = &img.data[(y * img.width + x) * 3..][..3];
                        for (o, v) in out[gy * 16 + gx].iter_mut().zip(px) {
                            *o += *v as f64 / n;
                        }
                    }
                }
            }
        }
        out
    };
    let worst = grid(&a)
        .iter()
        .zip(grid(&b))
        .flat_map(|(p, q)| (0..3).map(move |c| (p[c] - q[c]).abs()))
        .fold(0f64, f64::max);
    assert!(
        worst < 5.0,
        "drag preview differs from a 768 px render by up to {worst:.2} levels in a block"
    );
}

mod inspection {
    use argus_engine::tools::{Part, Tools};
    use serde_json::{json, Value};

    fn library() -> (tempfile::TempDir, Tools) {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photos");
        std::fs::create_dir(&src).unwrap();
        let img = image::RgbImage::from_fn(1800, 500, |x, _| {
            image::Rgb([if x < 900 { 40u8 } else { 130 }, 56, 90])
        });
        img.save(src.join("sample.jpg")).unwrap();
        let tools = Tools::new(dir.path().join("sample.library"));
        tools.call("import_folder", json!({"folder":src})).unwrap();
        (dir, tools)
    }

    fn preview(t: &Tools, name: &str, args: Value) -> (Value, image::RgbImage) {
        let result = t.call(name, args).unwrap();
        let [Part::Json(info), Part::Jpeg(jpeg)] = result.as_slice() else {
            panic!("missing JPEG")
        };
        (
            info.clone(),
            image::load_from_memory(jpeg).unwrap().to_rgb8(),
        )
    }

    #[test]
    fn draft_comparison_matches_framing_at_native_detail_without_saving() {
        let (_dir, t) = library();
        let (info, img) = preview(
            &t,
            "render_photo",
            json!({"photo_id":1,"compare":true,
            "set":{"exposure":1.0, "crop.w":0.5, "crop.x":0.5},
            "region":{"x":0.0,"y":0.5,"edge":128}}),
        );
        assert_eq!(img.dimensions(), (256, 128));
        assert_eq!(info["region"]["frame_width"], 900);
        assert_eq!(info["region"]["left"], 0);
        assert_eq!(info["source"], "draft");
        assert_eq!(info["revision"], "0");
        assert_eq!(info["denoise"]["state"], "off");
        let left = img.get_pixel(64, 64)[0];
        assert!(left > 100 && img.get_pixel(192, 64)[0] > left + 10);
        assert!(matches!(
            &t.call("read_recipe", json!({"photo_id":1})).unwrap()[0],
            Part::Json(Value::Null)
        ));
        assert!(t
            .call(
                "render_photo",
                json!({"photo_id":1,"region":{"x":1.1,"y":0.1}})
            )
            .is_err());
        let (info, _) = preview(
            &t,
            "render_photo",
            json!({"photo_id":1,"compact":true,"set":{"denoise":50}}),
        );
        assert!(info.get("recipe").is_none());
        assert_eq!(info["denoise"]["state"], "unsupported");
    }

    #[test]
    fn original_saved_and_draft_share_the_requested_crop() {
        let (_dir, t) = library();
        t.call(
            "edit_recipe",
            json!({"photo_ids":[1],"set":{"exposure":-1.0}}),
        )
        .unwrap();
        let (info, img) = preview(
            &t,
            "render_photo",
            json!({
                "photo_id":1, "original":true, "compare":true, "compact":true,
                "set":{"exposure":1.0,"crop.w":0.5,"crop.x":0.5},
                "region":{"x":0.0,"y":0.5,"edge":128}
            }),
        );
        assert_eq!(img.dimensions(), (384, 128));
        assert_eq!(info["comparison"]["left"], 0);
        assert_eq!(info["comparison"]["middle"], "saved");
        assert_eq!(info["comparison"]["right"], "draft");
        let original = img.get_pixel(64, 64)[0];
        let saved = img.get_pixel(192, 64)[0];
        let draft = img.get_pixel(320, 64)[0];
        assert!(original > 100 && saved + 10 < original && original + 10 < draft);
        let (pair, pair_img) = preview(
            &t,
            "render_photo",
            json!({
                "photo_id":1,"original":true,"region":{"x":0.8,"y":0.5,"edge":128}
            }),
        );
        assert_eq!(pair_img.dimensions(), (256, 128));
        assert_eq!(pair["comparison"]["left"], 0);
        assert_eq!(pair["comparison"]["right"], "saved");
        assert_eq!(info["revision"], pair["revision"]);
    }

    #[test]
    fn inspect_export_uses_the_verified_file_even_after_another_edit() {
        let (dir, t) = library();
        let export =
            json!({"folder":dir.path().join("finished"),"long_edge":800,"shoot_folder":false});
        let request = json!({"photo_id":1,"export":export,"region":{"x":0.8,"y":0.5,"edge":80}});
        assert!(t.call("inspect_export", request.clone()).is_err());
        let mut options = export.clone();
        options["photo_ids"] = json!([1]);
        let result = t.call("export_photos", options).unwrap();
        let Part::Json(record) = &result[0] else {
            panic!()
        };
        t.call(
            "edit_recipe",
            json!({"photo_ids":[1],"set":{"exposure":-3}}),
        )
        .unwrap();
        let (info, img) = preview(&t, "inspect_export", request.clone());
        assert_eq!(img.dimensions(), (80, 80));
        assert!(img.get_pixel(40, 40)[0] > 100);
        assert_eq!(info["region"]["frame_width"], 800);
        assert_eq!(info["revision"], "0");
        assert_ne!(info["current_revision"], info["revision"]);
        assert_eq!(info["verified"], true);
        let path = record["exported"][0]["path"].as_str().unwrap();
        let mut bytes = std::fs::read(path).unwrap();
        bytes[100] ^= 1;
        std::fs::write(path, bytes).unwrap();
        assert!(t.call("inspect_export", request).is_err());
    }

    /// The Apply popover flags a Photo where a carried Layer's Mask finds nothing, by
    /// name, and leaves Layers that land (and hidden ones) alone.
    #[test]
    fn preview_names_layers_whose_mask_finds_nothing() {
        let (_dir, t) = library();
        let layer = |id: &str, mask: serde_json::Value, hidden: bool| json!({"id": id, "name": id, "mask": mask, "adjust": {"exposure": 0.5}, "hidden": hidden});
        let recipe = json!({"local": [
            layer("Glow", json!({"kind":"radial","x":0.5,"y":0.5,"rx":0.3,"ry":0.3}), false),
            layer("Nothing", json!({"kind":"brush","dots":[]}), false),
            layer("Off", json!({"kind":"brush","dots":[]}), true),
        ]});
        let args = json!({"photo_ids":[1],"long_edge":96,"change":{"kind":"recipes","recipes":{"1":recipe}}});
        let (info, _) = preview(&t, "apply_preview", args);
        assert_eq!(info["frames"][0]["missed"], json!(["Nothing"]));
    }

    #[test]
    fn preview_of_a_pasted_click_finds_the_same_person() {
        if !crate::has_bench() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photos");
        std::fs::create_dir(&src).unwrap();
        let bench = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fixtures/bench/cull/2024-08-10/photos/"
        );
        for f in ["DSC05583.jpg", "DSC05593.jpg", "DSC05576.jpg"] {
            std::fs::copy(format!("{bench}{f}"), src.join(f)).unwrap();
        }
        let t = Tools::new(dir.path().join("t.library"));
        t.call("import_folder", json!({"folder":src})).unwrap();
        let photos = t.call("list_photos", json!({})).unwrap();
        let Part::Json(list) = &photos[0] else {
            panic!()
        };
        let id = |f: &str| {
            list.as_array()
                .unwrap()
                .iter()
                .find(|p| {
                    p["file_name"].as_str().unwrap_or("").contains(f)
                        || p["path"].as_str().unwrap_or("").contains(f)
                })
                .unwrap_or_else(|| panic!("{f} in {list}"))["id"]
                .as_i64()
                .unwrap()
        };
        let (from, same, other) = (id("DSC05583"), id("DSC05593"), id("DSC05576"));
        t.call("add_mask", json!({"photo_ids":[from],"name":"Brown shirt","mask":{"kind":"select","points":[{"x":0.27,"y":0.6}]},"adjust":{"exposure":0.5}})).unwrap();
        let args = json!({"photo_ids":[same, other],"long_edge":256,"change":{"kind":"paste","from":from,"groups":["masks"]}});
        let out = t.call("apply_preview", args).unwrap();
        let Part::Json(info) = &out[0] else { panic!() };
        let missed = |id: i64| {
            info["frames"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["photo_id"] == id)
                .unwrap()
                .get("missed")
                .cloned()
                .unwrap_or(json!([]))
        };
        assert_eq!(missed(same), json!([]), "{info}");
        assert_eq!(missed(other), json!(["Brown shirt"]), "{info}");
    }

    #[test]
    fn preview_batch_separates_images_and_preserves_app_contract() {
        let (_dir, t) = library();
        let args = json!({"photo_ids":[1],"long_edge":96,"change":{"kind":"recipes","recipes":{"1":{"global":{"exposure":0.5}}}}});
        let (info, img) = preview(&t, "apply_preview", args.clone());
        assert_eq!(img.width(), 96);
        assert_eq!(info["frames"][0]["image_index"], 0);
        assert!(info["frames"][0].get("image").is_none());
        let app = argus_engine::commands::dispatch(&t, "apply_preview", args).unwrap();
        assert!(app["frames"][0]["image"]
            .as_str()
            .unwrap()
            .starts_with("data:image/jpeg;base64,"));
        assert_eq!(
            argus_engine::commands::dispatch(&t, "denoise_status", json!({"photo_id":1})).unwrap()
                ["raw"],
            false
        );
    }
}
