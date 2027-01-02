//! The job the person handed an AI app and what passes between them while it works: the
//! Brief as `agent_status` tells it, the edits it asks them about, how far it has got, and a
//! line on each thing it did (`crate::library::Brief`).

use super::*;
use crate::ai_apps::AiApp;
use crate::library::{
    time, Ask, AskId, Brief, BriefKind, Delivery, LastAnswer, NewAsk, Offer, Rules, Shown, Step,
    StepKind,
};
use std::time::{Duration, Instant};

/// As many as the person can compare at once.
const MAX_OFFERS: usize = 4;
const MAX_PHOTOS: usize = 6;
/// An MCP client gives a call about a minute.
const MAX_WAIT: u64 = 50;
/// Mean colour difference (CIELAB) under which two styles look the same side by side.
const ALIKE: f64 = 4.0;

pub(super) fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "start_brief",
            description: "Tell Argus which Photos you're about to edit, once the person has agreed to them: photo_ids, or picks_of for a Shoot's Picks without the ones they edited (edited_by_person). They can follow, pause or undo it. Skip it when start_here has a brief, or for a tweak.",
            input_schema: json!({ "type": "object", "additionalProperties": false, "properties": {
                "photo_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1 },
                "picks_of": { "type": "integer", "description": "A Shoot's id" },
                "note": { "type": "string", "description": "What they asked for, in their words" },
                "choose_for_them": { "type": "boolean", "default": false, "description": "Only when they told you to choose the style yourself" },
                "export": { "type": "boolean", "default": true, "description": "false if they said no files" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "ask_person",
            description: "Show Drafts to the person in Argus and let them answer with one tap: several edits of the same Photos to choose a style, or one edit to check finished Photos. Replaces a question they haven't answered. alike lists pairs that look nearly the same: make them more distinct and ask again. Then call read_answer.",
            input_schema: json!({ "type": "object", "required": ["photo_ids", "edits"], "additionalProperties": false, "properties": {
                "photo_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1, "maxItems": MAX_PHOTOS },
                "edits": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": MAX_OFFERS, "description": "Draft names, or saved. Each must be on every Photo" },
                "suggested": { "type": "string", "description": "The one you would pick" },
                "note": { "type": "string", "description": "One or two short sentences for the person: why you suggest it, or what you did" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "answer_from_chat",
            description: "Pass on the person's answer to an open ask_person when they gave it in this chat instead of in Argus, so the job runs with the Argus window closed. Only their own reply to what you showed them: quote it word for word in their_words; Argus shows it to them. choice: the edit they took (null: other styles). Then carry on as read_answer says.",
            input_schema: json!({ "type": "object", "required": ["ask_id", "their_words"], "additionalProperties": false, "properties": {
                "ask_id": { "type": "integer" },
                "their_words": { "type": "string", "minLength": 1, "description": "Their reply, word for word" },
                "choice": { "type": ["string", "null"] },
                "note": { "type": "string" },
                "fixes": { "type": "object", "description": "Photo id to the fix they asked for" } } }),
            read_only: false,
        },
        ToolSpec {
            name: "read_answer",
            description: "The person's answer to ask_person, waiting up to wait seconds. choice is the edit they took, or null when they want other styles. note is for every Photo, fixes for some: fix those, then carry on without asking again. While status is open, call again; after about five minutes, stop and tell them you're waiting for them in Argus.",
            input_schema: json!({ "type": "object", "required": ["ask_id"], "additionalProperties": false, "properties": {
                "ask_id": { "type": "integer" },
                "wait": { "type": "integer", "minimum": 0, "maximum": MAX_WAIT, "default": 45 } } }),
            read_only: true,
        },
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartBrief {
    photo_ids: Option<Vec<PhotoId>>,
    picks_of: Option<ShootId>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    choose_for_them: bool,
    #[serde(default = "yes")]
    export: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskPerson {
    photo_ids: Vec<PhotoId>,
    edits: Vec<String>,
    suggested: Option<String>,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadAnswer {
    ask_id: i64,
    wait: Option<u64>,
}

impl Tools {
    pub(super) fn call_briefs(
        &self,
        name: &str,
        args: Value,
        mut lib: Library,
        _batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "start_brief" => start_brief(&mut lib, parse(args)?, &self.client),
            "ask_person" => ask_person(&mut lib, parse(args)?, &self.client),
            "read_answer" => read_answer(&lib, parse(args)?),
            "answer_from_chat" => answer_from_chat(&lib, parse(args)?),
            other => Err(unknown_tool(other)),
        }
    }
}

/// Who is asking, in the person's words.
fn app_name(client: &str) -> &str {
    AiApp::of_client(client).map_or("Your AI", AiApp::name)
}

fn start_brief(lib: &mut Library, a: StartBrief, client: &str) -> Result<Vec<Part>> {
    let (photos, by_person) = match (a.photo_ids, a.picks_of) {
        (Some(ids), None) => {
            let by_person = edited_by_person(lib, &ids)?;
            (ids, by_person)
        }
        (None, Some(shoot)) => {
            let mut picks = picks(lib, shoot)?;
            if picks.is_empty() {
                return Err(Error("This Shoot has no Picks yet. Cull it first.".into()));
            }
            let by_person = edited_by_person(lib, &picks)?;
            picks.retain(|id| !by_person.contains(id));
            if picks.is_empty() {
                return Err(Error("The person edited every Pick here. Ask which ones they want changed, then pass those as photo_ids.".into()));
            }
            (picks, by_person)
        }
        _ => return Err(Error("Pass photo_ids or picks_of.".into())),
    };
    let (kind, note) = match (a.choose_for_them, a.note.trim()) {
        (false, note) => (BriefKind::Edit, note),
        (true, "") => (
            BriefKind::Custom,
            "Edit these and choose the style yourself.",
        ),
        (true, note) => (BriefKind::Custom, note),
    };
    let brief = lib.start_brief(app_name(client), kind, &photos, note)?;
    let delivery = a.export.then(|| default_delivery(lib)).transpose()?;
    lib.set_brief_delivery(brief.id, delivery.as_ref())?;
    one(json!({
        "photo_ids": brief.photo_ids, "edited_by_person": by_person,
        "ask_style": kind == BriefKind::Edit, "export": delivery,
    }))
}

/// Where the whole flow's files go when the person didn't say: after their last Export.
pub(crate) fn default_delivery(lib: &Library) -> Result<Delivery> {
    let last = lib.last_export()?;
    Ok(Delivery::after(last.as_ref().map(|l| &l["settings"])))
}

/// The Photos whose saved edit is the person's own: finished work.
pub(super) fn edited_by_person(lib: &Library, photos: &[PhotoId]) -> Result<Vec<PhotoId>> {
    let mut theirs = Vec::new();
    for &id in photos {
        let now = lib.read_recipe(id)?;
        if now.is_some_and(|r| r.author == Author::Person) {
            theirs.push(id);
        }
    }
    Ok(theirs)
}

/// A Shoot's Picks, in capture order.
pub(super) fn picks(lib: &Library, shoot: ShootId) -> Result<Vec<PhotoId>> {
    let photos = lib.shoot_photos(shoot)?;
    let picks = photos.iter().filter(|p| p.verdict == Verdict::Pick);
    Ok(picks.map(|p| p.id).collect())
}

fn ask_person(lib: &mut Library, a: AskPerson, client: &str) -> Result<Vec<Part>> {
    if a.photo_ids.len() > MAX_PHOTOS || a.edits.len() > MAX_OFFERS {
        return Err(Error(format!(
            "Show at most {MAX_PHOTOS} Photos and {MAX_OFFERS} edits at once."
        )));
    }
    let offers = a
        .edits
        .iter()
        .map(|name| {
            let mut offer = Offer {
                name: name.trim().to_string(),
                note: String::new(),
                photos: BTreeMap::new(),
            };
            for &id in &a.photo_ids {
                let photo = lib.find_photo(id)?;
                let (recipe, note) = match offer.name.as_str() {
                    "saved" => (lib.current_recipe(id)?, String::new()),
                    name => {
                        let d = lib.draft(id, name)?;
                        (d.recipe, d.note)
                    }
                };
                if offer.note.is_empty() {
                    offer.note.clone_from(&note);
                }
                let shown = Shown {
                    recipe: lib.with_look(&photo, &recipe)?.to_value(),
                    findings: lib.inspection(id, &recipe)?,
                    note,
                };
                offer.photos.insert(id, shown);
            }
            Ok(offer)
        })
        .collect::<Result<Vec<_>>>()?;
    let alike = alike(lib, &a.photo_ids, &offers)?;
    let ask = lib.ask(NewAsk {
        app: app_name(client).into(),
        photo_ids: a.photo_ids,
        offers,
        suggested: a.suggested,
        note: a.note,
    })?;
    one(json!({ "ask_id": ask.id, "status": "open", "alike": alike }))
}

/// Pairs of offers the person would struggle to tell apart, with how far apart they look.
fn alike(lib: &Library, photos: &[PhotoId], offers: &[Offer]) -> Result<Vec<Value>> {
    if offers.len() < 2 {
        return Ok(Vec::new());
    }
    // One Photo at a time: a Photo's edits share its decode.
    let mut sums = vec![vec![0.0; offers.len()]; offers.len()];
    for id in photos {
        let photo = lib.find_photo(*id)?;
        let looks = offers
            .iter()
            .map(|o| {
                let r = Recipe::from_value(&o.photos[id].recipe)?;
                Ok(crate::board::shrink(
                    &render::render_in(lib, &photo, &r, Some(256))?,
                    96,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        for i in 0..looks.len() {
            for j in i + 1..looks.len() {
                sums[i][j] += mean_difference(&looks[i], &looks[j]);
            }
        }
    }
    let mut out = Vec::new();
    for i in 0..offers.len() {
        for j in i + 1..offers.len() {
            let d = sums[i][j] / photos.len() as f64;
            if d < ALIKE {
                out.push(json!([
                    offers[i].name,
                    offers[j].name,
                    (d * 10.0).round() / 10.0
                ]));
            }
        }
    }
    Ok(out)
}

/// How far apart two renders of one frame look, in CIELAB, pixel by pixel.
fn mean_difference(a: &crate::RgbImage, b: &crate::RgbImage) -> f64 {
    let lab = |p: &[u8; 3]| crate::edit_head::lab(p.map(f32::from));
    let (a, b) = (a.data.as_chunks::<3>().0, b.data.as_chunks::<3>().0);
    let n = a.len().min(b.len()).max(1);
    let apart = |(p, q)| {
        let (p, q): ([f32; 3], [f32; 3]) = (lab(p), lab(q));
        (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f32>().sqrt() as f64
    };
    a.iter().zip(b).map(apart).sum::<f64>() / n as f64
}

fn read_answer(lib: &Library, a: ReadAnswer) -> Result<Vec<Part>> {
    let end = Instant::now() + Duration::from_secs(a.wait.unwrap_or(45).min(MAX_WAIT));
    loop {
        let ask = lib.find_ask(a.ask_id)?;
        if ask.answer.is_some() {
            lib.answer_was_read(ask.id)?;
        }
        if ask.answer.is_some() || ask.withdrawn || Instant::now() >= end {
            return one(answered(&ask));
        }
        // The answer comes from another process, through the Library.
        std::thread::sleep(Duration::from_millis(400));
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FromChat {
    ask_id: AskId,
    their_words: String,
    choice: Option<String>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    fixes: std::collections::BTreeMap<PhotoId, String>,
}

/// The person answered in the chat: record it as their answer, with their words, so the Rules
/// that wait on an answer (a chosen style, a yes to samples) see it without a tap in Argus.
fn answer_from_chat(lib: &Library, a: FromChat) -> Result<Vec<Part>> {
    let words = a.their_words.trim();
    if words.is_empty() {
        return Err(Error(
            "Pass their reply word for word in their_words. Without one, wait for them to answer."
                .into(),
        ));
    }
    let answer = crate::library::Answer {
        choice: a.choice,
        note: a.note,
        fixes: a.fixes,
        in_chat: Some(words.to_string()),
    };
    let ask = lib.answer_ask(a.ask_id, &answer)?;
    log_answer(lib, &ask)?;
    lib.answer_was_read(ask.id)?;
    one(answered(&ask))
}

fn answered(ask: &Ask) -> Value {
    match &ask.answer {
        Some(answer) => {
            let mut v = json!(answer);
            v["status"] = json!("answered");
            v
        }
        None if ask.withdrawn => json!({ "status": "withdrawn" }),
        None => json!({ "status": "open" }),
    }
}

/// Where to pick the job up in the guide (`guide.md`): in this chat, or a new one that
/// finds it half done. The person's words are the note.
fn how(
    kind: BriefKind,
    chosen: bool,
    p: &Progress,
    open: Option<AskId>,
    last: Option<&LastAnswer>,
    delivery: bool,
) -> String {
    if let Some(id) = open {
        return format!("You asked them about these edits in Argus and they haven't answered yet: call read_answer with ask_id {id} before you change anything.");
    }
    if let Some(a) = last.filter(|a| !a.read) {
        return format!("They answered in Argus while no chat was listening: call read_answer with ask_id {} first, and do what it says.", a.ask);
    }
    let saved = p.total > 0 && p.saved == p.total;
    match kind {
        _ if saved && delivery && p.exported.is_some_and(|n| n == p.total) => {
            "Every Photo is saved and exported: tell them where the files are, by step 6 of the guide."
        }
        _ if saved && delivery => {
            "Every Photo is saved: export them now as `export` says, without asking, at step 6 of the guide."
        }
        _ if saved => "Every Photo is saved: go to step 6 of the guide.",
        BriefKind::Edit | BriefKind::CullAndEdit if chosen => {
            "The style is chosen: go on with the Photos left, at step 4 of the guide."
        }
        BriefKind::Edit | BriefKind::CullAndEdit if last.is_some_and(|a| a.others) => {
            "They want other styles than the Drafts so far: make three new ideas, at step 3 of the guide."
        }
        BriefKind::Edit | BriefKind::CullAndEdit if p.drafted > 0 => {
            "There are Drafts they haven't been shown: look at them in render_proofs, finish them, then ask_person, at step 3 of the guide."
        }
        BriefKind::Edit => "The Photos are agreed: start at step 3 of the guide.",
        BriefKind::CullAndEdit => "Start at step 2 of the guide: cull these Photos, then go straight on to choosing a style with the Picks, at step 3.",
        BriefKind::Custom => "Do what the note says and nothing else, by steps 4 and 5 of the guide.",
    }
    .into()
}

/// The open Brief as the AI app reads it, in `agent_status`.
pub(super) fn for_agent(lib: &Library) -> Result<Option<Value>> {
    let Some(b) = lib.open_brief()? else {
        return Ok(None);
    };
    let by_person = edited_by_person(lib, &b.photo_ids)?;
    let chosen = lib.chosen_style(b.id)?;
    let progress = progress_of(lib, &b)?;
    let open = lib.open_ask()?.map(|a| a.id);
    let last = lib.last_answer(b.id)?;
    let delivery = lib.brief_delivery(b.id)?;
    let how = how(
        b.kind,
        chosen.is_some(),
        &progress,
        open,
        last.as_ref(),
        delivery.is_some(),
    );
    Ok(Some(json!({
        "shoot_id": b.shoot_id, "photo_ids": b.photo_ids, "edited_by_person": by_person, "note": b.note,
        "how": how, "export": delivery, "paused": b.paused, "chosen": chosen, "waiting_ask": open,
        "progress": progress,
    })))
}

/// How many of some Photos are at each step of an edit. A later step counts for the ones
/// before it, except `inspected`, which only a close look earns.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
pub struct Progress {
    pub total: usize,
    pub drafted: usize,
    pub inspected: usize,
    pub saved: usize,
    /// None when the Usage log, which knows about Exports, is off.
    pub exported: Option<usize>,
}

/// Progress on `photos` of one Shoot, counting only what happened since `brief` began.
pub(super) fn progress(
    lib: &Library,
    shoot: ShootId,
    photos: &[PhotoId],
    brief: Option<&Brief>,
) -> Result<Progress> {
    let drafts = lib.drafted(shoot, brief.map(|b| b.at.as_str()))?;
    let exported = lib.recorded_exports(shoot)?;
    let mut p = Progress {
        total: photos.len(),
        exported: exported.as_ref().map(|_| 0),
        ..Default::default()
    };
    for &id in photos {
        let saved = lib.read_recipe(id)?.is_some_and(|r| {
            r.author == Author::Ai && brief.is_none_or(|b| r.version > b.version_before(id))
        });
        let draft = drafts.get(&id);
        p.saved += usize::from(saved);
        p.drafted += usize::from(saved || draft.is_some());
        p.inspected +=
            usize::from(draft == Some(&true) || (saved && lib.saved_inspection(id)?.is_some()));
        if let (Some(n), Some(done)) = (&mut p.exported, &exported) {
            *n += usize::from(done.contains(&id) && (brief.is_none() || saved));
        }
    }
    Ok(p)
}

fn progress_of(lib: &Library, b: &Brief) -> Result<Progress> {
    let mut photos = b.photo_ids.clone();
    if b.kind == BriefKind::CullAndEdit {
        let kept = picks(lib, b.shoot_id)?;
        photos.retain(|id| kept.contains(id));
    }
    progress(lib, b.shoot_id, &photos, Some(b))
}

/// Seconds left at the pace since the person last answered, once there is a pace.
fn eta(p: &Progress, since_s: f64) -> Option<u64> {
    let done = p.drafted + p.inspected + p.saved;
    let left = 3 * p.total - done;
    (done >= 9 && left > 0 && since_s > 0.0).then(|| (since_s / done as f64 * left as f64) as u64)
}

/// How long an answer may wait before the person should nudge the app.
const UNREAD_AFTER_S: f64 = 20.0;

/// The window's one poll: the job in hand, what it's asking, and how it's going.
pub fn status(lib: &Library) -> Result<Value> {
    lib.snapshot(|lib| {
        let ask = lib.open_ask()?;
        let brief = lib.open_brief()?;
        let shoot = brief
            .as_ref()
            .map(|b| b.shoot_id)
            .or(ask.as_ref().map(|a| a.shoot_id));
        let shoots = lib.shoots()?;
        let mut out = json!({
            "brief": brief, "ask": ask.as_ref().map(on_screen), "photos": shown_photos(lib, ask.as_ref())?,
            "shoot": shoots.iter().find(|s| Some(s.id) == shoot).map(|s| &s.name),
        });
        let Some(brief) = brief else {
            return Ok(out);
        };
        let p = progress_of(lib, &brief)?;
        let last = lib.last_answer(brief.id)?;
        let since = last.as_ref().map_or(&brief.at, |a| &a.at);
        let gone = time::seconds_between(since, &time::now()).unwrap_or(0.0);
        out["eta_s"] = json!(eta(&p, gone));
        out["progress"] = json!(p);
        out["steps"] = json!(lib.steps(brief.id, 6)?);
        // Nobody has read the answer: the app stopped waiting for it.
        out["unread"] =
            json!(last.is_some_and(|a| !a.read) && ask.is_none() && gone > UNREAD_AFTER_S);
        Ok(out)
    })
}

/// An Ask without its Recipes: the window draws them with [`picture`].
fn on_screen(ask: &Ask) -> Value {
    let mut v = json!(ask);
    for offer in v["offers"].as_array_mut().into_iter().flatten() {
        for shown in offer["photos"].as_object_mut().into_iter().flatten() {
            shown.1["recipe"].take();
        }
    }
    v
}

/// What the window needs to lay out an Ask's Photos, whichever Shoot is open there.
fn shown_photos(lib: &Library, ask: Option<&Ask>) -> Result<Vec<Value>> {
    let ids = ask.map_or(&[][..], |a| &a.photo_ids);
    ids.iter()
        .map(|&id| {
            let p = lib.find_photo(id)?;
            let preview = p.preview.strip_prefix(lib.root()).unwrap_or(&p.preview);
            Ok(
                json!({ "id": id, "file": p.file_name, "width": p.width, "height": p.height,
                       "preview": preview.to_string_lossy().replace('\\', "/") }),
            )
        })
        .collect()
}

/// One edit of an Ask as the person was shown it, or `original`, as a JPEG.
pub fn picture(
    lib: &Library,
    ask: i64,
    edit: &str,
    photo: PhotoId,
    edge: usize,
) -> Result<Vec<u8>> {
    let ask = lib.find_ask(ask)?;
    let shown = |o: &Offer| o.photos.get(&photo).map(|s| Recipe::from_value(&s.recipe));
    let offer = match edit {
        // Before, in the same frame: what changed is the edit, not the crop.
        "original" => ask.offers.first().and_then(shown).map(|r| {
            r.map(|r| Recipe {
                crop: r.crop,
                ..Default::default()
            })
        }),
        name => ask.offers.iter().find(|o| o.name == name).and_then(shown),
    };
    let recipe =
        offer.ok_or_else(|| Error(format!("{edit:?} wasn't shown on Photo {photo}")))??;
    let img = render::render_in(lib, &lib.find_photo(photo)?, &recipe, Some(edge))?;
    render::encode_jpeg(&img, 88)
}

/// What the person just answered, on the list of what happened.
pub fn log_answer(lib: &Library, ask: &Ask) -> Result<()> {
    let (Some(brief), Some(said)) = (ask.brief_id, &ask.answer) else {
        return Ok(());
    };
    let text = match (&said.choice, said.fixes.len()) {
        (None, _) => "You asked for other styles".into(),
        (Some(_), 1) => "You asked for 1 fix".into(),
        (Some(_), n) if n > 1 => format!("You asked for {n} fixes"),
        (Some(_), _) if !ask.is_choice() => "You approved the first ones".into(),
        (Some(name), _) => format!("You chose {name}"),
    };
    let text = match &said.in_chat {
        Some(words) => format!("{text} in {}: \u{201c}{}\u{201d}", ask.app, short(words)),
        None => text,
    };
    lib.log_step(
        brief,
        &Step {
            kind: StepKind::Ask,
            text,
            at: String::new(),
        },
    )
}

/// Whether an AI app may write now: not while the person has paused it.
pub(super) fn check_paused(brief: Option<&Brief>, name: &str) -> Result<()> {
    if !brief.is_some_and(|b| b.paused) || name == "save_handoff" {
        return Ok(());
    }
    if !Tools::specs().iter().any(|s| s.name == name && s.read_only) {
        return Err(Error(
            "The person paused your edits in Argus. Stop here and tell them so. Carry on when they ask you to, or when agent_status says paused false.".into(),
        ));
    }
    Ok(())
}

/// Most lines one call adds.
const LINES: usize = 3;

/// Tell the person what a call did in the open Brief, in their words.
pub(super) fn log(lib: &Library, name: &str, args: &Value, out: &Result<Vec<Part>>) -> Result<()> {
    let Some(brief) = lib.open_brief()? else {
        return Ok(());
    };
    lib.brief_begun(brief.id)?;
    for step in steps(lib, name, args, out).into_iter().take(LINES) {
        lib.log_step(brief.id, &step)?;
    }
    Ok(())
}

fn steps(lib: &Library, name: &str, args: &Value, out: &Result<Vec<Part>>) -> Vec<Step> {
    let step = |kind, text: String| Step {
        kind,
        text,
        at: String::new(),
    };
    let reply = match out {
        Ok(parts) => match parts.first() {
            Some(Part::Json(v)) => v,
            _ => &Value::Null,
        },
        Err(e) => {
            let refused = Rules::refusal(e).map(|r| step(StepKind::Refused, r.into()));
            return refused.into_iter().collect();
        }
    };
    let stem = |id: &Value| {
        let photo = id.as_i64().and_then(|id| lib.find_photo(id).ok());
        photo.map_or_else(
            || "A Photo".into(),
            |p| crate::crop_offer::stem(&p.file_name).to_string(),
        )
    };
    let count = |v: &Value| v.as_array().map_or(0, Vec::len);
    match name {
        "save_draft" => {
            let drafts = args["drafts"].as_array().map_or(&[][..], Vec::as_slice);
            let photos: usize = drafts.iter().map(|d| count(&d["photo_ids"])).sum();
            if photos > LINES {
                let names: std::collections::BTreeSet<&str> =
                    drafts.iter().filter_map(|d| d["name"].as_str()).collect();
                let names: Vec<&str> = names.into_iter().collect();
                return vec![step(
                    StepKind::Edit,
                    format!("Drafted {} on {}", names.join(", "), counted(photos)),
                )];
            }
            let line = |d: &Value, id: &Value| {
                let said = d["note"].as_str().filter(|n| !n.is_empty());
                let what = said.map_or_else(
                    || format!("drafted {}", d["name"].as_str().unwrap_or_default()),
                    str::to_string,
                );
                step(StepKind::Edit, format!("{}: {what}", stem(id)))
            };
            drafts
                .iter()
                .flat_map(|d| {
                    let ids = d["photo_ids"].as_array().map_or(&[][..], Vec::as_slice);
                    ids.iter().map(move |id| line(d, id))
                })
                .collect()
        }
        "inspect_edit" if args["photo_ids"].is_array() => {
            let looked = reply["photos"].as_array().map_or(&[][..], Vec::as_slice);
            let found = looked.iter().filter(|p| count(&p["findings"]) > 0).count();
            let what = match found {
                0 => "nothing to fix".to_string(),
                n => format!("{} worth a closer look", counted(n)),
            };
            vec![step(
                StepKind::Check,
                format!("Checked {} at 100%: {what}", counted(looked.len())),
            )]
        }
        "inspect_edit" => {
            let what = match count(&reply["findings"]) {
                0 => "nothing to fix at 100%",
                1 => "1 spot worth a look at 100%",
                _ => "some spots worth a look at 100%",
            };
            vec![step(
                StepKind::Check,
                format!("{}: {what}", stem(&args["photo_id"])),
            )]
        }
        "commit_drafts" => {
            let n = count(&reply["photo_ids"]);
            let text = if reply["applied"] == true {
                format!("Saved the edits of {}", counted(n))
            } else {
                format!("Left {} for you to review", counted(n))
            };
            vec![step(StepKind::Edit, text)]
        }
        "start_brief" => vec![step(
            StepKind::Edit,
            format!("Started on {}", counted(count(&reply["photo_ids"]))),
        )],
        "ask_person" => {
            let n = counted(count(&args["photo_ids"]));
            let text = if count(&args["edits"]) > 1 {
                format!("Asked you to choose a style, on {n}")
            } else {
                format!("Asked you to check {n}")
            };
            vec![step(StepKind::Ask, text)]
        }
        "cull_batch" => vec![step(
            StepKind::Cull,
            format!("Flagged {}", counted(count(&args["decisions"]))),
        )],
        "run_export" | "export_photos" => match reply["exported"].as_u64() {
            Some(n) if n > 0 => vec![step(
                StepKind::Export,
                format!("Exported {}", counted(n as usize)),
            )],
            _ => Vec::new(),
        },
        _ => match count(&reply["photo_ids"]) {
            n if n > 0 && reply["batch_id"].is_i64() => {
                vec![step(StepKind::Edit, format!("Edited {}", counted(n)))]
            }
            _ => Vec::new(),
        },
    }
}

fn counted(n: usize) -> String {
    format!("{n} {}", if n == 1 { "Photo" } else { "Photos" })
}

/// Their words, cut to a line for the Status bar.
fn short(words: &str) -> String {
    const MAX: usize = 80;
    let one: String = words.split_whitespace().collect::<Vec<_>>().join(" ");
    match one.char_indices().nth(MAX) {
        Some((i, _)) => format!("{}…", &one[..i]),
        None => one,
    }
}
