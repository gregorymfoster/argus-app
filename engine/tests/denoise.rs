//! AI Denoise end to end through the tool layer: saving a Denoise Amount queues the base,
//! the Queue computes it, renders blend it in by Amount, and an export that needs it makes
//! it. The model is swapped for a box blur (`ARGUS_DENOISE_FAKE`) so a full frame takes a
//! second; `denoise::tests` checks the real model. Skips without sample RAWs.

use argus_engine::compute::Compute;
use argus_engine::library::Library;
use argus_engine::tools::{Part, Tools};
use argus_engine::{denoise, jobs};
use serde_json::{json, Value};
use std::path::Path;

fn json1(tools: &Tools, name: &str, args: Value) -> Value {
    match tools.call(name, args).unwrap().remove(0) {
        Part::Json(v) => v,
        _ => panic!("{name}: expected JSON"),
    }
}

fn jpeg(tools: &Tools, photo: i64) -> image::RgbImage {
    let parts = tools
        .call(
            "render_photo",
            json!({ "photo_id": photo, "long_edge": 1024 }),
        )
        .unwrap();
    let bytes = parts
        .iter()
        .find_map(|p| match p {
            Part::Jpeg(b) => Some(b.clone()),
            _ => None,
        })
        .unwrap();
    image::load_from_memory(&bytes).unwrap().to_rgb8()
}

/// Mean absolute difference between horizontal neighbours: grain and fine detail.
fn roughness(img: &image::RgbImage) -> f64 {
    let (w, h) = img.dimensions();
    let mut sum = 0.0;
    for y in 0..h {
        for x in 1..w {
            let (a, b) = (img.get_pixel(x, y), img.get_pixel(x - 1, y));
            sum += (0..3)
                .map(|c| (a[c] as f64 - b[c] as f64).abs())
                .sum::<f64>();
        }
    }
    sum / (w as f64 * h as f64 * 3.0)
}

#[test]
fn denoise_amount_queues_the_base_and_renders_blend_it() {
    let raws = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw");
    let Some(raw) = std::fs::read_dir(&raws).ok().and_then(|d| {
        d.flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
    }) else {
        eprintln!("denoise: no fixtures/raw/*.ARW, skipping");
        return;
    };
    let _env = crate::env_lock();
    std::env::set_var("ARGUS_DENOISE_FAKE", "1");
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    std::fs::copy(&raw, card.join(raw.file_name().unwrap())).unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": card.to_str().unwrap(), "shoot_name": "2026-10-21_Denoise" }),
    );
    let id = 1;
    // The person has it open, so an Agent edit's Denoise is made straight away.
    argus_engine::commands::dispatch(&tools, "focus_photo", json!({ "photo_id": id })).unwrap();
    let plain = jpeg(&tools, id);

    // Denoise off: nothing queued.
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [id], "set": { "exposure": 0.5 } }),
    );
    let queued = |tools: &Tools| json1(tools, "list_jobs", json!({ "kind": "denoise" }));
    assert_eq!(queued(&tools).as_array().unwrap().len(), 0);

    // Turning it on queues the base; until it exists the Photo renders as before.
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [id], "set": { "denoise": 100 } }),
    );
    let jobs_now = queued(&tools);
    assert_eq!(jobs_now.as_array().unwrap().len(), 1, "{jobs_now}");
    let lib = Library::open(tools.library()).unwrap();
    let photo = lib.photo(id).unwrap().unwrap();
    assert!(denoise::ready(&photo).is_none());
    let before = jpeg(&tools, id);
    let status = |tools: &Tools| {
        argus_engine::commands::dispatch(tools, "denoise_status", json!({ "photo_id": id }))
            .unwrap()
    };
    let s = status(&tools);
    assert_eq!(
        (s["raw"].as_bool(), s["ready"].as_bool()),
        (Some(true), Some(false)),
        "{s}"
    );
    assert_eq!(s["job"]["status"], "queued", "{s}");

    jobs::drain(&tools, Compute::Full).unwrap();
    let done = queued(&tools);
    assert_eq!(done[0]["status"], "done", "{done}");
    // The job says where the model ran and how long each stage took, so a slow Denoise
    // on the Mac can be told apart: the CPU after a Core ML stall, or a busy Mac.
    let made = &done[0]["result"]["made"];
    assert!(
        matches!(made["backend"].as_str(), Some("cpu" | "coreml"))
            && made["fell_back"] == false
            && made["tiles"].as_u64() > Some(0)
            && ["decode_s", "model_s", "save_s"]
                .iter()
                .all(|k| made[k].as_f64().is_some_and(|v| v >= 0.0)),
        "{done}"
    );
    let file = denoise::ready(&photo).expect("base written");
    let s = status(&tools);
    assert_eq!(
        (s["ready"].as_bool(), &s["job"]),
        (Some(true), &Value::Null),
        "{s}"
    );
    // Canonical on both sides: macOS temp dirs live behind the /var -> /private/var link.
    let cache = tmp
        .path()
        .canonicalize()
        .unwrap()
        .join("Argus.library/cache/denoise");
    assert!(file.canonicalize().unwrap().starts_with(&cache), "{file:?}");

    let full = jpeg(&tools, id);
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [id], "set": { "denoise": 50 } }),
    );
    let half = jpeg(&tools, id);
    let (r0, r50, r100) = (roughness(&before), roughness(&half), roughness(&full));
    eprintln!(
        "roughness: off {r0:.2}, 50 {r50:.2}, 100 {r100:.2} (plain {:.2})",
        roughness(&plain)
    );
    assert!(r100 < r50 && r50 < r0, "{r0} {r50} {r100}");
    assert_eq!(
        queued(&tools).as_array().unwrap().len(),
        1,
        "base exists: no new job"
    );

    // Clear cache drops the base; an export that needs it makes it, uses it and drops it
    // again (a whole exported Shoot would otherwise fill the disk).
    json1(&tools, "clear_cache", json!({}));
    assert!(denoise::ready(&photo).is_none());
    let export = |folder: &str| -> image::RgbImage {
        let out = tmp.path().join(folder);
        let r = json1(
            &tools,
            "export_photos",
            json!({ "photo_ids": [id], "folder": out.to_str().unwrap(), "long_edge": 800 }),
        );
        let file = r["exported"][0]["path"]
            .as_str()
            .unwrap_or_else(|| panic!("{r}"));
        image::open(file).unwrap().to_rgb8()
    };
    let denoised = export("out");
    assert!(
        denoise::ready(&photo).is_none(),
        "the export's own base stays out of the cache"
    );
    // An 800 px export runs the model on the 800 px image it renders, not the full frame
    // (2026-12-21: a 2048 px export of a 61 MP frame made all 1,080 tiles for ~54 needed).
    match denoise::for_export(&photo, Some(800)).unwrap() {
        denoise::ForExport::Held(h) => assert_eq!(h.long_edge(), 800),
        denoise::ForExport::File(f) => panic!("no base was cached, yet it used {f:?}"),
    }
    // With a full-size base cached, the export reads it instead (shrunk to 800 px). The
    // fake model is a fixed-radius blur, so the two pictures aren't compared here; the real
    // model's quality on a shrunk image is `view_size_base_quality`'s.
    denoise::compute(&photo, &|_, _| {}).unwrap();
    assert!(matches!(
        denoise::for_export(&photo, Some(800)).unwrap(),
        denoise::ForExport::File(_)
    ));
    assert_eq!(export("out-cached").dimensions(), denoised.dimensions());
    assert!(denoise::ready(&photo).is_some(), "an existing base is kept");
    json1(&tools, "clear_cache", json!({}));
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [id], "set": { "denoise": 0 } }),
    );
    let plain = export("out-plain");
    assert!(
        roughness(&denoised) < roughness(&plain),
        "the export was denoised: {} vs {}",
        roughness(&denoised),
        roughness(&plain)
    );
}

