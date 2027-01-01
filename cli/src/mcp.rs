//! `argus mcp`: the tool layer ([`argus_engine::tools`]) as an MCP server over stdio, for
//! Claude Desktop, Claude Code and other MCP clients (ADR 0003). A thin transport: it lists
//! the engine's tool specs and forwards each call. stdout carries the protocol, so logs go
//! to stderr.

use crate::catalog;
use crate::handover::{Handover, Who};
use crate::slow::Slow;
use argus_engine::ai_apps::{AiApp, Places};
use argus_engine::board;
use argus_engine::tools::{Part, Tools};
use base64::Engine as _;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::{Peer, RequestContext, ServiceError};
use rmcp::{ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What an AI app reads on connecting. Claude's own app drops it and Codex shows its model
/// about the first 250 characters, so it only leads to `start_here`, which every app gets
/// (`engine/src/guide.md`).
const INSTRUCTIONS: &str = "Argus is the person's photo Library on this Mac: cull, edit, retouch and export their photos with these tools. \
Call start_here before any other Argus tool. It returns the whole guide to working here, the job they handed you, their rules, their newest Shoots and the styles they chose before. Follow it: they need no skill or prompt of their own. \
Work on your own between the questions it tells you to ask, and put many Photos in one call. Originals are never modified. \
Need a tool that isn't listed? find_tools looks one up by name or topic, then read_tool or run_tool calls it.";
const _: () = assert!(INSTRUCTIONS.len() < 1000);

/// After this long without a call, the next one is likely another chat, which hasn't read the
/// guide: Claude's app keeps one helper for all of them.
const NEW_CHAT_AFTER: Duration = Duration::from_secs(20 * 60);

/// How long a call may keep the AI waiting before it hears that the work goes on: well inside
/// what every app allows, and often enough to tell the person how far it is. A test sets
/// ARGUS_CALL_SECONDS.
fn patience() -> Duration {
    let set = std::env::var("ARGUS_CALL_SECONDS").ok();
    Duration::from_secs_f64(set.and_then(|s| s.parse().ok()).unwrap_or(100.0))
}

struct Server {
    /// The Library to stay on, or None to follow the one the app has open.
    pinned: Option<PathBuf>,
    open: Mutex<Option<Open>>,
    compact: bool,
    slow: Slow<argus_engine::Result<Vec<Part>>>,
    handover: Handover,
}

/// The Library the client has been told about, and when it last called.
struct Open {
    tools: Arc<Tools>,
    last: Instant,
}

impl Server {
    /// The tools for this call by `client`. Nothing runs before the client has the guide, nor
    /// when the person has switched Libraries: ids mean other Photos there.
    fn tools(&self, call: &str, client: &str) -> argus_engine::Result<Arc<Tools>> {
        let refuse = |why: String| Err(argus_engine::Error(why));
        let now = match &self.pinned {
            Some(p) => p.clone(),
            None => argus_engine::libraries::open_in_app()?,
        };
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if call == "start_here" {
            Places::of_this_mac().saw(client);
        } else {
            return match &mut *open {
                Some(o) if o.tools.library() != now => refuse(format!(
                    "The person opened another Library in Argus: {}. Photo and Shoot ids from {} don't apply there. Call start_here, then find the Photos again.",
                    now.display(),
                    o.tools.library().display()
                )),
                Some(o) if o.last.elapsed() < NEW_CHAT_AFTER => {
                    o.last = Instant::now();
                    Ok(o.tools.clone())
                }
                _ => refuse(
                    "Call start_here first. It has the guide to working in Argus and what the person wants done.".into(),
                ),
            };
        }
        let tools = Arc::new(Tools::new(now).for_client(client));
        *open = Some(Open {
            tools: tools.clone(),
            last: Instant::now(),
        });
        Ok(tools)
    }

    /// The helper of a newer Argus, which answers in this one's place once Argus has updated.
    /// It asks for start_here first, so the AI also reads the new guide. An answer still owed
    /// here is given here.
    async fn next(&self, context: &RequestContext<RoleServer>) -> Option<Peer<RoleClient>> {
        if self.slow.owes() {
            return None;
        }
        match self.handover.who(context.client_info()).await {
            Who::Us => None,
            Who::Next { peer, first } => {
                if first {
                    // An app that can't hear it keeps its list; the calls go on either way.
                    let _ = context.peer.notify_tool_list_changed().await;
                }
                Some(peer)
            }
        }
    }
}

/// What the new helper couldn't answer, as this one's own error.
fn passed_on(e: ServiceError) -> ErrorData {
    match e {
        ServiceError::McpError(e) => e,
        e => ErrorData::internal_error(e.to_string(), None),
    }
}

/// The name the client gives. Codex and ChatGPT speak the 2026-07-28 protocol, which has no
/// handshake: the name comes with each request.
fn caller(context: &RequestContext<RoleServer>) -> String {
    context.client_info().map(|i| i.name).unwrap_or_default()
}

/// What a client goes by when it decides whether to ask the person before a call. ChatGPT asks
/// about each write that is destructive or reaches outside, and takes an unsaid one as yes, so
/// a Draft or a saved edit says it is neither: it stays in the Library and Undo takes it back.
fn hints(tool: &str, read_only: bool) -> ToolAnnotations {
    let lasting = tool.starts_with("remove_")
        || tool.starts_with("delete_")
        || matches!(
            tool,
            "clear_cache"
                | "compress_originals"
                | "free_up_space"
                | "merge_shoots"
                | "relink_originals"
                | "set_keep_originals"
                | "undo_batch"
        );
    // Files, other apps, other services, and `run_tool`, which can call any of them.
    let outside = matches!(
        tool,
        "add_backup_place"
            | "add_to_apple_photos"
            | "deep_models"
            | "download_originals"
            | "export_photos"
            | "finish_shoot"
            | "meaning_model"
            | "reconcile_delivery"
            | "run_backup"
            | "run_export"
            | "run_tool"
            | "send_to_photos"
            | "update_backup_place"
    );
    let hints = ToolAnnotations::new()
        .read_only(read_only)
        .destructive(!read_only && (lasting || outside));
    if read_only {
        return hints;
    }
    hints.open_world(outside)
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let can = ServerCapabilities::builder()
            .enable_tools()
            .enable_tool_list_changed()
            .build();
        ServerConfig::new(can)
            .with_server_info(Implementation::new("argus", argus_engine::VERSION))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if let Some(next) = self.next(&context).await {
            return next.list_tools(request).await.map_err(passed_on);
        }
        // The first thing every client asks.
        Places::of_this_mac().saw(&caller(&context));
        let tools = catalog::list(self.compact)
            .into_iter()
            .map(|s| {
                let schema = match s.input_schema {
                    Value::Object(m) => m,
                    _ => unreachable!("tool schemas are objects"),
                };
                Tool::new(s.name, s.description, Arc::new(schema))
                    .with_annotations(hints(s.name, s.read_only))
            })
            .collect();
        Ok(ListToolsResult {
            tools,
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if let Some(next) = self.next(&context).await {
            let answer = next.call_tool(request).await.map_err(passed_on)?;
            return Ok(answer.into());
        }
        let name = request.name.to_string();
        let client = caller(&context);
        let tools = match self.tools(&name, &client) {
            Ok(tools) => tools,
            Err(e) => return Ok(CallToolResult::error(vec![ContentBlock::text(e.0)]).into()),
        };
        // A client may leave them out for a tool that needs none.
        let args = Value::Object(request.arguments.unwrap_or_default());
        let compact = self.compact;
        let reads = reads(&client);
        let (tool, given) = asked_for(&name, &args);
        let tool = tool.to_string();
        let read_only = catalog::describe(&tool).is_ok_and(|s| s["readOnly"] == true);
        let asked = format!("{}\n{tool}\n{given}", tools.library().display());
        // Tools hit SQLite and decode images: keep them off the async workers.
        let called = tool.clone();
        let slow = self.slow.run(asked, patience(), move || {
            let out = catalog::call(&tools, compact, &name, args);
            if called == "ask_person" && out.is_ok() {
                argus_engine::ai_apps::show_argus(&client);
            }
            out
        });
        let Some(out) = slow.await else {
            return Ok(
                CallToolResult::success(vec![ContentBlock::text(working(&tool, compact))]).into(),
            );
        };
        let out = out.map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(match out {
            Ok(parts) => reply(parts, read_only, reads),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e.to_string())]),
        }
        .into())
    }
}

