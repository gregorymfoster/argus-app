//! Drafts, proofs and close inspection through the tool layer, as an assistant calls them.

use argus_engine::tools::{Part, Tools};
use serde_json::{json, Value};
use std::path::Path;

/// A plain wall lit from the left with a dark door: smooth where a bad Mask edge shows.
fn wall(path: &Path, seed: u32) {
    let (w, h) = (1200u32, 800u32);
    let mut s = seed;
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (s >> 24) as f32 / 255.0 * 4.0 - 2.0;
        let door = (850..1050).contains(&x) && y > 200;
        let v = if door {
            45.0
        } else {
            165.0 - x as f32 * 0.04 - y as f32 * 0.02
        } + noise;
        image::Rgb([(v + 4.0) as u8, v as u8, (v - 6.0) as u8])
    });
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut out = std::fs::File::create(path).unwrap();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 97)
        .encode_image(&img)
        .unwrap();
}

fn library(n: u32) -> (tempfile::TempDir, Tools, Vec<i64>) {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("2026-10-12_wall");
    for i in 0..n {
        wall(&src.join(format!("w{i}.jpg")), i + 3);
    }
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(&tools, "import_folder", json!({ "folder": src }));
    let ids = json1(&tools, "list_photos", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    (tmp, tools, ids)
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

fn picture(tools: &Tools, name: &str, args: Value) -> (Value, image::RgbImage) {
    let mut parts = call(tools, name, args);
    match (parts.remove(0), parts.remove(0)) {
        (Part::Json(v), Part::Jpeg(b)) => {
            assert!(b.len() <= argus_engine::board::MAX_BYTES, "{}", b.len());
            (v, image::load_from_memory(&b).unwrap().to_rgb8())
        }
        p => panic!("{name}: {p:?}"),
    }
}

fn err(tools: &Tools, name: &str, args: Value) -> String {
    tools.call(name, args).expect_err(name).to_string()
}

fn saved(tools: &Tools, id: i64) -> Value {
    json1(tools, "read_recipe", json!({ "photo_id": id }))
}

fn draft(tools: &Tools, d: Value) -> Value {
    json1(tools, "save_draft", json!({ "drafts": [d] }))
}

/// A round local adjustment on the wall. `feather` 0 is a hard edge.
fn spotlight(feather: f64) -> Value {
    json!({ "id": "glow", "name": "Glow",
        "mask": { "kind": "radial", "x": 0.35, "y": 0.5, "rx": 0.2, "ry": 0.3, "feather": feather },
        "adjust": { "exposure": 0.7 } })
}

#[test]
fn a_draft_holds_masks_and_spots_and_changes_nothing_until_it_is_saved() {
    let (_tmp, tools, ids) = library(2);
    let r = draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Editorial", "set": { "contrast": 12 },
            "local": [spotlight(0.8)], "spots": [{ "x": 0.2, "y": 0.2, "r": 0.01 }], "note": "Warm pool of light" }),
    );
    assert_eq!(r["drafts"][0]["photo_ids"], json!(ids), "{r}");
    assert_eq!(r["drafts"][0]["local"], json!({ "glow": "Glow" }), "{r}");
    assert!(saved(&tools, ids[0]).is_null(), "nothing saved yet");

    // Another session refines it by id, and branches from it.
    draft(
        &tools,
        json!({ "photo_ids": [ids[0]], "name": "Editorial",
            "set": { "local.glow.exposure": 0.4, "local.glow.amount": 80, "spots.spot.feather": 20 } }),
    );
    draft(
        &tools,
        json!({ "photo_ids": [ids[0]], "name": "Quiet", "from": "Editorial", "remove": ["glow"] }),
    );
    let list = json1(
        &tools,
        "list_drafts",
        json!({ "photo_ids": [ids[0]], "full": true }),
    );
    let (editorial, quiet) = (&list["drafts"][0], &list["drafts"][1]);
    let glow = &editorial["recipe"]["local"][0];
    assert_eq!(glow["adjust"]["exposure"], 0.4, "{glow}");
    assert_eq!(glow["amount"], 80.0);
    assert_eq!(editorial["recipe"]["spots"][0]["feather"], 20.0);
    assert_eq!(editorial["note"], "Warm pool of light", "kept");
    assert_eq!(quiet["parent"], "Editorial");
    assert_eq!(quiet["local"], json!({}));
    assert_eq!(quiet["recipe"]["global"]["contrast"], 12.0);

    let done = json1(
        &tools,
        "commit_drafts",
        json!({ "apply": true, "drafts": [{ "photo_ids": ids, "name": "Editorial" }] }),
    );
    assert_eq!(done["not_inspected"], json!(ids), "{done}");
    for &id in &ids {
        assert_eq!(saved(&tools, id)["version"], 1, "one Version, whole edit");
    }
    // One batch undoes both Photos.
    json1(
        &tools,
        "undo_batch",
        json!({ "batch_id": done["batch_id"] }),
    );
    for &id in &ids {
        assert_eq!(saved(&tools, id)["recipe"]["local"], json!([]));
    }
}

