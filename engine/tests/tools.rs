//! The tool layer through its one entry point, as the Agent and MCP call it: JSON in,
//! JSON and JPEGs out, against a temp Library of generated JPEGs.

use argus_engine::cull::{ContactSheet, CullPhoto, CullResult, Provider};
use argus_engine::library::Verdict;
use argus_engine::tools::{Part, Tools};
use argus_engine::Result;
use serde_json::{json, Value};
use std::path::Path;

fn write_jpeg(path: &Path, w: u16, h: u16, seed: u8) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let data: Vec<u8> = (0..w as usize * h as usize * 3)
        .map(|i| (i as u8).wrapping_mul(seed))
        .collect();
    jpeg_encoder::Encoder::new_file(path, 90)
        .unwrap()
        .encode(&data, w, h, jpeg_encoder::ColorType::Rgb)
        .unwrap();
}

/// A Library with one imported Shoot of `n` distinct JPEGs.
fn library(n: u8) -> (tempfile::TempDir, Tools) {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("2026-10-12_tahoe");
    for i in 0..n {
        write_jpeg(&src.join(format!("p{i:02}.jpg")), 320, 240, i * 2 + 3);
    }
    let tools = Tools::new(tmp.path().join("Argus.library"));
    let r = json1(&tools, "import_folder", json!({ "folder": src }));
    assert_eq!(r["imported"], n as u64, "{r}");
    (tmp, tools)
}

