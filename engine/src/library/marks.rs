//! Whose a flag or a star is when a model set it. Argus's own cull and an AI app working
//! through the tools (Claude, ChatGPT) both write as [`Author::Ai`](super::Author), so the
//! batch says which: Argus's cull names its batches [`CULL_BATCH`], and the stars it
//! refreshes as the person flags carry no batch.

use super::{db_err, Library, PhotoId, ShootId};
use crate::Result;
use std::collections::BTreeSet;

/// The batch every cull of Argus's own writes into.
pub const CULL_BATCH: &str = "AI cull";

/// The Photos of a Shoot an AI app decided about, where its mark still stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppMarks {
    pub verdicts: BTreeSet<PhotoId>,
    pub stars: BTreeSet<PhotoId>,
}

impl Library {
    /// Which Verdicts and stars in a Shoot are an AI app's. An app looked at those Photos
    /// for the person, so Argus's own cull leaves them alone, as it leaves a person's.
    /// Undo writes the earlier mark back under its own batch, so the answer comes from the
    /// batch that first made the mark.
    pub fn app_marks(&self, shoot: ShootId) -> Result<AppMarks> {
        let by_app = |now: &str, log: &str, same: &str| -> Result<BTreeSet<PhotoId>> {
            // With MAX, SQLite takes the other columns from the newest matching entry.
            let mut q = self
                .db
                .prepare(&format!(
                    "SELECT m.photo_id, b.label, MAX(l.id) FROM {log} l
                     JOIN {now} m ON m.photo_id = l.photo_id AND m.author = l.author AND {same}
                     JOIN photos p ON p.id = l.photo_id AND p.shoot_id = ?1
                     LEFT JOIN batches b ON b.id = l.batch_id
                     WHERE l.author = 'ai' AND COALESCE(b.label, '') NOT LIKE 'Undo: %'
                     GROUP BY m.photo_id"
                ))
                .map_err(db_err)?;
            let rows = q
                .query_map([shoot], |r| {
                    Ok((r.get::<_, PhotoId>(0)?, r.get::<_, Option<String>>(1)?))
                })
                .map_err(db_err)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(db_err)?;
            Ok(rows
                .into_iter()
                .filter(|(_, label)| label.as_ref().is_some_and(|l| l != CULL_BATCH))
                .map(|(id, _)| id)
                .collect())
        };
        Ok(AppMarks {
            verdicts: by_app(
                "verdicts",
                "verdict_log",
                "m.verdict = l.verdict AND m.reason IS l.reason",
            )?,
            stars: by_app("ratings", "rating_log", "m.stars = l.stars")?,
        })
    }
}
