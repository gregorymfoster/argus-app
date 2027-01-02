//! Commands: what the UI calls, by name with JSON arguments, over any transport.
//!
//! `argus serve` (HTTP) and the Tauri app (`invoke`) both call [`dispatch`]. Every tool
//! in [`crate::tools`] is a command under its own name (`list_shoots`, `import_folder`,
//! `cull_shoot`, ...), so the UI, the CLI and MCP share one implementation. A few
//! commands exist only for the UI, because the person, not a model, is acting, and one
//! tells the UI which AI Providers there are:
//!
//! | command     | args                                      | returns                       |
//! |-------------|-------------------------------------------|-------------------------------|
//! | `providers` | {}                                        | {default, providers: [{id, label, model, note, down?}]}; `down` says why one can't run now (Ollama not running) |
//! | `models`    | {}                                        | {model, pinned, models: [{name, bytes, loaded}], error?} |
//! | `set_model` | {model}                                   | {model}                       |
//! | `set_api_key` | {key}                                   | {ok} (macOS Keychain; offers `claude-api` in `providers`) |
//! | `ai_rules` | {}                                       | [`crate::library::Rules`]: what AI apps must keep to in this Library |
//! | `set_ai_rules` | [`crate::library::Rules`]            | as `ai_rules`                 |
//! | `ai_apps` | {}                                       | {apps: [{id, name, installed, connected, last_seen}]}: Claude and ChatGPT on this Mac |
//! | `connect_ai_app` | {app: claude\|chatgpt}           | {file, next}: sets Argus up in it; `next` is what the person does now |
//! | `hand_to_ai` | {app, photo_ids, kind: edit\|cull_and_edit\|custom, note, export?: {export, send}} | {brief_id}: starts a Brief and opens the app with a message ready to send; `export` is where the finished Photos go ([`crate::library::Delivery`]) |
//! | `brief_status` | {}                                 | {brief, shoot, ask, photos, progress?, eta_s?, steps?, unread?}: the job an AI app has, what it's asking and how it's going; polled |
//! | `ask_image` | {ask_id, edit (or `original`), photo_id, long_edge} | {images: [data URL]}: an edit as the Ask holds it |
//! | `answer_ask` | {ask_id, choice, note?, fixes?: {"<photo>": text}} | {answered}; `choice` null asks for other styles |
//! | `pause_ai` | {paused}                               | {paused}: AI apps can look but not change anything |
//! | `undo_brief` | {}                                   | {batch_id, photo_ids}: takes the AI's edits off, keeping the person's, and ends the Brief |
//! | `end_brief` | {}                                    | {ended}                       |
//! | `open_ai_app` | {app}                               | {opened}                      |
//! | `photos` | {shoot_id?, verdict?, query?, album_id?, person_id?, photo_ids?}                      | [Photo] with `preview`, and `edit`: a stamp of the current Recipe (null if never edited) |
//! | `eye_flags` | {shoot_id?}                               | [{id, closed, soft}]: stored eye Facts only, never computes; Photos with neither left out |
//! | `flag`   | {ids, verdict, author = "person", reason?, label?, batch_id?} | {flagged, batch_id, photos: [CullState]} |
//! | `rate`   | {ids, stars (0-5), author = "person", label?, batch_id?} | {rated, batch_id, photos: [CullState]} |
//! | `photo_states` | {ids}                                | [CullState]                   |
//! | `mark_pass` | {ids, pass (2+), mark: keep\|cut\|clear, author = "person", label?, batch_id?} | {marked, batch_id, photos: [CullState]}: a Cull Round (GLOSSARY: Round) |
//! | `log_moment` | [`crate::library::MomentLog`]          | {logged}: a Cull mode choice for the Usage log |
//! | `denoise_status` | {photo_id}                         | {raw, ready, job: {status, done, total, eta_s} or null}: AI Denoise's base for the Edit panel |
//! | `as_person` | {tool, args, label}                     | the tool's result plus `batch_id` |
//! | `edit`   | {photo_id, recipe, label?}                   | {version, batch_id}           |
//! | `thumbnail`    | {path, long_edge = 320}                | {images: [data URL]}          |
//! | `face_crops`   | {faces: [{photo_id, face}], edge = 160} | {"<photo>-<face>": Library-relative square JPEG of the face, or null}; cached on disk |
//! | `edited_previews` | {photo_ids, long_edge}              | {"<id>": Library-relative JPEG of the Photo with its edits, or null}; cached on disk by what it shows |
//! | `shoot_look_preview` | {hero_id, recipe?, photo_ids?, long_edge?} | {hero_id, anchors, frames: [{photo_id, anchor, sliders, reach, check, image?, error}], ms}: the Shoot matched to the hero as dragged (crate::shoot_look) |
//! | `apply_preview` | {change: {kind: paste, from, groups?} \| {kind: auto}, photo_ids, long_edge?} | {frames: [{photo_id, hand, image?, error}], ms}: the Apply popover's tiles, nothing saved (crate::apply_preview) |
//! | `framing_preview` | {photo_ids, crop?, long_edge?}          | {frames: [{photo_id, crop, reasons, kept, image?, error}], ms}: Crop & straighten's proposals (crate::framing) |
//! | `suggest_name` | {paths? \| shoot_id?, captured_at?, provider?} | {name, by, note}       |
//! | `shoot_name`   | {title, captured_at?}                  | {shoot_name, originals}       |
//! | `reveal`       | {shoot_id? \| photo_id? \| path?}      | {path, shown}                 |
//! | `progress` | {}                                      | `queue_status` plus `tasks` (scan, import) |
//! | `focus_photo` | {photo_id, next_ids?}                | {raised}                      |
//! | `render_previews` | {shoot_id?, compute?}           | [`crate::library::PreviewReport`] |
//! | `pending_previews` | {shoot_id?}                    | {pending}                     |
//! | `start_import` | as `import_folder` (`shoot_id` adds to that Shoot), or `shoots: [{shoot_name, files}]` for a card split into Shoots | {started: true} |
//! | `import_result` | {}                                    | {running, report?, error?}: a split Import's report lists every Shoot's `failed`, and `all` totals the whole Import ({shoots, found, imported, duplicates}) |
//! | `render_detail` | as `render_photo`, long_edge up to full size | as `render_photo`: the zoomed view's sharp render |
//! | `cancel_import` | {}                                    | {cancelled}: stops after the files in hand, keeping them |
//! | `google_photos_status` | {}                              | {client, client_id, connected, waiting, waited_s, auth_url, error}: Settings › Export ([`crate::google_photos`]) |
//! | `google_photos_client` | {client_id, client_secret}       | as `google_photos_status`: the person's own Desktop OAuth client, kept on this Mac |
//! | `google_photos_connect` | {open = true}                   | {auth_url}: opens Google's consent page; poll `google_photos_status` |
//! | `google_photos_console` | {}                              | {opened}: Google Cloud's Credentials page in the browser, to make the client |
//! | `google_photos_disconnect` | {}                           | as `google_photos_status` |
//! | `google_drive_status` | {}                               | {configured, accounts, waiting, waited_s, auth_url, error, account}: Settings › Backup ([`crate::google_drive`]) |
//! | `google_drive_connect` | {open = true}                    | {auth_url}: opens Google's consent page; poll `google_drive_status` |
//! | `google_drive_disconnect` | {account}                     | as `google_drive_status`; that account's Backup place stays and asks for a sign-in |
//! | `cancel_task` | {kind: "auto"\|"cull"\|"import"}       | {cancelled}: Auto stops between Photos (keeping those done, as one undoable batch); the AI cull stops at the next piece of the model's reply and changes nothing |
//!
//! `thumbnail` and `suggest_name` serve the Import dialog, for files not imported yet;
//! `suggest_name` with a `shoot_id` names a Shoot already in the Library from its previews.
//! `shoot_name` turns what the person typed into the Shoot name and originals folder
//! Argus will use (`2026-10-18_Boat-Trip`), by the rules in [`crate::naming`].
//! `reveal` shows a Shoot's originals folder, one Photo's original, or a folder Export
//! wrote (`path`, which must be an existing folder), in Finder
//! (`open -R`; elsewhere the folder opens in the file manager). `shown` is false when no
//! file manager could be started; `path` says what it would have shown.
//! `render_previews` replaces the camera previews Import leaves on RAWs with Argus's own
//! render (`import_folder` also starts it in the background); `pending_previews` counts
//! what's left.
//!
//! `start_import` runs `import_folder` on its own thread and returns at once, so the app
//! can open the new Shoot (its Photos land as they're copied) without a request in flight
//! across a page load (Tauri resends one the page dropped, which imported twice).
//! `import_result` says how the last one ended. One Import runs at a time. With `shoots`
//! (the Splits the person kept, from `scan_folder`) it imports each as its own Shoot, in
//! order, with the other arguments shared; `report` is the last one's, and a cancel stops
//! before the next Shoot.
//!
//! A tool that returns images (`render_photo`, `get_preview`, `get_contact_sheet`) comes
//! back as its JSON object plus `images`: the JPEGs as `data:` URLs, so they travel over
//! any transport that carries JSON.
//!
//! The Library is the only source of truth for Verdicts and stars. A person's `flag` or
//! `rate` is its own batch (`batch_id`), answered with the Photos' [`CullState`] as the
//! Library now has them; an `edit` (one slider drag, one Mask) is a batch too. The UI's
//! Undo is `undo_batch` on that batch, its Redo is
//! `undo_batch` on the Undo's batch, and `photo_states` re-reads Photos after either.
//!
//! [`CullState`]: crate::library::CullState
//!
//! `flag` and `rate` write exactly what they are told, including `author: "ai"` so Undo can put an AI
//! Verdict back (the `set_verdict` tool never overrules the person). A Photo's `preview`
//! is relative to the Library root (`previews/ab/cdef.jpg`), so each transport can serve
//! it its own way.

