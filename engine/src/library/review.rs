//! Saved edits shared by the window, Contact sheets, and external clients.
use super::{db_err, Library, PhotoId, ShootId, Verdict};
use crate::{recipe::Recipe, Error, Result};
use std::collections::{BTreeMap, BTreeSet, HashSet};

impl Library {
    /// A consistent read without reserving the writer while rendering.
    pub(crate) fn snapshot<T>(&self, read: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        if !self.db.is_autocommit() {
            return read(self);
        }
        let tx =
            rusqlite::Transaction::new_unchecked(&self.db, rusqlite::TransactionBehavior::Deferred)
                .map_err(db_err)?;
        let out = read(self)?;
        tx.commit().map_err(db_err)?;
        Ok(out)
    }

    pub(crate) fn saved_recipe(&self, id: PhotoId, version: i64) -> Result<Recipe> {
        if version == 0 {
            return Ok(Recipe::default());
        }
        let v = self
            .versions(id)?
            .into_iter()
            .find(|v| v.version == version)
            .ok_or_else(|| Error(format!("No Version {version} on Photo {id}")))?;
        Recipe::from_value(&v.recipe)
    }

    pub(crate) fn revision(&self, id: PhotoId) -> Result<String> {
        let photo = self.find_photo(id)?;
        let saved = self.read_recipe(id)?;
        let Some(saved) = saved else {
            return Ok("0".into());
        };
        let r = Recipe::from_value(&saved.recipe)?;
        let effective = self.with_look(&photo, &r)?;
        let hash = blake3::hash(effective.to_value().to_string().as_bytes());
        Ok(format!("{}.{}", saved.version, &hash.to_hex()[..16]))
    }

    pub(crate) fn revisions(&self, ids: &[PhotoId]) -> Result<BTreeMap<PhotoId, String>> {
        ids.iter().map(|&id| Ok((id, self.revision(id)?))).collect()
    }

    pub(crate) fn shoot_picks(&self, shoot: ShootId) -> Result<Vec<PhotoId>> {
        Ok(self
            .shoot_photos(shoot)?
            .into_iter()
            .filter(|photo| photo.verdict == Verdict::Pick)
            .map(|photo| photo.id)
            .collect())
    }

    /// Compare membership, not order. A person can arrange an Export independently.
    pub(crate) fn check_picks(&self, shoot: ShootId, ids: &[PhotoId]) -> Result<()> {
        let now: BTreeSet<_> = self.shoot_picks(shoot)?.into_iter().collect();
        let reviewed: BTreeSet<_> = ids.iter().copied().collect();
        if now != reviewed {
            let added: Vec<_> = now.difference(&reviewed).collect();
            let removed: Vec<_> = reviewed.difference(&now).collect();
            return Err(Error(format!("Picks changed in Shoot {shoot}: added {added:?}, removed {removed:?}. Review the Picks again.")));
        }
        Ok(())
    }

    pub(crate) fn check_revisions(
        &self,
        ids: &[PhotoId],
        expected: Option<&BTreeMap<PhotoId, String>>,
    ) -> Result<()> {
        let mut seen = HashSet::new();
        if ids.is_empty() || !ids.iter().all(|id| seen.insert(id)) {
            return Err(Error("Select distinct Photos first".into()));
        }
        if let Some(expected) = expected {
            let mut stale = Vec::new();
            let mut missing = Vec::new();
            for &id in ids {
                match expected.get(&id) {
                    None => missing.push(id),
                    Some(r) if *r != self.revision(id)? => stale.push(id),
                    Some(_) => {}
                }
            }
            if !missing.is_empty() {
                return Err(Error(format!("Photos {missing:?} weren't in the review. Call review_selection on every Photo this change reads or saves (a paste's source too) and pass its revisions.")));
            }
            if !stale.is_empty() {
                return Err(Error(format!("Photos {stale:?} changed since the review. Compare the latest edit with your draft before saving.")));
            }
        }
        Ok(())
    }
}