/// Auto Denoise: AI edits (here Auto) give a noisy RAW the Amount its measured noise calls
/// for and leave a clean one alone; the base waits until the person opens the Photo; and a
/// Denoise someone set is never overridden.
#[test]
fn auto_sets_denoise_from_the_raws_own_noise() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw-a7rv");
    // DSC08006: a dim room at high ISO; DSC07856: a bright, clean frame.
    let (noisy, clean) = (dir.join("DSC08006.ARW"), dir.join("DSC07856.ARW"));
    if !noisy.is_file() || !clean.is_file() {
        eprintln!("auto denoise: needs fixtures/raw-a7rv DSC08006 and DSC07856, skipping");
        return;
    }
    let _env = crate::env_lock();
    std::env::set_var("ARGUS_DENOISE_FAKE", "1");
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    for f in [&noisy, &clean] {
        std::fs::copy(f, card.join(f.file_name().unwrap())).unwrap();
    }
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": card.to_str().unwrap(), "shoot_name": "2026-11-01_Auto-Denoise" }),
    );
    let lib = Library::open(tools.library()).unwrap();
    let photos = lib.list_photos(&Default::default()).unwrap();
    let id = |name: &str| photos.iter().find(|p| p.file_name == name).unwrap().id;
    let (n, c) = (id("DSC08006.ARW"), id("DSC07856.ARW"));
    drop(lib);
    let denoise_of = |photo: i64| -> Option<f64> {
        let lib = Library::open(tools.library()).unwrap();
        let r = lib.read_recipe(photo).unwrap()?;
        r.recipe["global"]["denoise"].as_f64()
    };

    json1(&tools, "auto_edit", json!({ "photo_ids": [n, c] }));
    let amount = denoise_of(n).expect("the noisy frame got Denoise");
    assert!((25.0..=50.0).contains(&amount), "{amount}");
    assert_eq!(denoise_of(c), None, "the clean frame was left alone");
    let status = |photo: i64| -> Value {
        argus_engine::commands::dispatch(&tools, "denoise_status", json!({ "photo_id": photo }))
            .unwrap()
    };
    assert!(
        status(n)["job"].is_null(),
        "no base until it is opened: {}",
        status(n)
    );
    argus_engine::commands::dispatch(
        &tools,
        "focus_photo",
        json!({ "photo_id": n, "next_ids": [c] }),
    )
    .unwrap();
    assert!(
        status(n)["job"].is_object(),
        "opening it queued the base: {}",
        status(n)
    );
    assert!(
        status(c)["job"].is_null(),
        "the clean frame has nothing to build"
    );

    // Someone turns it off; Auto again keeps their 0.
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [n], "set": { "denoise": 0 } }),
    );
    json1(&tools, "auto_edit", json!({ "photo_ids": [n] }));
    assert_eq!(denoise_of(n), Some(0.0));
}

