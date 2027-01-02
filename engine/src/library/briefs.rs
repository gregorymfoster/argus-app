//! Briefs and Asks: what the person handed an AI app, and what it asks them back.
//!
//! A [`Brief`] is a job: these Photos, this kind of edit, this note. The person starts one in
//! Argus ("Hand to AI"), or the app does once they've agreed on the Photos in a chat. The
//! newest one that hasn't ended is the open one. An [`Ask`] is the AI
//! app putting edits in front of the person: a few styles to choose between, or finished
//! Photos to check. It holds the Recipes as they were, so what the person answers about is
//! what they saw, whatever the Drafts become. One Ask is open at a time, and it is answered
//! once (`formal/Asks.tla`).

use super::{db_err, time, Author, BatchId, Library, PhotoId, ShootId};
use crate::recipe::Recipe;
use crate::{Error, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

pub type BriefId = i64;
pub type AskId = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BriefKind {
    /// Edit every Photo in it, once the person has chosen a style.
    Edit,
    /// Cull first, then edit the Picks.
    CullAndEdit,
    /// Only what the note says.
    Custom,
}

#[derive(Debug, Clone, Serialize)]
pub struct Brief {
    pub id: BriefId,
    pub shoot_id: ShootId,
    pub app: String,
    pub kind: BriefKind,
    pub photo_ids: Vec<PhotoId>,
    pub note: String,
    pub at: String,
    /// The person stopped the AI app's edits for now.
    pub paused: bool,
    /// Each Photo's saved Version when it began (0: none), for "Undo all".
    #[serde(skip)]
    started_at: BTreeMap<PhotoId, i64>,
    /// The AI app has called since: it isn't waiting for the person to press Return there.
    pub begun: bool,
}

impl Brief {
    /// The Photo's saved Version when the Brief began (0: none).
    pub fn version_before(&self, photo: PhotoId) -> i64 {
        self.started_at.get(&photo).copied().unwrap_or(0)
    }
}

/// The person's last answer in a Brief.
pub struct LastAnswer {
    pub ask: AskId,
    pub at: String,
    /// They took none of the edits on offer and want others.
    pub others: bool,
    /// The AI app has it.
    pub read: bool,
}

/// Where a Brief's finished Photos go: the flow ends in files, not in a question (Greg,
/// 2027-01-01: pick the best, show a few styles, edit every one hard, "and then export them to
/// high quality and iPhoto"). Kept beside the Brief in the Library's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    /// `export_photos`' settings, without photo_ids. No size: the Rule and the 15 MB JPEG
    /// default decide it.
    pub export: Value,
    /// Photo apps the files go to once all are out (`start_run`'s send).
    #[serde(default)]
    pub send: Vec<String>,
}

/// Export settings that only make a smaller or lesser file; the whole flow never carries them
/// over from an earlier Export (a 2048 px share stays that one Export's).
const SMALLER: [&str; 6] = [
    "long_edge",
    "short_edge",
    "megapixels",
    "quality",
    "max_mb",
    "allow_small",
];
/// Where the whole flow's files go when the person never exported anything.
pub const EXPORTS_FOLDER: &str = "~/Pictures/Argus/Exports";

impl Delivery {
    /// The whole flow's files after `last` (`Library::last_export`'s settings): its folder,
    /// naming and color, at full size and top quality, and into Apple Photos.
    pub fn after(last: Option<&Value>) -> Self {
        let mut export = last.and_then(Value::as_object).cloned().unwrap_or_default();
        for key in SMALLER
            .iter()
            .chain(&["photo_ids", "run_id", "record", "learn"])
        {
            export.remove(*key);
        }
        if export.get("format") == Some(&json!("original")) {
            export.remove("format");
        }
        if !export.get("folder").is_some_and(Value::is_string) {
            export.insert("folder".into(), json!(EXPORTS_FOLDER));
        }
        Self {
            export: Value::Object(export),
            send: vec!["apple_photos".into()],
        }
    }

    /// Checked before it is kept: a folder, no smaller size, known photo apps.
    fn check(&self) -> Result<()> {
        let map = self
            .export
            .as_object()
            .ok_or_else(|| Error("Export settings must be an object.".into()))?;
        if !map.get("folder").is_some_and(Value::is_string) {
            return Err(Error("Say which folder the files go to.".into()));
        }
        if let Some(k) = SMALLER.iter().find(|k| map.contains_key(**k)) {
            return Err(Error(format!(
                "The whole flow exports at full size and top quality; leave {k} out."
            )));
        }
        if let Some(bad) = self
            .send
            .iter()
            .find(|to| !matches!(to.as_str(), "apple_photos" | "google_photos"))
        {
            return Err(Error(format!("Unknown photo app: {bad}")));
        }
        Ok(())
    }
}

