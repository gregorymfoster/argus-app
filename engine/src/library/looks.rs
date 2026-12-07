//! Looks: a Shoot's shared creative styles. Each save appends a row, so tuning a Look
//! is undoable and every Photo whose Recipe names it follows the newest version.

use super::{db_err, time, BatchId, Library, PhotoId, ShootId};
use crate::recipe::{Adjust, Recipe};
use crate::{Error, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// A shared style: sliders applied under every Photo's own Recipe (prototype: `Look`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// Stable within its Shoot (`warm-film`); a Recipe's `look` names it.
    pub id: String,
    pub name: String,
    pub adjust: Adjust,
}

impl Library {
    /// The current version of each of a Shoot's Looks, oldest Look first.
    pub fn looks(&self, shoot: ShootId) -> Result<Vec<Look>> {
        let mut stmt = self
            .db
            .prepare("SELECT look FROM looks WHERE shoot_id = ?1 ORDER BY id")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([shoot], |r| r.get::<_, String>(0))
            .map_err(db_err)?;
        let mut out: Vec<Look> = Vec::new();
        for json in rows {
            let look: Look = serde_json::from_str(&json.map_err(db_err)?)
                .map_err(|e| Error(format!("look: {e}")))?;
            match out.iter_mut().find(|l| l.id == look.id) {
                Some(slot) => *slot = look,
                None => out.push(look),
            }
        }
        Ok(out)
    }

    /// The current version of one Look, or None.
    pub fn look(&self, shoot: ShootId, id: &str) -> Result<Option<Look>> {
        Ok(self.looks(shoot)?.into_iter().find(|l| l.id == id))
    }

    /// What the renderer sees: the Recipe with its Look's sliders underneath its own. A Look
    /// this Shoot doesn't have (one from the prototype's demo set) is ignored.
    pub fn with_look(&self, photo: &super::Photo, recipe: &Recipe) -> Result<Recipe> {
        let mut r = recipe.clone();
        if let Some(id) = &recipe.look {
            if let Some(look) = self.look(photo.shoot_id, id)? {
                r.global = look.adjust.plus(&recipe.global);
            }
        }
        Ok(r)
    }

    /// Save a new version of a Look (creating it if its id is new).
    pub fn save_look(&mut self, shoot: ShootId, look: &Look, batch: Option<BatchId>) -> Result<()> {
        let exists = self
            .db
            .query_row("SELECT 1 FROM shoots WHERE id = ?1", [shoot], |_| Ok(()))
            .optional()
            .map_err(db_err)?;
        if exists.is_none() {
            return Err(Error(format!("no Shoot with id {shoot}")));
        }
        let json = serde_json::to_string(look).expect("Look serialises");
        self.db
            .execute(
                "INSERT INTO looks (shoot_id, look, at, batch_id) VALUES (?1, ?2, ?3, ?4)",
                params![shoot, json, time::now(), batch],
            )
            .map_err(db_err)?;
        Ok(())
    }
}

/// What Sync to Look would do for a Photo, without saving: the Look as it will be, whether
/// it is new, and every Photo it will reach (the source included).
pub struct SyncPlan {
    pub photo: super::Photo,
    pub look: Look,
    pub created: bool,
    pub under: Vec<PhotoId>,
}

impl Library {
    /// A Shoot's Picks, or all its Photos when nothing is Picked yet: who a new Look reaches.
    pub fn picks_or_all(&self, shoot: ShootId) -> Result<Vec<PhotoId>> {
        let photos = self.shoot_photos(shoot)?;
        let picks: Vec<PhotoId> = photos
            .iter()
            .filter(|p| p.verdict == super::Verdict::Pick)
            .map(|p| p.id)
            .collect();
        Ok(if picks.is_empty() {
            photos.iter().map(|p| p.id).collect()
        } else {
            picks
        })
    }

    /// The Photos of a Shoot whose Recipe follows Look `look`.
    pub fn photos_under_look(&self, shoot: ShootId, look: &str) -> Result<Vec<PhotoId>> {
        let mut out = Vec::new();
        for p in self.shoot_photos(shoot)? {
            if self.current_recipe(p.id)?.look.as_deref() == Some(look) {
                out.push(p.id);
            }
        }
        Ok(out)
    }

    /// What Sync to Look would do for `photo_id` (the `sync_to_look` tool and the Apply
    /// popover's preview share it).
    pub fn sync_to_look_plan(&self, photo_id: PhotoId) -> Result<SyncPlan> {
        let photo = self.find_photo(photo_id)?;
        let r = self.current_recipe(photo.id)?;
        let looks = self.looks(photo.shoot_id)?;
        let current = r
            .look
            .as_ref()
            .and_then(|id| looks.iter().find(|l| &l.id == id))
            .or(looks.first())
            .cloned();
        let created = current.is_none();
        let mut look = current.unwrap_or_else(|| Look {
            id: "shoot-look".into(),
            name: "Shoot Look".into(),
            adjust: Default::default(),
        });
        look.adjust = look.adjust.plus(&r.global).clamped();
        let mut under = if created {
            self.picks_or_all(photo.shoot_id)?
        } else {
            self.photos_under_look(photo.shoot_id, &look.id)?
        };
        if !under.contains(&photo.id) {
            under.insert(0, photo.id);
        }
        Ok(SyncPlan {
            photo,
            look,
            created,
            under,
        })
    }
}
