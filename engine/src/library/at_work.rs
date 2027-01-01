//! The Shoots an AI app (Claude, ChatGPT) is working on. It cuts between looking, drafting
//! and waiting for the person's answer, so for a day after its last call about a Shoot the
//! originals there stay on the Mac ([`super::places::cloud`]): every look at 100% and every
//! Export needs them, and fetching one back from Google Drive takes minutes.

use super::{db_err, time, Library, PhotoId, ShootId};
use crate::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const KEY: &str = "ai.at_work";
/// How long a Shoot counts as being worked on after an app's last call about it.
const HOURS: f64 = 24.0;
/// Noted at most this often, so a burst of calls isn't a burst of writes.
const EVERY_MINUTES: f64 = 10.0;

fn hours_since(at: &str) -> f64 {
    time::seconds_between(at, &time::now()).map_or(f64::MAX, |s| s / 3600.0)
}

/// The Photos and Shoots a call names, however deep ("drafts": [{"photo_ids": ..}]).
fn named(args: &Value, photos: &mut BTreeSet<PhotoId>, shoots: &mut BTreeSet<ShootId>) {
    match args {
        Value::Array(all) => all.iter().for_each(|v| named(v, photos, shoots)),
        Value::Object(all) => {
            for (key, v) in all {
                match key.as_str() {
                    "photo_id" => photos.extend(v.as_i64()),
                    "photo_ids" => {
                        let ids = v.as_array().into_iter().flatten();
                        photos.extend(ids.filter_map(Value::as_i64));
                    }
                    "shoot_id" => shoots.extend(v.as_i64()),
                    _ => named(v, photos, shoots),
                }
            }
        }
        _ => {}
    }
}

impl Library {
    fn at_work(&self) -> Result<BTreeMap<String, String>> {
        let mut all: BTreeMap<String, String> = self
            .setting(KEY)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        all.retain(|_, at| hours_since(at) < HOURS);
        Ok(all)
    }

    /// An AI app made a call about these Photos or Shoots.
    pub(crate) fn note_app_work(&self, args: &Value) -> Result<()> {
        let (mut photos, mut shoots) = (BTreeSet::new(), BTreeSet::new());
        named(args, &mut photos, &mut shoots);
        let mut q = self
            .db
            .prepare(
                "SELECT DISTINCT shoot_id FROM photos
                 WHERE id IN (SELECT value FROM json_each(?1))",
            )
            .map_err(db_err)?;
        let of = q
            .query_map([json!(photos).to_string()], |r| r.get(0))
            .map_err(db_err)?;
        for shoot in of {
            shoots.insert(shoot.map_err(db_err)?);
        }
        let mut all = self.at_work()?;
        let due = |s: &ShootId| {
            all.get(&s.to_string())
                .is_none_or(|at| hours_since(at) * 60.0 >= EVERY_MINUTES)
        };
        let due: Vec<_> = shoots.iter().filter(|s| due(s)).collect();
        if due.is_empty() {
            return Ok(());
        }
        for shoot in due {
            all.insert(shoot.to_string(), time::now());
        }
        self.set_setting(KEY, &json!(all))
    }

    /// The Shoots an AI app is working on.
    pub(crate) fn shoots_at_work(&self) -> Result<BTreeSet<ShootId>> {
        let all = self.at_work()?;
        Ok(all.keys().filter_map(|s| s.parse().ok()).collect())
    }
}
