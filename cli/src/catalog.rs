//! The compact catalog is a view of the same engine contract. Never forward an
//! unregistered name to the app's person-only command dispatcher from MCP.
use argus_engine::tools::{agent, Part, ToolSpec, Tools};
use argus_engine::{Error, Result};
use serde_json::{json, Value};

const CORE: &[&str] = &[
    "start_here",
    "agent_status",
    "list_shoots",
    "get_contact_sheet",
    "review_selection",
    "cull_batch",
    "render_photo",
    "save_draft",
    "render_proofs",
    "inspect_edit",
    "start_brief",
    "ask_person",
    "read_answer",
    "commit_drafts",
    "export_plan",
    "start_run",
    "run_export",
    "inspect_export",
    "undo_batch",
];

pub fn describe(name: &str) -> Result<Value> {
    let s = agent::specs()
        .into_iter()
        .find(|s| s.name == name)
        .ok_or_else(|| Error(format!("Unknown tool {name:?}. Search the catalog first.")))?;
    Ok(
        json!({"name":s.name, "description":s.description,"inputSchema":s.input_schema,
              "readOnly":s.read_only}),
    )
}

pub fn list(compact: bool) -> Vec<ToolSpec> {
    let mut specs = agent::specs();
    if !compact {
        return specs;
    }
    specs.retain(|s| CORE.contains(&s.name));
    for s in &mut specs {
        if matches!(s.name, "render_photo" | "get_contact_sheet")
            && s.input_schema["properties"]["compact"].is_object()
        {
            s.input_schema["properties"]["compact"]["default"] = json!(true);
        }
        if s.name == "save_draft" {
            // The plan's full schema is in describe; the listing names its fields.
            let d = &mut s.input_schema["properties"]["drafts"]["items"]["properties"];
            d["plan"] = json!({"type":"object"});
            d["plans"] = json!({"type":"object"});
        }
        if s.name == "review_selection" && s.input_schema["properties"]["short"].is_object() {
            s.input_schema["properties"]["short"]["default"] = json!(true);
        }
        s.description=match s.name {
            "render_photo"=>"Preview saved edit or try set without saving. compare shows both. Add original for three views. Check denoise.state. Use face or region at 100%. Find edit_recipe for slider paths.",
            "start_run"=>"Freeze reviewed Export. Pass photo_ids, expected and export (folder, format, quality, long_edge) in args. Include picks_of for all Picks. Use run_export next.",
            "undo_batch"=>"Undo an explicit batch using its returned revisions as expected.",
            "review_selection"=>"Review ordered photo_ids or picks_of (Shoot ID). Use returned revisions as expected. Reopen selection to detect conflicts.",
            "cull_batch"=>"Record different Verdicts and stars together. Person choices win. Keep batch_id and revisions for Undo.",
            _=>s.description,
        };
    }
    specs.push(ToolSpec {
        name:"find_tools",read_only:true,
        description:"Search all tools. query: the job in plain words, or an exact name for its instructions, schema and readOnly. Includes import_folder, masks and settings.",
        input_schema:json!({"type":"object","properties":{"query":{"type":"string"},"name":{"type":"string"}}}),
    });
    let schema = json!({"type":"object","required":["name","arguments"],"properties":{"name":{"type":"string"},"arguments":{"type":"object"}}});
    specs.push(ToolSpec {
        name: "read_tool",
        read_only: true,
        description: "Call a readOnly specialist from find_tools.",
        input_schema: schema.clone(),
    });
    specs.push(ToolSpec {name:"run_tool",read_only:false,description:"Call a write tool from find_tools. Check its schema and the user's scope before acting.",input_schema:schema});
    specs
}

pub fn call(tools: &Tools, compact: bool, name: &str, mut args: Value) -> Result<Vec<Part>> {
    if !compact {
        return tools.call_agent(name, args);
    }
    if !args.is_object() {
        return Err(Error("Pass an object of tool arguments.".into()));
    }
    match name {
        "find_tools" => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Search {
                name: Option<String>,
                query: Option<String>,
            }
            let a: Search = serde_json::from_value(args).map_err(|e| Error(e.to_string()))?;
            let query = a.query.unwrap_or_default();
            // A tool's exact name is asked for either way.
            let v = match a.name {
                Some(name) => describe(&name)?,
                None => describe(query.trim())
                    .unwrap_or_else(|_| crate::find::answer(&query, &agent::specs())),
            };
            Ok(vec![Part::Json(v)])
        }
        "read_tool" | "run_tool" => {
            let target = args["name"]
                .as_str()
                .ok_or_else(|| Error("Supply a tool name.".into()))?;
            if !args["arguments"].is_object() {
                return Err(Error("Supply an arguments object.".into()));
            }
            let read = describe(target)?["readOnly"] == true;
            if read != (name == "read_tool") {
                return Err(Error(format!(
                    "Use {} for {target}.",
                    if read { "read_tool" } else { "run_tool" }
                )));
            }
            tools.call_agent(target, args["arguments"].clone())
        }
        key if CORE.contains(&key) => {
            if matches!(key, "get_contact_sheet" | "render_photo") && args.get("compact").is_none()
            {
                args["compact"] = json!(true);
            }
            if key == "review_selection" && args.get("short").is_none() {
                args["short"] = json!(true);
            }
            tools.call_agent(name, args)
        }
        _ => Err(Error(format!(
            "Look up {name} with find_tools and use read_tool or run_tool."
        ))),
    }
}