#[test]
fn a_draft_can_start_from_a_preset() {
    let (_tmp, tools, ids) = library(1);
    let id = ids[0];
    let made = |d: Value| {
        draft(&tools, d);
        let all = json1(
            &tools,
            "list_drafts",
            json!({ "photo_ids": [id], "full": true }),
        );
        let all = all["drafts"].as_array().unwrap().clone();
        let d = all.iter().find(|d| d["name"] == "Mono").unwrap();
        d["recipe"].clone()
    };
    // On top of the edit it starts from, and under what the Draft sets itself.
    let r = made(
        json!({ "photo_ids": [id], "name": "Mono", "preset": "bw-contrast", "set": { "exposure": 0.4 } }),
    );
    let exposure = r["global"]["exposure"].as_f64().unwrap();
    assert!(
        r["global"]["saturation"] == -100.0 && exposure == 0.4,
        "{r}"
    );
    assert_ne!(saved(&tools, id)["global"]["saturation"], -100.0);
    // By the name the person sees; a second one replaces the first.
    let again = made(json!({ "photo_ids": [id], "name": "Mono", "preset": "bright and AIRY" }));
    assert_ne!(again["global"]["saturation"], -100.0, "{again}");
    let e = err(
        &tools,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": [id], "name": "Mono", "preset": "sepia dream" }] }),
    );
    assert!(e.contains("list_presets"), "{e}");
}

#[test]
fn a_draft_never_replaces_an_edit_the_person_made_since() {
    let (_tmp, tools, ids) = library(2);
    for name in ["Natural", "Editorial"] {
        draft(
            &tools,
            json!({ "photo_ids": ids, "name": name, "set": { "contrast": if name == "Natural" { 5 } else { 20 } } }),
        );
    }
    let commit =
        |name: &str| json!({ "apply": true, "drafts": [{ "photo_ids": ids, "name": name }] });
    // Switching between its own Drafts, refining one and saving again is fine.
    json1(&tools, "commit_drafts", commit("Natural"));
    json1(&tools, "commit_drafts", commit("Editorial"));
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Natural", "set": { "contrast": 8 } }),
    );
    let b = json1(&tools, "commit_drafts", commit("Natural"));
    json1(&tools, "undo_batch", json!({ "batch_id": b["batch_id"] }));
    let b = json1(&tools, "commit_drafts", commit("Natural"));
    // So is one made on top of its own saved Draft, after that one is undone.
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Warmer", "from": "saved", "set": { "temp": 6 } }),
    );
    json1(&tools, "undo_batch", json!({ "batch_id": b["batch_id"] }));
    json1(&tools, "commit_drafts", commit("Warmer"));

    // The person's own change on one Photo stops the whole save, staged or applied.
    let edit = json!({ "photo_ids": [ids[1]], "set": { "exposure": 1.0 } });
    json1(&tools, "edit_recipe", edit);
    let before = [saved(&tools, ids[0]), saved(&tools, ids[1])];
    for apply in [true, false] {
        let mut args = commit("Editorial");
        args["apply"] = json!(apply);
        let e = err(&tools, "commit_drafts", args);
        assert!(e.contains(&format!("[{}]", ids[1])), "{e}");
    }
    assert_eq!(before, [saved(&tools, ids[0]), saved(&tools, ids[1])]);
    let list = json1(&tools, "list_drafts", json!({ "photo_ids": ids }));
    for d in list["drafts"].as_array().unwrap() {
        assert_eq!(d["saved_edit_changed"], d["photo_id"] == ids[1], "{d}");
    }

    // Made again from what the person has now, it saves.
    draft(
        &tools,
        json!({ "photo_ids": [ids[1]], "name": "Editorial", "from": "saved", "set": { "contrast": 20 } }),
    );
    json1(&tools, "commit_drafts", commit("Editorial"));
    assert_eq!(
        saved(&tools, ids[1])["recipe"]["global"]["exposure"],
        1.0,
        "on top of the person's edit"
    );
}

