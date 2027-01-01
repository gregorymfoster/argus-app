//! Inspections: that `inspect_edit` looked at one exact edit of a Photo, and what it found.
//! Keyed by the edit itself, so any change to it makes it unseen again, and a Draft stays
//! seen once it is saved.

use super::{db_err, time, Library, PhotoId};
use crate::recipe::Recipe;
use crate::Result;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;

impl Library {
    /// Names an edit by what it renders, Look included.
    pub(super) fn edit_hash(&self, photo: PhotoId, edit: &Recipe) -> Result<String> {
        let whole = self.with_look(&self.find_photo(photo)?, edit)?.to_value();
        Ok(blake3::hash(whole.to_string().as_bytes()).to_hex()[..16].to_string())
    }

    /// Record a close look at `edit` and its Findings.
    pub(crate) fn record_inspection(
        &self,
        photo: PhotoId,
        edit: &Recipe,
        findings: &Value,
    ) -> Result<()> {
        self.db
            .execute(
                "INSERT OR REPLACE INTO inspections (photo_id, edit, findings, at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    photo,
                    self.edit_hash(photo, edit)?,
                    findings.to_string(),
                    time::now()
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// The Findings of the last close look at `edit`, or None when nobody has looked.
    pub fn inspection(&self, photo: PhotoId, edit: &Recipe) -> Result<Option<Value>> {
        let found: Option<String> = self
            .db
            .query_row(
                "SELECT findings FROM inspections WHERE photo_id = ?1 AND edit = ?2",
                params![photo, self.edit_hash(photo, edit)?],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        Ok(found.map(|f| serde_json::from_str(&f).unwrap_or_default()))
    }

    /// The Findings of the last close look at the Photo's saved edit.
    pub fn saved_inspection(&self, photo: PhotoId) -> Result<Option<Value>> {
        self.inspection(photo, &self.current_recipe(photo)?)
    }

    /// Keep a fresh reviewer's verdict on `edit`.
    pub(crate) fn record_review(
        &self,
        photo: PhotoId,
        edit: &Recipe,
        review: &crate::critic::Review,
    ) -> Result<()> {
        let review = serde_json::to_string(review).map_err(|e| crate::Error(e.to_string()))?;
        self.db
            .execute(
                "INSERT OR REPLACE INTO reviews (photo_id, edit, review, at) VALUES (?1, ?2, ?3, ?4)",
                params![photo, self.edit_hash(photo, edit)?, review, time::now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// A fresh reviewer's verdict on exactly `edit`, or None when none has seen it.
    pub fn review(&self, photo: PhotoId, edit: &Recipe) -> Result<Option<crate::critic::Review>> {
        let found: Option<String> = self
            .db
            .query_row(
                "SELECT review FROM reviews WHERE photo_id = ?1 AND edit = ?2",
                params![photo, self.edit_hash(photo, edit)?],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        Ok(found.and_then(|f| serde_json::from_str(&f).ok()))
    }
}
