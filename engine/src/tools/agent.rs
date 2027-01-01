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
                "description":"Revisions from review_selection, sources included."
            });
            require(s, "expected");
            if spec.name == "undo_batch" {
                require(s, "batch_id");
                spec.description = "Undo an explicit assistant batch using its returned revisions. Refuses newer changes. Supply photo_ids to restore only those Photos without changing shared Looks.";
            }
        }
        if spec.name == "export_photos" {
            require(s, "expected");
            s["properties"]["allow_small"] = json!({
                "type": "boolean",
                "description": "Only when the person asked for files smaller than their Rule allows (agent_status rules)."
            });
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
            return Err(Error(match name {
                "undo_batch" => "Pass batch_id and its revisions as expected, as the edit returned them. In a new chat, agent_status with shoot_id lists ai_edit_batches and review_selection gives the revisions.",
                "export_photos" | "start_run" => "Use review_selection first. Supply its revisions as expected (inside args for start_run).",
                _ => "Use review_selection first and supply its revisions as expected. For a slider, Mask or Spot, save_draft is simpler: it needs no revisions and shows the change before it's saved.",
            }.into()));
        }
        paths::settle(name, &mut args)?;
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
        let mut lib = Library::open(&self.library)?;
        briefs::check_paused(lib.open_brief()?.as_ref(), name)?;
        let rules = lib.hold_to_rules()?;
        let settings = match name {
            "export_photos" => Some(""),
            "export_plan" | "inspect_export" | "save_handoff" => Some("/export"),
            "start_run" => Some("/args/export"),
            _ => None,
        };
        if let Some(settings) = settings.and_then(|at| args.pointer_mut(at)) {
            let held = rules.hold_export(settings);
            // Looking at a file that's already there makes no smaller one.
            if name != "inspect_export" {
                held?;
            }
        }
        // Before the work, so nothing it reads leaves for Drive meanwhile.
        lib.note_app_work(&args)?;
        if name == "list_jobs" && args["limit"].is_null() {
            args["limit"] = json!(JOBS);
        }
        let mut out = self.run(name, args.clone(), lib, None);
        if let (true, Ok(parts)) = (matches!(name, "list_jobs" | "list_runs"), &mut out) {
            parts.iter_mut().for_each(|p| {
                if let Part::Json(v) = p {
                    count_long_lists(v, true);
                }
            });
        }
        // The work is done either way: a line the person misses isn't worth failing it.
        let _ = Library::open(&self.library).and_then(|lib| briefs::log(&lib, name, &args, &out));
        out
    }
}

/// The AI's newest batches `agent_status` lists.
const BATCHES: usize = 10;
/// Jobs `list_jobs` gives an AI app that doesn't say how many.
const JOBS: usize = 20;
/// Values a list inside a job or Run may have before it's only counted.
const LISTED: usize = 12;