fn call(tools: &Tools, name: &str, args: Value) -> Vec<Part> {
    tools
        .call(name, args)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn json1(tools: &Tools, name: &str, args: Value) -> Value {
    match call(tools, name, args).remove(0) {
        Part::Json(v) => v,
        p => panic!("{name}: expected JSON first, got {p:?}"),
    }
}

fn jpeg(part: &Part) -> image::RgbImage {
    match part {
        Part::Jpeg(b) => image::load_from_memory(b).unwrap().to_rgb8(),
        p => panic!("expected a JPEG, got {p:?}"),
    }
}

fn ids(tools: &Tools) -> Vec<i64> {
    json1(tools, "list_photos", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect()
}

#[test]
fn every_tool_has_an_object_schema_and_a_unique_name() {
    let specs = Tools::specs();
    let mut names: Vec<_> = specs.iter().map(|s| s.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), specs.len());
    for s in &specs {
        assert_eq!(s.input_schema["type"], "object", "{}", s.name);
        assert!(!s.description.is_empty());
    }
}

/// docs/mcp.md's tool table is what an MCP user reads: every tool the server offers is in it,
/// and it names no tool that is gone (7 tools were missing on 2026-12-04).
#[test]
fn the_mcp_doc_lists_every_tool_and_no_other() {
    let doc =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/mcp.md")).unwrap();
    let specs = Tools::specs();
    let missing: Vec<_> = specs
        .iter()
        .map(|s| s.name)
        .filter(|n| !doc.contains(&format!("`{n}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "add these tools to docs/mcp.md's table: {missing:?}"
    );
    let table = doc
        .split("## The tools")
        .nth(1)
        .expect("docs/mcp.md has a ## The tools table");
    let gone: Vec<_> = table
        .lines()
        .filter(|l| l.starts_with("| `"))
        .flat_map(|l| {
            l.split('|')
                .nth(1)
                .unwrap_or("")
                .split('/')
                .map(|c| c.trim().trim_matches('`').to_string())
        })
        .filter(|n| {
            !n.is_empty()
                && !n.contains('.')
                && !n.contains(' ')
                && !specs.iter().any(|s| s.name == n)
        })
        .collect();
    assert!(
        gone.is_empty(),
        "docs/mcp.md lists tools the server no longer has: {gone:?}"
    );
}

#[test]
fn list_and_preview() {
    let (_tmp, tools) = library(3);
    let shoots = json1(&tools, "list_shoots", json!(null));
    assert_eq!(shoots[0]["name"], "2026-10-12_tahoe");
    assert_eq!(shoots[0]["photos"], 3);

    let photos = json1(&tools, "list_photos", json!({ "shoot_id": 1 }));
    assert_eq!(photos.as_array().unwrap().len(), 3);
    assert_eq!(photos[0]["verdict"], "unflagged");
    assert!(
        photos[0].get("preview").is_none(),
        "no Library-internal paths"
    );

    let parts = call(
        &tools,
        "get_preview",
        json!({ "photo_id": photos[0]["id"], "long_edge": 100 }),
    );
    assert_eq!(parts.len(), 2);
    let img = jpeg(&parts[1]);
    assert_eq!((img.width(), img.height()), (100, 75));
}

#[test]
fn contact_sheet_pages_mark_every_photo_with_its_id() {
    let (_tmp, tools) = library(32);
    let parts = call(&tools, "get_contact_sheet", json!({ "shoot_id": 1 }));
    let Part::Json(info) = &parts[0] else {
        panic!()
    };
    assert_eq!(
        (info["pages"].as_u64(), info["photos_in_shoot"].as_u64()),
        (Some(2), Some(32))
    );
    assert_eq!(info["photos"].as_array().unwrap().len(), 30);
    assert_eq!(info["photos"][0]["photo_id"], ids(&tools)[0]);
    let sheet = jpeg(&parts[1]);
    assert_eq!((sheet.width(), sheet.height()), (6 * 256, 5 * 256));
    // The tag in a cell's corner is the Photo's id, whatever its place on the sheet: an
    // assistant that took a place for an id would edit the wrong Photo.
    let two = call(&tools, "get_contact_sheet", json!({ "photo_ids": [12, 3] }));
    let two = jpeg(&two[1]);
    let digit = |cell: u32, place: u32| {
        let left = cell * 256 + 8 + place * 16;
        (left..left + 12).any(|x| (8..28).any(|y| two.get_pixel(x, y).0[0] > 200))
    };
    assert!(digit(0, 0) && digit(0, 1), "Photo 12 has two digits");
    assert!(digit(1, 0) && !digit(1, 1), "Photo 3 has one");

    let page2 = call(
        &tools,
        "get_contact_sheet",
        json!({ "shoot_id": 1, "page": 2 }),
    );
    let Part::Json(info2) = &page2[0] else {
        panic!()
    };
    assert_eq!(info2["photos"][0]["photo_id"], ids(&tools)[30]);
    assert_eq!(jpeg(&page2[1]).width(), 2 * 256);

    let err = tools
        .call("get_contact_sheet", json!({ "shoot_id": 1, "page": 3 }))
        .unwrap_err();
    assert!(err.0.contains("out of range"), "{err}");
}

#[test]
fn ai_verdicts_never_overwrite_the_persons_flags() {
    let (_tmp, tools) = library(3);
    let ids = ids(&tools);
    json1(
        &tools,
        "set_verdict",
        json!({ "photo_ids": [ids[0]], "verdict": "pick", "as": "person" }),
    );
    let r = json1(
        &tools,
        "set_verdict",
        json!({ "photo_ids": ids, "verdict": "reject", "reason": "soft focus" }),
    );
    assert_eq!(r["changed"], json!([ids[1], ids[2]]));
    assert_eq!(r["kept_person_verdicts"], json!([ids[0]]));

    let picks = json1(&tools, "list_photos", json!({ "verdict": "pick" }));
    assert_eq!(picks[0]["id"], ids[0]);
    let rejects = json1(&tools, "list_photos", json!({ "verdict": "reject" }));
    assert_eq!(rejects[0]["reason"], "soft focus");
    assert_eq!(rejects[0]["verdict_by"], "ai");
}

#[test]
fn stacks_round_trip_best_first() {
    let (_tmp, tools) = library(4);
    let ids = ids(&tools);
    let r = json1(
        &tools,
        "set_stacks",
        json!({ "shoot_id": 1, "stacks": [[ids[2], ids[1]], [ids[3]]] }),
    );
    assert_eq!(r, json!([[ids[2], ids[1]]]), "singletons are dropped");
    assert_eq!(json1(&tools, "list_stacks", json!({ "shoot_id": 1 })), r);
}

struct Fake;
impl Provider for Fake {
    fn cull(&self, sheet: &ContactSheet) -> Result<CullResult> {
        Ok(CullResult {
            summary: "fake".into(),
            photos: sheet
                .photos
                .iter()
                .map(|p| CullPhoto {
                    n: p.n,
                    verdict: if p.n == 1 {
                        Verdict::Pick
                    } else {
                        Verdict::Reject
                    },
                    reason: "fake".into(),
                    stack: Some(1),
                    rank: Some(p.n as u32),
                    stars: Some(if p.n == 1 { 4 } else { 1 }),
                    best: (p.n == 1).then_some(1),
                })
                .collect(),
        })
    }
}

#[test]
fn cull_shoot_checks_with_the_rules_by_default_and_asks_no_model() {
    let (_tmp, tools) = library(3);
    let tools = tools.with_providers(|name, _| panic!("asked the model {name:?}"));
    let r = json1(&tools, "cull_shoot", json!({ "provider": "ollama" }));
    assert_eq!(r["picks"].as_u64(), Some(0), "the rules never pick");
    assert_eq!(
        r["rated"].as_u64(),
        Some(3),
        "Taste still rates every Photo"
    );
}

#[test]
fn cull_shoot_defaults_to_the_newest_shoot_and_passes_provider_choice() {
    // ARGUS_CULL_ASK changes what every cull in the process asks.
    let test = "tools::cull_shoot_defaults_to_the_newest_shoot_and_passes_provider_choice";
    crate::alone(test, || {
        let (_tmp, tools) = library(3);
        let tools = tools.with_providers(|name, compute| {
            assert_eq!(name, Some("ollama"));
            assert_eq!(compute.map(|c| format!("{c:?}")), Some("Gentle".into()));
            Ok(Box::new(Fake))
        });
        let r = json1(
            &tools,
            "cull_shoot",
            json!({ "provider": "ollama", "compute": "gentle", "check": "model" }),
        );
        // The model only sees doubtful frames, and these three are sound, so it rejects nothing.
        assert_eq!(
            (r["picks"].as_u64(), r["rejects"].as_u64()),
            (Some(0), Some(0))
        );
        std::env::set_var("ARGUS_CULL_ASK", "all");
        let r = json1(
            &tools,
            "cull_shoot",
            json!({ "provider": "ollama", "compute": "gentle", "check": "model" }),
        );
        assert_eq!(
            (
                r["picks"].as_u64(),
                r["rejects"].as_u64(),
                r["stacks"].as_u64()
            ),
            (Some(0), Some(2), Some(1))
        );
        assert_eq!(
            json1(&tools, "list_stacks", json!({ "shoot_id": 1 }))
                .as_array()
                .unwrap()[0]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    });
}

#[test]
fn stack_bursts_stacks_near_identical_frames_without_a_model() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("2026-10-12_tahoe");
    write_jpeg(&src.join("p00.jpg"), 320, 240, 3);
    // The same frame again, one pixel apart, so Import keeps both.
    let mut retry: Vec<u8> = (0..320 * 240 * 3)
        .map(|i| (i as u8).wrapping_mul(3))
        .collect();
    retry[0] ^= 0xff;
    jpeg_encoder::Encoder::new_file(src.join("p01.jpg"), 90)
        .unwrap()
        .encode(&retry, 320, 240, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"))
        .with_providers(|name, _| panic!("asked the model {name:?}"));
    json1(&tools, "import_folder", json!({ "folder": src }));
    // Both frames have the same capture time, so the list's order between them can vary.
    let mut ids = ids(&tools);
    ids.sort();

    let stacks = json1(&tools, "stack_bursts", json!({ "shoot_id": 1 }));
    let stack: Vec<i64> = serde_json::from_value(stacks[0].clone()).unwrap();
    let mut sorted = stack.clone();
    sorted.sort();
    assert_eq!(sorted, ids, "{stacks}");
    assert_eq!(
        json1(&tools, "list_stacks", json!({ "shoot_id": 1 })),
        stacks
    );
}

#[test]
fn rerate_shoot_counts_the_persons_flags_and_asks_no_model() {
    let (_tmp, tools) = library(3);
    let tools = tools.with_providers(|name, _| panic!("asked the model {name:?}"));
    let ids = ids(&tools);
    json1(
        &tools,
        "set_verdict",
        json!({ "photo_ids": [ids[0]], "verdict": "pick", "as": "person" }),
    );
    json1(
        &tools,
        "set_verdict",
        json!({ "photo_ids": [ids[1]], "verdict": "reject", "reason": "the AI's" }),
    );
    let r = json1(&tools, "rerate_shoot", json!({ "shoot_id": 1 }));
    assert_eq!(
        (&r["shoot_id"], &r["picks"], &r["rejects"], &r["learning"]),
        (&json!(1), &json!(1), &json!(0), &json!(false)),
        "only the person's flags count, and one is too few to learn from: {r}"
    );
    assert!(tools
        .call("rerate_shoot", json!({ "shoot_id": 99 }))
        .is_err());
}

#[test]
fn rank_presets_queues_one_job_per_shoot() {
    let (_tmp, tools) = library(2);
    let r = json1(&tools, "rank_presets", json!({ "shoot_id": 1 }));
    assert_eq!(r["status"], "queued", "{r}");
    assert_eq!(r["created"], true);
    let again = json1(
        &tools,
        "rank_presets",
        json!({ "shoot_id": 1, "now": true }),
    );
    assert_eq!(
        (&again["job_id"], &again["created"]),
        (&r["job_id"], &json!(false)),
        "asking again reuses the queued job"
    );
    assert!(tools
        .call("rank_presets", json!({ "shoot_id": 99 }))
        .is_err());
}

#[test]
fn recipes_version_per_photo_in_one_batch() {
    let (_tmp, tools) = library(2);
    let ids = ids(&tools);
    assert_eq!(
        json1(&tools, "read_recipe", json!({ "photo_id": ids[0] })),
        Value::Null
    );
    let recipe = json!({ "schema": 1, "global": { "exposure": 0.3 } });
    let r = json1(
        &tools,
        "write_recipe",
        json!({ "photo_ids": ids, "recipe": recipe }),
    );
    assert_eq!(r["versions"][ids[0].to_string()], 1);
    json1(
        &tools,
        "write_recipe",
        json!({ "photo_ids": [ids[0]], "recipe": { "schema": 1 } }),
    );
    let v = json1(&tools, "read_recipe", json!({ "photo_id": ids[0] }));
    assert_eq!(
        (v["version"].as_i64(), v["author"].as_str()),
        (Some(2), Some("ai"))
    );
    assert_eq!(
        json1(&tools, "read_recipe", json!({ "photo_id": ids[1] }))["recipe"]["global"],
        recipe["global"]
    );
    // A setting outside `global` is a mistake a model can fix, not something to keep silently.
    let err = tools
        .call(
            "write_recipe",
            json!({ "photo_ids": [ids[0]], "recipe": { "exposure": 0.3 } }),
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("global"), "{err}");
}

fn luma(img: &image::RgbImage) -> f64 {
    let p = img.as_raw();
    p.chunks(3)
        .map(|c| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64)
        .sum::<f64>()
        / (p.len() / 3) as f64
}

#[test]
fn auto_edit_sets_lightrooms_auto_sliders_as_one_undoable_batch() {
    let (_tmp, tools) = library(3);
    let ids = ids(&tools);
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [ids[0]], "set": { "saturation": 15, "exposure": 2.0 } }),
    );
    let r = json1(&tools, "auto_edit", json!({ "shoot_id": 1 }));
    assert_eq!(r["photos"].as_object().unwrap().len(), 3, "{r}");
    let g = &json1(&tools, "read_recipe", json!({ "photo_id": ids[0] }))["recipe"]["global"];
    // Auto replaces its own sliders (the +2 EV) and keeps the rest.
    assert_eq!(g["saturation"], 15.0, "{g}");
    assert!(g["exposure"].as_f64().unwrap_or(0.0) < 2.0, "{g}");
    // Auto twice gives the same answer.
    let again = json1(&tools, "auto_edit", json!({ "photo_ids": [ids[0]] }));
    assert_eq!(again["photos"][ids[0].to_string()]["global"], *g);
    // The whole Shoot's Auto undoes in one step.
    json1(
        &tools,
        "undo_batch",
        json!({ "batch_id": again["batch_id"] }),
    );
    json1(&tools, "undo_batch", json!({ "batch_id": r["batch_id"] }));
    let g = &json1(&tools, "read_recipe", json!({ "photo_id": ids[0] }))["recipe"]["global"];
    assert_eq!(g["exposure"], 2.0, "{g}");
    assert!(tools.call("auto_edit", json!({})).is_err());
}

#[test]
fn every_lightroom_panel_renders_through_the_tools() {
    let (_tmp, tools) = library(1);
    let id = ids(&tools)[0];
    let plain = jpeg(&call(&tools, "render_photo", json!({ "photo_id": id }))[1]);
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [id], "set": {
            "curve.rgb": [[0, 30], [255, 255]], "grading.shadows.hue": 220,
            "grading.shadows.sat": 40, "calibration.blue.sat": 30, "clarity": 40,
            "dehaze": 20, "vignette": -50, "grain": 30, "sharpen": 60 } }),
    );
    let v = json1(&tools, "read_recipe", json!({ "photo_id": id }));
    assert_eq!(
        v["recipe"]["global"]["curve"]["rgb"],
        json!([[0.0, 30.0], [255.0, 255.0]])
    );
    assert_eq!(v["recipe"]["global"]["clarity"], 40.0);
    let edited = jpeg(&call(&tools, "render_photo", json!({ "photo_id": id }))[1]);
    assert_eq!(edited.dimensions(), plain.dimensions());
    let diff: f64 = plain
        .pixels()
        .zip(edited.pixels())
        .map(|(a, b)| (a[2] as f64 - b[2] as f64).abs())
        .sum::<f64>()
        / (plain.width() * plain.height()) as f64;
    assert!(diff > 3.0, "the settings show in the render: {diff}");
}