/// Picks get their Denoise base made ahead of time (lowest priority, so only while the Mac is
/// idle), but only when the frame is noisy; opening a Photo raises its queued precompute.
#[test]
fn picks_get_their_base_precomputed_when_noisy() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw-a7rv");
    let (noisy, clean) = (dir.join("DSC08006.ARW"), dir.join("DSC07856.ARW"));
    if !noisy.is_file() || !clean.is_file() {
        eprintln!("precompute: needs fixtures/raw-a7rv DSC08006 and DSC07856, skipping");
        return;
    }
    let _env = crate::env_lock();
    std::env::set_var("ARGUS_DENOISE_FAKE", "1");
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    for f in [&noisy, &clean] {
        std::fs::copy(f, card.join(f.file_name().unwrap())).unwrap();
    }
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": card.to_str().unwrap(), "shoot_name": "2026-11-02_Precompute" }),
    );
    let lib = Library::open(tools.library()).unwrap();
    let photos = lib.list_photos(&Default::default()).unwrap();
    let photo = |name: &str| photos.iter().find(|p| p.file_name == name).unwrap().clone();
    let (n, c) = (photo("DSC08006.ARW"), photo("DSC07856.ARW"));
    drop(lib);
    // Let import's own background work finish first, so only the Picks' jobs are new.
    jobs::drain(&tools, Compute::Gentle).unwrap();
    json1(
        &tools,
        "set_verdict",
        json!({ "photo_ids": [n.id, c.id], "verdict": "pick", "as": "person" }),
    );
    let queued = json1(&tools, "list_jobs", json!({ "kind": "denoise" }));
    let queued = queued.as_array().unwrap();
    assert_eq!(queued.len(), 2, "{queued:?}");
    assert!(
        queued
            .iter()
            .all(|j| j["priority"] == denoise::PRIORITY_PRECOMPUTE_PICK),
        "{queued:?}"
    );
    // Opening the noisy one puts its base first.
    argus_engine::commands::dispatch(&tools, "focus_photo", json!({ "photo_id": n.id })).unwrap();
    let raised = json1(&tools, "list_jobs", json!({ "kind": "denoise" }));
    assert!(
        raised
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["args"]["photo_id"] == n.id && j["priority"] == jobs::PRIORITY_FOCUS),
        "{raised}"
    );
    jobs::drain(&tools, Compute::Gentle).unwrap();
    assert!(
        denoise::ready(&n).is_some(),
        "the noisy Pick's base was made"
    );
    assert!(denoise::ready(&c).is_none(), "the clean Pick was skipped");
}

/// An AI app's Draft asks for Denoise on a Photo nobody has open: the base is made for its
/// next look, without waiting for an idle Mac, though the saved edit has none and the Photo
/// isn't a Pick.
#[test]
fn an_ai_apps_look_gets_its_denoise_made() {
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw-a7rv/DSC07856.ARW");
    if !raw.is_file() {
        eprintln!("looked at: needs fixtures/raw-a7rv DSC07856, skipping");
        return;
    }
    let _env = crate::env_lock();
    std::env::set_var("ARGUS_DENOISE_FAKE", "1");
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    std::fs::copy(&raw, card.join("DSC07856.ARW")).unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": card.to_str().unwrap(), "shoot_name": "2026-12-31_Looked-At" }),
    );
    jobs::drain(&tools, Compute::Gentle).unwrap();
    json1(
        &tools,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": [1], "name": "Natural", "set": { "denoise": 34 } }] }),
    );
    let look = || {
        let v = json1(
            &tools,
            "render_proofs",
            json!({ "photo_ids": [1], "edits": ["Natural"] }),
        );
        v["cells"][0][9].as_str().unwrap().to_owned()
    };
    assert_eq!(look(), "pending");
    // Its close ups are drawn before Denoise, and the checks say so, one Photo or many.
    let one = json1(
        &tools,
        "inspect_edit",
        json!({ "photo_id": 1, "edit": "Natural" }),
    );
    assert!(one["denoise_note"].is_string(), "{one}");
    let many = json1(
        &tools,
        "inspect_edit",
        json!({ "photo_ids": [1], "edit": "Natural" }),
    );
    assert!(many["photos"][0]["denoise_note"].is_string(), "{many}");
    // Everything an idle Mac would do is held, as while the app renders one proof after another.
    let held = [&jobs::MODEL_KINDS[..], &jobs::SIDE_KINDS[..]].concat();
    while jobs::run_next_holding(&tools, Compute::Gentle, i64::MIN, &held)
        .unwrap()
        .is_some()
    {}
    assert_eq!(look(), "view");
}