#[test]
fn staged_drafts_wait_for_the_person() {
    let (_tmp, tools, ids) = library(1);
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Natural", "local": [spotlight(0.8)], "note": "Softer" }),
    );
    let r = json1(
        &tools,
        "commit_drafts",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Natural" }] }),
    );
    assert!(saved(&tools, ids[0]).is_null());
    let s = r["suggestion_ids"][0].clone();
    json1(
        &tools,
        "accept_suggestion",
        json!({ "suggestion_ids": [s] }),
    );
    assert_eq!(
        saved(&tools, ids[0])["recipe"]["local"][0]["id"],
        "glow",
        "Masks survive the review"
    );
}

#[test]
fn two_takes_on_a_photo_stay_side_by_side_and_keep_their_names() {
    let (_tmp, tools, ids) = library(1);
    for (name, contrast) in [("Natural", 5), ("After Dark", 20)] {
        draft(
            &tools,
            json!({ "photo_ids": ids, "name": name, "set": { "contrast": contrast } }),
        );
    }
    let take = |name: &str| json!({ "photo_ids": ids, "name": name });
    let offer = |names: &[&str]| {
        let list: Vec<Value> = names.iter().map(|n| take(n)).collect();
        json1(&tools, "commit_drafts", json!({ "drafts": list }))["suggestion_ids"].clone()
    };
    let titles = || -> Vec<(String, String)> {
        json1(
            &tools,
            "list_suggestions",
            json!({ "photo_id": ids[0], "all": true }),
        )
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["status"] != "dismissed")
        .map(|s| {
            let text = |k: &str| s[k].as_str().unwrap().to_string();
            (text("title"), text("status"))
        })
        .collect()
    };
    let open = |names: [(&str, &str); 2]| names.map(|(t, s)| (t.to_string(), s.to_string()));
    let contrast = || saved(&tools, ids[0])["recipe"]["global"]["contrast"].clone();

    // Offered in one call or in two, both wait; the same name again replaces its own.
    offer(&["Natural"]);
    offer(&["After Dark"]);
    let offered = offer(&["Natural", "After Dark"]);
    assert_eq!(
        titles(),
        open([("Natural", "open"), ("After Dark", "open")])
    );

    // The person can take one, then the other: neither goes stale.
    for (n, want, other) in [
        (0, 5, "After Dark"),
        (1, 20, "Natural"),
        (0, 5, "After Dark"),
    ] {
        json1(
            &tools,
            "accept_suggestion",
            json!({ "suggestion_ids": [offered[n]] }),
        );
        assert_eq!(contrast().as_f64(), Some(want as f64));
        assert!(
            titles().contains(&(other.to_string(), "open".to_string())),
            "{:?}",
            titles()
        );
    }

    // But never both at once, and never over the person's own edit.
    json1(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": ids, "set": { "exposure": 1.0 } }),
    );
    err(
        &tools,
        "accept_suggestion",
        json!({ "suggestion_ids": [offered[1]] }),
    );
    for name in ["Natural", "After Dark"] {
        draft(
            &tools,
            json!({ "photo_ids": ids, "name": name, "from": "saved", "set": { "vibrance": 4 } }),
        );
    }
    let again = offer(&["Natural", "After Dark"]);
    let e = err(
        &tools,
        "accept_suggestion",
        json!({ "suggestion_ids": again }),
    );
    assert!(e.contains("one edit per Photo"), "{e}");
    let both = json!({ "apply": true, "drafts": [take("Natural"), take("After Dark")] });
    let e = err(&tools, "commit_drafts", both);
    assert!(e.contains("one Draft per Photo"), "{e}");

    // Saved straight away, each Version says which take it is, and the ones offered still stand.
    for name in ["Natural", "After Dark"] {
        json1(
            &tools,
            "commit_drafts",
            json!({ "apply": true, "drafts": [take(name)] }),
        );
    }
    let history = json1(&tools, "list_versions", json!({ "photo_id": ids[0] }));
    json1(
        &tools,
        "accept_suggestion",
        json!({ "suggestion_ids": [again[0]] }),
    );
    let labels: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["label"].as_str())
        .collect();
    assert!(labels.ends_with(&["Natural", "After Dark"]), "{history}");
    assert!(labels.contains(&"Suggestion: After Dark"), "{history}");
}

