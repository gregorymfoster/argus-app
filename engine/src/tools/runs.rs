//! Resumable runs: an Export records its selection and effective edits
//! here, so a quit, a crash or a closed lid never loses it ([`crate::library::Run`]).

use super::*;

pub(super) fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "start_run",
            description: "Record an Export before it starts, so it finishes after a quit or crash: kind export, args {photo_ids, export (export_photos' settings, without photo_ids), send? ([apple_photos, google_photos]: where the files go once all are out, as send_photos), album?}. Pass expected revisions and selection from review_selection. For all Picks, pass picks_of with the Shoot ID. Call run_export with the returned run_id. Keeps the Mac from idle sleep while it runs. A run whose process is gone resumes on the Queue from the Photo it reached.",
            input_schema: json!({ "type": "object", "required": ["kind", "args"], "properties": {
                "kind": { "enum": ["export"] },
                "label": { "type": "string" },
                "args": { "type": "object", "required": ["photo_ids", "export"], "properties": {
                    "photo_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1 },
                    "expected":{"type":"object"}, "export": { "type": "object" },
                    "selection":{"type":"string"}, "picks_of":{"type":"integer"},
                    "sequence_ids":{"type":"array","items":{"type":"integer"}},
                    "allow_rejected":{"type":"boolean","description":"Only when deliberately exporting a person's Rejects."},
                    "send": { "type": "array", "items": { "enum": ["apple_photos", "google_photos"] } },
                    "album": { "type": "string" } } } } }),
            read_only: false,
        },
        ToolSpec {
            name: "reconcile_delivery",
            description: "Check the destination with the person first. Pass the failed job’s entire args.uncertain list as uncertain and the paths that arrived as accepted. An empty accepted list resends the uncertain files.",
            input_schema: json!({"type":"object","required":["job_id","uncertain","accepted"],"properties":{
                "job_id":{"type":"integer"}, "uncertain":{"type":"array","items":{"type":"string"}},
                "accepted":{"type":"array","items":{"type":"string"}}}}),
            read_only:false,
        },
        ToolSpec {
            name: "run_export",
            description:"Write a saved Export or resume one. Use action status for progress or stop for cancellation. Delivery runs separately in the Queue.",
            input_schema:json!({"type":"object","required":["run_id"],"properties":{"run_id":{"type":"integer"},"action":{"enum":["write","status","stop"]}}}),
            read_only:false,
        },
        ToolSpec {
            name: "finish_run",
            description: "End a run from start_run: done, or stopped (the person stopped it: the file being written is cleared, the finished ones stay).",
            input_schema: json!({ "type": "object", "required": ["run_id"], "properties": {
                "run_id": { "type": "integer" },
                "stopped": { "type": "boolean" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "list_runs",
            description: "Exports and Imports not finished: running, or paused (note quit: Argus quit or crashed and the Queue finishes it; card: its card is not connected), with how many Photos are done.",
            input_schema: json!({ "type": "object", "properties": {} }),
            read_only: true,
        },
    ]
}

impl Tools {
    pub(super) fn call_runs(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        _batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "start_run" => {
                let mut a: StartRun = parse(args)?;
                if a.kind != "export" {
                    return Err(Error("Only Export runs may be started here".into()));
                }
                let ids = a.args.get("photo_ids").and_then(Value::as_array);
                let total = ids.map_or(0, |v| v.len()) as i64;
                if total == 0 || !a.args.get("export").is_some_and(Value::is_object) {
                    return Err(Error(
                        "start_run needs args.photo_ids and args.export".into(),
                    ));
                }
                let label = a.label.unwrap_or_else(|| format!("Exporting {total}"));
                let id = lib.atomic(|lib| {
                    super::exports::freeze(lib, &mut a.args)?;
                    lib.start_run(&a.kind, &label, &a.args, total)
                })?;
                // The window drives this run across many tool calls, so it can't hold a
                // LiveRun; finish_run lets the Mac sleep again.
                crate::power::hold_awake(&crate::library::awake_name(lib.root(), id), true);
                one(json!({ "run_id": id }))
            }
            "reconcile_delivery" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Confirm {
                    job_id: i64,
                    uncertain: Vec<String>,
                    accepted: Vec<String>,
                }
                let a: Confirm = parse(args)?;
                lib.reconcile_delivery(a.job_id, &a.uncertain, &a.accepted)?;
                one(json!({"queued":a.job_id}))
            }
            "run_export" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request {
                    run_id: i64,
                    action: Option<String>,
                }
                let a: Request = parse(args)?;
                let run = lib.run(a.run_id)?;
                if run.kind != "export" {
                    return Err(Error("Not an Export".into()));
                }
                match a.action.as_deref().unwrap_or("write") {
                    "status" => one(json!({"done":run.done,"total":run.total,"status":run.status})),
                    "stop" => {
                        lib.set_setting(&format!("export-stop-{}", run.id), &json!(true))?;
                        one(json!({"stopping":run.id}))
                    }
                    "write" => one(jobs::drive_export(self, None, &lib, &run)?),
                    _ => Err(Error("Unknown Export action".into())),
                }
            }
            "finish_run" => {
                let a: FinishRun = parse(args)?;
                one(end_run(&lib, a.run_id, a.stopped.unwrap_or(false))?)
            }
            "list_runs" => one(lib.unfinished_runs()?),
            other => Err(unknown_tool(other)),
        }
    }
}

/// End a run ([`Library::end_run`]) and let the Mac sleep again.
fn end_run(lib: &Library, id: crate::library::RunId, stopped: bool) -> Result<Value> {
    let run = lib.end_run(id, stopped)?;
    crate::power::hold_awake(&crate::library::awake_name(lib.root(), id), false);
    Ok(serde_json::to_value(run).unwrap_or_default())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartRun {
    kind: String,
    label: Option<String>,
    args: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FinishRun {
    run_id: i64,
    stopped: Option<bool>,
}