/// Denoise is made at the size it is looked at (Greg, 2026-12-15): the view-size base comes
/// first (35 tiles of a 61 MP frame's 1,080) and shows the Amount at once; a zoom past it
/// brings the half-size base and, past half size, the full one. The Edit view at Fit keeps
/// rendering from the view-size base throughout.
#[test]
fn the_view_size_base_comes_first_and_a_zoom_brings_the_bigger_ones() {
    let raws = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw");
    let Some(raw) = std::fs::read_dir(&raws).ok().and_then(|d| {
        d.flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
    }) else {
        eprintln!("denoise: no fixtures/raw/*.ARW, skipping");
        return;
    };
    let _env = crate::env_lock();
    std::env::set_var("ARGUS_DENOISE_FAKE", "1");
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    std::fs::copy(&raw, card.join(raw.file_name().unwrap())).unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": card.to_str().unwrap(), "shoot_name": "2026-11-27_Half-Base" }),
    );
    let id = 1;
    argus_engine::commands::dispatch(&tools, "focus_photo", json!({ "photo_id": id })).unwrap();
    // Import's own work (previews, Analyzers) out of the way first.
    jobs::drain(&tools, Compute::Full).unwrap();
    let plain = jpeg(&tools, id);
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [id], "set": { "denoise": 100 } }),
    );
    let of = |kind: &str| json1(&tools, "list_jobs", json!({ "kind": kind }));
    let first = of("denoise");
    assert_eq!(first.as_array().unwrap().len(), 1, "{first}");
    assert_eq!(first[0]["args"]["size"], "view", "{first}");
    assert_eq!(of("denoise_full").as_array().unwrap().len(), 0);

    let ran = jobs::run_next(&tools, Compute::Full).unwrap().unwrap();
    assert_eq!(ran.kind, "denoise");
    let made = &of("denoise")[0]["result"]["made"];
    assert_eq!(made["size"], "view", "{made}");
    let view_tiles = made["tiles"].as_u64().unwrap();
    assert!(
        view_tiles <= denoise::tiles(denoise::VIEW_EDGE, denoise::VIEW_EDGE) as u64,
        "{made}"
    );
    let lib = Library::open(tools.library()).unwrap();
    let photo = lib.photo(id).unwrap().unwrap();
    let (full, half, view) = (
        denoise::base_file(&photo).unwrap(),
        denoise::half_file(&photo).unwrap(),
        denoise::view_file(&photo).unwrap(),
    );
    assert!(view.is_file() && !half.is_file() && !full.is_file());
    assert_eq!(denoise::ready(&photo), Some(view.clone()));
    assert!(
        std::fs::metadata(&view).unwrap().len() > 0,
        "the view base has pixels"
    );
    // The Amount shows already, from the view base alone.
    let shown = jpeg(&tools, id);
    assert!(
        roughness(&shown) < roughness(&plain),
        "denoised from the view base: {} vs {}",
        roughness(&shown),
        roughness(&plain)
    );
    // The Edit view's own size and its Drag preview fit the base exactly.
    for edge in [denoise::VIEW_EDGE, denoise::VIEW_EDGE / 2] {
        let at = tools
            .call("render_photo", json!({ "photo_id": id, "long_edge": edge }))
            .unwrap();
        assert!(at.iter().any(|p| matches!(p, Part::Jpeg(_))), "{edge}");
    }
    // A render bigger than the view base (here full size) takes it scaled up, not an error.
    let big = tools
        .call("render_photo", json!({ "photo_id": id }))
        .unwrap();
    assert!(big.iter().any(|p| matches!(p, Part::Jpeg(_))));

    // Editing at Fit never needs more: no full-size base is queued for an open Photo
    // (2026-12-12: one on every open cost Greg's editing about a minute of GPU each).
    assert_eq!(of("denoise_full").as_array().unwrap().len(), 0);
    // A view the view base covers asks for nothing.
    tools
        .render_detail(json!({ "photo_id": id, "long_edge": 1024 }))
        .unwrap();
    let queued = |kind: &str| {
        of(kind)
            .as_array()
            .unwrap()
            .iter()
            .filter(|j| j["status"] == "queued")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(queued("denoise").is_empty() && queued("denoise_full").is_empty());
    // A zoom past it, still within half size, asks for the half-size base only.
    tools
        .render_detail(json!({ "photo_id": id, "long_edge": photo.width.max(photo.height) / 2 }))
        .unwrap();
    let stepping = queued("denoise");
    assert_eq!(stepping.len(), 1, "{stepping:?}");
    assert_eq!(stepping[0]["args"]["size"], "half", "{stepping:?}");
    assert_eq!(
        stepping[0]["priority"],
        json!(denoise::PRIORITY_FULL_OPEN),
        "{stepping:?}"
    );
    assert!(
        queued("denoise_full").is_empty(),
        "a zoom the half base covers"
    );
    let status = json1(&tools, "denoise_status", json!({ "photo_id": id }));
    assert_eq!(status["job"]["id"], stepping[0]["id"], "{status}");
    let ran = jobs::run_next(&tools, Compute::Full).unwrap().unwrap();
    assert_eq!(ran.kind, "denoise");
    assert!(half.is_file() && view.is_file() && !full.is_file());
    assert_eq!(denoise::ready(&photo), Some(half.clone()));
    assert_eq!(
        denoise::ready_for(&photo, Some(denoise::VIEW_EDGE)),
        Some(view.clone()),
        "the Edit view at Fit stays on its own base"
    );
    // A zoom past half size asks for the full one, behind the open Photo's own work.
    tools
        .render_detail(json!({ "photo_id": id, "long_edge": photo.width.max(photo.height) }))
        .unwrap();
    assert!(
        queued("denoise").is_empty(),
        "the half base is made already"
    );
    let next = of("denoise_full");
    assert_eq!(next.as_array().unwrap().len(), 1, "{next}");
    assert_eq!(next[0]["status"], "queued", "{next}");
    assert_eq!(
        next[0]["priority"],
        json!(denoise::PRIORITY_FULL_OPEN),
        "{next}"
    );
    // It runs while the person works: the hold that keeps model work for an idle Mac lets
    // the open Photo's full base through (until 2026-11-28 it waited for the idle boost).
    let ran = jobs::run_next_unblocked(
        &tools,
        Compute::Full,
        i64::MIN,
        &jobs::MODEL_KINDS,
        &[],
        &[],
        jobs::Lane::Side,
    )
    .unwrap()
    .expect("the open Photo's full base is not held");
    assert_eq!(ran.kind, "denoise_full");
    let made = &of("denoise_full")[0]["result"]["made"];
    assert_eq!(made["size"], "full", "{made}");
    assert!(
        made["tiles"].as_u64().unwrap() > 20 * view_tiles,
        "the view base took a small part of the tiles: {view_tiles} of {made}"
    );
    assert!(
        full.is_file() && !half.is_file() && view.is_file(),
        "the full base replaces the half one; the view one stays"
    );
    assert_eq!(denoise::ready(&photo), Some(full));
    assert_eq!(
        denoise::ready_for(&photo, Some(denoise::VIEW_EDGE)),
        Some(view)
    );
    assert!(roughness(&jpeg(&tools, id)) < roughness(&plain));
    // Nothing more is queued for it.
    assert!(jobs::run_next(&tools, Compute::Full).unwrap().is_none());
}