#[test]
fn bad_drafts_say_what_is_wrong_and_the_rest_are_kept() {
    let (_tmp, tools, ids) = library(1);
    for (d, want) in [
        (
            json!({ "photo_ids": ids, "name": "saved" }),
            "already means",
        ),
        (
            json!({ "photo_ids": ids, "name": "A", "from": "Nope" }),
            "no Draft \"Nope\"",
        ),
        (
            json!({ "photo_ids": ids, "name": "A", "set": { "local.sky.exposure": 1 } }),
            "no local adjustment \"sky\"",
        ),
        (
            json!({ "photo_ids": ids, "name": "A", "set": { "spots.dust.r": 1 } }),
            "no Spot \"dust\"",
        ),
        (
            json!({ "photo_ids": ids, "name": "A", "local": [{ "id": "x y", "mask": { "kind": "sky" } }] }),
            "letters, digits",
        ),
        (
            json!({ "photo_ids": ids, "name": "A", "local": [{ "id": "new", "adjust": { "exposure": 1 } }] }),
            "needs a mask",
        ),
        (
            json!({ "photo_ids": ids, "name": "A", "remove": ["glow"] }),
            "nothing called \"glow\"",
        ),
        (
            json!({ "photo_ids": ids, "name": "A", "local": [{ "mask": { "kind": "radial", "x": 0.5, "y": 0.5, "rx": 0.1, "ry": 0.1 }, "adjust": { "crop.angle": 3 } }] }),
            "sliders only",
        ),
    ] {
        // Alone it fails the call; beside a good one it's listed and the good one is kept.
        let e = err(&tools, "save_draft", json!({ "drafts": [d] }));
        assert!(e.contains(want), "{d}: {e}");
        let good = json!({ "photo_ids": ids, "name": "Good" });
        let r = json1(&tools, "save_draft", json!({ "drafts": [good, d] }));
        assert_eq!(r["drafts"][0]["name"], "Good", "{r}");
        let why = r["failed"][0]["error"].as_str().unwrap();
        assert!(why.contains(want), "{r}");
    }
    let list = json1(&tools, "list_drafts", json!({ "photo_ids": ids }));
    assert_eq!(list["drafts"].as_array().unwrap().len(), 1, "{list}");
}

