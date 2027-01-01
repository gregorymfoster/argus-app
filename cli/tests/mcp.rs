//! `argus mcp` end to end: a real MCP client spawns the binary over stdio, as Claude
//! Desktop does, and drives a temp Library through the tools.

use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, ContentBlock,
    Implementation,
};
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::ServiceExt;
use serde_json::{json, Value};
use std::path::Path;

fn write_jpeg(path: &Path, seed: u8) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let data: Vec<u8> = (0..320 * 240 * 3)
        .map(|i| (i as u8).wrapping_mul(seed))
        .collect();
    jpeg_encoder::Encoder::new_file(path, 90)
        .unwrap()
        .encode(&data, 320, 240, jpeg_encoder::ColorType::Rgb)
        .unwrap();
}

fn args(v: Value) -> rmcp::model::JsonObject {
    match v {
        Value::Object(m) => m,
        _ => panic!("arguments must be an object"),
    }
}

fn text(r: &CallToolResult) -> Value {
    match &r.content[0] {
        ContentBlock::Text(t) => {
            serde_json::from_str(&t.text).unwrap_or(Value::String(t.text.clone()))
        }
        c => panic!("expected text first, got {c:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_desktop_style_session_over_stdio() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("2026-10-12_tahoe");
    for i in 0..3 {
        write_jpeg(&src.join(format!("p{i}.jpg")), i * 2 + 3);
    }
    let library = tmp.path().join("Argus.library");

    let result = std::process::Command::new(env!("CARGO_BIN_EXE_argus"))
        .arg("mcp")
        .arg("--library")
        .arg(&library)
        .output()
        .unwrap();
    assert!(!result.status.success() && !library.exists());
    argus_engine::library::Library::open(&library).unwrap();
    let transport = TokioChildProcess::new(
        tokio::process::Command::new(env!("CARGO_BIN_EXE_argus")).configure(|c| {
            c.arg("mcp").arg("--library").arg(&library);
        }),
    )
    .unwrap();
    let client = ().serve(transport).await.unwrap();

    let info = client.peer_info().unwrap();
    assert_eq!(info.server_info.as_ref().unwrap().name, "argus");
    assert!(info
        .instructions
        .as_deref()
        .unwrap_or("")
        .contains("start_here"));

    let tools = client.list_all_tools().await.unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    for want in [
        "list_shoots",
        "list_photos",
        "import_folder",
        "get_preview",
        "get_contact_sheet",
        "set_verdict",
        "list_stacks",
        "set_stacks",
        "cull_shoot",
        "read_recipe",
        "write_recipe",
    ] {
        assert!(names.contains(&want), "missing {want} in {names:?}");
    }

    let call = |name: &'static str, a: Value| {
        let client = &client;
        async move {
            client
                .call_tool(CallToolRequestParams::new(name).with_arguments(args(a)))
                .await
                .unwrap()
        }
    };

    // Nothing runs before the guide, which holds the whole workflow.
    let r = call("list_shoots", json!({})).await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).as_str().unwrap().contains("start_here"), "{r:?}");
    let start = text(&call("start_here", json!({})).await);
    assert!(start["guide"].as_str().unwrap().contains("ask_person"));

    let r = call("import_folder", json!({ "folder": src })).await;
    assert_eq!(text(&r)["imported"], 3, "{r:?}");

    let r = call("get_contact_sheet", json!({ "shoot_id": 1 })).await;
    assert_eq!(text(&r)["photos"].as_array().unwrap().len(), 3);
    match &r.content[1] {
        ContentBlock::Image(img) => assert_eq!(img.mime_type, "image/jpeg"),
        c => panic!("expected the sheet image, got {c:?}"),
    }

    let r = call(
        "set_verdict",
        json!({ "photo_ids": [1, 3], "verdict": "pick", "reason": "sharp" }),
    )
    .await;
    assert_eq!(text(&r)["changed"], json!([1, 3]));
    let r = call("list_photos", json!({ "verdict": "pick" })).await;
    assert_eq!(text(&r).as_array().unwrap().len(), 2);

    // A tool failure is a tool error the model can read, not a protocol error.
    let r = call("get_preview", json!({ "photo_id": 42 })).await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).as_str().unwrap().contains("no Photo with id 42"));

    client.cancel().await.unwrap();
}