/// A base made ahead (a Pick's, a likely keeper's) is never worth minutes of every core: while
/// Core ML is out it is left unmade, and the Photo's base is made once the person opens it.
/// (2026-11-28: idle precompute fell back to the CPU and ran the app at 1000%.)
#[test]
fn a_base_made_ahead_is_left_while_core_ml_is_out() {
    let raws = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw");
    let Some(raw) = std::fs::read_dir(&raws).ok().and_then(|d| {
        d.flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
    }) else {
        eprintln!("denoise: no fixtures/raw/*.ARW, skipping");
        return;
    };
    let _env = crate::env_lock();
    std::env::set_var("ARGUS_DENOISE_FAKE", "1");
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    std::fs::copy(&raw, card.join(raw.file_name().unwrap())).unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": card.to_str().unwrap(), "shoot_name": "2026-11-28_Made-Ahead" }),
    );
    let id = 1;
    jobs::drain(&tools, Compute::Full).unwrap();
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [id], "set": { "denoise": 100 } }),
    );
    jobs::drain(&tools, Compute::Full).unwrap();
    let lib = Library::open(tools.library()).unwrap();
    let photo = lib.photo(id).unwrap().unwrap();
    drop(lib);
    assert_eq!(denoise::ready(&photo), None, "nothing made it yet");

    std::env::set_var("ARGUS_COREML_OUT", "1");
    json1(
        &tools,
        "enqueue_job",
        json!({ "kind": "denoise", "args": { "photo_id": id, "precompute": true, "keeper": true, "half": true } }),
    );
    let ran = jobs::run_next(&tools, Compute::Full).unwrap().unwrap();
    let left = json1(&tools, "list_jobs", json!({ "kind": "denoise" }));
    let result = left
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["id"] == json!(ran.id))
        .map(|j| j["result"].clone())
        .unwrap();
    assert_eq!(result["skipped"], "Core ML is busy", "{left}");
    assert_eq!(denoise::ready(&photo), None, "no base made on the CPU");
    assert!(
        jobs::run_next(&tools, Compute::Full).unwrap().is_none(),
        "and no full base queued behind it"
    );

    // The person opens the Photo: now someone waits, so it is made anyway.
    argus_engine::commands::dispatch(&tools, "focus_photo", json!({ "photo_id": id })).unwrap();
    let asked = jobs::run_next(&tools, Compute::Full);
    std::env::remove_var("ARGUS_COREML_OUT");
    assert_eq!(asked.unwrap().unwrap().kind, "denoise");
    assert!(denoise::ready(&photo).is_some(), "made for the open Photo");
}