/// One edit on offer, on every Photo of the Ask.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub name: String,
    /// One line on the idea.
    pub note: String,
    pub photos: BTreeMap<PhotoId, Shown>,
}

/// One Photo of an [`Offer`], kept as the person sees it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shown {
    /// The whole Recipe, as it renders.
    pub recipe: Value,
    /// What was done to this Photo.
    pub note: String,
    /// What `inspect_edit` found in it, or None when it hasn't looked.
    pub findings: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    /// The offer they took by name, or None: show me other styles.
    pub choice: Option<String>,
    #[serde(default)]
    pub note: String,
    /// Photos that need a fix, and what to change on each.
    #[serde(default)]
    pub fixes: BTreeMap<PhotoId, String>,
    /// Their own words, when they answered in the chat rather than in Argus: the AI app passed
    /// the answer on (Greg, 2027-01-01: "make it so ai can drive the whole thing headless").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_chat: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ask {
    pub id: AskId,
    pub brief_id: Option<BriefId>,
    pub shoot_id: ShootId,
    /// Who asks: "Claude".
    pub app: String,
    pub photo_ids: Vec<PhotoId>,
    pub offers: Vec<Offer>,
    pub suggested: Option<String>,
    pub note: String,
    pub at: String,
    /// Another Ask took its place before it was answered.
    pub withdrawn: bool,
    pub answer: Option<Answer>,
}

impl Ask {
    /// Several edits to choose between, rather than one to check.
    pub fn is_choice(&self) -> bool {
        self.offers.len() > 1
    }
}

/// One line of what an AI app did, as the person reads it.
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub kind: StepKind,
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Drafted or saved an edit.
    Edit,
    /// Looked at edits at 100%.
    Check,
    /// Asked the person something.
    Ask,
    /// A Rule turned something down.
    Refused,
    Export,
    Cull,
}

/// Steps kept across Briefs.
const STEPS_KEPT: i64 = 200;

/// What to put in front of the person.
pub struct NewAsk {
    pub app: String,
    pub photo_ids: Vec<PhotoId>,
    pub offers: Vec<Offer>,
    pub suggested: Option<String>,
    pub note: String,
}