/// Claude's app keeps the helper it started for days. Once Argus updates, that helper passes
/// the calls on to the new version's, which gives the AI its own guide before anything else.
#[tokio::test(flavor = "multi_thread")]
async fn a_helper_hands_over_when_argus_updates_under_it() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("library");
    argus_engine::library::Library::open(&lib).unwrap();
    let program = tmp.path().join("argus");
    // Put in place by another process: a helper another test starts meanwhile would hold our
    // file open for writing, and a program open for writing can't be run ("Text file busy").
    let update = |to: &str| {
        let put = format!(r#"cd "$1" && {to} && chmod +x new && mv new argus"#);
        let done = std::process::Command::new("sh")
            .args(["-c", &put, "sh"])
            .arg(tmp.path())
            .arg(env!("CARGO_BIN_EXE_argus"))
            .status();
        assert!(done.unwrap().success());
    };
    update(r#"cp "$2" new"#);
    let transport = TokioChildProcess::new(tokio::process::Command::new(&program).configure(|c| {
        c.args(["mcp", "--compact", "--library"])
            .arg(&lib)
            .env("ARGUS_CONFIG", tmp.path().join("libraries.json"))
            .env("ARGUS_LOG_DIR", tmp.path());
    }))
    .unwrap();
    let client = ().serve(transport).await.unwrap();
    // Without arguments, as MCP allows for a tool that needs none.
    let call = async |name: &'static str| {
        let r = client.call_tool(CallToolRequestParams::new(name));
        text(&r.await.unwrap())
    };
    assert!(call("start_here").await["guide"].is_string());
    assert!(call("list_shoots").await.is_array());

    // One that doesn't start: the helper goes on by itself.
    update("echo broken > new");
    assert!(call("list_shoots").await.is_array());

    // The next version, which leaves a mark when it starts.
    update(
        r#"printf '#!/bin/sh\necho "$ARGUS_TAKES_OVER" > "%s/ran"\nexec "%s" "$@"\n' "$1" "$2" > new"#,
    );
    let told = call("list_shoots").await;
    assert!(told.as_str().unwrap().contains("start_here"), "{told}");
    let ran = std::fs::read_to_string(tmp.path().join("ran"));
    assert_eq!(
        ran.unwrap().trim(),
        "1",
        "the new program knows it takes over"
    );
    assert!(call("start_here").await["guide"].is_string());
    assert!(call("list_shoots").await.is_array());
    assert!(!client.list_all_tools().await.unwrap().is_empty());
    client.cancel().await.unwrap();
}

/// After an update the Argus from before it stays open until the person restarts it. A helper
/// that is to take over leaves the work to the old one until then, which still can; one an AI
/// app starts by itself says what to do.
#[test]
fn a_new_helper_waits_for_the_restart_while_the_last_argus_is_open() {
    use argus_engine::{jobs, library::Library, tools::Tools};
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("library");
    drop(Library::open(&lib).unwrap());
    let mut open = jobs::Rounds::default();
    open.tick(&Tools::new(&lib), jobs::TickOptions::default())
        .unwrap();
    let before = argus_engine::library::SCHEMA_VERSION - 1;
    rusqlite::Connection::open(lib.join("library.db"))
        .unwrap()
        .pragma_update(None, "user_version", before)
        .unwrap();
    // No input: a helper that starts ends at once, and well.
    let helper = |takes_over: bool| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_argus"));
        c.args(["mcp", "--compact"])
            .env("ARGUS_CONFIG", tmp.path().join("libraries.json"))
            .env("ARGUS_LIBRARY", &lib)
            .env("ARGUS_LOG_DIR", tmp.path())
            .stdin(std::process::Stdio::null());
        if takes_over {
            c.env("ARGUS_TAKES_OVER", "1");
        }
        let out = c.output().unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let said = helper(true);
    assert!(said.contains("Restart to update"), "{said}");
    let said = helper(false);
    assert!(said.contains("serving the Library open in Argus"), "{said}");
    drop(open);
    let said = helper(true);
    assert!(said.contains("serving the Library open in Argus"), "{said}");
}