/// The tool a call is for and what it's given, whichever way it's called. So `read_tool` waits
/// for a write that is still running, and ChatGPT, which asks the person before every
/// run_export, doesn't ask again for each wait.
fn asked_for<'a>(name: &'a str, args: &'a Value) -> (&'a str, &'a Value) {
    match (name, args["name"].as_str()) {
        ("read_tool" | "run_tool", Some(tool)) => (tool, &args["arguments"]),
        _ => (name, args),
    }
}

/// What the AI reads when a call to `tool` outlasts [`patience`].
fn working(tool: &str, compact: bool) -> String {
    let again = if compact {
        format!("call read_tool with name {tool} and the same arguments")
    } else {
        "make the same call again".into()
    };
    let running: Vec<_> = argus_engine::progress::snapshot()
        .into_iter()
        .map(|t| json!({ "what": t.label, "done": t.done, "of": t.total, "seconds": t.elapsed_s.round(), "seconds_left": t.eta_s.map(f64::round) }))
        .collect();
    json!({
        "still_working": true,
        "running": running,
        "next": format!("Nothing is wrong and the work goes on. Tell the person how far it is, then {again} to wait for its answer."),
    })
    .to_string()
}

/// How many characters of one answer the AI in `client` gets to read. ChatGPT shows its model
/// about 48,000 and drops the middle of a longer one (Codex 0.180.0), so Photos would go
/// missing from a list and nobody would know. Claude's apps stop at about 150,000.
fn reads(client: &str) -> usize {
    match AiApp::of_client(client) {
        Some(AiApp::Chatgpt) => 45_000,
        _ => 140_000,
    }
}