fn from_json<T: serde::de::DeserializeOwned>(r: &Row, i: usize) -> rusqlite::Result<T> {
    let text: String = r.get(i)?;
    serde_json::from_str(&text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn brief(r: &Row) -> rusqlite::Result<Brief> {
    let started_at: BTreeMap<PhotoId, i64> = from_json(r, 4)?;
    Ok(Brief {
        id: r.get(0)?,
        shoot_id: r.get(1)?,
        app: r.get(2)?,
        kind: from_json(r, 3)?,
        photo_ids: from_json(r, 5)?,
        note: r.get(6)?,
        at: r.get(7)?,
        paused: r.get(8)?,
        started_at,
        begun: r.get(9)?,
    })
}

fn ask(r: &Row) -> rusqlite::Result<Ask> {
    let answer: Option<String> = r.get(9)?;
    Ok(Ask {
        id: r.get(0)?,
        brief_id: r.get(1)?,
        shoot_id: r.get(2)?,
        app: r.get(3)?,
        photo_ids: from_json(r, 4)?,
        offers: from_json(r, 5)?,
        suggested: r.get(6)?,
        note: r.get(7)?,
        at: r.get(8)?,
        answer: answer.and_then(|a| serde_json::from_str(&a).ok()),
        withdrawn: r.get(10)?,
    })
}

const ASK: &str = "SELECT id, brief_id, shoot_id, app, photos, offers, suggested, note, at, answer,
    withdrawn FROM asks";

impl Library {
    /// Hand `photos` of one Shoot to an AI app. The Brief open before it ends.
    pub fn start_brief(
        &mut self,
        app: &str,
        kind: BriefKind,
        photos: &[PhotoId],
        note: &str,
    ) -> Result<Brief> {
        self.atomic(|lib| {
            let first = *photos
                .first()
                .ok_or_else(|| Error("Choose the Photos to hand over.".into()))?;
            let shoot = lib.find_photo(first)?.shoot_id;
            let mut started = BTreeMap::new();
            for &id in photos {
                if lib.find_photo(id)?.shoot_id != shoot {
                    return Err(Error("Hand over Photos from one Shoot at a time.".into()));
                }
                started.insert(id, lib.read_recipe(id)?.map_or(0, |v| v.version));
            }
            if kind == BriefKind::Custom && note.trim().is_empty() {
                return Err(Error("Write what you want done.".into()));
            }
            lib.end_brief()?;
            lib.db
                .execute(
                    "INSERT INTO briefs (shoot_id, app, kind, started, photos, note, at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        shoot,
                        app,
                        json!(kind).to_string(),
                        json!(started).to_string(),
                        json!(photos).to_string(),
                        note.trim(),
                        time::now()
                    ],
                )
                .map_err(db_err)?;
            Ok(lib.open_brief()?.expect("just written"))
        })
    }

    /// The Brief in hand, if there is one. Photos removed since are left out.
    pub fn open_brief(&self) -> Result<Option<Brief>> {
        let found = self
            .db
            .query_row(
                "SELECT id, shoot_id, app, kind, started, photos, note, at, paused, begun FROM briefs
                 WHERE ended IS NULL ORDER BY id DESC LIMIT 1",
                [],
                brief,
            )
            .optional()
            .map_err(db_err)?;
        let Some(mut b) = found else {
            return Ok(None);
        };
        let mut q = self
            .db
            .prepare("SELECT id FROM photos WHERE shoot_id = ?1")
            .map_err(db_err)?;
        let here = q
            .query_map([b.shoot_id], |r| r.get(0))
            .and_then(|rows| rows.collect::<rusqlite::Result<HashSet<PhotoId>>>())
            .map_err(db_err)?;
        b.photo_ids.retain(|id| here.contains(id));
        Ok(Some(b))
    }

    /// Close the open Brief and whatever it was asking.
    pub fn end_brief(&mut self) -> Result<()> {
        self.atomic(|lib| {
            let at = time::now();
            lib.withdraw_asks()?;
            lib.db
                .execute("UPDATE briefs SET ended = ?1 WHERE ended IS NULL", [at])
                .map_err(db_err)?;
            Ok(())
        })
    }

    /// Where this Brief's finished Photos go, if anywhere ([`Delivery`]).
    pub fn brief_delivery(&self, id: BriefId) -> Result<Option<Delivery>> {
        Ok(self
            .setting(&delivery_key(id))?
            .and_then(|v| serde_json::from_value(v).ok()))
    }

    /// Set where this Brief's finished Photos go; None: nowhere, the person exports.
    pub fn set_brief_delivery(&self, id: BriefId, d: Option<&Delivery>) -> Result<()> {
        match d {
            Some(d) => {
                d.check()?;
                self.set_setting(&delivery_key(id), &json!(d))
            }
            None => self
                .db
                .execute("DELETE FROM settings WHERE key = ?1", [delivery_key(id)])
                .map(|_| ())
                .map_err(db_err),
        }
    }

    pub(crate) fn brief_begun(&self, id: BriefId) -> Result<()> {
        self.db
            .execute(
                "UPDATE briefs SET begun = 1 WHERE id = ?1 AND begun = 0",
                [id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn pause_brief(&self, paused: bool) -> Result<()> {
        self.db
            .execute(
                "UPDATE briefs SET paused = ?1 WHERE ended IS NULL",
                [paused],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Take the AI's edits off every Photo of the Brief, as one batch, back to what the
    /// person last had there, and end it. Returns the batch and those Photos. A Photo the person has
    /// edited since stays as it is.
    pub fn undo_brief(&mut self, brief: &Brief) -> Result<(BatchId, Vec<PhotoId>)> {
        self.atomic(|lib| {
            let batch = lib.begin_batch(Author::Person, &format!("Undo {}'s edits", brief.app))?;
            let mut undone = Vec::new();
            for (&id, &version) in &brief.started_at {
                let Ok(Some(now)) = lib.read_recipe(id) else {
                    continue;
                };
                if now.author != Author::Ai || now.version <= version {
                    continue;
                }
                let theirs: i64 = lib
                    .db
                    .query_row(
                        "SELECT COALESCE(MAX(version), ?2) FROM recipe_versions
                         WHERE photo_id = ?1 AND version > ?2 AND author = 'person'",
                        params![id, version],
                        |r| r.get(0),
                    )
                    .map_err(db_err)?;
                let before = lib.saved_recipe(id, theirs)?;
                lib.append_recipe(id, &before.to_value(), Author::Person, Some(batch))?;
                undone.push(id);
            }
            lib.end_brief()?;
            Ok((batch, undone))
        })
    }

    /// Put edits in front of the person, in place of any Ask still open.
    pub fn ask(&mut self, new: NewAsk) -> Result<Ask> {
        self.atomic(|lib| {
            let first = *new
                .photo_ids
                .first()
                .ok_or_else(|| Error("Choose the Photos to show.".into()))?;
            for o in &new.offers {
                for id in &new.photo_ids {
                    let shown = o
                        .photos
                        .get(id)
                        .ok_or_else(|| Error(format!("{:?} has no edit for Photo {id}", o.name)))?;
                    Recipe::from_value(&shown.recipe)?;
                }
            }
            if new.offers.is_empty() {
                return Err(Error("Choose the edits to show.".into()));
            }
            let names: Vec<&str> = new.offers.iter().map(|o| o.name.as_str()).collect();
            if let Some(s) = new.suggested.as_deref().filter(|s| !names.contains(s)) {
                return Err(Error(format!("suggested {s:?} isn't one of {names:?}")));
            }
            let shoot = lib.find_photo(first)?.shoot_id;
            let brief = lib.open_brief()?.map(|b| b.id);
            lib.withdraw_asks()?;
            lib.db
                .execute(
                    "INSERT INTO asks (brief_id, shoot_id, app, photos, offers, suggested, note, at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        brief,
                        shoot,
                        new.app,
                        json!(new.photo_ids).to_string(),
                        json!(new.offers).to_string(),
                        new.suggested,
                        new.note.trim(),
                        time::now()
                    ],
                )
                .map_err(db_err)?;
            lib.find_ask(lib.db.last_insert_rowid())
        })
    }

    pub fn find_ask(&self, id: AskId) -> Result<Ask> {
        self.db
            .query_row(&format!("{ASK} WHERE id = ?1"), [id], ask)
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| Error(format!("no Ask with id {id}")))
    }

    /// The Ask waiting for the person, if there is one.
    pub fn open_ask(&self) -> Result<Option<Ask>> {
        self.db
            .query_row(
                &format!("{ASK} WHERE answer IS NULL AND withdrawn = 0 ORDER BY id DESC LIMIT 1"),
                [],
                ask,
            )
            .optional()
            .map_err(db_err)
    }

    /// The person's answer. Refused when it's about an Ask that was withdrawn or answered.
    pub fn answer_ask(&self, id: AskId, answer: &Answer) -> Result<Ask> {
        let asked = self.find_ask(id)?;
        if let Some(c) = &answer.choice {
            if !asked.offers.iter().any(|o| &o.name == c) {
                return Err(Error(format!("{c:?} wasn't on offer")));
            }
        }
        if let Some(id) = answer.fixes.keys().find(|id| !asked.photo_ids.contains(id)) {
            return Err(Error(format!("Photo {id} wasn't shown")));
        }
        // One statement decides it, so an answer never lands on an Ask replaced meanwhile.
        let n = self
            .db
            .execute(
                "UPDATE asks SET answer = ?2, answered = ?3
                 WHERE id = ?1 AND answer IS NULL AND withdrawn = 0",
                params![id, json!(answer).to_string(), time::now()],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(Error(format!(
                "{} has moved on from this question. Look at what it's asking now.",
                asked.app
            )));
        }
        self.find_ask(id)
    }

    /// The AI app has read the answer.
    pub(crate) fn answer_was_read(&self, id: AskId) -> Result<()> {
        self.db
            .execute("UPDATE asks SET read = 1 WHERE id = ?1 AND read = 0", [id])
            .map_err(db_err)?;
        Ok(())
    }

    pub fn last_answer(&self, brief: BriefId) -> Result<Option<LastAnswer>> {
        self.db
            .query_row(
                "SELECT id, answered, read, json_extract(answer, '$.choice') IS NULL FROM asks
                 WHERE brief_id = ?1 AND answered IS NOT NULL ORDER BY id DESC LIMIT 1",
                [brief],
                |r| {
                    Ok(LastAnswer {
                        ask: r.get(0)?,
                        at: r.get(1)?,
                        read: r.get(2)?,
                        others: r.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    /// The style the person chose in this Brief and hasn't turned away from since.
    pub fn chosen_style(&self, brief: BriefId) -> Result<Option<Answer>> {
        let mut q = self
            .db
            .prepare(&format!(
                "{ASK} WHERE brief_id = ?1 AND answer IS NOT NULL ORDER BY id DESC"
            ))
            .map_err(db_err)?;
        let asks = q.query_map([brief], ask).map_err(db_err)?;
        for a in asks {
            let a = a.map_err(db_err)?;
            let choice = a.is_choice();
            match a.answer {
                Some(answer) if answer.choice.is_none() => return Ok(None),
                answer if choice => return Ok(answer),
                // A check of finished Photos: the style is the one chosen before it.
                _ => {}
            }
        }
        Ok(None)
    }

    /// The person has seen finished Photos of this Brief in an Ask with one edit and said
    /// yes to it (fixes may come with the yes).
    pub fn samples_approved(&self, brief: BriefId) -> Result<bool> {
        let mut q = self
            .db
            .prepare(&format!("{ASK} WHERE brief_id = ?1 AND answer IS NOT NULL"))
            .map_err(db_err)?;
        let asks = q.query_map([brief], ask).map_err(db_err)?;
        for a in asks {
            let a = a.map_err(db_err)?;
            if !a.is_choice() && a.answer.as_ref().is_some_and(|x| x.choice.is_some()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Note what the AI app just did, for the person watching. Keeps the last few.
    pub(crate) fn log_step(&self, brief: BriefId, step: &Step) -> Result<()> {
        self.db
            .execute(
                "INSERT INTO ai_steps (brief_id, kind, text, at) VALUES (?1, ?2, ?3, ?4)",
                params![brief, json!(step.kind).as_str(), step.text, time::now()],
            )
            .and_then(|_| {
                self.db.execute(
                    "DELETE FROM ai_steps WHERE id <= (SELECT MAX(id) FROM ai_steps) - ?1",
                    [STEPS_KEPT],
                )
            })
            .map_err(db_err)?;
        Ok(())
    }

    /// What the AI app did in this Brief, newest first.
    pub fn steps(&self, brief: BriefId, limit: usize) -> Result<Vec<Step>> {
        let mut q = self
            .db
            .prepare(
                "SELECT kind, text, at FROM ai_steps WHERE brief_id = ?1 ORDER BY id DESC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = q
            .query_map(params![brief, limit as i64], |r| {
                let kind: String = r.get(0)?;
                Ok(Step {
                    kind: serde_json::from_value(json!(kind)).unwrap_or(StepKind::Edit),
                    text: r.get(1)?,
                    at: r.get(2)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)
    }

    /// The styles the person chose most recently, newest first: the Shoot, what they took
    /// and what they said about it.
    pub fn past_choices(&self, limit: usize) -> Result<Vec<Value>> {
        let mut q = self
            .db
            .prepare(&format!(
                "{ASK} WHERE json_extract(answer, '$.choice') IS NOT NULL
                   AND json_array_length(offers) > 1 ORDER BY id DESC LIMIT ?1"
            ))
            .map_err(db_err)?;
        let asks = q
            .query_map([limit as i64], ask)
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<Ask>>>())
            .map_err(db_err)?;
        let shoots = self.shoots()?;
        Ok(asks
            .into_iter()
            .map(|a| {
                let said = a.answer.unwrap_or_default();
                let choice = said.choice.unwrap_or_default();
                let took = a.offers.iter().find(|o| o.name == choice);
                let turned_down = a.offers.iter().map(|o| &o.name).filter(|n| **n != choice);
                json!({
                    "shoot": shoots.iter().find(|s| s.id == a.shoot_id).map(|s| &s.name),
                    "style": choice, "idea": took.map(|o| &o.note), "they_said": said.note,
                    "over": turned_down.collect::<Vec<_>>(),
                })
            })
            .collect())
    }

    fn withdraw_asks(&self) -> Result<()> {
        self.db
            .execute(
                "UPDATE asks SET withdrawn = 1 WHERE answer IS NULL AND withdrawn = 0",
                [],
            )
            .map_err(db_err)?;
        Ok(())
    }
}

fn delivery_key(brief: BriefId) -> String {
    format!("brief.{brief}.delivery")
}