use crate::library::{Author, Library, PhotoFilter, PhotoId, ShootId, Verdict};
use crate::providers::{ClaudeCode, Ollama};
use crate::tools::{briefs, Part, Tools};
use crate::{Error, Result};
use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn person() -> Author {
    Author::Person
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PhotosArgs {
    photo_ids: Option<Vec<PhotoId>>,
    shoot_id: Option<ShootId>,
    verdict: Option<Verdict>,
    /// Only the Photos a search finds (search_photos words), in capture order.
    query: Option<String>,
    /// Only the Photos an Album finds.
    album_id: Option<i64>,
    /// Only the Photos a named person is in (the People view).
    person_id: Option<crate::library::PersonId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveArgs {
    #[serde(default)]
    photo_ids: Vec<i64>,
    #[serde(default)]
    shoot_ids: Vec<ShootId>,
    #[serde(default)]
    delete_originals: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemovalArgs {
    removal: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FlagArgs {
    ids: Vec<i64>,
    verdict: Verdict,
    #[serde(default = "person")]
    author: Author,
    reason: Option<String>,
    label: Option<String>,
    batch_id: Option<i64>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum PassMark {
    Keep,
    Cut,
    Clear,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkPassArgs {
    ids: Vec<i64>,
    pass: u8,
    mark: PassMark,
    #[serde(default = "person")]
    author: Author,
    label: Option<String>,
    batch_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RateArgs {
    ids: Vec<i64>,
    stars: u8,
    #[serde(default = "person")]
    author: Author,
    label: Option<String>,
    batch_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelArgs {
    kind: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FocusArgs {
    photo_id: crate::library::PhotoId,
    #[serde(default)]
    next_ids: Vec<crate::library::PhotoId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AsPersonArgs {
    tool: String,
    #[serde(default)]
    args: Value,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatesArgs {
    ids: Vec<i64>,
}

/// A person's flag or star change is its own batch, so the UI's Undo is `undo_batch` on
/// it (and Redo is `undo_batch` on the Undo). AI writes stay out of batches here: the
/// Agent's "undo the last change" looks for the newest AI batch. `join` adds to a batch
/// the UI already opened, so "keep this one, reject the rest" undoes in one step.
fn person_batch(
    lib: &mut Library,
    author: Author,
    join: Option<i64>,
    label: Option<String>,
    default: String,
) -> Result<Option<i64>> {
    if author != Author::Person {
        return Ok(None);
    }
    match join {
        Some(batch) => Ok(Some(batch)),
        None => lib.begin_batch(author, &label.unwrap_or(default)).map(Some),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewArgs {
    shoot_id: Option<ShootId>,
    compute: Option<crate::compute::Compute>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditedPreviewArgs {
    photo_ids: Vec<PhotoId>,
    long_edge: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FaceCropArgs {
    faces: Vec<crate::library::FaceRef>,
    #[serde(default = "face_edge")]
    edge: u32,
}

fn face_edge() -> u32 {
    160
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThumbnailArgs {
    path: String,
    long_edge: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SuggestNameArgs {
    #[serde(default)]
    paths: Vec<String>,
    shoot_id: Option<ShootId>,
    captured_at: Option<String>,
    provider: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevealArgs {
    shoot_id: Option<ShootId>,
    photo_id: Option<i64>,
    /// A folder, such as the one an Export wrote to.
    path: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShootNameArgs {
    title: String,
    captured_at: Option<String>,
}

/// Show `path` in Finder: selected when it's a file, opened when it's a folder.
fn reveal(path: &Path, is_file: bool) -> bool {
    let Ok(mut open) = crate::other_apps::open() else {
        return false;
    };
    if !is_file {
        open.arg(path);
    } else if cfg!(target_os = "macos") {
        open.arg("-R").arg(path);
    } else {
        open.arg(path.parent().unwrap_or(path));
    }
    open.spawn().is_ok()
}

/// What the person sends to their AI app when they hand it Photos: the Brief has the rest.
const HAND_OVER: &str =
    "Please edit the photos I just handed you in Argus. Start with its start_here tool.";

fn data_url(jpeg: &[u8]) -> Value {
    Value::String(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(jpeg)
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    expected_revision: Option<String>,
    photo_id: i64,
    recipe: Value,
    label: Option<String>,
}

fn args<T: DeserializeOwned>(command: &str, v: Value) -> Result<T> {
    let v = if v.is_null() { json!({}) } else { v };
    serde_json::from_value(v).map_err(|e| Error(format!("{command}: bad arguments: {e}")))
}

/// Run one command. Errors are plain messages for the UI.
/// The last `start_import`: whether one is running, and how the last one ended.
static IMPORT: std::sync::Mutex<(bool, Option<std::result::Result<Value, String>>)> =
    std::sync::Mutex::new((false, None));

/// Set by a cancel, so a split Import stops before its next Shoot.
static IMPORT_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `start_import`'s arguments as one `import_folder` call per Shoot: with `shoots`, each
/// gets the shared arguments plus its own `shoot_name` and `files`.
fn split_import(mut a: Value) -> Result<Vec<Value>> {
    let Some(shoots) = a.as_object_mut().and_then(|o| o.remove("shoots")) else {
        return Ok(vec![a]);
    };
    let shoots = shoots
        .as_array()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error("start_import: `shoots` must be a non-empty list".into()))?;
    shoots
        .iter()
        .map(|s| {
            let mut part = a.clone();
            for key in ["shoot_name", "files"] {
                match s.get(key) {
                    Some(v) => part[key] = v.clone(),
                    None if key == "files" => {
                        return Err(Error("start_import: each Shoot needs `files`".into()))
                    }
                    None => {}
                }
            }
            Ok(part)
        })
        .collect()
}

/// Polled every few seconds: in the Debug log only when slow or failing.
const POLLS: &[&str] = &[
    "google_photos_status",
    "google_drive_status",
    "queue_status",
    "progress",
    "import_result",
    "resource_usage",
    "list_jobs",
    "suggestions_progress",
];

/// [`run`], timed into the Debug log with its arguments (cut short) and outcome.
pub fn dispatch(tools: &Tools, command: &str, a: Value) -> Result<Value> {
    if !crate::debug_log::enabled() {
        return run(tools, command, a);
    }
    let args: String = a.to_string().chars().take(300).collect();
    let t = std::time::Instant::now();
    let watch = running::start(command, &args);
    let r = run(tools, command, a);
    running::end(watch);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    if !POLLS.contains(&command) || ms > 250.0 || r.is_err() {
        crate::debug_log::event(
            "command",
            json!({
                "command": command,
                "duration_ms": (ms * 10.0).round() / 10.0,
                "ok": r.is_ok(),
                "error": r.as_ref().err().map(|e| e.0.clone()),
                "args": args,
            }),
        );
    }
    r
}

/// Commands still running, so one that hangs shows up in the Debug log (`command_slow`, at
/// 30 s, 2 min and 10 min) instead of only when it ends, which a hung one never does
/// (Greg, 2026-11-02: an Apply look call sat for minutes and the log showed nothing).
mod running {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    const MARKS: [u64; 3] = [30, 120, 600];
    type Running = HashMap<u64, (String, String, Instant, usize)>;
    static RUNNING: OnceLock<Mutex<Running>> = OnceLock::new();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    fn table() -> &'static Mutex<Running> {
        RUNNING.get_or_init(|| {
            std::thread::spawn(|| loop {
                std::thread::sleep(Duration::from_secs(5));
                let mut t = table().lock().unwrap_or_else(|e| e.into_inner());
                for (cmd, args, at, marks) in t.values_mut() {
                    let s = at.elapsed().as_secs();
                    if *marks < MARKS.len() && s >= MARKS[*marks] {
                        *marks += 1;
                        crate::debug_log::event(
                            "command_slow",
                            serde_json::json!({ "command": cmd, "running_s": s, "args": args }),
                        );
                    }
                }
            });
            Default::default()
        })
    }

    pub fn start(command: &str, args: &str) -> u64 {
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        table()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, (command.into(), args.into(), Instant::now(), 0));
        id
    }

    pub fn end(id: u64) {
        table()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }
}

fn run(tools: &Tools, command: &str, a: Value) -> Result<Value> {
    match command {
        "google_photos_status" => Ok(crate::google_photos::status(
            &crate::google_photos::Config::from_env(),
        )),
        "google_photos_client" => crate::google_photos::set_client(
            &crate::google_photos::Config::from_env(),
            a["client_id"].as_str().unwrap_or(""),
            a["client_secret"].as_str().unwrap_or(""),
        ),
        "google_photos_connect" => crate::google_photos::connect(
            &crate::google_photos::Config::from_env(),
            a["open"].as_bool().unwrap_or(true),
        ),
        "google_photos_console" => {
            crate::google_photos::open_console();
            Ok(json!({ "opened": crate::google_photos::CONSOLE }))
        }
        "google_photos_disconnect" => {
            crate::google_photos::disconnect(&crate::google_photos::Config::from_env())
        }
        "google_drive_status" => Ok(crate::google_drive::status(
            &crate::google_drive::Config::from_env(),
        )),
        "google_drive_connect" => crate::google_drive::connect(
            &crate::google_drive::Config::from_env(),
            a["open"].as_bool().unwrap_or(true),
        ),
        "google_drive_disconnect" => crate::google_drive::disconnect(
            &crate::google_drive::Config::from_env(),
            a["account"].as_str().unwrap_or(""),
        ),
        "resource_usage" => Ok(crate::meter::snapshot(
            a["watch"].as_bool().unwrap_or(true),
            a["points"].as_u64().map(|n| n as usize),
        )),
        "start_import" => {
            {
                let mut state = IMPORT.lock().unwrap();
                if state.0 {
                    return Err(Error("An Import is already running".into()));
                }
                *state = (true, None);
            }
            let library = tools.library().to_path_buf();
            IMPORT_STOP.store(false, std::sync::atomic::Ordering::Relaxed);
            std::thread::spawn(move || {
                let tools = Tools::new(library);
                // A panic (a decoder on a damaged file) must still clear `running`, or every
                // later Import is refused until the app restarts.
                let run = std::panic::AssertUnwindSafe(|| match split_import(a) {
                    Ok(parts) => {
                        let mut last = Ok(json!(null));
                        // Every Shoot's failures, so the report of a split card says what
                        // didn't come in across all of them, not just the last Shoot.
                        let mut failed = Vec::new();
                        // What the whole Import brought in, so the app can say "84 Photos
                        // in 3 Shoots" when it ends rather than only the last Shoot's count.
                        let (mut shoots, mut found, mut imported, mut duplicates) = (0, 0, 0, 0);
                        for part in parts {
                            if IMPORT_STOP.load(std::sync::atomic::Ordering::Relaxed) {
                                break;
                            }
                            last = dispatch(&tools, "import_folder", part).map_err(|e| e.0);
                            match &last {
                                Ok(r) => {
                                    failed.extend(
                                        r["failed"].as_array().cloned().unwrap_or_default(),
                                    );
                                    shoots += u64::from(!r["shoot_id"].is_null());
                                    found += r["found"].as_u64().unwrap_or(0);
                                    imported += r["imported"].as_u64().unwrap_or(0);
                                    duplicates += r["duplicates"].as_u64().unwrap_or(0);
                                }
                                Err(_) => break,
                            }
                        }
                        if let Ok(r) = &mut last {
                            if r.is_object() {
                                r["failed"] = Value::Array(failed);
                                r["all"] = json!({ "shoots": shoots, "found": found,
                                    "imported": imported, "duplicates": duplicates });
                            }
                        }
                        last
                    }
                    Err(e) => Err(e.0),
                });
                let r = std::panic::catch_unwind(run)
                    .unwrap_or_else(|_| Err("Import stopped: a file crashed the importer".into()));
                *IMPORT.lock().unwrap_or_else(|p| p.into_inner()) = (false, Some(r));
            });
            Ok(json!({ "started": true }))
        }
        "import_result" => {
            let state = IMPORT.lock().unwrap();
            Ok(match &state.1 {
                Some(Ok(report)) => json!({ "running": state.0, "report": report }),
                Some(Err(e)) => json!({ "running": state.0, "error": e }),
                None => json!({ "running": state.0 }),
            })
        }
        "cancel_import" => {
            IMPORT_STOP.store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(json!({ "cancelled": crate::progress::cancel("import") }))
        }
        "cancel_task" => {
            let a: CancelArgs = args(command, a)?;
            if !["auto", "cull", "import"].contains(&a.kind.as_str()) {
                return Err(Error(format!("{} can't be cancelled", a.kind)));
            }
            if a.kind == "import" {
                IMPORT_STOP.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(json!({ "cancelled": crate::progress::cancel(&a.kind) }))
        }
        "render_detail" => Ok(parts_json(tools.render_detail(a)?)),
        "render_previews" => {
            let a: PreviewArgs = args(command, a)?;
            let lib = Library::open(tools.library())?;
            let compute = a.compute.unwrap_or_else(crate::compute::Compute::from_env);
            let report = lib.render_previews(a.shoot_id, compute, &|_, _| {})?;
            serde_json::to_value(report).map_err(|e| Error(format!("serialize: {e}")))
        }
        "pending_previews" => {
            let a: PreviewArgs = args(command, a)?;
            let lib = Library::open(tools.library())?;
            Ok(json!({ "pending": lib.pending_previews(a.shoot_id)? }))
        }
        // Edited Photos for the grid, filmstrip and Loupe: { "<id>": "previews/edited/…" | null }.
        "edited_previews" => {
            let a: EditedPreviewArgs = args(command, a)?;
            let lib = Library::open(tools.library())?;
            let files = crate::tools::preview_files(&lib, &a.photo_ids, a.long_edge, true)?;
            Ok(json!(files))
        }
        // The app uses a data URL per frame. CLI and MCP return the same
        // frames, with JPEG parts indexed separately instead of text.
        "shoot_look_preview" | "apply_preview" | "framing_preview" => {
            let mut out = parts_json(tools.call(command, a)?);
            let mut images = out["images"].take();
            out.as_object_mut().unwrap().remove("images");
            if let Some(frames) = out["frames"].as_array_mut() {
                for frame in frames {
                    if let Some(i) = frame["image_index"].as_u64() {
                        frame["image"] = images[i as usize].take();
                        frame.as_object_mut().unwrap().remove("image_index");
                    }
                }
            }
            Ok(out)
        }
        "face_crops" => {
            let a: FaceCropArgs = args(command, a)?;
            let lib = Library::open(tools.library())?;
            Ok(json!(crate::people::face_crops(&lib, &a.faces, a.edge)?))
        }
        "thumbnail" => {
            let a: ThumbnailArgs = args(command, a)?;
            let edge = a.long_edge.unwrap_or(320).clamp(64, 1024);
            let jpeg = crate::naming::thumbnail(Path::new(&a.path), edge)?;
            Ok(json!({ "images": [data_url(&jpeg)] }))
        }
        "suggest_name" => {
            let a: SuggestNameArgs = args(command, a)?;
            let (mut owned, mut captured_at) = (a.paths, a.captured_at);
            if let Some(shoot) = a.shoot_id {
                // A few previews spread across the Shoot, as Import samples a card.
                let lib = Library::open(tools.library())?;
                let photos = lib.list_photos(&PhotoFilter {
                    shoot: Some(shoot),
                    verdict: None,
                })?;
                let n = crate::naming::NAME_SAMPLE;
                let step = (photos.len() / n).max(1);
                owned = photos
                    .iter()
                    .step_by(step)
                    .take(n)
                    .map(|p| p.preview.to_string_lossy().into_owned())
                    .collect();
                captured_at = captured_at.or_else(|| photos.first().map(|p| p.captured_at.clone()));
            }
            let paths: Vec<&Path> = owned.iter().map(Path::new).collect();
            let s = crate::naming::suggest_shoot_name(
                &paths,
                captured_at.as_deref(),
                a.provider.as_deref(),
            );
            serde_json::to_value(s).map_err(|e| Error(format!("serialize: {e}")))
        }
        "shoot_name" => {
            let a: ShootNameArgs = args(command, a)?;
            let today = crate::library::time::now();
            // The capture date, else a date the title already starts with (a split card's
            // dated names), and only then today.
            let date = a
                .captured_at
                .as_deref()
                .and_then(crate::naming::capture_date)
                .or_else(|| crate::naming::capture_date(&a.title))
                .unwrap_or(&today[..10]);
            let name = crate::naming::shoot_name(date, &a.title);
            Ok(json!({ "shoot_name": name, "originals": crate::naming::originals_folder(&name) }))
        }
        "reveal" => {
            let a: RevealArgs = args(command, a)?;
            if let Some(path) = a.path {
                let path = crate::export::expand_home(&path);
                if !path.is_dir() {
                    return Err(Error(format!(
                        "There's no folder at {} any more",
                        path.display()
                    )));
                }
                return Ok(json!({ "path": path, "shown": reveal(&path, false) }));
            }
            let lib = Library::open(tools.library())?;
            let photos = lib.list_photos(&PhotoFilter {
                shoot: a.shoot_id,
                verdict: None,
            })?;
            let path = match (a.photo_id, a.shoot_id) {
                (Some(id), _) => photos
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| std::path::PathBuf::from(&p.path))
                    .ok_or_else(|| Error(format!("no Photo {id}")))?,
                // The folder its first original sits in: originals/<Shoot> when copied in.
                (None, Some(shoot)) => photos
                    .first()
                    .and_then(|p| Path::new(&p.path).parent().map(Path::to_path_buf))
                    .ok_or_else(|| Error(format!("Shoot {shoot} has no Photos")))?,
                (None, None) => return Err(Error("reveal: give a shoot_id or photo_id".into())),
            };
            Ok(json!({ "path": path, "shown": reveal(&path, a.photo_id.is_some()) }))
        }
        "providers" => {
            let default = std::env::var("ARGUS_PROVIDER").unwrap_or_else(|_| "ollama".into());
            let o = Ollama::from_env();
            let mut ollama = json!({ "id": "ollama", "label": "Ollama", "model": o.model,
                                     "note": "On this Mac · nothing leaves it" });
            // So the Agent panel can say so before a cull fails on it.
            if o.installed().is_err() {
                ollama["down"] = json!("Ollama isn't running");
            }
            let mut providers = vec![
                ollama,
                json!({ "id": "claude-code", "label": "Claude", "model": ClaudeCode::from_env().model,
                        "note": "Your Claude plan, through the claude CLI" }),
            ];
            // Only offered once a key is set up: Greg uses no API keys (ADR 0006).
            if crate::providers::Claude::from_env().is_ok() {
                providers.push(
                    json!({ "id": "claude-api", "label": "Claude API", "model": null,
                                       "note": "Your Anthropic API key" }),
                );
            }
            Ok(json!({ "default": default, "providers": providers }))
        }
        // The Ollama models pulled on this Mac, for Settings to choose from: only real ones.
        "models" => {
            let o = Ollama::from_env();
            let pinned = std::env::var("ARGUS_OLLAMA_MODEL").is_ok();
            Ok(match o.installed() {
                Ok(models) => json!({ "model": o.model, "pinned": pinned, "models": models }),
                Err(e) => json!({ "model": o.model, "pinned": pinned, "models": [], "error": e.0 }),
            })
        }
        "set_model" => {
            #[derive(Deserialize)]
            struct A {
                model: String,
            }
            let a: A = args(command, a)?;
            let lib = Library::open(tools.library())?;
            lib.set_setting(crate::tools::OLLAMA_MODEL_KEY, &json!(a.model))?;
            crate::providers::choose_ollama_model(Some(a.model));
            Ok(json!({ "model": Ollama::from_env().model }))
        }
        "set_api_key" => {
            #[derive(Deserialize)]
            struct A {
                key: String,
            }
            let a: A = args(command, a)?;
            crate::providers::store_api_key(&a.key)?;
            Ok(json!({ "ok": true }))
        }
        "ai_rules" => Ok(json!(Library::open(tools.library())?.rules()?)),
        "set_ai_rules" => {
            let lib = Library::open(tools.library())?;
            lib.set_rules(&args(command, a)?)?;
            Ok(json!(lib.rules()?))
        }
        "ai_apps" => Ok(crate::ai_apps::Places::of_this_mac().status()),
        "connect_ai_app" => {
            #[derive(Deserialize)]
            struct Args {
                app: crate::ai_apps::AiApp,
            }
            let a: Args = args(command, a)?;
            crate::ai_apps::connect(a.app)
        }
        "open_ai_app" => {
            #[derive(Deserialize)]
            struct Args {
                app: crate::ai_apps::AiApp,
            }
            let a: Args = args(command, a)?;
            crate::ai_apps::Places::of_this_mac().open(a.app, None)?;
            Ok(json!({ "opened": true }))
        }
        "hand_to_ai" => {
            #[derive(Deserialize)]
            struct Args {
                app: crate::ai_apps::AiApp,
                photo_ids: Vec<i64>,
                kind: crate::library::BriefKind,
                #[serde(default)]
                note: String,
                /// Where the finished Photos go; left out, nowhere.
                export: Option<crate::library::Delivery>,
            }
            let a: Args = args(command, a)?;
            let mut lib = Library::open(tools.library())?;
            let brief = lib.atomic(|lib| {
                let b = lib.start_brief(a.app.name(), a.kind, &a.photo_ids, &a.note)?;
                lib.set_brief_delivery(b.id, a.export.as_ref())?;
                Ok(b)
            })?;
            let link = a.app.link(HAND_OVER);
            if let Err(e) = crate::ai_apps::Places::of_this_mac().open(a.app, Some(&link)) {
                lib.end_brief()?;
                return Err(e);
            }
            Ok(json!({ "brief_id": brief.id }))
        }
        "brief_status" => briefs::status(&Library::open(tools.library())?),
        "ask_image" => {
            #[derive(Deserialize)]
            struct Args {
                ask_id: i64,
                edit: String,
                photo_id: i64,
                long_edge: usize,
            }
            let a: Args = args(command, a)?;
            let lib = Library::open(tools.library())?;
            let edge = a.long_edge.clamp(64, 4096);
            let jpeg = briefs::picture(&lib, a.ask_id, &a.edit, a.photo_id, edge)?;
            Ok(json!({ "images": [data_url(&jpeg)] }))
        }
        "answer_ask" => {
            let mut a = a;
            let id = a.as_object_mut().and_then(|m| m.remove("ask_id"));
            let id = id.and_then(|v| v.as_i64()).unwrap_or_default();
            let lib = Library::open(tools.library())?;
            let ask = lib.answer_ask(id, &args(command, a)?)?;
            briefs::log_answer(&lib, &ask)?;
            Ok(json!({ "answered": true }))
        }
        "pause_ai" => {
            #[derive(Deserialize)]
            struct Args {
                paused: bool,
            }
            let a: Args = args(command, a)?;
            Library::open(tools.library())?.pause_brief(a.paused)?;
            Ok(json!({ "paused": a.paused }))
        }
        "undo_brief" => {
            let mut lib = Library::open(tools.library())?;
            let brief = lib
                .open_brief()?
                .ok_or_else(|| Error("There's nothing to undo any more.".into()))?;
            let (batch, photos) = lib.undo_brief(&brief)?;
            Ok(json!({ "batch_id": batch, "photo_ids": photos }))
        }
        "end_brief" => {
            Library::open(tools.library())?.end_brief()?;
            Ok(json!({ "ended": true }))
        }
        "photos" => {
            let a: PhotosArgs = args(command, a)?;
            let lib = Library::open(tools.library())?;
            let root = lib.root().to_path_buf();
            let mut photos = lib.list_photos(&PhotoFilter {
                shoot: a.shoot_id,
                verdict: a.verdict,
            })?;
            if let Some(ids) = a.photo_ids {
                let order: std::collections::HashMap<_, _> =
                    ids.into_iter().enumerate().map(|(i, id)| (id, i)).collect();
                photos.retain(|p| order.contains_key(&p.id));
                photos.sort_by_key(|p| order[&p.id]);
            }
            let query = match a.album_id {
                Some(id) => Some(
                    lib.albums()?
                        .into_iter()
                        .find(|al| al.id == id)
                        .ok_or_else(|| Error(format!("no Album with id {id}")))?
                        .query,
                ),
                None => a.query.map(|q| json!({ "text": q })),
            };
            if let Some(q) = query {
                let found: std::collections::HashSet<_> =
                    crate::tools::album_photos(&lib, &q)?.into_iter().collect();
                photos.retain(|p| found.contains(&p.id));
            }
            if let Some(id) = a.person_id {
                let theirs: std::collections::HashSet<_> = crate::people::person(&lib, id)?
                    .photos
                    .into_iter()
                    .collect();
                photos.retain(|p| theirs.contains(&p.id));
            }
            let edits = lib.recipe_stamps()?;
            let adjusted = lib.edited_by(Author::Person)?;
            let marks = lib.all_pass_marks()?;
            Ok(Value::Array(
                photos
                    .into_iter()
                    .map(|p| {
                        let rel = p.preview.strip_prefix(&root).unwrap_or(&p.preview);
                        let rel = rel.to_string_lossy().replace('\\', "/");
                        let mut v = serde_json::to_value(&p).expect("Photo serializes");
                        v["preview"] = Value::String(rel);
                        v["edit"] = json!(edits.get(&p.id));
                        v["adjusted_by_you"] = json!(adjusted.contains(&p.id));
                        let r = crate::library::round_of(
                            p.verdict == Verdict::Pick,
                            marks.get(&p.id).map_or(&[][..], |m| &m[..]),
                        );
                        v["round"] = json!(r.round);
                        v["cut_in"] = json!(r.cut_in);
                        v
                    })
                    .collect(),
            ))
        }
        "eye_flags" => {
            // The grid's closed-eye and soft-focus badges: read what the background
            // `analyze` job stored, in one query for the whole Shoot.
            use crate::analyzers::{eyes, Analyzer, Fact};
            let a: PhotosArgs = args(command, a)?;
            let lib = Library::open(tools.library())?;
            let mut out = Vec::new();
            for (id, version, value) in lib.fact_values("eyes", a.shoot_id)? {
                if version != eyes::Eyes.version() {
                    continue;
                }
                let reads: Vec<_> = eyes::read(&Fact { value, blob: None })
                    .into_iter()
                    .filter(|r| r.read)
                    .collect();
                let closed = reads.iter().any(|r| r.eyes_closed);
                let soft = !reads.is_empty() && reads.iter().all(|r| r.focus < eyes::SOFT);
                if closed || soft {
                    out.push(json!({ "id": id, "closed": closed, "soft": soft }));
                }
            }
            Ok(Value::Array(out))
        }
        // Remove from Library is the person's own call, so it's a command, not an Agent tool.
        "remove_photos" => {
            let a: RemoveArgs = args(command, a)?;
            let mut lib = Library::open(tools.library())?;
            Ok(json!(lib.remove(
                &a.photo_ids,
                &a.shoot_ids,
                a.delete_originals
            )?))
        }
        "restore_removed" => {
            let a: RemovalArgs = args(command, a)?;
            let mut lib = Library::open(tools.library())?;
            Ok(json!(lib.restore_removed(a.removal)?))
        }
        "list_removed" => Ok(json!(Library::open(tools.library())?.removed()?)),
        "empty_removed" => {
            let a: RemovalArgs = args(command, a)?;
            let mut lib = Library::open(tools.library())?;
            Ok(json!({ "emptied": lib.empty_removed(a.removal)? }))
        }
        "flag" => {
            let a: FlagArgs = args(command, a)?;
            let ids = distinct(&a.ids);
            if ids.is_empty() {
                // Nothing to flag is no Undo step either.
                return Ok(json!({ "flagged": 0, "batch_id": null, "photos": [] }));
            }
            let mut lib = Library::open(tools.library())?;
            let label = format!("Flagged {} {}", ids.len(), a.verdict.as_str());
            let batch = person_batch(&mut lib, a.author, a.batch_id, a.label, label)?;
            lib.restore_verdict(&ids, a.verdict, a.author, a.reason.as_deref(), batch)?;
            let photos = lib.cull_states(&ids)?;
            Ok(json!({ "flagged": ids.len(), "batch_id": batch, "photos": photos }))
        }
        "mark_pass" => {
            let a: MarkPassArgs = args(command, a)?;
            let ids = distinct(&a.ids);
            if ids.is_empty() {
                return Ok(json!({ "marked": 0, "batch_id": null, "photos": [] }));
            }
            let mut lib = Library::open(tools.library())?;
            let (kept, word) = match a.mark {
                PassMark::Keep => (Some(true), "Kept"),
                PassMark::Cut => (Some(false), "Cut"),
                PassMark::Clear => (None, "Cleared"),
            };
            let label = format!("{word} {} in Round {}", ids.len(), a.pass);
            let batch = person_batch(&mut lib, a.author, a.batch_id, a.label, label)?;
            lib.set_pass_mark(&ids, a.pass, kept, a.author, batch)?;
            let photos = lib.cull_states(&ids)?;
            Ok(json!({ "marked": ids.len(), "batch_id": batch, "photos": photos }))
        }
        "log_moment" => {
            let m: crate::library::MomentLog = args(command, a)?;
            let mut lib = Library::open(tools.library())?;
            Ok(json!({ "logged": lib.log_moment(&m)? }))
        }
        "rate" => {
            let a: RateArgs = args(command, a)?;
            let ids = distinct(&a.ids);
            if ids.is_empty() {
                return Ok(json!({ "rated": 0, "batch_id": null, "photos": [] }));
            }
            let mut lib = Library::open(tools.library())?;
            let label = format!("Rated {} at {} stars", ids.len(), a.stars);
            let batch = person_batch(&mut lib, a.author, a.batch_id, a.label, label)?;
            lib.restore_rating(&ids, a.stars, a.author, batch)?;
            let photos = lib.cull_states(&ids)?;
            Ok(json!({ "rated": ids.len(), "batch_id": batch, "photos": photos }))
        }
        "photo_states" => {
            let a: StatesArgs = args(command, a)?;
            let lib = Library::open(tools.library())?;
            serde_json::to_value(lib.cull_states(&a.ids)?)
                .map_err(|e| Error(format!("photo_states: {e}")))
        }
        "edit" => {
            let a: EditArgs = args(command, a)?;
            if !a.recipe.is_object() {
                return Err(Error("recipe must be a JSON object".into()));
            }
            let mut lib = Library::open(tools.library())?;
            let label = a.label.unwrap_or_else(|| "Edit".into());
            lib.atomic(|lib| {
                if let Some(revision) = a.expected_revision {
                    let expected = [(a.photo_id, revision)].into();
                    lib.check_revisions(&[a.photo_id], Some(&expected))?;
                }
                let batch = lib.begin_batch(Author::Person, &label)?;
                let version =
                    lib.write_recipe(a.photo_id, &a.recipe, Author::Person, Some(batch))?;
                let revision = lib.revision(a.photo_id)?;
                Ok(json!({ "version": version, "batch_id": batch, "revision": revision }))
            })
        }
        // The app's progress line reads the background queue.
        // The job queue's state, plus what this process is doing outside it (a card scan,
        // an import) as `tasks`, for progress bars with an ETA.
        "progress" => {
            let mut v = dispatch(tools, "queue_status", a)?;
            if let Some(o) = v.as_object_mut() {
                o.insert(
                    "tasks".into(),
                    serde_json::to_value(crate::progress::snapshot()).unwrap_or_default(),
                );
            }
            Ok(v)
        }
        // The person opened a Photo in Loupe or Edit: its queued Suggestions go first and
        // run at Full, the next few in the filmstrip (`next_ids`) right after.
        "focus_photo" => {
            let a: FocusArgs = args(command, a)?;
            let mut lib = Library::open(tools.library())?;
            let raised = crate::jobs::focus(&mut lib, a.photo_id, &a.next_ids)?;
            Ok(json!({ "raised": raised }))
        }
        // A tool the person runs from a screen (the Look screen's sliders, Sync to Look):
        // its changes are a batch of the person's own, so the UI's ⌘Z can undo it and the
        // Agent's "undo the last change" never picks it up.
        "as_person" => {
            let a: AsPersonArgs = args(command, a)?;
            let batch = Library::open(tools.library())?.begin_batch(Author::Person, &a.label)?;
            let mut out = parts_json(tools.call_in(&a.tool, a.args, Some(batch))?);
            if let Some(o) = out.as_object_mut() {
                o.insert("batch_id".into(), json!(batch));
            }
            Ok(out)
        }
        tool => Ok(parts_json(tools.call(tool, a)?)),
    }
}

/// A tool's result as one JSON value, its images as `data:` URLs under `images`.
fn parts_json(parts: Vec<Part>) -> Value {
    let mut out = json!({});
    let mut images = Vec::new();
    for part in parts {
        match part {
            Part::Json(v) => out = v,
            Part::Jpeg(bytes) => images.push(data_url(&bytes)),
        }
    }
    if images.is_empty() {
        return out;
    }
    if !out.is_object() {
        out = json!({ "result": out });
    }
    out["images"] = Value::Array(images);
    out
}

/// Long edge of the grid's thumbnails (`previews/thumbs/...`): crisp on a Retina screen up
/// to tiles of 240 points. Decoding one costs a twentieth of a 2048 px preview, which is
/// what made scrolling a big Shoot heavy (docs/agents/performance.md).
pub const THUMB_EDGE: u32 = 480;
const THUMBS: &str = "previews/thumbs/";

/// Resolve a Library-relative file a transport was asked for (a preview), refusing
/// anything that could escape the Library's previews folder. `previews/thumbs/<preview>`
/// is that preview at [`THUMB_EDGE`], made on first request and kept as cache (Settings ›
/// Library › Clear cache removes them) until the preview changes.
pub fn library_file(lib_root: &Path, rel: &str) -> Option<PathBuf> {
    let rel = rel.trim_start_matches('/');
    let ok = rel.starts_with("previews/")
        && !rel
            .split(['/', '\\'])
            .any(|part| part == ".." || part.is_empty());
    let rel = ok.then_some(rel)?;
    if let Some(of) = rel.strip_prefix(THUMBS) {
        let thumb = lib_root.join(rel);
        let preview = library_file(lib_root, &format!("previews/{of}"))?;
        let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let fresh = matches!((modified(&thumb), modified(&preview)), (Some(t), Some(p)) if t >= p);
        if !fresh {
            if let Err(e) = write_thumb(&preview, &thumb) {
                eprintln!("thumbnail of {}: {e}", preview.display());
                // The preview itself still shows.
                return Some(preview);
            }
        }
        return Some(thumb);
    }
    let path = lib_root.join(rel);
    // A camera preview Argus has since replaced with its own render: a page that listed
    // the Photos before the swap still asks for the old name.
    if !path.exists() {
        if let Some(stem) = rel.strip_suffix(".camera.jpg") {
            let own = lib_root.join(format!("{stem}.jpg"));
            if own.is_file() {
                return Some(own);
            }
        }
    }
    Some(path)
}

fn write_thumb(preview: &Path, thumb: &Path) -> Result<()> {
    let bytes = std::fs::read(preview).map_err(|e| Error(e.to_string()))?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .map_err(|e| Error(e.to_string()))?
        .thumbnail(THUMB_EDGE, THUMB_EDGE)
        .to_rgb8();
    let (width, height) = img.dimensions();
    let jpeg = crate::render::encode_jpeg(
        &crate::RgbImage {
            width: width as usize,
            height: height as usize,
            data: img.into_raw(),
        },
        82,
    )?;
    let dir = thumb.parent().expect("a thumbnail has a folder");
    std::fs::create_dir_all(dir).map_err(|e| Error(e.to_string()))?;
    // Via a temporary file, so a reader never sees half of one.
    let tmp = thumb.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, jpeg).map_err(|e| Error(e.to_string()))?;
    std::fs::rename(&tmp, thumb).map_err(|e| Error(e.to_string()))
}

/// The ids once each, in the order given: a selection sent twice is still one change per Photo.
fn distinct<T: Copy + Eq + std::hash::Hash>(ids: &[T]) -> Vec<T> {
    let mut seen = std::collections::HashSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}
