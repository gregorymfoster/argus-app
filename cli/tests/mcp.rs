//! `argus mcp` end to end: a real MCP client spawns the binary over stdio, as Claude
//! Desktop does, and drives a temp Library through the tools.

use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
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
        .contains("Contact sheet"));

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

    let r = call("import_folder", json!({ "folder": src })).await;
    assert_eq!(text(&r)["imported"], 3, "{r:?}");

    let r = call("get_contact_sheet", json!({ "shoot_id": 1 })).await;
    assert_eq!(text(&r)["photos"][2]["n"], 3);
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
    let names = run(&["tools", "--query", "recipe"]);
    assert!(names.as_array().unwrap().contains(&json!("edit_recipe")));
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
    assert!(tools.len() <= 18 && serde_json::to_vec(&tools).unwrap().len() < 17000);
    let call = |name: &'static str, a: Value| {
        let client = &client;
        async move {
            client
                .call_tool(CallToolRequestParams::new(name).with_arguments(args(a)))
                .await
                .unwrap()
        }
    };
    let import = json!({"name":"import_folder","arguments":{"folder":source}});
    assert_eq!(
        text(&call("find_tools", json!({"name":"import_folder"})).await)["readOnly"],
        false
    );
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
    let applied = text(
        &call(
            "propose_edits",
            json!({"expected":review["revisions"],"apply":true,
        "edits":[{"photo_id":1,"set":{"exposure":0.2}},{"photo_id":2,"set":{"contrast":10}}]}),
        )
        .await,
    );
    assert_eq!(
        call("review_selection", json!({"selection":review["selection"]}))
            .await
            .is_error,
        Some(true)
    );
    let reviewed = text(&call("review_selection", json!({"picks_of":1})).await);
    assert_eq!(reviewed["revisions"], applied["revisions"]);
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
    let status = argus_engine::tools::Tools::new(&lib)
        .call_agent("agent_status", json!({"shoot_id":1}))
        .unwrap();
    let argus_engine::tools::Part::Json(status) = &status[0] else {
        panic!()
    };
    assert_eq!(status["shoot"]["last_handoff"], saved);
    assert_eq!(status["shoot"]["remaining_ids"], json!([]));
}
