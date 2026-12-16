//! Shared external client contract. The window has separate, person-authored commands.
//! Both local transports advertise and enforce the same revision requirements here.
use super::*;

pub(super) type Expected = Option<BTreeMap<PhotoId, String>>;

fn requires_review(name: &str) -> bool {
    matches!(
        name,
        "write_recipe"
            | "edit_recipe"
            | "propose_edits"
            | "add_mask"
            | "edit_mask"
            | "remove_mask"
            | "undo_batch"
            | "apply_shoot_look"
            | "apply_preset"
            | "auto_edit"
            | "white_balance"
            | "apply_framing"
            | "rotate_photos"
            | "paste_settings"
            | "add_spot"
            | "edit_spot"
            | "remove_spot"
            | "set_look"
            | "remove_look"
            | "sync_to_look"
            | "accept_suggestion"
    )
}

fn require(schema: &mut Value, key: &str) {
    if let Some(keys) = schema["required"].as_array_mut() {
        if !keys.iter().any(|k| k == key) {
            keys.push(json!(key));
        }
    } else {
        schema["required"] = json!([key]);
    }
}

pub fn specs() -> Vec<ToolSpec> {
    let mut all = Tools::specs();
    for spec in &mut all {
        let s = &mut spec.input_schema;
        if matches!(spec.name, "set_verdict" | "set_rating") {
            s["properties"]["as"]["enum"] = json!(["ai"]);
            spec.description = if spec.name == "set_rating" {
                "Set AI stars (0 to 5). Keeps the person's ratings. Save batch_id and revisions for Undo."
            } else {
                "Set an AI Verdict with an optional reason. Keeps the person's flags. Save batch_id and revisions for Undo."
            };
        }
        if requires_review(spec.name) {
            s["properties"]["expected"] = json!({
                "type":"object","additionalProperties":{"type":"string"},
                "description":"Revisions from review_selection for affected Photos, including sources."
            });
            require(s, "expected");
            if spec.name == "undo_batch" {
                require(s, "batch_id");
                spec.description = "Undo an explicit assistant batch using its returned revisions. Refuses newer changes. Supply photo_ids to restore only those Photos without changing shared Looks.";
            }
        }
        if spec.name == "export_photos" {
            require(s, "expected");
        }
        if spec.name == "start_run" {
            require(&mut s["properties"]["args"], "expected");
        }
    }
    all
}

impl Tools {
    pub fn call_agent(&self, name: &str, mut args: Value) -> Result<Vec<Part>> {
        if !Library::is_library(&self.library) {
            return Err(Error("Open an existing Argus Library first.".into()));
        }
        if matches!(name, "set_verdict" | "set_rating") && args["as"] == "person" {
            return Err(Error(
                "Record personal decisions in Argus or via flag/rate --person.".into(),
            ));
        }
        if (requires_review(name) && !args["expected"].is_object())
            || (name == "undo_batch" && !args["batch_id"].is_i64())
            || (name == "export_photos" && !args["expected"].is_object())
            || (name == "start_run" && !args["args"]["expected"].is_object())
        {
            return Err(Error("Use review_selection first. Supply its revisions as expected (inside args for start_run). For Undo supply the explicit batch_id and revisions returned by that edit.".into()));
        }
        // The Shoot match reads the hero too. Include it in the same snapshot
        // as the targets. The matcher never applies a change to the hero.
        if name == "apply_shoot_look" {
            let hero = args["photo_id"].clone();
            if let Some(ids) = args["photo_ids"].as_array_mut() {
                if !ids.contains(&hero) {
                    ids.push(hero);
                }
            }
        }
        self.call(name, args)
    }
}

/// Heavy analysis happens before this transaction. Recheck the affected Photos and
/// assemble the receipt while the same transaction still owns the write.
pub(super) fn reviewed(
    lib: &mut Library,
    expected: &Expected,
    ids: &[PhotoId],
    write: impl FnOnce(&mut Library) -> Result<Vec<Part>>,
) -> Result<Vec<Part>> {
    if expected.is_none() {
        return write(lib);
    }
    lib.atomic(|lib| {
        lib.check_revisions(ids, expected.as_ref())?;
        let mut parts = write(lib)?;
        if let Some(Part::Json(v)) = parts.first_mut() {
            v["revisions"] = json!(lib.revisions(ids)?);
        }
        Ok(parts)
    })
}

pub const VERSION: &str = match option_env!("ARGUS_RELEASE_VERSION") {
    Some(v) => v,
    None => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
};

pub(super) fn status_spec() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name:"agent_status",
        description:"Check the connected Library, helper version, Queue worker and resumable Runs. Include shoot_id for Picks, remaining edits and handoff status.",
        input_schema:json!({"type":"object","properties":{"shoot_id":{"type":"integer"}}}),
        read_only:true,
    }, ToolSpec {
        name:"save_handoff",
        description:"Remember a reviewed selection in this Shoot for the next session. Include skipped_ids and optionally export settings to verify its files now. agent_status shows the last checkpoint.",
        input_schema:json!({"type":"object","required":["shoot_id","selection"],"properties":{
            "shoot_id":{"type":"integer"},"selection":{"type":"string"},
            "skipped_ids":{"type":"array","items":{"type":"integer"},"uniqueItems":true},
            "export":{"type":"object"}
        }}),
        read_only:false,
    }]
}

