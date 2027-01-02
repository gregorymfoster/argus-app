//! The job the person hands an AI app, from both sides: the window's commands
//! (`commands::dispatch`) and the tools the app calls (`call_agent`).

use argus_engine::commands::dispatch;
use argus_engine::library::{BriefKind, Library};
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
    let tools = Tools::new(tmp.path().join("Argus.library")).for_client("claude-ai");
    json_of(tools.call("import_folder", json!({ "folder": src })));
    let photos = json_of(tools.call("list_photos", json!({})));
    let photos = photos.as_array().unwrap();
    let ids = photos.iter().map(|p| p["id"].as_i64().unwrap()).collect();
    (tmp, tools, ids)
}

fn json_of(r: argus_engine::Result<Vec<Part>>) -> Value {
    match r.unwrap().remove(0) {
        Part::Json(v) => v,
        p => panic!("expected JSON first, got {p:?}"),
    }
}

fn ai(t: &Tools, name: &str, args: Value) -> Value {
    json_of(t.call_agent(name, crate::rules::planned(name, args)))
}

fn refused(t: &Tools, name: &str, args: Value) -> String {
    t.call_agent(name, crate::rules::planned(name, args))
        .expect_err(name)
        .to_string()
}

fn person(t: &Tools, command: &str, args: Value) -> Value {
    dispatch(t, command, args).unwrap_or_else(|e| panic!("{command}: {e}"))
}

/// What pressing Open Claude writes, without opening it.
fn hand_over(t: &Tools, kind: BriefKind, ids: &[i64], note: &str) {
    let mut lib = Library::open(t.library()).unwrap();
    lib.start_brief("Claude", kind, ids, note).unwrap();
}

fn styles(t: &Tools, ids: &[i64]) {
    for (name, exposure) in [("Natural", 0.1), ("Harbor", -1.4), ("Faded", 1.6)] {
        ai(
            t,
            "save_draft",
            json!({ "drafts": [{ "photo_ids": ids, "name": name, "note": format!("{name} idea"),
                "set": { "exposure": exposure } }] }),
        );
    }
}

fn exposure(t: &Tools, id: i64) -> f64 {
    let r = ai(t, "read_recipe", json!({ "photo_id": id }));
    r["recipe"]["global"]["exposure"].as_f64().unwrap_or(0.0)
}