#[test]
fn white_balance_presets_and_eyedropper() {
    let (_tmp, tools) = library(1);
    let id = ids(&tools)[0];
    let wb = |args: serde_json::Value| json1(&tools, "white_balance", args);
    let auto = wb(json!({ "photo_ids": [id], "preset": "auto", "dry_run": true }));
    assert!(auto["photos"][id.to_string()]["temp"].is_number());
    let picked = wb(json!({ "photo_ids": [id], "at": { "x": 0.5, "y": 0.5 } }));
    let temp = picked["photos"][id.to_string()]["temp"].clone();
    let v = json1(&tools, "read_recipe", json!({ "photo_id": id }));
    assert_eq!(v["recipe"]["global"]["temp"], temp);
    wb(json!({ "photo_ids": [id], "preset": "as_shot" }));
    let v = json1(&tools, "read_recipe", json!({ "photo_id": id }));
    assert!(v["recipe"]["global"]["temp"].is_null());
    // The fixtures are JPEGs: Kelvin presets need a RAW.
    let err = tools
        .call(
            "white_balance",
            json!({ "photo_ids": [id], "preset": "tungsten" }),
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("RAW"), "{err}");
}

#[test]
fn edit_recipe_changes_settings_and_render_shows_them() {
    let (tmp, tools) = library(2);
    let ids = ids(&tools);
    let before = jpeg(&call(&tools, "render_photo", json!({ "photo_id": ids[0] }))[1]);
    let r = json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": ids, "set": { "exposure": 0.5, "hsl.blue.sat": -20 } }),
    );
    assert_eq!(r["photos"][ids[0].to_string()]["version"], 1);
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [ids[0]], "set": { "exposure": 0.5 }, "relative": true }),
    );
    let v = json1(&tools, "read_recipe", json!({ "photo_id": ids[0] }));
    assert_eq!(v["recipe"]["global"]["exposure"], 1.0);
    assert_eq!(v["recipe"]["global"]["hsl"]["blue"]["sat"], -20.0);
    let after = jpeg(&call(&tools, "render_photo", json!({ "photo_id": ids[0] }))[1]);
    assert!(luma(&after) > luma(&before) + 10.0);
    // A draft Recipe renders without being saved.
    let draft = call(
        &tools,
        "render_photo",
        json!({ "photo_id": ids[1], "recipe": { "global": { "exposure": -2.0 } } }),
    );
    assert!(luma(&jpeg(&draft[1])) < luma(&before));
    let v1 = json1(&tools, "read_recipe", json!({ "photo_id": ids[1] }));
    assert_eq!(v1["version"], 1);
    let err = tools
        .call(
            "edit_recipe",
            json!({ "photo_ids": [ids[0]], "set": { "clarty": 10 } }),
        )
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("highlights") && err.contains("clarity"),
        "{err}"
    );

    let out = tmp.path().join("2026-10-18_export");
    let e = json1(
        &tools,
        "export_photos",
        json!({ "photo_ids": [ids[0], ids[0]], "folder": out, "long_edge": 200 }),
    );
    let paths: Vec<&str> = e["exported"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["path"].as_str().unwrap())
        .collect();
    assert!(
        paths[0].ends_with("/2026-10-12_tahoe_p00.jpg")
            && paths[1].ends_with("/2026-10-12_tahoe_p00-2.jpg"),
        "{paths:?}"
    );
    let img = image::open(paths[0]).unwrap().to_rgb8();
    assert_eq!(img.width().max(img.height()), 200);
}