/// ChatGPT as Codex 0.180.0 speaks it (2026-12-31): no handshake, its name in every request.
#[test]
fn chatgpt_is_known_and_asks_the_person_only_about_what_undo_cant_take_back() {
    use std::io::{BufRead as _, Write as _};
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("library");
    let source = tmp.path().join("photos");
    for seed in 1..=160 {
        write_jpeg(&source.join(format!("{seed:03}.jpg")), seed);
    }
    argus_engine::library::Library::open(&lib).unwrap();
    let mut helper = std::process::Command::new(env!("CARGO_BIN_EXE_argus"))
        .args(["mcp", "--compact", "--library"])
        .arg(&lib)
        .env("ARGUS_CONFIG", tmp.path().join("libraries.json"))
        .env("ARGUS_LOG_DIR", tmp.path())
        // No patience at all: every call outlasts it, so every answer here was waited for.
        .env("ARGUS_CALL_SECONDS", "0")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = helper.stdin.take().unwrap();
    let mut from = std::io::BufReader::new(helper.stdout.take().unwrap()).lines();
    let mut ask = |method: &str, mut params: Value| -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "codex-mcp-client", "version": "0.180.0" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        writeln!(to, "{request}").unwrap();
        let reply: Value = serde_json::from_str(&from.next().unwrap().unwrap()).unwrap();
        reply["result"].clone()
    };
    assert!(ask("server/discover", json!({}))["instructions"].is_string());
    let tools = ask("tools/list", json!({}));
    // Codex's own rule (`requires_mcp_tool_approval`): what a tool doesn't say counts against it.
    let asks: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| {
            let says =
                |hint: &str, unsaid: bool| t["annotations"][hint].as_bool().unwrap_or(unsaid);
            !says("readOnlyHint", false)
                && (says("destructiveHint", true) || says("openWorldHint", true))
        })
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(asks, ["undo_batch", "run_export", "run_tool"]);
    let seen = std::fs::read_to_string(tmp.path().join("ai-apps.json")).unwrap();
    assert!(seen.contains("ChatGPT"), "{seen}");

    let mut waits = 0;
    let mut call = |name: &str, arguments: Value| -> Result<Value, String> {
        let mut call = json!({ "name": name, "arguments": arguments });
        let mut r = ask("tools/call", call.clone());
        if !name.ends_with("_tool") {
            call = json!({ "arguments": call });
        }
        call["name"] = json!("read_tool");
        while r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("still_working")
        {
            waits += 1;
            r = ask("tools/call", call.clone());
        }
        let said = r["content"][0]["text"].as_str().unwrap();
        if r["isError"] == true {
            return Err(said.into());
        }
        Ok(serde_json::from_str(said).unwrap())
    };
    call("start_here", json!({})).unwrap();
    let import = json!({ "name": "import_folder", "arguments": { "folder": source } });
    let imported = call("run_tool", import).unwrap();
    assert_eq!(imported["imported"], 160, "waited for, not run twice");
    call("start_brief", json!({ "photo_ids": [1] })).unwrap();
    // Codex would drop the middle of this many, so it hears that there are too many instead.
    let mut list = |a: Value| {
        call(
            "read_tool",
            json!({ "name": "list_photos", "arguments": a }),
        )
    };
    let refused = list(json!({})).unwrap_err();
    assert!(refused.contains("limit and offset"), "{refused}");
    let page = |photos: Value| -> Vec<i64> {
        let photos = photos.as_array().unwrap().iter();
        photos.map(|p| p["id"].as_i64().unwrap()).collect()
    };
    let three = page(list(json!({ "limit": 3 })).unwrap());
    let two = page(list(json!({ "limit": 2, "offset": 1 })).unwrap());
    assert_eq!((three.len(), &three[1..]), (3, &two[..]));
    // A heavily painted edit still reads: its strokes are counted, not listed, and a count
    // can't be saved as if it were the painting.
    let dots: Vec<Value> = (0..3000)
        .map(|i| json!({ "x": f64::from(i) / 3000.0, "y": 0.5, "r": 0.02 }))
        .collect();
    let paint = json!({ "id": "burn", "mask": { "kind": "brush", "dots": dots }, "adjust": { "exposure": -0.3 } });
    call(
        "save_draft",
        json!({ "drafts": [{ "photo_ids": [1], "name": "Painted", "local": [paint], "plan": plan() }] }),
    )
    .unwrap();
    let drafts = call(
        "read_tool",
        json!({ "name": "list_drafts", "arguments": { "photo_ids": [1], "full": true } }),
    );
    let recipe = &drafts.unwrap()["drafts"][0]["recipe"];
    assert_eq!(
        recipe["local"][0]["mask"]["dots"], "3000 dots, left out",
        "{recipe}"
    );
    let copied = call(
        "save_draft",
        json!({ "drafts": [{ "photo_ids": [1], "name": "Copied", "recipe": recipe, "plan": plan() }] }),
    );
    let refused = copied.unwrap_err();
    assert!(refused.contains("left out"), "{refused}");
    drop(to);
    helper.wait().unwrap();
    assert!(waits > 0, "nothing was slow");
    let brief = argus_engine::library::Library::open(&lib)
        .unwrap()
        .open_brief()
        .unwrap()
        .unwrap();
    assert_eq!(brief.app, "ChatGPT");
}