fn handoff_key(shoot: ShootId) -> String {
    format!("assistant.handoff.{shoot}")
}

fn checkpoint(lib: &mut Library, args: Value) -> Result<Vec<Part>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Save {
        shoot_id: ShootId,
        selection: String,
        #[serde(default)]
        skipped_ids: Vec<PhotoId>,
        export: Option<Value>,
    }
    let a: Save = parse(args)?;
    let key = lib.library_id()?;
    let read = |lib: &Library| {
        let (ids, _) = library::reopen(lib, &key, &a.selection)?;
        for id in ids.iter().chain(&a.skipped_ids) {
            if lib.find_photo(*id)?.shoot_id != a.shoot_id {
                return Err(Error("Handoff Photos must belong to one Shoot.".into()));
            }
        }
        Ok(ids)
    };
    let ids = lib.snapshot(read)?;
    let mut saved =
        json!({"selection":a.selection,"reviewed":ids.len(),"skipped_ids":a.skipped_ids});
    // Hash the files outside the write transaction. Never infer verification
    // from a completed Run, or persist a caller-provided claim of success.
    if let Some(settings) = &a.export {
        let parts = exports::plan(
            lib,
            json!({"photo_ids":ids,"selection":a.selection,"export":settings,"verify":true}),
        )?;
        if let Some(Part::Json(plan)) = parts.first() {
            saved["verified_files"] = json!(plan["receipts"].as_array().map_or(0, Vec::len));
            saved["needs_export"] = plan["changes"].clone();
            saved["export"] = settings.clone();
        }
    }
    lib.atomic(|lib| {
        let ids = read(lib)?;
        let mut applied = 0;
        for id in ids {
            if lib.read_recipe(id)?.is_some_and(|r| r.author == Author::Ai) {
                applied += 1;
            }
        }
        saved["assistant_edits"] = json!(applied);
        lib.set_setting(&handoff_key(a.shoot_id), &saved)?;
        one(saved)
    })
}

impl Tools {
    pub(super) fn agent_status(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        _batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        if name == "save_handoff" {
            return checkpoint(&mut lib, args);
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Status {
            shoot_id: Option<ShootId>,
        }
        let a: Status = parse(args)?;
        lib.snapshot(|lib| {
            let runs = lib.unfinished_runs()?.into_iter().map(|r| json!({
                "run_id":r.id,"kind":r.kind,"done":r.done,"total":r.total,"status":r.status,"note":r.note
            })).collect::<Vec<_>>();
            let queue=lib.queue_summary()?;
            let mut report=json!({
                "version":VERSION, "library":lib.root(), "shoots":lib.shoots()?.len(),
                "worker_present":jobs::worker_present(lib.root()), "queued":queue.queued,
                "unfinished_runs":runs, "tools":Tools::specs().len(),
                "preview":{"max_edge":MAX_PREVIEW_EDGE,"compare":true,"detail":true,"export":true}
            });
            if let Some(id)=a.shoot_id {
                let photos=lib.shoot_photos(id)?;
                let mut picks=0;
                let mut hand=0;
                let mut waiting=Vec::new();
                let mut remaining=Vec::new();
                let mut applied=0;
                let drafts=lib.suggestions(None,Some(id),false)?.into_iter()
                    .filter(|s|s.proposal.is_some()&&s.status=="open")
                    .map(|s|s.photo_id).collect::<std::collections::BTreeSet<_>>();
                let mut batches=std::collections::BTreeSet::new();
                for p in &photos {
                    if p.verdict != Verdict::Pick {continue;}
                    picks+=1;
                    let recipe=lib.read_recipe(p.id)?;
                    if recipe.is_none() || drafts.contains(&p.id) { remaining.push(p.id); }
                    match recipe {
                        None=>waiting.push(p.id),
                        Some(saved) if saved.author==Author::Person=>hand+=1,
                        Some(saved)=>{applied+=1; batches.extend(saved.batch_id);},
                    }
                }
                let last=lib.setting(&handoff_key(id))?;
                let flagged=photos.iter().filter(|p|p.verdict_by.is_some()).count();
                report["shoot"]=json!({"shoot_id":id,"photos":photos.len(),"picks":picks,"person_edits_on_picks":hand,
                    "picks_without_recipe":waiting,"ai_edit_batches":batches,"pending_assistant_drafts":drafts.len(),
                    "remaining_ids":remaining,"flagged_or_reviewed":flagged,"assistant_edits_on_picks":applied,"last_handoff":last});
            }
            one(report)
        })
    }
}