#[test]
fn mistakes_come_back_as_messages_a_model_can_act_on() {
    let (_tmp, tools) = library(1);
    for (name, args, want) in [
        ("nope", json!({}), "unknown tool"),
        ("get_preview", json!({}), "missing field `photo_id`"),
        (
            "get_preview",
            json!({ "photo_id": 1, "size": 9 }),
            "unknown field `size`",
        ),
        (
            "get_preview",
            json!({ "photo_id": 99 }),
            "no Photo with id 99",
        ),
        (
            "set_verdict",
            json!({ "photo_ids": [99], "verdict": "pick" }),
            "no Photo with id 99",
        ),
        (
            "set_verdict",
            json!({ "photo_ids": [1], "verdict": "maybe" }),
            "unknown variant",
        ),
        (
            "write_recipe",
            json!({ "photo_ids": [1], "recipe": 3 }),
            "JSON object",
        ),
        (
            "list_stacks",
            json!({ "shoot_id": 7 }),
            "no Shoot with id 7",
        ),
        (
            "cull_shoot",
            json!({ "provider": "gpt", "check": "model" }),
            "unknown provider",
        ),
    ] {
        let e = tools.call(name, args).unwrap_err();
        assert!(e.0.contains(want), "{name}: {e}");
    }
}

#[test]
fn import_can_auto_tone_and_queue_the_cull() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("card");
    for i in 0..2 {
        write_jpeg(&src.join(format!("p{i}.jpg")), 320, 240, i * 5 + 7);
    }
    let tools = Tools::new(tmp.path().join("Argus.library"));
    let r = json1(
        &tools,
        "import_folder",
        json!({ "folder": src, "auto": true, "cull": true }),
    );
    assert_eq!(r["imported"], 2, "{r}");
    for id in ids(&tools) {
        let rec = json1(&tools, "read_recipe", json!({ "photo_id": id }));
        let global = rec["recipe"]["global"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert!(
            global
                .values()
                .any(|v| v.as_f64().is_some_and(|x| x != 0.0)),
            "Auto left Photo {id} untouched: {rec}"
        );
    }
    let queued = json1(&tools, "list_jobs", json!({ "status": "queued" }));
    let kinds: Vec<&str> = queued
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|j| j["kind"].as_str())
        .collect();
    assert!(
        // The cull's rules run at once (check_shoot); a model cull would be cull_shoot.
        kinds.contains(&"check_shoot") && kinds.contains(&"suggest_shoot"),
        "{kinds:?}"
    );
}

