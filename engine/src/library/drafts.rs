//! Drafts: named edits an assistant keeps beside a Photo's Recipe while it tries ideas.
//! Whole Recipes, so Masks and Spots are in them, kept across sessions and changing nothing
//! until one is saved as a Version ([`Library::commit_drafts`]) or staged for the person.
//!
//! The one rule: saving a Draft never replaces an edit it wasn't made against. `bases` holds
//! hashes of the saved edits it may replace: the one it started from, plus each one saved
//! from this Photo's Drafts since. So the assistant can save Natural, switch to Editorial,
//! undo and save again, and a person's edit in between stops it (`formal/Drafts.tla`).

use super::{db_err, time, Author, BatchId, Library, PhotoId, ShootId};
use crate::recipe::Recipe;
use crate::{Error, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
pub struct Draft {
    pub photo_id: PhotoId,
    pub name: String,
    #[serde(skip)]
    pub recipe: Recipe,
    #[serde(skip)]
    bases: Vec<String>,
    /// What it started from: `saved`, `original`, `auto` or another Draft's name.
    pub parent: String,
    pub note: String,
    /// `inspect_edit` has looked at this Draft as it is now.
    pub inspected: bool,
    pub at: String,
}

/// Where a Draft starts: the edit to change, and which saved edits it may replace.
pub struct DraftStart {
    pub recipe: Recipe,
    bases: Vec<String>,
    parent: String,
}

/// Names that mean something else wherever a Draft's name is accepted.
const RESERVED: &[&str] = &["original", "saved", "auto"];

fn draft(r: &Row) -> rusqlite::Result<(Draft, String)> {
    let recipe: String = r.get(2)?;
    let bases: String = r.get(3)?;
    Ok((
        Draft {
            photo_id: r.get(0)?,
            name: r.get(1)?,
            recipe: Recipe::default(),
            bases: serde_json::from_str(&bases).unwrap_or_default(),
            parent: r.get(4)?,
            note: r.get(5)?,
            inspected: false,
            at: r.get(6)?,
        },
        recipe,
    ))
}

const COLS: &str = "d.photo_id, d.name, d.recipe, d.bases, d.parent, d.note, d.at";

impl Library {
    fn saved_hash(&self, photo: PhotoId) -> Result<String> {
        self.edit_hash(photo, &self.current_recipe(photo)?)
    }

    /// Where a Draft starts: from `saved`, from `original` (the saved framing, no edits) or
    /// from another Draft. Read before any slow work, so an edit the person makes meanwhile
    /// still counts as newer.
    pub fn draft_start(&self, photo: PhotoId, from: &str) -> Result<DraftStart> {
        self.snapshot(|lib| {
            let from = from.trim();
            let recipe = match from {
                "saved" | "auto" => lib.current_recipe(photo)?,
                "original" => Recipe {
                    crop: lib.current_recipe(photo)?.crop,
                    ..Default::default()
                },
                name => {
                    let d = lib.draft(photo, name)?;
                    return Ok(DraftStart {
                        recipe: d.recipe,
                        bases: d.bases,
                        parent: d.name,
                    });
                }
            };
            // On top of one of its own saved Drafts, it may also replace what that one could,
            // so an Undo doesn't strand it.
            let now = lib.saved_hash(photo)?;
            let mut bases: Vec<String> = lib
                .drafts(Some(photo), None)?
                .into_iter()
                .filter(|d| d.bases.contains(&now))
                .flat_map(|d| d.bases)
                .chain([now.clone()])
                .collect();
            bases.sort();
            bases.dedup();
            Ok(DraftStart {
                recipe,
                bases,
                parent: from.into(),
            })
        })
    }

    /// Keep `recipe`, made from `start`, as this Photo's Draft `name`, replacing the one
    /// with that name.
    pub fn save_draft(
        &self,
        photo: PhotoId,
        name: &str,
        recipe: &Recipe,
        start: &DraftStart,
        note: &str,
    ) -> Result<()> {
        self.check_blur(photo, &recipe.to_value())?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
            return Err(Error("name a Draft in 1 to 40 characters".into()));
        }
        if RESERVED.contains(&name.to_lowercase().as_str()) {
            return Err(Error(format!(
                "{name:?} already means something else; name the Draft after its idea, such as Natural"
            )));
        }
        self.db
            .execute(
                "INSERT INTO drafts (photo_id, name, recipe, bases, parent, note, at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT (photo_id, name) DO UPDATE SET recipe = excluded.recipe,
                   bases = excluded.bases, note = excluded.note, at = excluded.at,
                   parent = CASE excluded.parent WHEN name THEN parent ELSE excluded.parent END",
                params![
                    photo,
                    name,
                    recipe.to_value().to_string(),
                    serde_json::json!(start.bases).to_string(),
                    start.parent,
                    note,
                    time::now()
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// A Photo's Drafts, or a whole Shoot's, oldest first.
    pub fn drafts(&self, photo: Option<PhotoId>, shoot: Option<ShootId>) -> Result<Vec<Draft>> {
        let mut stmt = self
            .db
            .prepare(&format!(
                "SELECT {COLS} FROM drafts d JOIN photos p ON p.id = d.photo_id
                 WHERE (?1 IS NULL OR d.photo_id = ?1) AND (?2 IS NULL OR p.shoot_id = ?2)
                 ORDER BY d.photo_id, d.id"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![photo, shoot], draft)
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.into_iter().map(|row| self.whole(row)).collect()
    }

    /// The Photos of a Shoot with a Draft written since `since`, and whether one of those was
    /// looked at as it is now. The window asks every two seconds, so only Drafts that could
    /// have been are read.
    pub(crate) fn drafted(
        &self,
        shoot: ShootId,
        since: Option<&str>,
    ) -> Result<BTreeMap<PhotoId, bool>> {
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT d.photo_id, d.recipe,
                        EXISTS (SELECT 1 FROM inspections i WHERE i.photo_id = d.photo_id)
                 FROM drafts d JOIN photos p ON p.id = d.photo_id
                 WHERE p.shoot_id = ?1 AND (?2 IS NULL OR d.at >= ?2)
                 ORDER BY d.at DESC",
            )
            .map_err(db_err)?;
        let mut rows = stmt.query(params![shoot, since]).map_err(db_err)?;
        let mut out = BTreeMap::new();
        while let Some(row) = rows.next().map_err(db_err)? {
            let photo = row.get(0).map_err(db_err)?;
            let inspected = out.entry(photo).or_insert(false);
            if !*inspected && row.get(2).map_err(db_err)? {
                let recipe: String = row.get(1).map_err(db_err)?;
                let v: Value =
                    serde_json::from_str(&recipe).map_err(|e| Error(format!("Draft: {e}")))?;
                *inspected = self.inspection(photo, &Recipe::from_value(&v)?)?.is_some();
            }
        }
        Ok(out)
    }

    /// One Draft by name.
    pub fn draft(&self, photo: PhotoId, name: &str) -> Result<Draft> {
        let row = self
            .db
            .query_row(
                &format!("SELECT {COLS} FROM drafts d WHERE d.photo_id = ?1 AND d.name = ?2"),
                params![photo, name.trim()],
                draft,
            )
            .optional()
            .map_err(db_err)?;
        match row {
            Some(row) => self.whole(row),
            None => {
                let have: Vec<String> = self
                    .drafts(Some(photo), None)?
                    .into_iter()
                    .map(|d| d.name)
                    .collect();
                Err(Error(format!(
                    "Photo {photo} has no Draft {name:?}; it has {have:?}"
                )))
            }
        }
    }

    /// Forget Drafts by name, or all of these Photos' Drafts. Returns how many went.
    pub fn drop_drafts(&self, photos: &[PhotoId], name: Option<&str>) -> Result<usize> {
        let mut n = 0;
        for &p in photos {
            n += self
                .db
                .execute(
                    "DELETE FROM drafts WHERE photo_id = ?1 AND (?2 IS NULL OR name = ?2)",
                    params![p, name],
                )
                .map_err(db_err)?;
        }
        Ok(n)
    }

    /// Whether saving `d` would replace an edit it wasn't made against.
    pub fn draft_is_stale(&self, d: &Draft) -> Result<bool> {
        Ok(!d.bases.contains(&self.saved_hash(d.photo_id)?))
    }

    /// Save Drafts (one per Photo) as new Versions in one undoable batch, or none of them:
    /// a stale one stops them all.
    pub fn commit_drafts(
        &mut self,
        list: &[(PhotoId, String)],
        batch: Option<BatchId>,
    ) -> Result<(BatchId, Vec<Draft>)> {
        self.atomic(|lib| {
            let drafts = lib.fresh_drafts(list)?;
            lib.check_inspected(&drafts)?;
            let batch = match batch {
                Some(b) => b,
                None => lib.begin_batch(Author::Ai, "Assistant edits")?,
            };
            for d in &drafts {
                // The Drafts that could be saved a moment ago may replace this one too.
                let siblings: Vec<Draft> = lib
                    .drafts(Some(d.photo_id), None)?
                    .into_iter()
                    .filter_map(|s| match lib.draft_is_stale(&s) {
                        Ok(true) => None,
                        Ok(false) => Some(Ok(s)),
                        Err(e) => Some(Err(e)),
                    })
                    .collect::<Result<_>>()?;
                lib.write_recipe(d.photo_id, &d.recipe.to_value(), Author::Ai, Some(batch))?;
                let now = lib.saved_hash(d.photo_id)?;
                for mut s in siblings {
                    if !s.bases.contains(&now) {
                        s.bases.push(now.clone());
                        lib.db
                            .execute(
                                "UPDATE drafts SET bases = ?3 WHERE photo_id = ?1 AND name = ?2",
                                params![s.photo_id, s.name, serde_json::json!(s.bases).to_string()],
                            )
                            .map_err(db_err)?;
                    }
                }
            }
            Ok((batch, drafts))
        })
    }

    /// Hand Drafts (one per Photo) to the person as Suggestions to review in Argus.
    pub fn stage_drafts(&mut self, list: &[(PhotoId, String)]) -> Result<(Vec<i64>, Vec<Draft>)> {
        self.atomic(|lib| {
            let drafts = lib.fresh_drafts(list)?;
            let edits: Vec<_> = drafts
                .iter()
                .map(|d| (d.photo_id, d.recipe.to_value(), d.note.clone()))
                .collect();
            Ok((lib.stage_edits(&edits)?, drafts))
        })
    }

    fn fresh_drafts(&self, list: &[(PhotoId, String)]) -> Result<Vec<Draft>> {
        let mut seen = std::collections::HashSet::new();
        if list.is_empty() || !list.iter().all(|(id, _)| seen.insert(*id)) {
            return Err(Error("choose one Draft per Photo".into()));
        }
        let mut drafts = Vec::new();
        let mut stale = Vec::new();
        for (id, name) in list {
            let d = self.draft(*id, name)?;
            if self.draft_is_stale(&d)? {
                stale.push(*id);
            }
            drafts.push(d);
        }
        if !stale.is_empty() {
            return Err(Error(format!(
                "Photos {stale:?} were edited since these Drafts were made, so nothing was saved. Compare \"saved\" with the Draft in render_proofs, then make the Draft again from \"saved\"."
            )));
        }
        Ok(drafts)
    }

    fn whole(&self, (mut d, recipe): (Draft, String)) -> Result<Draft> {
        let v: Value = serde_json::from_str(&recipe).map_err(|e| Error(format!("Draft: {e}")))?;
        d.recipe = Recipe::from_value(&v)?;
        d.inspected = self.inspection(d.photo_id, &d.recipe)?.is_some();
        Ok(d)
    }
}
