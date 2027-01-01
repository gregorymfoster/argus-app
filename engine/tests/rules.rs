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

/// Every Draft an AI app saves here comes with a plan, as the `plan_first` Rule asks; the
/// Rule itself is tested in rules.rs.
pub(crate) fn planned(name: &str, mut args: Value) -> Value {
    if name == "save_draft" {
        for d in args["drafts"].as_array_mut().into_iter().flatten() {
            if d.get("plan").is_none() {
                d["plan"] = json!({ "leads": "the people", "light_from": "the window, left",
                    "quiet": ["nothing"], "feel": "calm" });
            }
        }
    }
    args
}

fn ai(t: &Tools, name: &str, args: Value) -> Value {
    match t.call_agent(name, planned(name, args)) {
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
    assert_eq!(crate::look(&t, &ids, "Natural").len(), 3);
    ai(&t, "commit_drafts", commit);
    assert_eq!(
        progress(&t),
        json!({ "total": 3, "drafted": 3, "inspected": 3, "saved": 3, "exported": 0 })
    );
    // The saved edit is the one that was looked at, and forgetting its Draft keeps that.
    ai(&t, "drop_drafts", json!({ "photo_ids": ids }));
    assert_eq!(progress(&t)["inspected"], 3);
}

/// Greg, 2027-01-01: "the people are like masked and then brightened", then "let's save this
/// rule so we don't make this same error again", into Argus itself.
#[test]
fn an_edit_that_cuts_someone_out_is_not_saved_until_it_is_fixed_or_the_rule_is_off() {
    if !crate::has_bench() {
        return;
    }
    let (_tmp, t, id) = crate::drafts::boat();
    let try_walls = |exposure: f64| {
        ai(
            &t,
            "save_draft",
            json!({ "drafts": [{ "photo_ids": [id], "name": "Moody",
                "local": [{ "id": "walls", "mask": { "kind": "background" }, "adjust": { "exposure": exposure } }] }] }),
        );
        ai(
            &t,
            "inspect_edit",
            json!({ "photo_ids": [id], "edit": "Moody" }),
        )
    };
    let commit = json!({ "apply": true, "drafts": [{ "photo_ids": [id], "name": "Moody" }] });

    let seen = try_walls(-1.5);
    let found = &seen["photos"][0]["findings"];
    assert_eq!(found[0]["kind"], "cut_out", "said first: {seen}");
    let e = refused(&t, "commit_drafts", commit.clone());
    assert!(e.contains("Rule") && e.contains("walls"), "{e}");
    try_walls(-0.4);
    ai(&t, "commit_drafts", commit.clone());

    // The person can want it: a picture made to look like a cut-out.
    try_walls(-1.5);
    dispatch(&t, "set_ai_rules", json!({ "no_cut_outs": false })).unwrap();
    ai(&t, "commit_drafts", commit);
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
        seen["failed"][0]["photo_ids"],
        json!([ids[0]]),
        "no such Draft: {seen}"
    );
    // Eight at most, fewer when time runs out, and every Photo is accounted for.
    let left = seen["left"].as_array().unwrap().len();
    assert!((1..9).contains(&left), "{seen}");
    assert_eq!(seen["left"], json!(ids[9 - left..]));
    assert_eq!(seen["photos"].as_array().unwrap().len(), 8 - left);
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
    let start = json!({ "no_added_blur": true, "min_long_edge": null, "inspect_first": true, "no_cut_outs": true, "ask_style": true, "plan_first": true, "samples_first": true, "fresh_review": false });
    assert_eq!(ai(&t, "agent_status", json!({}))["rules"], start);
    for name in ["set_ai_rules", "ai_rules"] {
        assert!(refused(&t, name, json!({})).contains("unknown tool"));
    }
    for bad in [json!({ "min_long_edge": 90 }), json!({ "blur": true })] {
        assert!(dispatch(&t, "set_ai_rules", bad).is_err());
    }
    let mine = json!({ "no_added_blur": true, "min_long_edge": 8000, "inspect_first": true, "no_cut_outs": true, "ask_style": false, "plan_first": true, "samples_first": true, "fresh_review": false });
    assert_eq!(dispatch(&t, "set_ai_rules", mine.clone()).unwrap(), mine);
    assert_eq!(ai(&t, "agent_status", json!({}))["rules"], mine);
}