#[test]
fn one_bad_photo_doesnt_stop_a_batch_and_the_reply_stays_short() {
    let (_tmp, tools, mut ids) = library(3);
    let real = ids.clone();
    ids.push(999);
    // "Auto" is a fine name: measured first, refined by name, and shown.
    let r = draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Auto", "from": "auto", "local": [spotlight(0.8)] }),
    );
    assert_eq!(
        r["drafts"],
        json!([{ "name": "Auto", "photo_ids": real, "local": { "glow": "Glow" }, "spots": 0 }]),
        "one line for the Photos that came out alike"
    );
    assert_eq!(r["failed"][0]["photo_ids"], json!([999]), "{r}");
    draft(
        &tools,
        json!({ "photo_ids": [real[0]], "name": "Auto", "set": { "contrast": 9 } }),
    );
    let list = json1(
        &tools,
        "list_drafts",
        json!({ "photo_ids": [real[0]], "full": true }),
    );
    let recipe = &list["drafts"][0]["recipe"];
    assert_eq!(recipe["local"][0]["id"], "glow", "refined, not begun again");
    assert_eq!(recipe["global"]["contrast"], 9.0);

    // The board shows the Photos it can, and says which it couldn't.
    draft(
        &tools,
        json!({ "photo_ids": [real[1], real[2]], "name": "Warm", "set": { "temp": 9 } }),
    );
    let (info, _) = picture(
        &tools,
        "render_proofs",
        json!({ "photo_ids": ids, "edits": ["Auto", "Warm"] }),
    );
    let shown: Vec<&Value> = info["cells"].as_array().unwrap().iter().collect();
    assert_eq!(shown.len(), 4, "two Photos, two edits each: {info}");
    let failed = info["failed"].as_array().unwrap();
    let bad: Vec<&Value> = failed.iter().map(|f| &f["photo_ids"][0]).collect();
    assert_eq!(bad, [&json!(real[0]), &json!(999)], "{info}");
    let e = err(
        &tools,
        "render_proofs",
        json!({ "photo_ids": [999], "edits": ["saved"] }),
    );
    assert!(e.contains("999"), "{e}");
}

#[test]
fn proofs_put_every_photo_and_edit_on_one_board() {
    let (_tmp, tools, ids) = library(3);
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Bright", "set": { "exposure": 1 } }),
    );
    let (v, img) = picture(&tools, "render_proofs", json!({ "photo_ids": ids }));
    assert_eq!(v["cells"].as_array().unwrap().len(), 6, "{v}");
    assert_eq!(v["not_shown"], json!([]));
    let mean = |i: usize| v["cells"][i][2].as_f64().unwrap();
    assert_eq!(v["cells"][0][1], "original");
    assert_eq!(v["cells"][1][1], "Bright");
    assert!(mean(1) > mean(0) + 8.0, "{v}");
    assert!(img.width().max(img.height()) <= 2048);
    // The right column is the brighter one.
    let at = |x: f32| img.get_pixel((img.width() as f32 * x) as u32, img.height() / 6)[1] as i32;
    assert!(at(0.55) > at(0.05) + 15, "{} {}", at(0.55), at(0.05));

    // More than fits at a useful size comes back to ask for again.
    let many: Vec<i64> = ids.iter().cycle().take(12).copied().collect();
    let v = json1(
        &tools,
        "render_proofs",
        json!({ "photo_ids": many, "edits": ["original", "Bright"] }),
    );
    let shown = v["cells"].as_array().unwrap().len() / 2;
    assert_eq!(shown + v["not_shown"].as_array().unwrap().len(), 12);
    assert!((2..12).contains(&shown), "{shown}");

    let e = err(
        &tools,
        "render_proofs",
        json!({ "photo_ids": ids, "edits": ["Moody"] }),
    );
    assert!(
        e.contains("no Draft \"Moody\"") && e.contains("Bright"),
        "{e}"
    );
}

#[test]
fn a_close_up_shows_the_same_place_in_every_cell() {
    let (_tmp, tools, ids) = library(1);
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Bright", "set": { "exposure": 0.5 } }),
    );
    // The door is dark, the wall is not.
    let look = |x: f64| {
        json1(
            &tools,
            "render_proofs",
            json!({ "photo_ids": ids, "region": { "x": x, "y": 0.7, "size": 0.1 } }),
        )
    };
    let (door, wall) = (look(0.79), look(0.3));
    for i in 0..2 {
        assert!(door["cells"][i][2].as_f64().unwrap() < 35.0, "{door}");
        assert!(wall["cells"][i][2].as_f64().unwrap() > 45.0, "{wall}");
    }
}

