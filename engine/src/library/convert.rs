//! Edits made on the old rendering (ADR 0023): marking them when a Library is upgraded, which
//! Photos still wait for the new one, and saving a Photo's new Version over nobody's edit.
//! [`crate::convert`] works the new Recipe out. Modelled in `formal/Convert.tla`; it all goes
//! with the old rendering.

use super::{db_err, time, Author, BatchId, Library, Original, Photo, PhotoId};
use crate::develop::Process;
use crate::recipe::{Adjust, Correction, Recipe};
use crate::Result;
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::Value;

/// Setting holding the batch every converted Version is in. No setting: nothing to convert.
const BATCH: &str = "conversion_batch";

/// Mark every saved edit, and every one in the usage log, as made for the old rendering
/// (`process: 1`), and open the batch the Photos' new Versions go in. What was made to go on
/// top of the edits as they were (open Suggestions, an AI app's question) is put away: on
/// the new rendering it would show something else. The person's own Presets keep the
/// strength of their Temp.
pub(super) fn mark_old(tx: &Transaction) -> Result<()> {
    for (table, column, at) in [
        ("recipe_versions", "recipe", "/global"),
        ("drafts", "recipe", "/global"),
        ("looks", "look", "/adjust"),
    ] {
        let rows: Vec<(i64, String)> = {
            let mut q = tx
                .prepare(&format!("SELECT rowid, {column} FROM {table}"))
                .map_err(db_err)?;
            let rows = q
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db_err)?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(db_err)?
        };
        let mut save = tx
            .prepare(&format!(
                "UPDATE {table} SET {column} = ?1 WHERE rowid = ?2"
            ))
            .map_err(db_err)?;
        for (row, json) in rows {
            let Ok(mut v) = serde_json::from_str::<Value>(&json) else {
                continue;
            };
            let sliders = v.pointer_mut(at).and_then(Value::as_object_mut);
            if let Some(sliders) = sliders {
                sliders.insert("process".into(), 1.into());
            }
            if table == "looks" || draws_by_it(&v) {
                save.execute(params![v.to_string(), row]).map_err(db_err)?;
            }
        }
    }
    tx.execute_batch(
        "UPDATE usage_events SET data = json_set(data, '$.recipe.global.process', 1)
         WHERE json_valid(data) AND json_type(data, '$.recipe.global') = 'object';
         UPDATE suggestions SET status = 'dismissed' WHERE status = 'open';
         UPDATE asks SET withdrawn = 1 WHERE answer IS NULL;",
    )
    .map_err(db_err)?;
    let yours: Option<String> = tx
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [crate::presets::YOURS_KEY],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;
    if let Some(mut list) = yours.and_then(|v| serde_json::from_str::<Value>(&v).ok()) {
        crate::convert::presets(&mut list);
        tx.execute(
            "UPDATE settings SET value = ?2 WHERE key = ?1",
            params![crate::presets::YOURS_KEY, list.to_string()],
        )
        .map_err(db_err)?;
    }
    tx.execute(
        "INSERT INTO batches (author, label, at) VALUES (?1, 'New color engine', ?2)",
        params![Author::Ai.as_str(), time::now()],
    )
    .map_err(db_err)?;
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)",
        params![BATCH, tx.last_insert_rowid().to_string()],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Whether anything in a marked Recipe draws differently by rendering. One that only crops,
/// say, is left without a mark, as a Photo nobody edited is.
fn draws_by_it(recipe: &Value) -> bool {
    let Ok(r) = Recipe::from_value(recipe) else {
        return false;
    };
    let untouched = Adjust {
        process: Some(1),
        ..Adjust::default()
    };
    r.global != untouched
        || r.look.is_some()
        || !r.local.is_empty()
        || r.correction != Correction::default()
}

impl Library {
    fn conversion_batch(&self) -> Result<Option<BatchId>> {
        Ok(self.setting(BATCH)?.and_then(|v| v.as_i64()))
    }

    /// The Photos whose edit (or the Look under it) was made for the old rendering and that can
    /// move to the new one now, the last edited first: an old Version put back from History
    /// too. One whose original is away waits for it, and the one open on screen waits until
    /// another is.
    pub fn to_convert(&self) -> Result<Vec<PhotoId>> {
        if self.conversion_batch()?.is_none() {
            return Ok(Vec::new());
        }
        let open = crate::denoise::focused(self)?;
        let mut q = self
            .db
            .prepare(
                "SELECT photo_id FROM recipe_versions v
                 WHERE version = (SELECT MAX(version) FROM recipe_versions WHERE photo_id = v.photo_id)
                   AND (json_extract(recipe, '$.global.process') = 1
                        OR json_extract(recipe, '$.look') IS NOT NULL)
                 ORDER BY at DESC, photo_id",
            )
            .map_err(db_err)?;
        let ids = q.query_map([], |r| r.get(0)).map_err(db_err)?;
        let ids: Vec<PhotoId> = ids.collect::<std::result::Result<_, _>>().map_err(db_err)?;
        let mut ready = Vec::new();
        for id in ids.into_iter().filter(|&id| Some(id) != open) {
            let photo = self.find_photo(id)?;
            let old = !Process::of(&self.drawn(&photo)?.global).is_new();
            if old && matches!(photo.original(), Original::Here(_)) {
                ready.push(id);
            }
        }
        Ok(ready)
    }

    /// The Photo's saved edit as it draws, its Look folded in.
    fn drawn(&self, photo: &Photo) -> Result<Recipe> {
        self.with_look(photo, &self.current_recipe(photo.id)?)
    }

    /// Whether the Photo's saved edit was finished on today's rendering, so what the person
    /// likes there can be learned from it: not made for the old one, nor a conversion of it.
    pub fn finished_on_todays(&self, photo: &Photo) -> Result<bool> {
        let converted = self.conversion_batch()?.is_some_and(|batch| {
            self.db
                .query_row(
                    "SELECT batch_id = ?2 FROM recipe_versions WHERE photo_id = ?1
                     ORDER BY version DESC LIMIT 1",
                    params![photo.id, batch],
                    |r| r.get::<_, Option<bool>>(0),
                )
                .is_ok_and(|same| same == Some(true))
        });
        Ok(!converted && Process::of(&self.drawn(photo)?.global).is_new())
    }

    /// Save the Recipe worked out from Version `from` as the Photo's new Version, by the same
    /// author: it is still their edit. False, with nothing saved, when the Photo has a newer
    /// Version: edited since, or moved by another process. Not in the usage log, as nobody
    /// edited anything.
    pub fn save_converted(&mut self, photo: PhotoId, from: i64, recipe: &Recipe) -> Result<bool> {
        let Some(batch) = self.conversion_batch()? else {
            return Ok(false);
        };
        let saved = self
            .db
            .execute(
                "INSERT INTO recipe_versions (photo_id, version, recipe, author, batch_id, at)
                 SELECT photo_id, version + 1, ?3, author, ?4, ?5 FROM recipe_versions v
                 WHERE photo_id = ?1 AND version = ?2 AND NOT EXISTS
                   (SELECT 1 FROM recipe_versions
                    WHERE photo_id = v.photo_id AND version > v.version)",
                params![
                    photo,
                    from,
                    recipe.to_value().to_string(),
                    batch,
                    time::now()
                ],
            )
            .map_err(db_err)?;
        Ok(saved == 1)
    }
}
