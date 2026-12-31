//! `argus mcp`: the tool layer ([`argus_engine::tools`]) as an MCP server over stdio, for
//! Claude Desktop, Claude Code and other MCP clients (ADR 0003). A thin transport: it lists
//! the engine's tool specs and forwards each call. stdout carries the protocol, so logs go
//! to stderr.

use crate::catalog;
use argus_engine::ai_apps::Places;
use argus_engine::tools::{Part, Tools};
use base64::Engine as _;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What an AI app reads on connecting. Claude's own app drops it and Codex reads the first
/// 512 characters, so it only leads to `start_here`, which every app gets
/// (`engine/src/guide.md`).
const INSTRUCTIONS: &str = "Argus is the person's photo Library on this Mac: cull, edit, retouch and export their photos with these tools. \
Call start_here before any other Argus tool. It returns the whole guide to working here, the job they handed you, their rules, their newest Shoots and the styles they chose before. Follow it: they need no skill or prompt of their own. \
Work on your own between the questions it tells you to ask, and put many Photos in one call. Originals are never modified. \
Need a tool that isn't listed? find_tools looks one up by name or topic, then read_tool or run_tool calls it.";
const _: () = assert!(INSTRUCTIONS.len() < 1000);

/// After this long without a call, the next one is likely another chat, which hasn't read the
/// guide: Claude's app keeps one helper for all of them.
const NEW_CHAT_AFTER: Duration = Duration::from_secs(20 * 60);

struct Server {
    /// The Library to stay on, or None to follow the one the app has open.
    pinned: Option<PathBuf>,
    open: Mutex<Option<Open>>,
    compact: bool,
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
        if call != "start_here" {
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
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("argus", argus_engine::VERSION))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = catalog::list(self.compact)
            .into_iter()
            .map(|s| {
                let schema = match s.input_schema {
                    serde_json::Value::Object(m) => m,
                    _ => unreachable!("tool schemas are objects"),
                };
                Tool::new(s.name, s.description, Arc::new(schema)).with_annotations(
                    ToolAnnotations::new().read_only(s.read_only).destructive(
                        !s.read_only
                            && (s.name.starts_with("remove_")
                                || s.name.starts_with("delete_")
                                || matches!(
                                    s.name,
                                    "run_export"
                                        | "run_tool"
                                        | "reconcile_delivery"
                                        | "free_up_space"
                                        | "clear_cache"
                                        | "set_keep_originals"
                                        | "compress_originals"
                                        | "merge_shoots"
                                        | "relink_originals"
                                        | "undo_batch"
                                        | "export_photos"
                                        | "add_to_apple_photos"
                                        | "send_to_photos"
                                )),
                    ),
                )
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
        let name = request.name.to_string();
        let client = context
            .peer
            .peer_info()
            .map(|i| i.client_info.name.clone())
            .unwrap_or_default();
        let tools = match self.tools(&name, &client) {
            Ok(tools) => tools,
            Err(e) => return Ok(CallToolResult::error(vec![ContentBlock::text(e.0)]).into()),
        };
        let args = request
            .arguments
            .map(serde_json::Value::Object)
            .unwrap_or_default();
        let compact = self.compact;
        // Tools hit SQLite and decode images: keep them off the async workers.
        let out = tokio::task::spawn_blocking(move || {
            let out = catalog::call(&tools, compact, &name, args);
            if name == "ask_person" && out.is_ok() {
                argus_engine::ai_apps::show_argus(&client);
            }
            out
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(match out {
            Ok(parts) => CallToolResult::success(parts.into_iter().map(content).collect()),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e.to_string())]),
        }
        .into())
    }
}

fn content(part: Part) -> ContentBlock {
    match part {
        Part::Json(v) => ContentBlock::text(v.to_string()),
        Part::Jpeg(bytes) => ContentBlock::image(
            base64::engine::general_purpose::STANDARD.encode(bytes),
            "image/jpeg",
        ),
    }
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
        // The client may start before Argus has a Library: each call then says so.
        eprintln!("argus mcp: serving the Library open in Argus on stdio");
    }
    let server = Server {
        pinned: library.map(Path::to_path_buf),
        open: Mutex::default(),
        compact,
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
            if let Some(client) = running.peer().peer_info() {
                Places::of_this_mac().saw(&client.client_info.name);
            }
            running.waiting().await?;
            Ok(())
        })
}
