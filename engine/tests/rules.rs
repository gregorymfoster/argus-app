//! The person's Rules for AI apps, through the door an AI app comes in by (`call_agent`),
//! beside the one the person's own window uses (`call`, `commands::dispatch`).

use argus_engine::commands::dispatch;
use argus_engine::tools::{Part, Tools};
use serde_json::{json, Value};

fn library(n: u8) -> (tempfile::TempDir, Tools, Vec<i64>) {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("2026-10-12_walk");
    std::fs::create_dir_all(&src).unwrap();
    for i in 0..n {
        let img = image::RgbImage::from_fn(600, 400, |x, y| {
            image::Rgb([(x / 3) as u8, (y / 2) as u8, i * 40 + 60])
        });
        img.save(src.join(format!("w{i}.jpg"))).unwrap();
    }
    let tools = Tools::new(tmp.path().join("Argus.library"));
    first(tools.call("import_folder", json!({ "folder": src })));
    let ids = first(tools.call("list_photos", json!({})))
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    (tmp, tools, ids)
}

fn first(r: argus_engine::Result<Vec<Part>>) -> Value {
    match r.unwrap().remove(0) {
        Part::Json(v) => v,
        p => panic!("expected JSON first, got {p:?}"),
    }
}

fn ai(t: &Tools, name: &str, args: Value) -> Value {
    match t.call_agent(name, args) {
        Ok(mut parts) => match parts.remove(0) {
            Part::Json(v) => v,
            p => panic!("{name}: expected JSON first, got {p:?}"),
        },
        Err(e) => panic!("{name}: {e}"),
    }
}

fn refused(t: &Tools, name: &str, args: Value) -> String {
    t.call_agent(name, args).expect_err(name).to_string()
}

fn revisions(t: &Tools, ids: &[i64]) -> Value {
    ai(t, "review_selection", json!({ "photo_ids": ids }))["revisions"].clone()
}

fn person_edits(t: &Tools, id: i64, recipe: Value) {
    dispatch(t, "edit", json!({ "photo_id": id, "recipe": recipe })).unwrap();
}

fn blur(t: &Tools, id: i64) -> f64 {
    let r = ai(t, "read_recipe", json!({ "photo_id": id }));
    r["recipe"]["lensBlur"]["amount"].as_f64().unwrap_or(0.0)
}

#[test]
fn an_ai_app_cannot_add_blur_by_any_road_but_keeps_what_the_person_set() {
    let (_tmp, t, ids) = library(1);
    let (id, set) = (ids[0], json!({ "lensBlur.amount": 30 }));
    let says = |e: String| assert!(e.contains("Rule") && e.contains("blur"), "{e}");
    says(refused(
        &t,
        "edit_recipe",
        json!({ "photo_ids": ids, "set": set, "expected": revisions(&t, &ids) }),
    ));
    says(refused(
        &t,
        "write_recipe",
        json!({ "photo_ids": ids, "recipe": { "lensBlur": { "amount": 30 } }, "expected": revisions(&t, &ids) }),
    ));
    says(refused(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Dreamy", "set": set }] }),
    ));
    says(refused(
        &t,
        "propose_edits",
        json!({ "edits": [{ "photo_id": id, "set": set }], "expected": revisions(&t, &ids) }),
    ));
    assert_eq!(
        ai(&t, "list_drafts", json!({ "photo_ids": ids }))["drafts"],
        json!([])
    );

    // The person blurs it. The AI app may edit on top, turn it down, and undo that.
    person_edits(&t, id, json!({ "lensBlur": { "amount": 40 } }));
    let edit = |set: Value| {
        ai(
            &t,
            "edit_recipe",
            json!({ "photo_ids": ids, "set": set, "expected": revisions(&t, &ids) }),
        )
    };
    edit(json!({ "contrast": 10 }));
    assert_eq!(blur(&t, id), 40.0);
    says(refused(
        &t,
        "edit_recipe",
        json!({ "photo_ids": ids, "set": { "lensBlur.amount": 41 }, "expected": revisions(&t, &ids) }),
    ));
    let less = edit(json!({ "lensBlur.amount": 0 }));
    ai(
        &t,
        "undo_batch",
        json!({ "batch_id": less["batch_id"], "expected": less["revisions"] }),
    );
    assert_eq!(blur(&t, id), 40.0, "Undo puts the person's blur back");

    // Off in Settings, and it may.
    dispatch(&t, "set_ai_rules", json!({ "no_added_blur": false })).unwrap();
    edit(json!({ "lensBlur.amount": 60 }));
    assert_eq!(blur(&t, id), 60.0);
}