/// One answer, as the app will take it: its pictures fit together, and words the AI would only
/// see part of become a sentence that says so.
fn reply(mut parts: Vec<Part>, read_only: bool, reads: usize) -> CallToolResult {
    let length = |parts: &[Part]| -> usize {
        let of = |p: &Part| match p {
            Part::Json(v) => v.to_string().len(),
            Part::Jpeg(_) => 0,
        };
        parts.iter().map(of).sum()
    };
    if length(&parts) > reads {
        for part in &mut parts {
            if let Part::Json(v) = part {
                fold_strokes(v);
            }
        }
    }
    let long = length(&parts);
    if long <= reads {
        let pictures = parts.iter_mut().filter_map(|p| match p {
            Part::Jpeg(bytes) => Some(std::mem::take(bytes)),
            Part::Json(_) => None,
        });
        return match board::fit_answer(pictures.collect()) {
            Ok(fitted) => {
                let mut fitted = fitted.into_iter();
                let blocks = parts.into_iter().filter_map(|p| match p {
                    Part::Json(v) => Some(ContentBlock::text(v.to_string())),
                    Part::Jpeg(_) => fitted.next().map(picture),
                });
                CallToolResult::success(blocks.collect())
            }
            Err(e) => CallToolResult::error(vec![ContentBlock::text(format!(
                "{e}. Ask for fewer Photos at a time."
            ))]),
        };
    }
    let less = "Ask for less at a time: fewer photo_ids, one Shoot, or limit and offset where the tool has them.";
    if read_only {
        return CallToolResult::error(vec![ContentBlock::text(format!(
            "This answer is {long} characters and you would only be shown part of it. {less}"
        ))]);
    }
    CallToolResult::success(vec![ContentBlock::text(format!(
        "Done. The answer is {long} characters and you would only be shown part of it, so read back what you need. {less}"
    ))])
}

/// Put a count in place of every brush stroke. A painted Mask can hold thousands of dots, which
/// no AI reads and which would push out the rest of the edit. A count isn't a stroke, so a
/// Recipe sent back with one is refused instead of losing the person's painting.
fn fold_strokes(v: &mut Value) {
    match v {
        Value::Object(fields) => {
            for (name, value) in fields {
                match value.as_array().map(Vec::len) {
                    Some(n) if name == "dots" => *value = format!("{n} dots, left out").into(),
                    _ => fold_strokes(value),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(fold_strokes),
        _ => {}
    }
}

fn picture(jpeg: Vec<u8>) -> ContentBlock {
    ContentBlock::image(
        base64::engine::general_purpose::STANDARD.encode(jpeg),
        "image/jpeg",
    )
}

pub fn run(library: Option<&Path>, compact: bool) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(library) = library {
        // Fail fast on a bad Library path rather than on the first tool call.
        if !argus_engine::library::Library::is_library(library) {
            return Err(format!("No existing Argus Library at {}", library.display()).into());
        }
        argus_engine::library::Library::open(library)?;
        eprintln!("argus mcp: serving Library {} on stdio", library.display());
    } else {
        // The one before goes on until this one can open the Library.
        if std::env::var_os(crate::handover::TAKES_OVER).is_some() {
            if let Ok(library) = argus_engine::libraries::open_in_app() {
                argus_engine::library::Library::open(&library)?;
            }
        }
        // The client may start before Argus has a Library: each call then says so.
        eprintln!("argus mcp: serving the Library open in Argus on stdio");
    }
    let server = Server {
        pinned: library.map(Path::to_path_buf),
        open: Mutex::default(),
        compact,
        slow: Slow::default(),
        handover: Handover::watch(),
    };
    // Reviewing a selection should not start unrelated queued deliveries or imports.
    // The window runs the Queue. Headless clients may explicitly opt in.
    let root = library.map(Path::to_path_buf);
    let root = move || {
        root.clone()
            .or_else(|| argus_engine::libraries::open_in_app().ok())
    };
    let _queue = (std::env::var("ARGUS_QUEUE").as_deref() == Ok("on"))
        .then(|| argus_engine::jobs::Worker::start(root, Tools::new));
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let running = server.serve(rmcp::transport::stdio()).await?;
            running.waiting().await?;
            Ok(())
        })
}