/// Lightroom's Create Preset: the person's own Presets are saved from a Photo, set rather
/// than add, reset the rest of their groups, scale with Amount and replace a built-in Look.
#[test]
fn your_own_presets_save_apply_and_go() {
    let (_tmp, tools) = library(2);
    let ids = ids(&tools);
    let (a, b) = (ids[0], ids[1]);
    let write = |id: i64, global: Value| {
        json1(
            &tools,
            "write_recipe",
            json!({ "photo_ids": [id], "recipe": { "schema": 1, "global": global } }),
        );
    };
    write(
        a,
        json!({ "exposure": 0.7, "contrast": 20, "clarity": 15, "temp": 10 }),
    );
    write(
        b,
        json!({ "exposure": -0.3, "shadows": 40, "temp": -5, "texture": 10 }),
    );
    let global = |id: i64| {
        json1(&tools, "read_recipe", json!({ "photo_id": id }))["recipe"]["global"].clone()
    };
    let num = |g: &Value, k: &str| g[k].as_f64().unwrap_or(0.0);

    let saved = json1(
        &tools,
        "save_preset",
        json!({ "name": "Tahoe light", "photo_id": a, "groups": ["light", "effects"] }),
    );
    let id = saved["id"].as_str().unwrap().to_string();
    assert_eq!(id, "yours-tahoe-light");
    let list = json1(&tools, "list_presets", json!({}));
    assert_eq!(list["groups"][0], "Yours");
    assert_eq!(list["presets"][0]["id"], id.as_str());
    assert_eq!(list["presets"][0]["settings"], json!(["light", "effects"]));

    json1(
        &tools,
        "apply_preset",
        json!({ "photo_ids": [b], "preset": id }),
    );
    let g = global(b);
    assert_eq!(
        (num(&g, "exposure"), num(&g, "contrast"), num(&g, "clarity")),
        (0.7, 20.0, 15.0)
    );
    assert_eq!(
        (num(&g, "shadows"), num(&g, "texture")),
        (0.0, 0.0),
        "the rest of its groups goes to neutral"
    );
    assert_eq!(num(&g, "temp"), -5.0, "White balance wasn't in it");

    json1(
        &tools,
        "apply_preset",
        json!({ "photo_ids": [b], "preset": id, "amount": 50 }),
    );
    let g = global(b);
    assert_eq!(
        (num(&g, "exposure"), num(&g, "shadows")),
        (0.2, 20.0),
        "Amount moves from the Photo's value toward the Preset's"
    );

    json1(
        &tools,
        "apply_preset",
        json!({ "photo_ids": [b], "preset": "natural" }),
    );
    let r = json1(&tools, "read_recipe", json!({ "photo_id": b }))["recipe"].clone();
    assert_eq!(
        r["presets"].as_array().unwrap().len(),
        1,
        "a built-in Look replaces it: {r}"
    );
    assert_eq!(num(&r["global"], "texture"), 10.0, "and it came off first");

    let dup = tools
        .call(
            "save_preset",
            json!({ "name": "tahoe LIGHT", "photo_id": b }),
        )
        .unwrap_err();
    assert!(dup.to_string().contains("already"), "{dup}");
    let renamed = json1(&tools, "save_preset", json!({ "id": id, "name": "Lake" }));
    assert_eq!(
        (renamed["id"].as_str(), renamed["name"].as_str()),
        (Some(id.as_str()), Some("Lake"))
    );
    json1(&tools, "delete_preset", json!({ "id": id }));
    let list = json1(&tools, "list_presets", json!({}));
    assert_ne!(list["groups"][0], "Yours");
    assert!(tools
        .call("apply_preset", json!({ "photo_ids": [b], "preset": id }))
        .is_err());
}

/// A bright frame with a band of near black along the bottom: shadows Auto should open.
fn write_dark_band(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (w, h) = (320u16, 240u16);
    let mut data = Vec::with_capacity(w as usize * h as usize * 3);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let v = if y > 200 {
                (x % 7) as u8 + 2
            } else {
                (110 + (x + y) % 90) as u8
            };
            data.extend([v, v, v.saturating_sub(6)]);
        }
    }
    jpeg_encoder::Encoder::new_file(path, 92)
        .unwrap()
        .encode(&data, w, h, jpeg_encoder::ColorType::Rgb)
        .unwrap();
}