#[test]
fn local_agent_discovers_tools_and_cannot_save_stale_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("test.library");
    let source = tmp.path().join("photos");
    write_jpeg(&source.join("one.jpg"), 5);
    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_argus"))
            .args(args)
            .current_dir(tmp.path())
            .env("ARGUS_LOG_DIR", tmp.path())
            .output()
            .unwrap()
    };
    let run = |args: &[&str]| {
        let p = cli(args);
        assert!(
            p.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&p.stderr)
        );
        serde_json::from_slice::<Value>(&p.stdout).unwrap()
    };
    let found = run(&["tools", "--query", "black and white"]);
    let named = |t: &Value| t["name"] == "edit_recipe";
    assert!(found["tools"].as_array().unwrap().iter().any(named));
    assert!(run(&["tools"])
        .as_array()
        .unwrap()
        .contains(&json!("edit_recipe")));
    assert_eq!(
        run(&["describe", "propose_edits"])["inputSchema"]["required"],
        json!(["expected", "edits"])
    );
    let lib = lib.to_str().unwrap();
    assert!(!cli(&["doctor", "--library", lib]).status.success());
    assert!(!Path::new(lib).exists());
    let first = run(&[
        "tool",
        "import_folder",
        &json!({"folder":source}).to_string(),
        "--library",
        lib,
    ]);
    assert_eq!(first["imported"], 1);
    let call = |name: &str, args: Value| run(&["tool", name, &args.to_string(), "--library", lib]);
    let before = call("review_selection", json!({"photo_ids":[1]}));
    assert!(!cli(&[
        "tool",
        "edit_recipe",
        r#"{"photo_ids":[1],"set":{"exposure":1}}"#,
        "--library",
        lib
    ])
    .status
    .success());
    let args = json!({"photo_ids":[1],"by":1,"expected":before["revisions"]});
    let changed = call("rotate_photos", args.clone());
    assert_ne!(changed["revisions"]["1"], before["revisions"]["1"]);
    assert!(
        !cli(&["tool", "rotate_photos", &args.to_string(), "--library", lib])
            .status
            .success()
    );
    assert_eq!(
        call("list_versions", json!({"photo_id":1}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let result = run(&[
        "tool",
        "render_detail",
        r#"{"photo_id":1}"#,
        "--library",
        lib,
        "--out",
        "detail.jpg",
    ]);
    assert!(!result.to_string().contains("base64"));
    assert!(tmp.path().join("detail.jpg").is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn compact_agent_finishes_a_shoot_and_leaves_a_verified_handoff() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("photos");
    for i in 1..=3 {
        write_jpeg(&source.join(format!("{i}.jpg")), 2 * i + 1);
    }
    let lib = tmp.path().join("library");
    argus_engine::library::Library::open(&lib).unwrap();
    let transport = TokioChildProcess::new(
        tokio::process::Command::new(env!("CARGO_BIN_EXE_argus")).configure(|c| {
            c.args(["mcp", "--compact", "--library"])
                .arg(&lib)
                .env("ARGUS_QUEUE", "off")
                .env("ARGUS_LOG_DIR", tmp.path());
        }),
    )
    .unwrap();
    let client = ().serve(transport).await.unwrap();
    let tools = client.list_all_tools().await.unwrap();
    // Every chat pays for this listing before its first word. How to work belongs in the guide,
    // so shorten a description before raising this.
    let bytes = serde_json::to_vec(&tools).unwrap().len();
    assert!(
        tools.len() <= 22 && bytes < 17_000,
        "{} {bytes}",
        tools.len()
    );
    let call = |name: &'static str, a: Value| {
        let client = &client;
        async move {
            client
                .call_tool(CallToolRequestParams::new(name).with_arguments(args(a)))
                .await
                .unwrap()
        }
    };
    call("start_here", json!({})).await;
    let import = json!({"name":"import_folder","arguments":{"folder":source}});
    assert_eq!(
        text(&call("find_tools", json!({"name":"import_folder"})).await)["readOnly"],
        false
    );
    let by = |how: &str| call("find_tools", json!({ how: "import_folder" }));
    assert_eq!(text(&by("name").await), text(&by("query").await));
    let crop = text(&call("find_tools", json!({"query":"crop tighter"})).await);
    assert_eq!(crop["tools"][0]["name"], "propose_framing", "{crop}");
    assert_eq!(call("read_tool", import.clone()).await.is_error, Some(true));
    assert_eq!(text(&call("run_tool", import).await)["imported"], 3);
    let sheet = call("get_contact_sheet", json!({"shoot_id":1})).await;
    assert!(text(&sheet)["photos"][0].is_array());
    let cull = text(
        &call(
            "cull_batch",
            json!({"decisions":[
        {"photo_id":1,"verdict":"pick","reason":"focus","stars":4},
        {"photo_id":2,"verdict":"pick","stars":3},
        {"photo_id":3,"verdict":"reject"}]}),
        )
        .await,
    );
    assert!(cull["batch_id"].is_i64(), "{cull}");
    let review = text(&call("review_selection", json!({"picks_of":1})).await);
    assert!(review["selection"].as_str().unwrap().len() < 100);
    let render = call(
        "render_photo",
        json!({"photo_id":1,"set":{"exposure":0.2},"compare":true}),
    )
    .await;
    assert!(matches!(
        render.content.get(1),
        Some(ContentBlock::Image(_))
    ));
    assert!(text(&render).get("recipe").is_none());
    // Drafts leave the reviewed edits alone until they're committed.
    let drafts = json!({"drafts":[{"photo_ids":[1,2],"name":"Natural"}],"apply":true});
    call(
        "save_draft",
        json!({"drafts":[
            {"photo_ids":[1],"name":"Natural","set":{"exposure":0.2},"plan":plan()},
            {"photo_ids":[2],"name":"Natural","set":{"contrast":10},"plan":plan()}]}),
    )
    .await;
    let proofs = call("render_proofs", json!({"photo_ids":[1,2]})).await;
    assert!(matches!(
        proofs.content.get(1),
        Some(ContentBlock::Image(_))
    ));
    let unseen = call("commit_drafts", drafts.clone()).await;
    assert_eq!(unseen.is_error, Some(true), "{unseen:?}");
    // A slow machine looks at one a call and says which are left.
    let mut left = json!([1, 2]);
    while left != json!([]) {
        let seen = call("inspect_edit", json!({"photo_ids":left,"edit":"Natural"})).await;
        assert_ne!(text(&seen)["left"], left);
        left = text(&seen)["left"].clone();
    }
    assert_eq!(
        text(&call("review_selection", json!({"picks_of":1})).await)["revisions"],
        review["revisions"]
    );
    let applied = text(&call("commit_drafts", drafts).await);
    assert_eq!(
        call("review_selection", json!({"selection":review["selection"]}))
            .await
            .is_error,
        Some(true)
    );
    let reviewed = text(&call("review_selection", json!({"picks_of":1})).await);
    assert_eq!(reviewed["revisions"], applied["revisions"]);
    // Finishing the edits says nothing about whether Argus recorded an Export.
    let shoot_status = || {
        let reply = argus_engine::tools::Tools::new(&lib)
            .call_agent("agent_status", json!({"shoot_id":1}))
            .unwrap();
        let argus_engine::tools::Part::Json(status) = &reply[0] else {
            panic!()
        };
        status["shoot"].clone()
    };
    let before = shoot_status();
    assert_eq!(before["remaining_ids"], json!([]));
    assert_eq!(
        before["picks_without_recorded_export"],
        reviewed["photo_ids"]
    );
    let export = json!({"folder":tmp.path().join("final"),"format":"jpeg"});
    let mut plan = json!({"expected":reviewed["revisions"],"selection":reviewed["selection"],
        "photo_ids":reviewed["photo_ids"],"picks_of":1,"export":export});
    let run = text(&call("start_run", json!({"kind":"export","args":plan})).await);
    assert!(run["run_id"].is_i64(), "{run}");
    let done = text(&call("run_export", run).await);
    assert_eq!(done["exported"], 2, "{done}");
    plan["verify"] = json!(true);
    let files = text(&call("export_plan", plan).await);
    assert_eq!(files["receipts"].as_array().unwrap().len(), 2);
    let img = call(
        "inspect_export",
        json!({"photo_id":files["receipts"][0]["photo_id"],
        "export":export,"digest":files["receipts"][0]["digest"]}),
    )
    .await;
    assert_eq!(text(&img)["verified"], true);
    assert!(matches!(img.content.get(1), Some(ContentBlock::Image(_))));
    let saved = text(
        &call(
            "run_tool",
            json!({"name":"save_handoff","arguments":{
        "shoot_id":1,"selection":reviewed["selection"],"export":export,"skipped_ids":[3]}}),
        )
        .await,
    );
    assert_eq!(saved["verified_files"], 2, "{saved}");
    client.cancel().await.unwrap();
    let after = shoot_status();
    assert_eq!(after["last_handoff"], saved);
    assert_eq!(after["remaining_ids"], json!([]));
    assert_eq!(after["picks_without_recorded_export"], json!([]));
    argus_engine::library::Library::open(&lib)
        .unwrap()
        .set_recording_usage(false)
        .unwrap();
    assert_eq!(shoot_status()["picks_without_recorded_export"], Value::Null);
}

/// Set up as the person would: `argus connect claude`, the extension unpacked as Claude
/// unpacks it, and its launcher started with nothing but the person's home and config.
#[tokio::test(flavor = "multi_thread")]
async fn claudes_extension_follows_the_library_open_in_argus() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config/libraries.json");
    let cli = |args: &[&str]| {
        let p = std::process::Command::new(env!("CARGO_BIN_EXE_argus"))
            .args(args)
            .env("HOME", tmp.path())
            .env("ARGUS_CONFIG", &config)
            .env_remove("CODEX_HOME")
            .output()
            .unwrap();
        assert!(p.status.success(), "{}", String::from_utf8_lossy(&p.stderr));
        serde_json::from_slice::<Value>(&p.stdout).unwrap()
    };
    let made = cli(&["connect", "claude"]);
    // On a Mac with Claude this opened its Install window, for a file gone when the test ended.
    let next = made["next"].as_str().unwrap();
    assert!(next.contains("Only the installed Argus"), "{next}");
    let unpacked = tmp.path().join("extension");
    let unzip = std::process::Command::new("unzip")
        .args(["-q", made["file"].as_str().unwrap(), "-d"])
        .arg(&unpacked)
        .status()
        .unwrap();
    assert!(unzip.success());
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(unpacked.join("manifest.json")).unwrap()).unwrap();
    let start = &manifest["server"]["mcp_config"];
    let script = start["args"][0]
        .as_str()
        .unwrap()
        .replace("${__dirname}", unpacked.to_str().unwrap());
    let transport = TokioChildProcess::new(
        tokio::process::Command::new(start["command"].as_str().unwrap()).configure(|c| {
            c.arg(script)
                .env("HOME", tmp.path())
                .env("ARGUS_CONFIG", &config)
                .env("ARGUS_LOG_DIR", tmp.path());
        }),
    )
    .unwrap();
    let client = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("claude-ai", "0.1.0"),
    )
    .serve(transport)
    .await
    .unwrap();
    let call = |name: &'static str| {
        let client = &client;
        async move {
            client
                .call_tool(CallToolRequestParams::new(name).with_arguments(args(json!({}))))
                .await
                .unwrap()
        }
    };
    // Claude may start it before Argus has a Library.
    let none = call("start_here").await;
    assert_eq!(none.is_error, Some(true));
    assert!(text(&none).as_str().unwrap().contains("Open Argus"));

    let open = |name: &str| {
        let dir = tmp.path().join(name);
        argus_engine::library::Library::open(&dir).unwrap();
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, json!({ "current": dir }).to_string()).unwrap();
    };
    open("first");
    call("start_here").await;
    assert_eq!(text(&call("list_shoots").await), json!([]));
    open("second");
    let switched = call("list_shoots").await;
    assert_eq!(switched.is_error, Some(true));
    assert!(text(&switched).as_str().unwrap().contains("start_here"));
    let now = text(&call("start_here").await);
    assert!(now["library"].as_str().unwrap().ends_with("second"));
    assert_eq!(text(&call("list_shoots").await), json!([]));

    let apps = cli(&["connect"]);
    assert_eq!(apps["apps"][0]["connected"], true, "it has called: {apps}");
    client.cancel().await.unwrap();
}

/// What an AI app says before it edits: the `plan_first` Rule asks for one with every Draft.
fn plan() -> serde_json::Value {
    serde_json::json!({ "leads": "the people", "light_from": "the window, left", "quiet": ["nothing"], "feel": "calm" })
}