#[test]
fn a_shoot_goes_from_hand_over_to_chosen_checked_saved_and_undone() {
    let (_tmp, t, ids) = library(4);
    hand_over(&t, BriefKind::Edit, &ids, "Warm, but keep skin natural.");
    let s = person(&t, "brief_status", json!({}));
    assert_eq!(s["brief"]["begun"], false, "{s}");
    let brief = ai(&t, "agent_status", json!({}))["brief"].clone();
    assert_eq!(brief["note"], "Warm, but keep skin natural.");
    assert_eq!(brief["photo_ids"], json!(ids));
    let start = ai(&t, "start_here", json!({}));
    assert_eq!(start["brief"]["note"], brief["note"]);
    assert_eq!(start["shoots"][0]["photos"], 4, "{}", start["shoots"]);
    assert!(start["guide"].as_str().unwrap().contains("ask_person"));
    assert_eq!(
        person(&t, "brief_status", json!({}))["brief"]["begun"],
        true
    );

    // Three styles on three Photos. Nothing is saved before the person chooses.
    let shown = &ids[..3];
    styles(&t, shown);
    let commit = json!({ "drafts": [{ "photo_ids": shown, "name": "Harbor" }], "apply": true });
    crate::look(&t, shown, "Harbor");
    assert!(refused(&t, "commit_drafts", commit.clone()).contains("choose"));
    let asked = ai(
        &t,
        "ask_person",
        json!({ "photo_ids": shown, "edits": ["Natural", "Harbor", "Faded"], "suggested": "Harbor" }),
    );
    assert_eq!(asked["alike"], json!([]), "{asked}");
    let ask = person(&t, "brief_status", json!({}))["ask"].clone();
    assert_eq!(ask["app"], "Claude");
    assert_eq!(ask["offers"][1]["note"], "Harbor idea");
    let id = &asked["ask_id"];
    assert_eq!(
        ai(&t, "read_answer", json!({ "ask_id": id, "wait": 0 }))["status"],
        "open"
    );

    // The window draws what was offered, even after the Draft moves on.
    let see = |edit: &str| {
        person(
            &t,
            "ask_image",
            json!({ "ask_id": id, "edit": edit, "photo_id": shown[0], "long_edge": 300 }),
        )["images"][0]
            .clone()
    };
    let before = see("Harbor");
    assert_ne!(before, see("original"));
    ai(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": shown, "name": "Harbor", "set": { "exposure": 0.5 } }] }),
    );
    assert_eq!(before, see("Harbor"));

    person(
        &t,
        "answer_ask",
        json!({ "ask_id": id, "choice": "Harbor", "note": "faces brighter" }),
    );
    let said = ai(&t, "read_answer", json!({ "ask_id": id }));
    assert_eq!(
        (&said["choice"], &said["note"]),
        (&json!("Harbor"), &json!("faces brighter"))
    );

    // The first three, checked, with a fix on one.
    crate::look(&t, shown, "Harbor");
    let check = ai(
        &t,
        "ask_person",
        json!({ "photo_ids": shown, "edits": ["Harbor"] }),
    );
    let on_screen = person(&t, "brief_status", json!({}))["ask"].clone();
    let one = &on_screen["offers"][0]["photos"][ids[1].to_string()];
    assert_eq!(one["findings"], json!([]), "{on_screen}");
    let fixes = json!({ ids[1].to_string(): "a bit darker" });
    person(
        &t,
        "answer_ask",
        json!({ "ask_id": check["ask_id"], "choice": "Harbor", "fixes": fixes }),
    );
    let said = ai(&t, "read_answer", json!({ "ask_id": check["ask_id"] }));
    assert_eq!(said["fixes"], fixes);

    let all = json!({ "drafts": [{ "photo_ids": ids, "name": "Harbor" }], "apply": true });
    ai(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": [ids[3]], "name": "Harbor", "note": "matched to the rest", "set": { "exposure": 0.5 } }] }),
    );
    crate::look(&t, &ids[3..], "Harbor");
    ai(&t, "commit_drafts", all);
    let s = person(&t, "brief_status", json!({}));
    let p = &s["progress"];
    assert_eq!(
        [&p["total"], &p["drafted"], &p["inspected"], &p["saved"]],
        [&json!(4); 4],
        "{s}"
    );
    let lines: Vec<&str> = s["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["text"].as_str().unwrap())
        .collect();
    assert_eq!(lines[0], "Saved the edits of 4 Photos");
    assert_eq!(lines[1], "Checked 1 Photo at 100%: nothing to fix");
    assert_eq!(lines[2], "w3: matched to the rest");

    let status = ai(&t, "agent_status", json!({}));
    let how = status["brief"]["how"].as_str().unwrap();
    assert!(how.contains("step 6"), "{how}");
    assert_eq!(status["last_export"], json!(null));
    json_of(t.call(
        "start_run",
        json!({ "kind": "export", "args": { "photo_ids": ids, "export": { "folder": "/tmp/first", "quality": 91 } } }),
    ));
    let last = ai(&t, "start_here", json!({}))["last_export"].clone();
    assert_eq!(last["settings"]["folder"], "/tmp/first", "{last}");
    assert_eq!(last["settings"]["quality"], 91, "{last}");

    // What they chose is there for the next Shoot.
    let before = ai(&t, "start_here", json!({}))["chosen_before"].clone();
    assert_eq!(before[0]["style"], "Harbor", "{before}");
    assert_eq!(before[0]["they_said"], "faces brighter");
    assert_eq!(
        before.as_array().unwrap().len(),
        1,
        "a check isn't a choice: {before}"
    );

    // The person changes one, then takes the rest back.
    assert_eq!(exposure(&t, ids[1]), 0.5);
    person(
        &t,
        "edit",
        json!({ "photo_id": ids[0], "recipe": { "global": { "exposure": 2.0 } } }),
    );
    let undone = person(&t, "undo_brief", json!({}));
    let mut rest = ids[1..].to_vec();
    rest.sort();
    assert_eq!(undone["photo_ids"], json!(rest), "{undone}");
    assert_eq!(exposure(&t, ids[0]), 2.0);
    assert_eq!(exposure(&t, ids[1]), 0.0);
    assert_eq!(person(&t, "brief_status", json!({}))["brief"], json!(null));
}

#[test]
fn a_job_agreed_in_the_chat_shows_in_argus_too() {
    let (_tmp, t, ids) = library(3);
    let ask = json!({ "picks_of": 1, "note": "warm" });
    assert!(refused(&t, "start_brief", ask.clone()).contains("no Picks"));
    let flag = json!({ "photo_ids": ids[..2], "verdict": "pick", "as": "person" });
    json_of(t.call("set_verdict", flag));
    ai(&t, "start_brief", ask);
    let s = person(&t, "brief_status", json!({}));
    assert_eq!(
        (&s["brief"]["app"], &s["brief"]["begun"]),
        (&json!("Claude"), &json!(true))
    );
    assert_eq!(s["brief"]["photo_ids"], json!(ids[..2]));
    assert_eq!(s["steps"][0]["text"], "Started on 2 Photos");

    // Told to choose for them, it saves without asking.
    ai(
        &t,
        "start_brief",
        json!({ "photo_ids": ids, "choose_for_them": true }),
    );
    styles(&t, &ids);
    crate::look(&t, &ids, "Faded");
    let commit = json!({ "drafts": [{ "photo_ids": ids, "name": "Faded" }], "apply": true });
    ai(&t, "commit_drafts", commit);
    assert_eq!(
        person(&t, "brief_status", json!({}))["progress"]["saved"],
        3
    );
}

/// The chat that was editing is gone (closed, or out of room) and a new one picks the job up.
#[test]
fn a_new_chat_is_told_where_the_last_one_stopped() {
    let (_tmp, t, ids) = library(3);
    hand_over(&t, BriefKind::Edit, &ids, "");
    let how = || {
        let start = ai(&t, "start_here", json!({}));
        start["brief"]["how"].as_str().unwrap().to_string()
    };
    assert!(how().contains("start at step 3"), "{}", how());
    styles(&t, &ids);
    assert!(how().contains("haven't been shown"), "{}", how());

    let ask = |edits: Value| {
        let args = json!({ "photo_ids": ids, "edits": edits });
        ai(&t, "ask_person", args)["ask_id"].as_i64().unwrap()
    };
    let answer = |id: i64, a: Value| {
        let mut args = a;
        args["ask_id"] = json!(id);
        person(&t, "answer_ask", args);
    };
    let first = ask(json!(["Natural", "Faded"]));
    let read = |id: i64| format!("read_answer with ask_id {id}");
    assert!(how().contains("haven't answered") && how().contains(&read(first)));
    answer(first, json!({ "note": "softer" }));
    assert!(how().contains("no chat was listening") && how().contains(&read(first)));
    ai(&t, "read_answer", json!({ "ask_id": first }));
    assert!(how().contains("other styles"), "{}", how());

    // A fix they asked for isn't lost behind the style they chose before it.
    let choice = ask(json!(["Harbor", "Faded"]));
    answer(choice, json!({ "choice": "Harbor" }));
    ai(&t, "read_answer", json!({ "ask_id": choice }));
    assert!(how().contains("style is chosen"), "{}", how());
    let check = ask(json!(["Harbor"]));
    let fixes = json!({ ids[1].to_string(): "darker" });
    answer(check, json!({ "choice": "Harbor", "fixes": fixes }));
    assert!(how().contains(&read(check)), "{}", how());
}

#[test]
fn a_question_is_asked_once_at_a_time_and_answered_once() {
    let (_tmp, t, ids) = library(2);
    styles(&t, &ids);
    let ask = |edits: Value| {
        ai(
            &t,
            "ask_person",
            json!({ "photo_ids": ids, "edits": edits }),
        )["ask_id"]
            .clone()
    };
    let answer = |id: &Value, choice: Value| {
        dispatch(&t, "answer_ask", json!({ "ask_id": id, "choice": choice }))
    };
    let first = ask(json!(["Natural", "Faded"]));
    let second = ask(json!(["Natural", "Harbor"]));
    assert!(answer(&first, json!("Natural"))
        .unwrap_err()
        .to_string()
        .contains("moved on"));
    assert_eq!(
        ai(&t, "read_answer", json!({ "ask_id": first }))["status"],
        "withdrawn"
    );
    assert!(answer(&second, json!("Faded"))
        .unwrap_err()
        .to_string()
        .contains("on offer"));
    answer(&second, json!("Harbor")).unwrap();
    assert!(answer(&second, json!("Natural")).is_err());
    assert_eq!(
        ai(&t, "read_answer", json!({ "ask_id": second }))["choice"],
        "Harbor"
    );
    assert_eq!(person(&t, "brief_status", json!({}))["ask"], json!(null));

    // Two that nobody could tell apart are called out, so the app makes a new one.
    ai(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Twin", "from": "Natural", "set": { "exposure": 0.12 } }] }),
    );
    let same = ai(
        &t,
        "ask_person",
        json!({ "photo_ids": ids, "edits": ["Natural", "Twin", "Harbor"] }),
    );
    assert_eq!(same["alike"][0][0], "Natural", "{same}");
    assert_eq!(same["alike"].as_array().unwrap().len(), 1, "{same}");
}

#[test]
fn turning_down_every_style_asks_for_new_ones_before_anything_is_saved() {
    let (_tmp, t, ids) = library(2);
    hand_over(&t, BriefKind::Edit, &ids, "");
    styles(&t, &ids);
    crate::look(&t, &ids, "Harbor");
    let commit = json!({ "drafts": [{ "photo_ids": ids, "name": "Harbor" }], "apply": true });
    let choose = |edits: Value, choice: Value| {
        let id = ai(
            &t,
            "ask_person",
            json!({ "photo_ids": ids, "edits": edits }),
        )["ask_id"]
            .clone();
        person(&t, "answer_ask", json!({ "ask_id": id, "choice": choice }));
    };
    // Too early to save: the app is sent back to the question it already asked.
    let asked = ai(
        &t,
        "ask_person",
        json!({ "photo_ids": ids, "edits": ["Natural", "Harbor"] }),
    );
    let early = refused(&t, "commit_drafts", commit.clone());
    let back = format!("read_answer with ask_id {},", asked["ask_id"]);
    assert!(early.contains(&back), "{early}");
    choose(json!(["Natural", "Harbor"]), json!(null));
    assert!(refused(&t, "commit_drafts", commit.clone()).contains("choose"));
    choose(json!(["Faded", "Harbor"]), json!("Harbor"));
    // Looking at the finished ones, the person wants another style after all.
    choose(json!(["Harbor"]), json!(null));
    assert!(refused(&t, "commit_drafts", commit.clone()).contains("choose"));
    // Switching the Rule off lets the app choose.
    let mut rules = person(&t, "ai_rules", json!({}));
    rules["ask_style"] = json!(false);
    person(&t, "set_ai_rules", rules);
    ai(&t, "commit_drafts", commit);
}

#[test]
fn a_paused_app_can_look_but_not_change_anything() {
    let (_tmp, t, ids) = library(1);
    hand_over(&t, BriefKind::Custom, &ids, "Lift the shadows");
    person(&t, "pause_ai", json!({ "paused": true }));
    let draft =
        json!({ "drafts": [{ "photo_ids": ids, "name": "Natural", "set": { "shadows": 20 } }] });
    assert!(refused(&t, "save_draft", draft.clone()).contains("paused"));
    assert_eq!(ai(&t, "agent_status", json!({}))["brief"]["paused"], true);
    person(&t, "pause_ai", json!({ "paused": false }));
    ai(&t, "save_draft", draft);
}

#[test]
fn what_a_rule_turned_down_shows_in_the_persons_words() {
    let (_tmp, t, ids) = library(1);
    hand_over(&t, BriefKind::Custom, &ids, "Make it dreamy");
    refused(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Dreamy", "set": { "lensBlur.amount": 40 } }] }),
    );
    let s = person(&t, "brief_status", json!({}));
    assert_eq!(s["steps"][0]["kind"], "refused");
    assert_eq!(s["steps"][0]["text"], "Argus turned down a background blur");
}

#[test]
fn the_guide_only_names_tools_and_fields_that_exist() {
    let (_tmp, t, _) = library(1);
    let start = ai(&t, "start_here", json!({}));
    let guide = start["guide"].as_str().unwrap();
    let mut known = Tools::specs()
        .iter()
        .map(|s| format!("\"{}\" {}", s.name, s.input_schema))
        .collect::<String>();
    known += &start.to_string();
    known += "\"find_tools\""; // The connector's own (cli/src/mcp.rs).
    let words = guide.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    for word in words.filter(|w| w.contains('_')) {
        assert!(known.contains(&format!("\"{word}\"")), "{word}");
    }
}

/// The natural first call, `picks_of`, used to take the person's finished Photos into the job
/// without a word, so an app that didn't look closer edited over them.
#[test]
fn a_brief_on_the_picks_leaves_the_persons_own_edits_out() {
    let (_tmp, t, mut ids) = library(4);
    ids.sort();
    person(&t, "flag", json!({ "ids": ids, "verdict": "pick" }));
    let mine = json!({ "photo_id": ids[1], "recipe": { "global": { "exposure": 0.4 } } });
    person(&t, "edit", mine.clone());
    ai(&t, "start_here", json!({}));
    let mut brief = ai(&t, "start_brief", json!({ "picks_of": 1 }));
    let photos = brief["photo_ids"].as_array_mut().unwrap();
    photos.sort_by_key(Value::as_i64);
    assert_eq!(brief["photo_ids"], json!([ids[0], ids[2], ids[3]]));
    assert_eq!(brief["edited_by_person"], json!([ids[1]]));
    // Naming the Photo is how the person asks for it again.
    let again = ai(&t, "start_brief", json!({ "photo_ids": [ids[1]] }));
    assert_eq!(again["photo_ids"], json!([ids[1]]));
    assert_eq!(again["edited_by_person"], json!([ids[1]]));
    assert!(refused(&t, "start_brief", json!({ "photo_ids": [] })).contains("Photo"));
    for &id in &ids {
        person(
            &t,
            "edit",
            json!({ "photo_id": id, "recipe": mine["recipe"] }),
        );
    }
    let all = refused(&t, "start_brief", json!({ "picks_of": 1 }));
    assert!(all.contains("edited every Pick"), "{all}");
}

#[test]
fn how_the_work_stands_is_a_short_answer() {
    let (_tmp, t, _) = library(1);
    let many: Vec<i64> = (0..300).collect();
    let args =
        json!({ "photo_ids": many, "places": [{ "ids": many }], "shoot_id": 1, "uncertain": many });
    let mut lib = Library::open(t.library()).unwrap();
    for i in 0..30 {
        let label = format!("Job {i}");
        lib.enqueue_job("analyze", &args, 0, &label, None).unwrap();
    }
    lib.start_run("export", "Exporting", &args, 300).unwrap();
    drop(lib);
    for (tool, rows) in [("list_jobs", 20), ("list_runs", 1)] {
        let said = ai(&t, tool, json!({}));
        assert_eq!(said.as_array().unwrap().len(), rows, "{tool}");
        let args = &said[0]["args"];
        assert_eq!(args["photo_ids"], "300 items", "{tool}: {args}");
        assert_eq!(args["places"][0]["ids"], "300 items", "{tool}: {args}");
        assert_eq!(args["shoot_id"], 1);
        assert_eq!(args["uncertain"], json!(many), "to be passed back whole");
        // The app's own window still reads them whole.
        let whole = json_of(t.call(tool, json!({})));
        assert_eq!(whole[0]["args"]["photo_ids"], json!(many), "{tool}");
    }
}

/// The plan Greg said yes to (2027-01-01): show a few finished first. Last night's first 179
/// edits would have been five.
#[test]
fn a_whole_shoot_waits_until_the_person_has_seen_a_few_finished() {
    let (_tmp, t, ids) = library(8);
    hand_over(&t, BriefKind::Edit, &ids, "");
    ai(&t, "start_here", json!({}));
    let shown = &ids[..3];
    styles(&t, shown);
    let asked = ai(
        &t,
        "ask_person",
        json!({ "photo_ids": shown, "edits": ["Natural", "Harbor", "Faded"] }),
    );
    person(
        &t,
        "answer_ask",
        json!({ "ask_id": asked["ask_id"], "choice": "Harbor" }),
    );
    ai(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Harbor", "set": { "exposure": -1.2 } }] }),
    );
    crate::look(&t, &ids, "Harbor");
    let commit =
        |ids: &[i64]| json!({ "drafts": [{ "photo_ids": ids, "name": "Harbor" }], "apply": true });

    let e = refused(&t, "commit_drafts", commit(&ids));
    assert!(
        e.contains("a few finished") && e.contains("ask_person"),
        "{e}"
    );
    // A few may be saved; five more at a time doesn't get round it.
    ai(&t, "commit_drafts", commit(shown));
    let e = refused(&t, "commit_drafts", commit(&ids[3..]));
    assert!(e.contains("8 of this Brief's Photos"), "{e}");

    let check = ai(
        &t,
        "ask_person",
        json!({ "photo_ids": shown, "edits": ["Harbor"] }),
    );
    let e = refused(&t, "commit_drafts", commit(&ids[3..]));
    assert!(e.contains("read_answer"), "waiting on them: {e}");
    person(
        &t,
        "answer_ask",
        json!({ "ask_id": check["ask_id"], "choice": "Harbor" }),
    );
    ai(&t, "commit_drafts", commit(&ids[3..]));
}

/// The whole flow ends in files (Greg, 2027-01-01: "and then export them to high quality and
/// iPhoto"): a job carries where they go, and once every Photo is saved the app is told to
/// export them without asking, at full size, into the last folder and Apple Photos.
#[test]
fn the_whole_flow_ends_by_exporting_at_full_quality() {
    let (_tmp, t, ids) = library(2);
    let start = |more: Value| {
        let mut args = json!({ "photo_ids": ids, "choose_for_them": true });
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        ai(&t, "start_brief", args)["export"].clone()
    };
    let how = || ai(&t, "start_here", json!({}))["brief"]["how"].clone();
    let apple = json!(["apple_photos"]);

    // Nothing exported before: Argus's Exports folder.
    let first = start(json!({}));
    assert_eq!(
        first["export"],
        json!({ "folder": "~/Pictures/Argus/Exports" })
    );
    assert_eq!(first["send"], apple);
    styles(&t, &ids);
    crate::look(&t, &ids, "Faded");
    let commit = json!({ "drafts": [{ "photo_ids": ids, "name": "Faded" }], "apply": true });
    ai(&t, "commit_drafts", commit);
    let said = how();
    assert!(said.as_str().unwrap().contains("export them now"), "{said}");

    // After a small share Export, the flow keeps its folder and naming, never its size.
    let small = json!({ "folder": "/tmp/mine", "naming": "original", "long_edge": 2048, "quality": 70, "max_mb": 2 });
    json_of(t.call(
        "start_run",
        json!({ "kind": "export", "args": { "photo_ids": ids, "export": small } }),
    ));
    let again = start(json!({}));
    assert_eq!(
        again["export"],
        json!({ "folder": "/tmp/mine", "naming": "original" })
    );
    assert_eq!(again["send"], apple);

    // Told not to export, it doesn't.
    assert_eq!(start(json!({ "export": false })), Value::Null);
    let said = how();
    assert!(
        !said.as_str().unwrap().contains("export them now"),
        "{said}"
    );

    // A job handed over in the window can't shrink the files.
    let lib = Library::open(t.library()).unwrap();
    let brief = lib.open_brief().unwrap().unwrap().id;
    let shrink: argus_engine::library::Delivery =
        serde_json::from_value(json!({ "export": { "folder": "/tmp/x", "long_edge": 1024 } }))
            .unwrap();
    let e = lib.set_brief_delivery(brief, Some(&shrink)).unwrap_err();
    assert!(e.to_string().contains("long_edge"), "{e}");
}

/// Headless (Greg, 2027-01-01: "make it so ai can drive the whole thing headless"): the person
/// chooses the style and says yes to the samples in the chat, and the app passes their words on,
/// so the whole Shoot is saved with the Argus window never touched. Argus shows the words.
#[test]
fn answers_given_in_the_chat_carry_the_whole_flow_without_argus() {
    let (_tmp, t, ids) = library(8);
    ai(&t, "start_brief", json!({ "photo_ids": ids }));
    let shown = &ids[..3];
    styles(&t, shown);
    let asked = ai(
        &t,
        "ask_person",
        json!({ "photo_ids": shown, "edits": ["Natural", "Harbor", "Faded"] }),
    );
    let e = refused(
        &t,
        "answer_from_chat",
        json!({ "ask_id": asked["ask_id"], "choice": "Harbor", "their_words": "  " }),
    );
    assert!(e.contains("word for word"), "{e}");
    let took = ai(
        &t,
        "answer_from_chat",
        json!({ "ask_id": asked["ask_id"], "choice": "Harbor", "their_words": "the harbor one, a bit warmer" }),
    );
    assert_eq!(took["status"], "answered", "{took}");
    assert_eq!(took["in_chat"], "the harbor one, a bit warmer");
    // Once answered it stays answered: a second pass can't change what they said.
    let e = refused(
        &t,
        "answer_from_chat",
        json!({ "ask_id": asked["ask_id"], "choice": "Faded", "their_words": "faded" }),
    );
    assert!(e.contains("moved on"), "{e}");

    ai(
        &t,
        "save_draft",
        json!({ "drafts": [{ "photo_ids": ids, "name": "Harbor", "set": { "exposure": -1.2 } }] }),
    );
    crate::look(&t, &ids, "Harbor");
    let commit =
        |ids: &[i64]| json!({ "drafts": [{ "photo_ids": ids, "name": "Harbor" }], "apply": true });
    ai(&t, "commit_drafts", commit(shown));
    let check = ai(
        &t,
        "ask_person",
        json!({ "photo_ids": shown, "edits": ["Harbor"] }),
    );
    ai(
        &t,
        "answer_from_chat",
        json!({ "ask_id": check["ask_id"], "choice": "Harbor", "their_words": "yes, do the rest" }),
    );
    ai(&t, "commit_drafts", commit(&ids[3..]));

    let status = person(&t, "brief_status", json!({}));
    assert_eq!(status["progress"]["saved"], 8, "{status}");
    let said = status["steps"].to_string();
    assert!(
        said.contains("in Claude: \u{201c}yes, do the rest\u{201d}"),
        "{said}"
    );
}