#[test]
fn inspection_points_at_a_hard_mask_edge_by_id_and_passes_a_soft_one() {
    let (_tmp, tools, ids) = library(1);
    for (name, feather) in [("Hard", 0.0), ("Soft", 1.0)] {
        draft(
            &tools,
            json!({ "photo_ids": ids, "name": name, "local": [spotlight(feather)] }),
        );
    }
    let look = |name: &str| {
        picture(
            &tools,
            "inspect_edit",
            json!({ "photo_id": ids[0], "edit": name }),
        )
        .0
    };
    let hard = look("Hard");
    let seam = hard["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "seam")
        .unwrap_or_else(|| panic!("no seam: {hard}"));
    assert_eq!(seam["local_id"], "glow");
    assert!(seam["panel"].is_i64(), "shown on the board: {seam}");
    let glow = &hard["local"][0];
    assert!(
        glow["after"]["light"].as_f64().unwrap() > glow["before"]["light"].as_f64().unwrap() + 5.0,
        "{glow}"
    );
    let soft = look("Soft");
    assert_eq!(soft["findings"], json!([]), "{soft}");

    // Looking counts until the Draft changes.
    let seen = |name: &str| {
        let list = json1(&tools, "list_drafts", json!({ "photo_ids": ids }));
        let d = list["drafts"].as_array().unwrap();
        d.iter().find(|d| d["name"] == name).unwrap()["inspected"].clone()
    };
    assert_eq!(seen("Soft"), true);
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Soft", "set": { "contrast": 1 } }),
    );
    assert_eq!(seen("Soft"), false);
    assert_eq!(seen("Hard"), true);
}

/// Film grain is on purpose. Told of "noise in lifted shadows", an assistant smooths it away.
#[test]
fn inspection_does_not_take_film_grain_for_noise() {
    let (_tmp, tools, ids) = library(1);
    let kinds = |name: &str, set: Value| {
        draft(
            &tools,
            json!({ "photo_ids": [ids[0]], "name": name, "set": set }),
        );
        let (seen, _) = picture(
            &tools,
            "inspect_edit",
            json!({ "photo_id": ids[0], "edit": name }),
        );
        let found = seen["findings"].as_array().unwrap().iter();
        found.map(|f| f["kind"].clone()).collect::<Vec<_>>()
    };
    let grainy = kinds("Film", json!({ "grain": 60, "shadows": 20 }));
    assert!(grainy.is_empty(), "{grainy:?}");
}

#[test]
fn inspection_lines_up_under_a_crop() {
    let (_tmp, tools, ids) = library(1);
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Tight", "local": [spotlight(0.0)],
            "set": { "crop.x": 0.1, "crop.y": 0.1, "crop.w": 0.6, "crop.h": 0.8, "crop.angle": 4 } }),
    );
    let (v, _) = picture(
        &tools,
        "inspect_edit",
        json!({ "photo_id": ids[0], "edit": "Tight" }),
    );
    let glow = &v["local"][0];
    // An ellipse of 0.2 x 0.3 is 19% of the whole frame and more of the crop.
    assert!(glow["covers"].as_f64().unwrap() > 30.0, "{glow}");
    assert!(
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "seam" && f["local_id"] == "glow"),
        "{v}"
    );
}

/// What a removal left behind is on the board, wherever the crop put it.
#[test]
fn inspection_shows_what_a_new_spot_left_behind() {
    let (_tmp, tools, ids) = library(1);
    let spot =
        |id: &str, x: f64, r: f64| json!({ "id": id, "mode": "remove", "x": x, "y": 0.3, "r": r });
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Clean", "set": { "crop.x": 0.1, "crop.w": 0.8 },
            "spots": [spot("dust", 0.6, 0.004), spot("sign", 0.4, 0.05), spot("speck", 0.7, 0.003), spot("gone", 0.02, 0.05)] }),
    );
    let look = |args: Value| picture(&tools, "inspect_edit", args).0;
    let one = look(json!({ "photo_id": ids[0], "edit": "Clean" }));
    let shown: Vec<&str> = one["spots"]
        .as_array()
        .unwrap_or_else(|| panic!("{one}"))
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(shown, ["sign", "dust"], "the largest first: {one}");
    assert_eq!(one["spots_not_shown"], 1, "one is outside the crop: {one}");
    // Against itself nothing is new.
    let same = look(json!({ "photo_id": ids[0], "edit": "Clean", "against": "Clean" }));
    assert_eq!(same["spots"], Value::Null, "{same}");
}