/// The nine edits Greg liked each had a plan; the ones he didn't were one look adjusted to
/// each photo's light (2027-01-01).
#[test]
fn a_draft_needs_a_plan_which_it_keeps() {
    let (_tmp, t, ids) = library(2);
    let bare =
        json!({ "drafts": [{ "photo_ids": ids, "name": "Natural", "set": { "contrast": 5 } }] });
    let e = refused(&t, "save_draft", bare.clone());
    assert!(e.contains("plan each edit") && e.contains("leads"), "{e}");
    let mut thin = bare.clone();
    thin["drafts"][0]["plan"] =
        json!({ "leads": " ", "light_from": "the lamp", "quiet": [], "feel": "warm" });
    let e = refused(&t, "save_draft", thin);
    assert!(e.ends_with("empty: leads, quiet"), "{e}");

    // One plan for the rest, one of its own for the hero.
    let mut shared = bare.clone();
    shared["drafts"][0]["plan"] = json!({ "leads": "the couple", "light_from": "window, left",
        "quiet": ["the exit sign"], "feel": "quiet morning", "middle": 38 });
    shared["drafts"][0]["plans"] = json!({ ids[1].to_string(): { "leads": "her laugh",
        "light_from": "window, left", "quiet": ["the bright table"], "feel": "joy" } });
    t.call_agent("save_draft", shared).unwrap();
    let plan =
        |id: i64| ai(&t, "list_drafts", json!({ "photo_ids": [id] }))["drafts"][0]["plan"].clone();
    assert_eq!(plan(ids[0])["middle"], 38.0);
    assert_eq!(plan(ids[1])["leads"], "her laugh");

    // Refining keeps it, and a new plan replaces it.
    t.call_agent("save_draft", json!({ "drafts": [{ "photo_ids": [ids[0]], "name": "Natural", "set": { "contrast": 8 } }] }))
        .unwrap();
    let kept = ai(&t, "list_drafts", json!({ "photo_ids": [ids[0]] }))["drafts"][0].clone();
    assert_eq!(kept["plan"]["leads"], "the couple");
    let e = refused(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": [ids[0]], "name": "Other", "plans": { "999": { "leads": "her", "light_from": "lamp", "quiet": ["nothing"], "feel": "warm" } } }] }),
    );
    assert!(e.contains("999"), "{e}");

    // The person's own Drafts need none, and the person can turn it off.
    first(t.call(
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Mine" }] }),
    ));
    dispatch(&t, "set_ai_rules", json!({ "plan_first": false })).unwrap();
    t.call_agent(
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Quick" }] }),
    )
    .unwrap();
}

/// A reviewer that answers from a script and checks it was shown every picture.
struct Scripted(std::sync::Mutex<Vec<&'static str>>);

impl argus_engine::critic::Reviewer for Scripted {
    fn review(&self, prompt: &str, dir: &std::path::Path) -> argus_engine::Result<String> {
        for name in ["R01.jpg", "R01-closeup.jpg", "R02.jpg", "R02-closeup.jpg"] {
            assert!(prompt.contains(name) && dir.join(name).exists(), "{name}");
        }
        Ok(self.0.lock().unwrap().remove(0).to_string())
    }
}

/// A second AI, shown only the finished edit and a close up, agreed with Greg on 8 of 8 of
/// the New Year's Eve edits (2027-01-01). Its verdict is kept per edit; the Rule is off
/// until it earns trust.
#[test]
fn a_fresh_review_is_kept_per_edit_and_the_rule_holds_a_redo() {
    let (_tmp, t, ids) = library(2);
    let t = t.with_reviewer(Scripted(std::sync::Mutex::new(vec![
        "{\"id\":\"R01\",\"verdict\":\"redo\",\"reads_as_edited\":[\"glow at his shoulder\"],\"fix\":\"stop darkening the wall around him\"}\n{\"id\":\"R02\",\"verdict\":\"keep\"}",
        "{\"id\":\"R01\",\"verdict\":\"keep\"}\n{\"id\":\"R02\",\"verdict\":\"keep\"}",
    ])));
    let save = |contrast: i64| {
        ai(
            &t,
            "save_draft",
            json!({ "drafts": [{ "photo_ids": ids, "name": "Natural", "set": { "contrast": contrast } }] }),
        );
        ai(
            &t,
            "inspect_edit",
            json!({ "photo_ids": ids, "edit": "Natural" }),
        );
    };
    save(9);
    let commit = json!({ "apply": true, "drafts": [{ "photo_ids": ids, "name": "Natural" }] });
    let review = json!({ "photo_ids": ids, "edit": "Natural" });
    let out = ai(&t, "review_edits", review.clone());
    assert_eq!(out["reviews"][0]["verdict"], "redo", "{out}");
    assert_eq!(out["reviews"][0]["photo_id"], ids[0]);
    assert_eq!(out["reviews"][1]["verdict"], "keep");

    dispatch(&t, "set_ai_rules", json!({ "fresh_review": true })).unwrap();
    let e = refused(&t, "commit_drafts", commit.clone());
    assert!(
        e.contains("second AI") && e.contains("stop darkening the wall"),
        "{e}"
    );
    // A changed edit is unseen again.
    save(6);
    let e = refused(&t, "commit_drafts", commit.clone());
    assert!(e.contains("hasn't seen"), "{e}");
    ai(&t, "review_edits", review);
    ai(&t, "commit_drafts", commit);
}