/// A likely keeper gets only its view-size base made ahead; the full one (~78 s, ~300 MB on
/// an A7R V) waits for 1:1 or export, unless the keeper becomes a Pick (2026-11-29).
#[test]
fn a_keeper_gets_only_the_view_base_ahead_until_it_is_a_pick() {
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw-a7rv/DSC08006.ARW");
    if !raw.is_file() {
        eprintln!("keeper precompute: needs fixtures/raw-a7rv/DSC08006.ARW, skipping");
        return;
    }
    let _env = crate::env_lock();
    std::env::set_var("ARGUS_DENOISE_FAKE", "1");
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    std::fs::copy(&raw, card.join("DSC08006.ARW")).unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": card.to_str().unwrap(), "shoot_name": "2026-11-29_Keeper" }),
    );
    let id = 1;
    jobs::drain(&tools, Compute::Full).unwrap();
    let photo = Library::open(tools.library())
        .unwrap()
        .photo(id)
        .unwrap()
        .unwrap();
    // Whatever import's own work made, start from no base.
    for f in [
        denoise::file_of(&photo, denoise::Size::Full),
        denoise::half_file(&photo),
        denoise::view_file(&photo),
    ]
    .into_iter()
    .flatten()
    {
        let _ = std::fs::remove_file(f);
    }
    // What Prepare queues for a likely keeper.
    let mut lib = Library::open(tools.library()).unwrap();
    denoise::queue_keepers(&mut lib, &[id]).unwrap();
    drop(lib);
    jobs::drain(&tools, Compute::Full).unwrap();
    assert_eq!(
        denoise::ready(&photo),
        denoise::view_file(&photo),
        "the view-size base was made"
    );
    assert!(
        denoise::full_ready(&photo).is_none(),
        "no full-size base for a keeper that isn't a Pick"
    );

    json1(
        &tools,
        "set_verdict",
        json!({ "photo_ids": [id], "verdict": "pick", "as": "person" }),
    );
    jobs::drain(&tools, Compute::Full).unwrap();
    assert!(
        denoise::full_ready(&photo).is_some(),
        "made a Pick, it gets its full-size base ahead"
    );
    std::env::remove_var("ARGUS_DENOISE_FAKE");
}

/// 2x2 box average, the grid of the half-size demosaic.
fn halve(rgb: &[f32], w: usize, h: usize) -> Vec<f32> {
    let (ow, oh) = (w / 2, h / 2);
    let mut out = vec![0f32; ow * oh * 3];
    for y in 0..oh {
        for x in 0..ow {
            for c in 0..3 {
                let at = |yy: usize, xx: usize| rgb[(yy * w + xx) * 3 + c];
                out[(y * ow + x) * 3 + c] = (at(y * 2, x * 2)
                    + at(y * 2, x * 2 + 1)
                    + at(y * 2 + 1, x * 2)
                    + at(y * 2 + 1, x * 2 + 1))
                    * 0.25;
            }
        }
    }
    out
}

/// PSNR where the person looks: both pushed so the clean frame's mean is mid-grey, then
/// display gamma.
fn psnr(clean: &[f32], test: &[f32]) -> f64 {
    assert_eq!(clean.len(), test.len());
    let mean = clean.iter().map(|&v| v as f64).sum::<f64>() / clean.len() as f64;
    let k = 0.18 / mean.max(1e-6);
    let show = |v: f32| ((v as f64 * k).clamp(0.0, 1.0)).powf(1.0 / 2.2);
    let mse = clean
        .iter()
        .zip(test)
        .map(|(&a, &b)| (show(a) - show(b)).powi(2))
        .sum::<f64>()
        / clean.len() as f64;
    -10.0 * mse.max(1e-12).log10()
}