#[test]
fn drafts_are_looked_at_before_they_are_saved() {
    let (_tmp, t, ids) = library(3);
    ai(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Natural", "set": { "contrast": 9 } }] }),
    );
    let commit = json!({ "apply": true, "drafts": [{ "photo_ids": ids, "name": "Natural" }] });
    ai(
        &t,
        "inspect_edit",
        json!({ "photo_id": ids[0], "edit": "Natural" }),
    );
    let e = refused(&t, "commit_drafts", commit.clone());
    assert!(e.contains(&format!("{:?}", &ids[1..])), "{e}");
    let progress = |t: &Tools| {
        let shoot = ai(t, "agent_status", json!({ "shoot_id": 1 }));
        shoot["shoot"]["progress"].clone()
    };
    first(t.call(
        "set_verdict",
        json!({ "photo_ids": ids, "verdict": "pick", "as": "person" }),
    ));
    assert_eq!(
        progress(&t),
        json!({ "total": 3, "drafted": 3, "inspected": 1, "saved": 0, "exported": 0 })
    );

    // Many in one call: a frame and a close up each.
    let mut parts = t
        .call_agent(
            "inspect_edit",
            json!({ "photo_ids": ids, "edit": "Natural" }),
        )
        .unwrap();
    let board = parts.pop().unwrap();
    assert!(matches!(board, Part::Jpeg(b) if b.len() <= argus_engine::board::MAX_BYTES));
    let Some(Part::Json(seen)) = parts.pop() else {
        panic!("no findings")
    };
    assert_eq!(seen["left"], json!([]), "{seen}");
    assert_eq!(seen["photos"].as_array().unwrap().len(), 3);
    ai(&t, "commit_drafts", commit);
    assert_eq!(
        progress(&t),
        json!({ "total": 3, "drafted": 3, "inspected": 3, "saved": 3, "exported": 0 })
    );
    // The saved edit is the one that was looked at, and forgetting its Draft keeps that.
    ai(&t, "drop_drafts", json!({ "photo_ids": ids }));
    assert_eq!(progress(&t)["inspected"], 3);
}

#[test]
fn many_at_once_says_what_it_could_not_look_at() {
    let (_tmp, t, ids) = library(9);
    ai(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids[1..], "name": "Natural", "set": { "contrast": 9 } }] }),
    );
    let seen = ai(
        &t,
        "inspect_edit",
        json!({ "photo_ids": ids, "edit": "Natural" }),
    );
    assert_eq!(
        seen["failed"][0]["photo_id"], ids[0],
        "no such Draft: {seen}"
    );
    assert_eq!(seen["left"], json!([ids[8]]), "eight per call");
}

#[test]
fn an_ai_apps_exports_reach_the_smallest_size_and_the_persons_do_not_change() {
    let (tmp, t, ids) = library(2);
    dispatch(
        &t,
        "set_ai_rules",
        json!({ "min_long_edge": 1024, "inspect_first": false }),
    )
    .unwrap();
    // One of them cropped: the size is what's delivered.
    person_edits(
        &t,
        ids[1],
        json!({ "crop": { "x": 0.2, "y": 0.2, "w": 0.5, "h": 0.5 } }),
    );
    let out = tmp.path().join("out");
    let export = json!({ "folder": out });
    let run = ai(
        &t,
        "start_run",
        json!({ "kind": "export", "args": { "photo_ids": ids, "expected": revisions(&t, &ids), "export": export } }),
    );
    let done = ai(&t, "run_export", json!({ "run_id": run["run_id"] }));
    assert_eq!(done["smallest_long_edge"], 1024, "{done}");
    for f in done["files"].as_array().unwrap() {
        let (w, h) = image::image_dimensions(f["path"].as_str().unwrap()).unwrap();
        assert_eq!((w.max(h), &f["enlarged"]), (1024, &json!(true)));
    }
    // The receipts are for the size the Rule gave, so a check by the same settings agrees.
    let plan = ai(
        &t,
        "export_plan",
        json!({ "photo_ids": ids, "export": export, "verify": true }),
    );
    assert_eq!(plan["changes"], json!([]), "{plan}");

    let small = |extra: Value| {
        let mut a = json!({ "photo_ids": [ids[0]], "folder": out, "long_edge": 300, "expected": revisions(&t, &ids) });
        a.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        a
    };
    let e = refused(&t, "export_photos", small(json!({})));
    assert!(e.contains("1024") && e.contains("allow_small"), "{e}");
    let asked = ai(&t, "export_photos", small(json!({ "allow_small": true })));
    assert_eq!(asked["smallest_long_edge"], 300);

    // The person's own Export is as they set it.
    let own = first(t.call(
        "export_photos",
        json!({ "photo_ids": [ids[0]], "folder": out }),
    ));
    assert_eq!(own["smallest_long_edge"], 600);
}

#[test]
fn a_tool_can_read_the_rules_but_only_the_person_changes_them() {
    let (_tmp, t, _) = library(1);
    let start = json!({ "no_added_blur": true, "min_long_edge": null, "inspect_first": true, "ask_style": true });
    assert_eq!(ai(&t, "agent_status", json!({}))["rules"], start);
    for name in ["set_ai_rules", "ai_rules"] {
        assert!(refused(&t, name, json!({})).contains("unknown tool"));
    }
    for bad in [json!({ "min_long_edge": 90 }), json!({ "blur": true })] {
        assert!(dispatch(&t, "set_ai_rules", bad).is_err());
    }
    let mine = json!({ "no_added_blur": true, "min_long_edge": 8000, "inspect_first": true, "ask_style": false });
    assert_eq!(dispatch(&t, "set_ai_rules", mine.clone()).unwrap(), mine);
    assert_eq!(ai(&t, "agent_status", json!({}))["rules"], mine);
}
