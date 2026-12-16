//! `argus mcp`: the tool layer ([`argus_engine::tools`]) as an MCP server over stdio, for
//! Claude Desktop, Claude Code and other MCP clients (ADR 0003). A thin transport: it lists
//! the engine's tool specs and forwards each call. stdout carries the protocol, so logs go
//! to stderr.

use crate::catalog;
use argus_engine::tools::{agent, Part, Tools};
use base64::Engine as _;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use std::path::Path;
use std::sync::Arc;

const INSTRUCTIONS: &str = "Argus is a photo Library on this Mac. Photos are grouped into \
Shoots (one per Import). A Verdict is a Lightroom-style flag: pick, reject or unflagged. \
Stacks group bursts of the same moment, best frame first. Before judging any Photo, look at \
its Shoot's Contact sheet (get_contact_sheet) so you know the whole outing. The person's own \
flags win over yours. Use review_selection and pass expected revisions on Recipe writes and Undo. Use propose_edits for different settings per Photo. Only set apply to true when the person asks to apply the edits now. On conflict show the proposed Recipe with render_photo before trying again. For all Picks use review_selection with picks_of and pass picks_of to start_run.args. Verify files with export_plan verify:true, then look at inspect_export. Check work_shoot for pending jobs. Use save_handoff before leaving a Shoot. In compact mode find_tools looks up any missing tool by name, then read_tool or run_tool calls it. Originals are never modified.";

struct Server {
    tools: Arc<Tools>,
    compact: bool,
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("argus", agent::VERSION))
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
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let tools = self.tools.clone();
        let name = request.name.to_string();
        let args = request
            .arguments
            .map(serde_json::Value::Object)
            .unwrap_or_default();
        let compact = self.compact;
        // Tools hit SQLite and decode images: keep them off the async workers.
        let out = tokio::task::spawn_blocking(move || catalog::call(&tools, compact, &name, args))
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

pub fn run(library: &Path, compact: bool) -> Result<(), Box<dyn std::error::Error>> {
    // Fail fast on a bad Library path rather than on the first tool call.
    if !argus_engine::library::Library::is_library(library) {
        return Err(format!("No existing Argus Library at {}", library.display()).into());
    }
    argus_engine::library::Library::open(library)?;
    let server = Server {
        compact,
        tools: Arc::new(Tools::new(library)),
    };
    eprintln!("argus mcp: serving Library {} on stdio", library.display());
    // Reviewing a selection should not start unrelated queued deliveries or imports.
    // The window runs the Queue. Headless clients may explicitly opt in.
    let root = library.to_path_buf();
    let _queue = (std::env::var("ARGUS_QUEUE").as_deref() == Ok("on"))
        .then(|| argus_engine::jobs::Worker::start(move || Some(root.clone()), Tools::new));
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async {
            server
                .serve(rmcp::transport::stdio())
                .await?
                .waiting()
                .await?;
            Ok(())
        })
}
