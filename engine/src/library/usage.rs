//! The usage log: an append-only record of what happened to each Photo (where it started,
//! every AI take, what the person kept, flagged and exported), so benches and a later
//! "learn my edits" can run on real use. Kept in the Library, never uploaded. Logging is
//! best-effort: a failed write never fails the edit it describes. Format: docs/usage-log.md.

use super::{db_err, time, BatchId, Library, PhotoId};
use crate::Result;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};

/// The setting that turns recording on or off (Settings › General). On by default.
pub const RECORD_KEY: &str = "record_usage";

#[derive(Debug, Clone, Serialize)]
pub struct UsageEvent {
    pub id: i64,
    pub photo_id: PhotoId,
    pub kind: String,
    pub data: Value,
    pub at: String,
}

/// A Cull mode choice (docs/usage-log.md, `moment`).
#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MomentLog {
    /// Ties the rows of one choice together.
    pub moment_id: String,
    /// "stack" (one Stack), "stacks" (several shown together) or "singles".
    pub kind: String,
    /// Every frame shown, in the order shown (each Stack best first).
    pub shown: Vec<PhotoId>,
    /// The Stacks shown, each a list of Photo ids, when kind is not singles.
    #[serde(default)]
    pub stacks: Vec<Vec<PhotoId>>,
    pub kept: Vec<PhotoId>,
    #[serde(default)]
    pub rejected: Vec<PhotoId>,
    /// The AI's best frame of each shown Stack.
    #[serde(default)]
    pub ai_best: Vec<PhotoId>,
    /// Frames the person opened big (Loupe or zoom) before choosing.
    #[serde(default)]
    pub zoomed: Vec<PhotoId>,
    /// Frames that had focus at some point, in order.
    #[serde(default)]
    pub looked: Vec<PhotoId>,
    pub seconds: f64,
    /// What happened to the frames not kept: "unflagged" or "reject".
    #[serde(default)]
    pub rest: String,
    /// Whether the AI's best was marked on screen when the person chose (then the keep is not blind).
    #[serde(default)]
    pub ai_best_shown: bool,
    /// "some", "none" (kept nothing) or "all" (kept every frame shown).
    #[serde(default)]
    pub outcome: String,
    /// The Cull pass: 1 is the flag pass, 2 and on are Rounds over the Picks (GLOSSARY: Round).
    #[serde(default = "first_pass")]
    pub pass: u8,
    /// The Stacks merged into one before choosing, as they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged_from: Vec<Vec<PhotoId>>,
}