/// Everything Deep mode's layers and Remove can do goes through a Draft too.
#[test]
fn a_draft_takes_layer_settings_and_a_brushed_remove() {
    let (_tmp, tools, ids) = library(1);
    let mut glow = spotlight(0.8);
    glow["opacity"] = json!(60);
    glow["blend"] = json!("luminosity");
    glow["group"] = json!("Light");
    let stroke = json!([{ "x": 0.2, "y": 0.3, "r": 0.01 }, { "x": 0.3, "y": 0.3, "r": 0.01 }]);
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Clean", "local": [glow],
            "spots": [{ "id": "wire", "mode": "remove", "dots": stroke }] }),
    );
    // Moving the stroke's centre moves its dots; a layer is hidden by its id.
    draft(
        &tools,
        json!({ "photo_ids": ids, "name": "Clean",
            "set": { "spots.wire.y": 0.5, "local.glow.hidden": true, "local.glow.group": "" } }),
    );
    let list = json1(
        &tools,
        "list_drafts",
        json!({ "photo_ids": ids, "full": true }),
    );
    let recipe = &list["drafts"][0]["recipe"];
    let (glow, wire) = (&recipe["local"][0], &recipe["spots"][0]);
    assert_eq!(
        (&glow["opacity"], &glow["blend"]),
        (&json!(60.0), &json!("luminosity"))
    );
    assert_eq!(
        (&glow["hidden"], &glow["group"]),
        (&json!(true), &json!(null))
    );
    assert_eq!(
        (&wire["mode"], &wire["x"]),
        (&json!("remove"), &json!(0.25))
    );
    assert_eq!(
        wire["dots"][1],
        json!({ "x": 0.3, "y": 0.5, "r": 0.01 }),
        "{wire}"
    );
    let look = picture(
        &tools,
        "inspect_edit",
        json!({ "photo_id": ids[0], "edit": "Clean" }),
    )
    .0;
    assert_eq!(
        look["local"],
        json!([]),
        "a hidden layer does nothing: {look}"
    );
    let e = err(
        &tools,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Clean", "set": { "local.glow.blend": "burn" } }] }),
    );
    assert!(e.contains("blend"), "{e}");
}

#[test]
fn a_remove_leaves_no_ring_where_the_thing_was() {
    // A dark disc on the wall, circled with room to spare as a person or an AI would: the
    // soft edge used to mix the disc's outline back in as a ring the check called a halo.
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("2026-10-12_wall").join("w.jpg");
    wall(&path, 5);
    let mut img = image::open(&path).unwrap().to_rgb8();
    for (x, y, p) in img.enumerate_pixels_mut() {
        if (x as f32 - 500.0).hypot(y as f32 - 400.0) < 40.0 {
            *p = image::Rgb([40, 30, 25]);
        }
    }
    img.save(&path).unwrap();
    let tools = Tools::new(tmp.path().join("Argus.library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": path.parent().unwrap() }),
    );
    let id = json1(&tools, "list_photos", json!({}))[0]["id"]
        .as_i64()
        .unwrap();
    draft(
        &tools,
        json!({ "photo_ids": [id], "name": "Clean",
            "spots": [{ "id": "disc", "mode": "remove", "x": 500.0 / 1200.0, "y": 0.5, "r": 0.045 }] }),
    );
    let (v, _) = picture(
        &tools,
        "inspect_edit",
        json!({ "photo_id": id, "edit": "Clean" }),
    );
    let findings = v["findings"].as_array().cloned().unwrap_or_default();
    assert!(
        findings
            .iter()
            .all(|f| !["halo", "seam"].contains(&f["kind"].as_str().unwrap_or(""))),
        "{v}"
    );
}