fn fixes_on(tools: &Tools, id: i64) -> Vec<(String, f64)> {
    let r = json1(tools, "read_recipe", json!({ "photo_id": id }))["recipe"].clone();
    r["presets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|p| p["id"].as_str().unwrap().starts_with("fix-"))
        .map(|p| {
            (
                p["id"].as_str().unwrap().to_string(),
                p["amount"].as_f64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn auto_adds_gentle_quick_fixes_where_they_fit_and_keeps_yours() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("2026-11-02_fixes");
    write_dark_band(&src.join("band.jpg"));
    write_jpeg(&src.join("plain.jpg"), 320, 240, 5);
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(&tools, "import_folder", json!({ "folder": src }));
    let photos = json1(&tools, "list_photos", json!({}));
    let id = |name: &str| {
        photos
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["file_name"] == name)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (band, plain) = (id("band.jpg"), id("plain.jpg"));

    // Off: Auto's sliders only.
    json1(
        &tools,
        "auto_edit",
        json!({ "photo_ids": [band], "fixes": false }),
    );
    assert!(fixes_on(&tools, band).is_empty());

    // On (the default): the near-black band gets Lift shadows, gently, and says so.
    let r = json1(&tools, "auto_edit", json!({ "photo_ids": [band, plain] }));
    let added = &r["photos"][band.to_string()]["fixes"];
    assert_eq!(added[0]["id"], "fix-shadows", "{r}");
    let on = fixes_on(&tools, band);
    assert_eq!(on.len(), 1, "{on:?}");
    assert!(on[0].1 < 0.75, "{on:?}");
    let g = json1(&tools, "read_recipe", json!({ "photo_id": band }))["recipe"]["global"].clone();

    // Again: the same Recipe, nothing stacked twice.
    let again = json1(&tools, "auto_edit", json!({ "photo_ids": [band] }));
    assert_eq!(again["photos"][band.to_string()]["global"], g);
    assert_eq!(again["photos"][band.to_string()]["fixes"], json!([]));
    assert_eq!(fixes_on(&tools, band), on);

    // A fix the person put on stays at their Amount through Auto.
    json1(
        &tools,
        "apply_preset",
        json!({ "photo_ids": [plain], "preset": "fix-skin", "amount": 100 }),
    );
    json1(&tools, "auto_edit", json!({ "photo_ids": [plain] }));
    let on = fixes_on(&tools, plain);
    assert!(on.contains(&("fix-skin".to_string(), 1.0)), "{on:?}");
    let g = &json1(&tools, "read_recipe", json!({ "photo_id": plain }))["recipe"]["global"];
    assert_eq!(g["skin"], 30.0, "{g}");

    // Taking Auto's fix off by hand is one click: the Preset comes off cleanly.
    json1(
        &tools,
        "apply_preset",
        json!({ "photo_ids": [band], "preset": "fix-shadows", "remove": true }),
    );
    assert!(fixes_on(&tools, band).is_empty());
}

#[test]
fn review_handoff_is_ordered_scoped_and_guarded() {
    let (_dir, t) = library(32);
    let (_other_dir, other) = library(2);
    let mut all = ids(&t);
    all.reverse();
    let pair = &all[30..];
    let review = json1(&t, "review_selection", json!({"photo_ids":all}));
    let reference = &review["selection"];
    json1(
        &t,
        "move_photos",
        json!({"photo_ids":[pair[1]],"new_shoot_name":"Second"}),
    );
    assert_eq!(
        json1(&t, "review_selection", json!({"selection":reference}))["photo_ids"],
        json!(all)
    );
    assert!(other
        .call("review_selection", json!({"selection":reference}))
        .unwrap_err()
        .to_string()
        .contains("Library"));
    let sheet = json1(
        &t,
        "get_contact_sheet",
        json!({"selection":reference,"edited":true,"page":2}),
    );
    assert_eq!(sheet["photos"][0]["photo_id"], pair[0]);
    let selection = json1(&t, "review_selection", json!({"photo_ids":pair}));
    assert_eq!(selection["photo_ids"], json!(pair));
    let args = json!({"photo_ids":pair,"expected":selection["revisions"],"relative":true,"set":{"exposure":1.0}});
    let commit = json1(&t, "edit_recipe", args.clone());
    let stale = t.call("edit_recipe", args).unwrap_err().to_string();
    assert!(stale.contains("changed since the review"), "{stale}");
    // A Photo the review didn't cover (a paste's source, say) gets told how to fix it.
    let one = json!({pair[0].to_string(): selection["revisions"][pair[0].to_string()]});
    let unseen = t
        .call(
            "edit_recipe",
            json!({"photo_ids":pair,"expected":one,"set":{"contrast":5}}),
        )
        .unwrap_err()
        .to_string();
    assert!(
        unseen.contains("weren't in the review") && unseen.contains("review_selection"),
        "{unseen}"
    );
    assert!(t
        .call("get_contact_sheet", json!({"selection":reference}))
        .is_err());
    let edited = json1(
        &t,
        "get_contact_sheet",
        json!({"photo_ids":pair,"edited":true}),
    );
    assert_eq!(edited["photos"][0]["preview"], "edited");
    json1(
        &t,
        "edit_recipe",
        json!({"photo_ids":[pair[1]],"set":{"contrast":20}}),
    );
    assert!(t
        .call(
            "undo_batch",
            json!({"batch_id":commit["batch_id"],"expected":commit["revisions"]})
        )
        .is_err());
    assert!(t
        .call(
            "write_recipe",
            json!({"photo_ids":pair,"recipe":{},"expected":commit["revisions"]})
        )
        .is_err());
    assert_eq!(
        json1(&t, "read_recipe", json!({"photo_id":pair[0]}))["version"],
        1
    );
    let frame = json1(
        &t,
        "render_photo",
        json!({"photo_id":pair[1],"version":1,"framing_version":2}),
    );
    assert_eq!(frame["recipe"]["global"]["exposure"], 1.0);
    assert_eq!(
        json1(&t, "read_recipe", json!({"photo_id":pair[1]}))["version"],
        2
    );
}

#[test]
fn assistant_proposals_are_distinct_guarded_and_undo_together() {
    let (_dir, t) = library(3);
    let photos = ids(&t);
    let (a, b) = (photos[0], photos[1]);
    let review = || json1(&t, "review_selection", json!({"photo_ids":[a,b]}))["revisions"].clone();
    let recipe = |id| json1(&t, "read_recipe", json!({"photo_id":id}))["recipe"]["global"].clone();
    let mut request = json!({"expected":review(),"edits":[
        {"photo_id":a,"set":{"exposure":0.5},"note":"Lift shadows"},
        {"photo_id":b,"set":{"exposure":-0.3},"relative":true}]});
    let proposal = json1(&t, "propose_edits", request.clone());
    let ids = &proposal["suggestion_ids"];
    assert_eq!(ids.as_array().unwrap().len(), 2);
    assert!(recipe(a).is_null());
    json1(
        &t,
        "edit_recipe",
        json!({"photo_ids":[b],"set":{"vibrance":15}}),
    );
    assert!(t
        .call("accept_suggestion", json!({"suggestion_ids":ids}))
        .is_err());
    assert!(recipe(a).is_null(), "stale draft rolled back");
    request["apply"] = json!(true);
    assert!(t.call("propose_edits", request.clone()).is_err());
    request["expected"] = review();
    let applied = json1(&t, "propose_edits", request.clone());
    assert!(t.call("propose_edits", request).is_err());
    assert_eq!(recipe(a)["exposure"], 0.5);
    assert_eq!(recipe(b)["exposure"], -0.3);
    assert_eq!(recipe(b)["vibrance"], 15.0);
    json1(
        &t,
        "undo_batch",
        json!({"batch_id":applied["batch_id"],"expected":applied["revisions"]}),
    );
    assert_ne!(recipe(a)["exposure"], 0.5);
    assert_eq!(recipe(b)["vibrance"], 15.0);
    let staged = json1(
        &t,
        "propose_edits",
        json!({"expected":review(),"edits":[{"photo_id":a,"set":{"contrast":10}},{"photo_id":b,"set":{"contrast":22}}]}),
    );
    json1(
        &t,
        "accept_suggestion",
        json!({"suggestion_id":staged["suggestion_ids"][0]}),
    );
    assert_eq!(recipe(a)["contrast"], 10.0);
    assert_ne!(recipe(b)["contrast"], 22.0);
}

#[test]
fn assistant_review_tracks_flags_and_guards_the_export_until_frozen() {
    let (dir, t) = library(4);
    let photos = ids(&t);
    let pair = &photos[..2];
    let flag = |ids: &[i64], verdict: &str| {
        json1(
            &t,
            "set_verdict",
            json!({"photo_ids":ids,"verdict":verdict,"as":"person"}),
        )
    };
    flag(pair, "pick");
    let old = json1(&t, "review_selection", json!({"photo_ids":pair}));
    let opts = json!({"folder":dir.path().join("output")});
    let plan = json!({"photo_ids":pair,"expected":old["revisions"],"export":opts});
    flag(&photos[1..2], "reject");
    assert!(t
        .call("review_selection", json!({"selection":old["selection"]}))
        .is_err());
    assert!(t.call("export_plan", plan.clone()).is_err());
    let start = |args: Value| t.call("start_run", json!({"kind":"export","args":args}));
    assert!(start(plan.clone()).is_err());
    assert!(t
        .call(
            "export_photos",
            json!({"photo_ids":pair,"folder":dir.path()})
        )
        .is_err());
    let mut intentional = plan.clone();
    intentional["allow_rejected"] = json!(true);
    assert_eq!(
        json1(&t, "export_plan", intentional)["changes"],
        json!(pair)
    );

    flag(&photos[1..2], "pick");
    let all = json1(&t, "review_selection", json!({"picks_of":1}));
    assert_eq!(all["photo_ids"], json!(pair));
    let reopened = json1(
        &t,
        "review_selection",
        json!({"selection":all["selection"]}),
    );
    assert_eq!(reopened["picks_of"], 1);
    let mut approved = plan;
    approved["picks_of"] = json!(1);
    flag(&photos[2..3], "pick");
    assert!(t
        .call("get_contact_sheet", json!({"selection":all["selection"]}))
        .is_err());
    flag(&photos[1..2], "unflagged");
    let err = start(approved.clone()).unwrap_err().0;
    assert!(
        err.contains(&format!("added [{}]", photos[2]))
            && err.contains(&format!("removed [{}]", photos[1])),
        "{err}"
    );
    flag(&photos[2..3], "unflagged");
    flag(&photos[1..2], "pick");
    let run = json1(&t, "start_run", json!({"kind":"export","args":approved}));
    flag(pair, "reject");
    let done = json1(&t, "run_export", json!({"run_id":run["run_id"]}));
    assert_eq!(
        done["exported"], 2,
        "later decisions cannot change an approved Run"
    );
}

#[test]
fn assistant_cull_applies_distinct_decisions_and_undo_respects_people() {
    let (_dir, t) = library(3);
    let p = ids(&t);
    let verdict = json1(
        &t,
        "set_verdict",
        json!({"photo_ids":[p[0]],"verdict":"pick","as":"person"}),
    );
    let rate = json1(
        &t,
        "set_rating",
        json!({"photo_ids":[p[1]],"stars":4,"as":"person"}),
    );
    for one in [&verdict, &rate] {
        assert!(one["batch_id"].is_number() && one["revisions"].is_object());
    }
    let before = json1(&t, "list_photos", json!({}));
    let review = json1(&t, "review_selection", json!({"photo_ids":p}));
    let request = json!({"expected":review["revisions"],"decisions":[
        {"photo_id":p[0],"verdict":"reject","stars":1},
        {"photo_id":p[1],"verdict":"pick","reason":"best smile","stars":3},
        {"photo_id":p[2],"verdict":"reject","reason":"blink","stars":2}
    ]});
    let mut bad = request.clone();
    bad["decisions"][2]["stars"] = json!(6);
    assert!(t.call("cull_batch", bad).is_err());
    assert_eq!(json1(&t, "list_photos", json!({})), before);
    let out = json1(&t, "cull_batch", request.clone());
    assert_eq!(out["kept_person_verdicts"], json!([p[0]]));
    assert_eq!(out["kept_person_ratings"], json!([p[1]]));
    let after = json1(&t, "list_photos", json!({}));
    assert_eq!(after[0]["stars"], 1);
    assert_eq!(after[0]["verdict"], "pick");
    assert_eq!(after[1]["stars"], 4);
    assert_eq!(after[1]["reason"], "best smile");
    assert_eq!(after[2]["verdict"], "reject");
    assert_eq!(after[2]["reason"], "blink");
    let undo = |batch: &Value| json!({"batch_id":batch["batch_id"],"expected":batch["revisions"]});
    json1(&t, "undo_batch", undo(&out));
    assert_eq!(json1(&t, "list_photos", json!({})), before);
    let second = json1(&t, "cull_batch", request);
    json1(
        &t,
        "set_rating",
        json!({"photo_ids":[p[2]],"stars":5,"as":"person"}),
    );
    assert!(t.call("undo_batch", undo(&second)).is_err());
    assert_eq!(json1(&t, "list_photos", json!({}))[2]["stars"], 5);
}

#[test]
fn assistant_compact_sheet_retains_every_field_and_photo_in_order() {
    let (_dir, t) = library(100);
    let p = ids(&t);
    json1(
        &t,
        "set_verdict",
        json!({"photo_ids":[p[1],p[95]],"verdict":"pick","as":"person"}),
    );
    for page in 1..=4 {
        let normal = call(&t, "get_contact_sheet", json!({"shoot_id":1,"page":page}));
        let compact = call(
            &t,
            "get_contact_sheet",
            json!({"shoot_id":1,"page":page,"compact":true}),
        );
        let (Part::Json(info), Part::Json(small)) = (&normal[0], &compact[0]) else {
            panic!()
        };
        assert_eq!(jpeg(&normal[1]), jpeg(&compact[1]));
        assert!(small.to_string().len() * 2 < info.to_string().len());
        let mut restored = small.clone();
        let map = restored.as_object_mut().unwrap();
        let shared = map.remove("shared").unwrap();
        let fields = map.remove("fields").unwrap();
        for row in map["photos"].as_array_mut().unwrap() {
            let mut obj = shared.clone();
            for (key, value) in fields
                .as_array()
                .unwrap()
                .iter()
                .zip(row.as_array().unwrap())
            {
                obj[key.as_str().unwrap()] = value.clone();
            }
            *row = obj;
        }
        assert_eq!(&restored, info);
    }
}

#[test]
fn assistant_short_selection_survives_restart_without_losing_scope_or_order() {
    let (dir, t) = library(25);
    let (_second, foreign) = library(25);
    let mut photos = ids(&t);
    photos.reverse();
    let review = json1(
        &t,
        "review_selection",
        json!({"photo_ids":photos,"short":true,"compact":true}),
    );
    let token = &review["selection"];
    assert!(token.as_str().unwrap().len() < 70 && review.get("revisions").is_none());
    let restarted = Tools::new(dir.path().join("Argus.library"));
    let next = json1(
        &restarted,
        "review_selection",
        json!({"selection":token,"short":true}),
    );
    assert_eq!(&next["selection"], token);
    assert_eq!(next["photo_ids"], json!(photos));
    assert!(t
        .call(
            "review_selection",
            json!({"selection":"argus:1:invalid:s0"})
        )
        .is_err());
    assert!(foreign
        .call("review_selection", json!({"selection":token}))
        .is_err());
    let cached = json1(&restarted, "get_contact_sheet", json!({"selection":token}));
    assert_eq!(cached["photos"][0]["photo_id"], photos[0]);
    let approved =
        json!({"photo_ids":photos,"selection":token,"export":{"folder":dir.path().join("out")}});
    json1(&restarted, "export_plan", approved.clone());
    json1(
        &t,
        "set_verdict",
        json!({"photo_ids":[photos[0]],"verdict":"pick","as":"person"}),
    );
    assert!(restarted.call("export_plan", approved).is_err());
    assert!(restarted
        .call("review_selection", json!({"selection":token}))
        .is_err());
    assert!(restarted
        .call(
            "export_photos",
            json!({"photo_ids":photos,"folder":dir.path(),"selection":token})
        )
        .is_err());
}

#[test]
fn agent_undo_checks_the_shared_look_even_without_a_new_recipe_version() {
    let (_dir, t) = library(2);
    let photos = ids(&t);
    let review = || json1(&t, "review_selection", json!({"photo_ids":photos}))["revisions"].clone();
    let set = |contrast| {
        json1(
            &t,
            "set_look",
            json!({"shoot_id":1,"set":{"contrast":contrast},"expected":review()}),
        )
    };
    set(5);
    let old = set(10);
    let latest = set(20);
    let undo = |batch: &Value| json!({"batch_id":batch["batch_id"],"expected":batch["revisions"]});
    assert!(t.call_agent("undo_batch", undo(&old)).is_err());
    assert_eq!(review(), latest["revisions"]);
    t.call_agent("undo_batch", undo(&latest)).unwrap();
    assert_eq!(review(), old["revisions"]);
    assert!(t
        .call_agent(
            "set_verdict",
            json!({"as":"person","photo_ids":photos,"verdict":"pick"})
        )
        .is_err());
}

#[test]
fn undo_says_which_photos_it_can_still_take_back() {
    let (_dir, t) = library(3);
    // The refusal lists ids in number order. Import gives them out as files finish, so on a busy
    // machine the list's own order can be 1, 3, 2.
    let mut photos = ids(&t);
    photos.sort();
    let review = json1(&t, "review_selection", json!({"photo_ids":photos}))["revisions"].clone();
    let edit = json1(
        &t,
        "edit_recipe",
        json!({"photo_ids":photos,"set":{"exposure":0.5},"expected":review}),
    );
    // Nobody picked anything, and the edit is still the AI's to find in a new chat.
    let status = json1(&t, "agent_status", json!({"shoot_id":1}));
    assert_eq!(
        status["shoot"]["ai_edit_batches"],
        json!([edit["batch_id"]])
    );
    let undo = |only: Option<&[i64]>| {
        let mut args = json!({"batch_id":edit["batch_id"],"expected":edit["revisions"]});
        if let Some(only) = only {
            args["photo_ids"] = json!(only);
        }
        t.call_agent("undo_batch", args)
    };
    undo(Some(&photos[..1])).unwrap();
    let said = undo(None).err().unwrap().0;
    let others = format!("pass photo_ids [{}, {}]", photos[1], photos[2]);
    assert!(said.contains(&others), "{said}");
    undo(Some(&photos[1..])).unwrap();
}

#[test]
fn a_wrong_kind_of_argument_is_named() {
    let (_dir, t) = library(1);
    for (tool, args, said) in [
        (
            "review_selection",
            json!({"photo_ids":{"1":true}}),
            "photo_ids: invalid type",
        ),
        (
            "get_contact_sheet",
            json!({"shoot_id":1,"page":"second"}),
            "page: invalid type",
        ),
        ("get_person", json!({}), "missing field `"),
    ] {
        let e = t.call_agent(tool, args).err().unwrap().0;
        assert!(e.contains(said) && !e.contains("line"), "{e}");
    }
}

#[test]
fn a_crop_can_be_asked_for_by_its_shape() {
    let (_dir, t) = library(1);
    let photo = ids(&t)[0];
    let whole = &json1(&t, "list_photos", json!({}))[0];
    let frame = whole["width"].as_f64().unwrap() / whole["height"].as_f64().unwrap();
    let crop = |set: Value| {
        json1(
            &t,
            "edit_recipe",
            json!({"photo_ids":[photo],"set":set,"expected":json1(&t, "review_selection", json!({"photo_ids":[photo]}))["revisions"]}),
        );
        let crop = json1(&t, "read_recipe", json!({"photo_id":photo}))["recipe"]["crop"].clone();
        ["x", "y", "w", "h"].map(|k| crop[k].as_f64().unwrap())
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} vs {b}");
    // The largest square of the Photo, centred.
    let [x, y, w, h] = crop(json!({"crop":{"aspect":"1:1"}}));
    near(w * frame / h, 1.0);
    near(w.max(h), 1.0);
    near(2.0 * x + w, 1.0);
    near(2.0 * y + h, 1.0);
    // Another shape starts from the whole Photo again, not from the square.
    let [_, _, w, h] = crop(json!({"crop.aspect":"16:9"}));
    near(w * frame / h, 16.0 / 9.0);
    near(w.max(h), 1.0);
    // Inside the part named with it.
    let [x, y, w, h] = crop(json!({"crop":{"aspect":"4:5","x":0.0,"y":0.0,"w":0.5,"h":0.5}}));
    near(w * frame / h, 0.8);
    near(w.max(h), 0.5);
    assert!(x + w <= 0.5 + 1e-6 && y + h <= 0.5 + 1e-6);
    let e = t
        .call_agent(
            "render_photo",
            json!({"photo_id":photo,"set":{"crop.aspect":"square"}}),
        )
        .err()
        .unwrap();
    assert!(e.0.contains("4:5"), "{e:?}");
}