/// A job's args and result name every Photo it works on. An AI app asks how the work stands,
/// so lists inside a row become "307 items"; the rows themselves stay, and so do the files
/// an Export may or may not have delivered, which `reconcile_delivery` takes as they are.
fn count_long_lists(v: &mut Value, rows: bool) {
    match v {
        Value::Array(a) if a.len() > LISTED && !rows => *v = json!(format!("{} items", a.len())),
        Value::Array(a) => a.iter_mut().for_each(|v| count_long_lists(v, false)),
        Value::Object(o) => o
            .iter_mut()
            .filter(|(key, _)| *key != "uncertain")
            .for_each(|(_, v)| count_long_lists(v, false)),
        _ => {}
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

pub(super) fn status_spec() -> Vec<ToolSpec> {
    let shoot = json!({"type":"object","additionalProperties":false,"properties":{"shoot_id":{"type":"integer"}}});
    vec![ToolSpec {
        name:"start_here",
        description:"Call this before any other Argus tool, in every new conversation. Returns the guide to culling, editing and exporting here (no skill is needed), the job the person handed you (brief), their Rules, newest Shoots and the styles they chose before. Include shoot_id for one Shoot's progress too.",
        input_schema:shoot.clone(),
        read_only:true,
    }, ToolSpec {
        name:"agent_status",
        description:"Where the work stands: the brief, Library, helper version, Rules, Queue worker and resumable Runs. Include shoot_id for Picks, progress on them (drafted, inspected, saved, exported), remaining edits, handoff and Picks without a recorded Export (null when Usage is off).",
        input_schema:shoot,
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
            let mut out = report(lib, a.shoot_id)?;
            if name == "start_here" {
                out["guide"] = json!(GUIDE);
                out["shoots"] = json!(newest_shoots(lib)?);
                out["chosen_before"] = json!(lib.past_choices(CHOICES)?);
            }
            one(out)
        })
    }
}

/// Where Argus stands: the job in hand, the Rules, and one Shoot's edits when asked.
fn report(lib: &Library, shoot: Option<ShootId>) -> Result<Value> {
    let runs = lib.unfinished_runs()?.into_iter().map(|r| json!({
        "run_id":r.id,"kind":r.kind,"done":r.done,"total":r.total,"status":r.status,"note":r.note
    })).collect::<Vec<_>>();
    let queue = lib.queue_summary()?;
    let mut report = json!({
        "version":crate::VERSION, "library":lib.root(), "shoots":lib.shoots()?.len(),
        "rules":lib.rules()?, "brief":briefs::for_agent(lib)?, "worker_present":jobs::worker_present(lib.root()), "queued":queue.queued,
        "unfinished_runs":runs, "last_export":lib.last_export()?, "tools":Tools::specs().len(),
        "preview":{"max_edge":MAX_PREVIEW_EDGE,"compare":true,"detail":true,"export":true}
    });
    if let Some(id) = shoot {
        let photos = lib.shoot_photos(id)?;
        let picks = photos
            .iter()
            .filter(|p| p.verdict == Verdict::Pick)
            .map(|p| p.id)
            .collect::<Vec<_>>();
        let missing_exports = lib.recorded_exports(id)?.map(|exported| {
            picks
                .iter()
                .copied()
                .filter(|p| !exported.contains(p))
                .collect::<Vec<_>>()
        });
        let progress = briefs::progress(lib, id, &picks, None)?;
        let mut by_person = Vec::new();
        let mut remaining = Vec::new();
        let drafts = lib
            .suggestions(None, Some(id), false)?
            .into_iter()
            .filter(|s| s.proposal.is_some() && s.status == "open")
            .map(|s| s.photo_id)
            .collect::<std::collections::BTreeSet<_>>();
        // The AI's edits stand on any Photo, whether or not the Shoot was culled.
        let mut batches = std::collections::BTreeSet::new();
        for p in &photos {
            let recipe = lib.read_recipe(p.id)?;
            if let Some(saved) = recipe.iter().find(|r| r.author == Author::Ai) {
                batches.extend(saved.batch_id);
            }
            if p.verdict != Verdict::Pick {
                continue;
            }
            let p = p.id;
            if recipe.is_none() || drafts.contains(&p) {
                remaining.push(p);
            }
            match recipe {
                Some(saved) if saved.author == Author::Person => by_person.push(p),
                _ => {}
            }
        }
        // A long edit saves hundreds: the newest are the ones to undo.
        let batches: Vec<_> = batches.into_iter().rev().take(BATCHES).collect();
        let last = lib.setting(&handoff_key(id))?;
        let flagged = photos.iter().filter(|p| p.verdict_by.is_some()).count();
        report["shoot"] = json!({"shoot_id":id,"photos":photos.len(),"picks":picks.len(),"edited_by_person":by_person,
            "ai_edit_batches":batches,"pending_assistant_drafts":drafts.len(),
            "progress":progress,
            "remaining_ids":remaining,"picks_without_recorded_export":missing_exports,
            "flagged_or_reviewed":flagged,"assistant_edits_on_picks":progress.saved,"last_handoff":last});
    }
    Ok(report)
}

/// How to edit in Argus, for whichever AI app is driving: the workflow, the taste and the
/// tools, so connecting Argus is all the person has to do.
const GUIDE: &str = include_str!("../guide.md");
/// Shoots and past choices `start_here` lists.
const SHOOTS: usize = 6;
const CHOICES: usize = 5;

/// The Shoots someone who says "my latest photos" means, with what's left to do on each.
fn newest_shoots(lib: &Library) -> Result<Vec<Value>> {
    let mut shoots = lib.shoots()?;
    shoots.retain(|s| s.photos > 0);
    shoots.sort_by(|a, b| b.taken.cmp(&a.taken));
    let line = |s: &crate::library::Shoot| {
        let picks = briefs::picks(lib, s.id)?;
        let p = briefs::progress(lib, s.id, &picks, None)?;
        Ok(json!({
            "shoot_id": s.id, "name": s.name, "taken": s.taken, "photos": s.photos,
            "picks": p.total, "ai_edited": p.saved, "exported": p.exported,
            "edited_by_person": briefs::edited_by_person(lib, &picks)?.len(),
        }))
    };
    shoots.iter().take(SHOOTS).map(line).collect()
}