fn first_pass() -> u8 {
    1
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageSummary {
    pub recording: bool,
    pub events: i64,
    pub photos: i64,
    pub takes: i64,
    pub exports: i64,
    pub since: Option<String>,
}

impl Library {
    /// Only evidence of a past Export. A receipt need not match the current
    /// Recipe or a file that still exists. Respect disabled Usage recording.
    pub(crate) fn recorded_exports(
        &self,
        shoot: super::ShootId,
    ) -> Result<Option<std::collections::HashSet<PhotoId>>> {
        if !self.recording_usage() {
            return Ok(None);
        }
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT p.id FROM photos p WHERE p.shoot_id=?1 AND EXISTS
             (SELECT 1 FROM usage_events e WHERE e.photo_id=p.id AND e.kind='export')",
            )
            .map_err(db_err)?;
        let ids = stmt
            .query_map([shoot], |row| row.get(0))
            .map_err(db_err)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db_err)?;
        Ok(Some(ids))
    }

    /// Latest rendered output for this destination. When Usage recording is
    /// disabled, do not use or write Export history.
    pub(crate) fn export_receipt(&self, id: PhotoId, destination: &str) -> Result<Option<Value>> {
        if !self.recording_usage() {
            return Ok(None);
        }
        let data: Option<String> = self
            .db
            .query_row(
                "SELECT data FROM usage_events WHERE photo_id=?1 AND kind='export'
             AND json_extract(data,'$.destination')=?2 ORDER BY id DESC LIMIT 1",
                params![id, destination],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        Ok(data.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn recording_usage(&self) -> bool {
        !matches!(self.setting(RECORD_KEY), Ok(Some(Value::Bool(false))))
    }

    pub fn set_recording_usage(&self, on: bool) -> Result<()> {
        self.set_setting(RECORD_KEY, &json!(on))
    }

    /// Append one event. A Photo's first event is preceded by a `start` holding the Recipe
    /// it had then (null: never edited, so the default develop).
    pub(crate) fn log_usage(&self, photo: PhotoId, kind: &str, data: Value) {
        if !self.recording_usage() {
            return;
        }
        if let Err(e) = self.try_log(photo, kind, data) {
            eprintln!("argus: usage log: {e}");
        }
    }

    fn try_log(&self, photo: PhotoId, kind: &str, data: Value) -> Result<()> {
        self.try_start(photo)?;
        self.insert_event(photo, kind, &data)
    }

    /// Log a Photo's `start` if it has no events yet. Write paths call this before they
    /// change the Photo, so the start is the state before the first change.
    pub(crate) fn log_start(&self, photo: PhotoId) {
        if self.recording_usage() {
            if let Err(e) = self.try_start(photo) {
                eprintln!("argus: usage log: {e}");
            }
        }
    }

    fn try_start(&self, photo: PhotoId) -> Result<()> {
        let seen = self
            .db
            .query_row(
                "SELECT 1 FROM usage_events WHERE photo_id = ?1 LIMIT 1",
                [photo],
                |_| Ok(()),
            )
            .optional()
            .map_err(db_err)?
            .is_some();
        if seen {
            return Ok(());
        }
        let start = self.read_recipe(photo)?;
        self.insert_event(
            photo,
            "start",
            &json!({
                "recipe": start.as_ref().map(|v| &v.recipe),
                "version": start.as_ref().map(|v| v.version),
            }),
        )
    }

    fn insert_event(&self, photo: PhotoId, kind: &str, data: &Value) -> Result<()> {
        self.db
            .execute(
                "INSERT INTO usage_events (photo_id, kind, data, at) VALUES (?1, ?2, ?3, ?4)",
                params![photo, kind, data.to_string(), time::now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// One moment of Cull mode: the frames shown side by side (a Stack, several Stacks
    /// together, or a run of single frames) and what the person kept. Logged as a `moment`
    /// event on every shown Photo, so benches can rebuild each choice set. Returns the rows
    /// written (0 with recording off).
    ///
    /// The moment_id must not be blank (bench export groups rows by it). A frame shown
    /// twice gets one row, an id that is no Photo none, and the rows land together.
    pub fn log_moment(&mut self, m: &MomentLog) -> Result<usize> {
        if m.moment_id.trim().is_empty() {
            return Err(crate::Error("log_moment: moment_id is blank".into()));
        }
        if !self.recording_usage() {
            return Ok(0);
        }
        let data = serde_json::to_value(m).map_err(|e| crate::Error(e.to_string()))?;
        self.atomic(|lib| {
            let mut done = std::collections::HashSet::new();
            let mut n = 0;
            for &id in &m.shown {
                if !done.insert(id) || !lib.is_photo(id)? {
                    continue;
                }
                lib.try_start(id)?;
                lib.insert_event(id, "moment", &data)?;
                n += 1;
            }
            Ok(n)
        })
    }

    fn is_photo(&self, id: PhotoId) -> Result<bool> {
        self.db
            .query_row("SELECT 1 FROM photos WHERE id = ?1", [id], |_| Ok(()))
            .optional()
            .map(|r| r.is_some())
            .map_err(db_err)
    }

    /// A Recipe Version was written: log it with who wrote it and the batch's label, which
    /// says where it came from ("Auto on import", an Agent request, "Suggestion: ...").
    pub(crate) fn log_recipe(
        &self,
        photo: PhotoId,
        version: i64,
        recipe: &Value,
        author: &str,
        batch: Option<BatchId>,
    ) {
        if !self.recording_usage() {
            return;
        }
        let label: Option<String> = batch.and_then(|b| {
            self.db
                .query_row("SELECT label FROM batches WHERE id = ?1", [b], |r| r.get(0))
                .ok()
        });
        self.log_usage(
            photo,
            "recipe",
            json!({ "version": version, "author": author, "batch_id": batch,
                    "label": label, "recipe": recipe }),
        );
    }

    /// Every event, oldest first, for one Photo or all of them.
    pub fn usage_events(&self, photo: Option<PhotoId>) -> Result<Vec<UsageEvent>> {
        let mut q = self
            .db
            .prepare(
                "SELECT id, photo_id, kind, data, at FROM usage_events
                 WHERE ?1 IS NULL OR photo_id = ?1 ORDER BY id",
            )
            .map_err(db_err)?;
        let rows = q
            .query_map([photo], |r| {
                let data: String = r.get(3)?;
                Ok(UsageEvent {
                    id: r.get(0)?,
                    photo_id: r.get(1)?,
                    kind: r.get(2)?,
                    data: serde_json::from_str(&data).unwrap_or(Value::Null),
                    at: r.get(4)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(db_err)
    }

    pub fn usage_summary(&self) -> Result<UsageSummary> {
        let count =
            |sql: &str| -> Result<i64> { self.db.query_row(sql, [], |r| r.get(0)).map_err(db_err) };
        Ok(UsageSummary {
            recording: self.recording_usage(),
            events: count("SELECT COUNT(*) FROM usage_events")?,
            photos: count("SELECT COUNT(DISTINCT photo_id) FROM usage_events")?,
            takes: count(
                "SELECT COUNT(*) FROM usage_events WHERE kind IN ('take', 'agent')
                 OR (kind = 'recipe' AND json_extract(data, '$.author') = 'ai'
                     AND json_extract(data, '$.label') LIKE 'Auto%')",
            )?,
            exports: count("SELECT COUNT(*) FROM usage_events WHERE kind = 'export'")?,
            since: self
                .db
                .query_row("SELECT MIN(at) FROM usage_events", [], |r| r.get(0))
                .map_err(db_err)?,
        })
    }

    /// Delete the whole usage log. Returns how many events went.
    pub fn clear_usage(&self) -> Result<i64> {
        let n = self
            .db
            .execute("DELETE FROM usage_events", [])
            .map_err(db_err)?;
        Ok(n as i64)
    }
}