/// The evidence for the half-size base (2026-11-27): on a clean sample RAW darkened four
/// stops with Poisson-Gaussian noise added to its mosaic, is the real model run on the
/// half-size demosaic as good, at half size, as today's full-size run halved? And what does
/// showing it upscaled at 1:1 cost until the full base is made? Slow (the real model on the
/// CPU), so run it by hand:
/// `cargo test --profile fast --test engine denoise::half_size_base_quality -- --ignored --nocapture`
#[test]
#[ignore]
fn half_size_base_quality() {
    use argus_engine::pipeline::{
        demosaic_bilinear, normalize_demosaic_half, normalize_white_balance,
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
    let mut raws: Vec<_> = ["raw", "raw-a7rv"]
        .iter()
        .filter_map(|d| std::fs::read_dir(dir.join(d)).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
        .collect();
    raws.sort();
    const SIDE: usize = 1024;
    let quiet = |_: usize, _: usize| {};
    for (n, raw) in raws.iter().enumerate() {
        for rel in [0.12f64, 0.3] {
            let (clean, noisy) = darkened_and_noised(raw, SIDE, rel, n as u64);
            let full = |r: &argus_engine::RawPhoto| {
                demosaic_bilinear(&normalize_white_balance(r), SIDE, SIDE, r.cfa)
            };
            let (clean_full, noisy_full) = (full(&clean), full(&noisy));
            let clean_half = halve(&clean_full, SIDE, SIDE);
            let today_full = denoise::denoise(&noisy_full, SIDE, SIDE, &quiet).unwrap();
            let today_half = halve(&today_full, SIDE, SIDE);
            let (noisy_half, hw, hh) = normalize_demosaic_half(&noisy);
            let new_half = denoise::denoise(&noisy_half, hw, hh, &quiet).unwrap();
            let new_up = denoise::upscale(&new_half, hw, hh, SIDE, SIDE);
            // What a render at half size or below starts from (`Demosaiced::new`): the clean
            // frame through the same half-size demosaic.
            let (clean_quads, ..) = normalize_demosaic_half(&clean);
            println!(
                "  against the half-size demosaic of the clean frame: noisy {:.2} dB, full run halved {:.2}, half run {:.2}",
                psnr(&clean_quads, &noisy_half),
                psnr(&clean_quads, &today_half),
                psnr(&clean_quads, &new_half),
            );
            println!(
                "{} noise {rel}: at half size noisy {:.2} dB, full run halved {:.2}, half run {:.2} | at full size noisy {:.2}, full run {:.2}, half run upscaled {:.2}",
                raw.file_name().unwrap().to_string_lossy(),
                psnr(&clean_half, &halve(&noisy_full, SIDE, SIDE)),
                psnr(&clean_half, &today_half),
                psnr(&clean_half, &new_half),
                psnr(&clean_full, &noisy_full),
                psnr(&clean_full, &today_full),
                psnr(&clean_full, &new_up),
            );
        }
    }
}

/// The evidence for the view-size base (2026-12-14): shown at the Edit view's scale (a sixth
/// of the frame), is the real model run on that already-shrunk image as good as the full or
/// half base shrunk to it? Same darkened, noised crops as [`half_size_base_quality`], 1536 px
/// shown at 256. Slow (the real model on the CPU, about 2 minutes a case), so run it by hand:
/// `cargo test --profile fast --test engine denoise::view_size_base_quality -- --ignored --nocapture`
#[test]
#[ignore]
fn view_size_base_quality() {
    use argus_engine::pipeline::{
        demosaic_bilinear, normalize_demosaic_half, normalize_white_balance, resize_area,
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
    let mut raws: Vec<_> = ["raw", "raw-a7rv"]
        .iter()
        .filter_map(|d| std::fs::read_dir(dir.join(d)).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
        .collect();
    raws.sort();
    const SIDE: usize = 1536;
    const SMALL: usize = 256;
    let quiet = |_: usize, _: usize| {};
    for (n, raw) in raws.iter().enumerate() {
        for rel in [0.12f64, 0.3] {
            let (clean, noisy) = darkened_and_noised(raw, SIDE, rel, n as u64);
            // What the Edit view starts from: the half-size demosaic, area-resized.
            let small = |rgb: &[f32], w: usize, h: usize| resize_area(rgb, w, h, SMALL).0;
            let (clean_half, hw, hh) = normalize_demosaic_half(&clean);
            let clean_small = small(&clean_half, hw, hh);
            let (noisy_half, ..) = normalize_demosaic_half(&noisy);
            let noisy_small = small(&noisy_half, hw, hh);
            let noisy_full =
                demosaic_bilinear(&normalize_white_balance(&noisy), SIDE, SIDE, noisy.cfa);
            let full_run = denoise::denoise(&noisy_full, SIDE, SIDE, &quiet).unwrap();
            let half_run = denoise::denoise(&noisy_half, hw, hh, &quiet).unwrap();
            let view_run = denoise::denoise(&noisy_small, SMALL, SMALL, &quiet).unwrap();
            println!(
                "{} noise {rel}: at view size noisy {:.2} dB, full base {:.2} ({} tiles), half base {:.2} ({} tiles), view-size base {:.2} ({} tiles)",
                raw.file_name().unwrap().to_string_lossy(),
                psnr(&clean_small, &noisy_small),
                psnr(&clean_small, &small(&full_run, SIDE, SIDE)),
                denoise::tiles(SIDE, SIDE),
                psnr(&clean_small, &small(&half_run, hw, hh)),
                denoise::tiles(hw, hh),
                psnr(&clean_small, &view_run),
                denoise::tiles(SMALL, SMALL),
            );
        }
    }
}

/// A sample RAW's centre `side` px crop four stops darker, like a party frame, and the same
/// with sensor noise added to its mosaic: variance a*s + b (s = 0..1 of white), `rel` of the
/// signal at the crop's median green (Auto Denoise's 0.12 is a room at ISO 2000, 0.3 is
/// ISO 12800). Returns (clean, noisy), both cropped.
fn darkened_and_noised(
    raw: &Path,
    side: usize,
    rel: f64,
    seed: u64,
) -> (argus_engine::RawPhoto, argus_engine::RawPhoto) {
    let mut clean = argus_engine::decode(raw).unwrap();
    // A centre crop on even sensor coordinates, so the colour pattern holds.
    let (cx, cy, cw, ch) = clean.crop;
    let x0 = (cx + (cw - side) / 2) & !1;
    let y0 = (cy + (ch - side) / 2) & !1;
    clean.crop = (x0, y0, side, side);
    let sw = clean.sensor_width;
    for y in y0..y0 + side {
        for x in x0..x0 + side {
            let q = (y & 1) * 2 + (x & 1);
            let v = &mut clean.mosaic[y * sw + x];
            *v = (clean.black[q] + (*v as f32 - clean.black[q]).max(0.0) / 16.0) as u16;
        }
    }
    let mut noisy = argus_engine::decode(raw).unwrap();
    noisy.crop = clean.crop;
    let mut greens: Vec<f32> = (y0..y0 + side)
        .step_by(2)
        .flat_map(|y| (x0..x0 + side).step_by(2).map(move |x| (y, x)))
        .map(|(y, x)| {
            let x = if clean.cfa[y & 1][x & 1] == 1 {
                x
            } else {
                x + 1
            };
            let q = (y & 1) * 2 + (x & 1);
            (clean.mosaic[y * sw + x] as f32 - clean.black[q]) / (clean.white[q] - clean.black[q])
        })
        .collect();
    greens.sort_by(f32::total_cmp);
    let median = greens[greens.len() / 2].max(1e-4) as f64;
    let a = 0.8 * rel * rel * median;
    let b = 0.2 * rel * rel * median * median;
    let mut seed = 0x2545F4914F6CDD1Du64 ^ seed;
    let mut uniform = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for y in y0..y0 + side {
        for x in x0..x0 + side {
            let q = (y & 1) * 2 + (x & 1);
            let range = (clean.white[q] - clean.black[q]) as f64;
            let s = (clean.mosaic[y * sw + x] as f64 - clean.black[q] as f64) / range;
            let g = (-2.0 * uniform().max(1e-12).ln()).sqrt()
                * (std::f64::consts::TAU * uniform()).cos();
            let v = s + g * (a * s.max(0.0) + b).sqrt();
            noisy.mosaic[y * sw + x] = (clean.black[q] as f64 + v * range)
                .round()
                .clamp(0.0, 65535.0) as u16;
        }
    }
    (clean, noisy)
}

/// Dragging a slider on a denoised Photo re-renders from memory: the base is read from disk
/// once, not on every Drag preview. Reading a base marks it recently used (its modified
/// time, for [`denoise::evict`]), and the render cache used to take that new time for a new
/// file, so every slider move decoded the ~370 MB base again (seconds per frame on a 61 MP
/// RAW, Greg 2026-12-12).
#[test]
fn slider_renders_read_the_denoise_base_once() {
    let raws = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw");
    let Some(raw) = std::fs::read_dir(&raws).ok().and_then(|d| {
        d.flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
    }) else {
        eprintln!("denoise drag: no fixtures/raw/*.ARW, skipping");
        return;
    };
    let _env = crate::env_lock();
    std::env::set_var("ARGUS_DENOISE_FAKE", "1");
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    std::fs::copy(&raw, card.join(raw.file_name().unwrap())).unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": card.to_str().unwrap(), "shoot_name": "2026-12-12_Drag" }),
    );
    let id = 1;
    argus_engine::commands::dispatch(&tools, "focus_photo", json!({ "photo_id": id })).unwrap();
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [id], "set": { "denoise": 60 } }),
    );
    jobs::drain(&tools, Compute::Full).unwrap();
    let lib = Library::open(tools.library()).unwrap();
    assert!(denoise::ready(&lib.photo(id).unwrap().unwrap()).is_some());
    let recipe = json1(&tools, "read_recipe", json!({ "photo_id": id }))["recipe"].clone();

    // What the Edit screen sends during a drag: full renders and Drag previews, each with a
    // slightly different Recipe.
    let loads = denoise::base_loads();
    let mut times = vec![];
    for (i, edge) in [1536, 768, 768, 1536, 768, 1536].into_iter().enumerate() {
        let mut r = recipe.clone();
        r["exposure"] = json!(0.1 * i as f64);
        let t = std::time::Instant::now();
        tools
            .call(
                "render_photo",
                json!({ "photo_id": id, "recipe": r, "long_edge": edge }),
            )
            .unwrap();
        times.push(format!("{edge}: {} ms", t.elapsed().as_millis()));
    }
    eprintln!("denoised drag renders: {}", times.join(", "));
    assert_eq!(
        denoise::base_loads() - loads,
        1,
        "the base is read once for the whole drag"
    );
}
