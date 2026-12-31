//! Renaming a Shoot, and moving Photos between Shoots. A Shoot's name is also the name of
//! the folder Import copied its originals into (`originals/2026-10-18_Boat-Trip`,
//! docs/naming.md), so a rename moves that folder too and rewrites the Photos' relative
//! paths, keeping Argus and Finder in step (ADR 0011, "Renaming a Shoot"). Moving a Photo
//! to another Shoot moves its copied original into that Shoot's folder the same way.

use super::{db_err, Library, PhotoId, ShootId, ORIGINALS_DIR};
use crate::{naming, Error, Result};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Where [`Library::move_photos`] puts the Photos.
#[derive(Debug, Clone)]
pub enum MoveTo {
    Shoot(ShootId),
    /// A new Shoot with this title (named by the naming rules, dated by its first Photo).
    New(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct PhotoMoveReport {
    pub shoot_id: ShootId,
    pub name: String,
    pub moved: usize,
    /// Shoots the move left without Photos; they are removed.
    pub removed_shoots: Vec<ShootId>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RenameReport {
    pub shoot_id: ShootId,
    /// The stored name, by the naming rules: `2026-10-10_Boat-Tour`.
    pub name: String,
    /// The Shoot's originals folder after the rename, relative to the Library, when its
    /// originals live inside the Library.
    pub originals: Option<String>,
}

impl Library {
    /// Rename a Shoot. `title` is what the person typed ("Boat tour"); it becomes
    /// `<date>_Boat-tour`, keeping the Shoot's date unless `title` starts with a new one.
    /// When Import copied the Shoot's originals into the Library, their folder is renamed
    /// to match (with `-2` if that name is taken) and the Photos' paths follow in one
    /// transaction; if the database can't be written the folder is moved back.
    pub fn rename_shoot(&mut self, shoot: ShootId, title: &str) -> Result<RenameReport> {
        let (old, first): (String, Option<String>) = self
            .db
            .query_row(
                "SELECT s.name, MIN(p.captured_at) FROM shoots s
                 LEFT JOIN photos p ON p.shoot_id = s.id WHERE s.id = ?1 GROUP BY s.id",
                [shoot],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| Error(format!("Shoot {shoot} is no longer in the Library")))?;
        if title.trim().is_empty() {
            return Err(Error("A Shoot needs a name".into()));
        }
        let date = naming::parse_shoot_name(&old).date.or(first);
        let name = naming::shoot_slug(title, date.as_deref());

        let folder = self.own_originals_folder(shoot)?;
        let mut moved: Option<(PathBuf, PathBuf)> = None;
        let mut new_folder = folder.clone();
        if let Some(old_rel) = &folder {
            let old_leaf = old_rel.trim_start_matches(&format!("{ORIGINALS_DIR}/"));
            let base = self.root.join(ORIGINALS_DIR);
            // A case-only change (`Boat-trip` -> `Boat-Trip`) isn't a clash with itself on
            // macOS's case-insensitive disks.
            let leaf = naming::unique_name(&name, |n| {
                !n.eq_ignore_ascii_case(old_leaf) && base.join(n).exists()
            });
            let from = self.root.join(old_rel);
            if leaf != old_leaf && from.is_dir() {
                let to = base.join(&leaf);
                std::fs::rename(&from, &to).map_err(|e| {
                    Error(format!(
                        "rename {} to {}: {e}",
                        from.display(),
                        to.display()
                    ))
                })?;
                moved = Some((from, to));
                new_folder = Some(format!("{ORIGINALS_DIR}/{leaf}"));
            }
        }

        let mut write = || -> Result<()> {
            let tx = self.db.transaction().map_err(db_err)?;
            tx.execute(
                "UPDATE shoots SET name = ?1 WHERE id = ?2",
                params![name, shoot],
            )
            .map_err(db_err)?;
            if let (Some(_), Some(from), Some(to)) = (&moved, &folder, &new_folder) {
                let (from, to) = (format!("{from}/"), format!("{to}/"));
                for col in ["path", "jpeg"] {
                    tx.execute(
                        &format!(
                            "UPDATE photos SET {col} = ?1 || substr({col}, ?2)
                             WHERE shoot_id = ?3 AND substr({col}, 1, ?4) = ?5"
                        ),
                        params![to, from.len() as i64 + 1, shoot, from.len() as i64, from],
                    )
                    .map_err(db_err)?;
                }
            }
            tx.commit().map_err(db_err)
        };
        if let Err(e) = write() {
            if let Some((from, to)) = &moved {
                let _ = std::fs::rename(to, from);
            }
            return Err(e);
        }
        Ok(RenameReport {
            shoot_id: shoot,
            name,
            originals: new_folder,
        })
    }

    /// `originals/<folder>` when every Photo of this Shoot that lives inside the Library
    /// sits in that one folder and no other Shoot's Photo does. Otherwise (originals read
    /// in place, or a folder shared with another Shoot) a rename leaves files alone.
    pub(super) fn own_originals_folder(&self, shoot: ShootId) -> Result<Option<String>> {
        let prefix = format!("{ORIGINALS_DIR}/");
        let folder_of = |p: &str| -> Option<String> {
            let rest = p.strip_prefix(&prefix)?;
            let (leaf, _) = rest.split_once('/')?;
            Some(format!("{prefix}{leaf}"))
        };
        let mut q = self
            .db
            .prepare("SELECT path, jpeg FROM photos WHERE shoot_id = ?1")
            .map_err(db_err)?;
        let rows = q
            .query_map([shoot], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })
            .map_err(db_err)?;
        let mut folders = std::collections::BTreeSet::new();
        for row in rows {
            let (path, jpeg) = row.map_err(db_err)?;
            for p in std::iter::once(path).chain(jpeg) {
                if let Some(f) = folder_of(&p) {
                    folders.insert(f);
                }
            }
        }
        let folder = match folders.len() {
            1 => folders.pop_first().expect("one folder"),
            _ => return Ok(None),
        };
        let dir = format!("{folder}/");
        let shared: i64 = self
            .db
            .query_row(
                "SELECT COUNT(*) FROM photos WHERE shoot_id != ?1
                 AND (substr(path, 1, ?2) = ?3 OR substr(jpeg, 1, ?2) = ?3)",
                params![shoot, dir.len() as i64, dir],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok((shared == 0).then_some(folder))
    }
}

impl Library {
    /// Move Photos to another Shoot (every Photo belongs to exactly one). Copied originals
    /// follow into the target's own originals folder when it has one, or when the move
    /// makes a new Shoot, so Finder matches Argus; originals read in place stay put. A
    /// moved Photo leaves its Stack and its old Shoot's Best Photos (the next cull redoes
    /// them), and a Shoot left empty is removed. Files are moved back if the database
    /// can't be written.
    pub fn move_photos(&mut self, photos: &[PhotoId], to: MoveTo) -> Result<PhotoMoveReport> {
        if photos.is_empty() {
            return Err(Error("move_photos needs photo_ids".into()));
        }
        let mut rows = Vec::new();
        for &id in photos {
            let row: (ShootId, String, Option<String>, String) = self
                .db
                .query_row(
                    "SELECT shoot_id, path, jpeg, captured_at FROM photos WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()
                .map_err(db_err)?
                .ok_or_else(|| Error(format!("no Photo {id}")))?;
            rows.push((id, row));
        }
        let sources: BTreeSet<ShootId> = rows.iter().map(|(_, r)| r.0).collect();

        // The target, and the folder its copied originals live in.
        let (target, name, folder) = match to {
            MoveTo::Shoot(t) => {
                let name: String = self
                    .db
                    .query_row("SELECT name FROM shoots WHERE id = ?1", [t], |r| r.get(0))
                    .optional()
                    .map_err(db_err)?
                    .ok_or_else(|| Error(format!("Shoot {t} is no longer in the Library")))?;
                let folder = self.own_originals_folder(t)?;
                (Some(t), name, folder)
            }
            MoveTo::New(title) => {
                if title.trim().is_empty() {
                    return Err(Error("A Shoot needs a name".into()));
                }
                let first = rows.iter().map(|(_, r)| r.3.as_str()).min();
                let name = naming::shoot_slug(&title, first);
                let base = self.root.join(ORIGINALS_DIR);
                let copied = rows
                    .iter()
                    .any(|(_, r)| r.1.starts_with(&format!("{ORIGINALS_DIR}/")));
                let folder = copied.then(|| {
                    let leaf = naming::unique_name(&name, |n| base.join(n).exists());
                    format!("{ORIGINALS_DIR}/{leaf}")
                });
                (None, name, folder)
            }
        };

        // Move copied originals (and their camera JPEGs) into the target's folder.
        let mut moved_files: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut new_paths: Vec<(PhotoId, String, Option<String>)> = Vec::new();
        let result = (|| -> Result<ShootId> {
            for (id, (from_shoot, path, jpeg, _)) in &rows {
                if Some(*from_shoot) == target {
                    new_paths.push((*id, path.clone(), jpeg.clone()));
                    continue;
                }
                let mut relocate = |stored: &str| -> Result<String> {
                    let Some(dir) = &folder else {
                        return Ok(stored.to_string());
                    };
                    if !stored.starts_with(&format!("{ORIGINALS_DIR}/")) {
                        return Ok(stored.to_string());
                    }
                    let from = self.root.join(stored);
                    let file = from
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let dest_dir = self.root.join(dir);
                    std::fs::create_dir_all(&dest_dir)
                        .map_err(|e| Error(format!("{}: {e}", dest_dir.display())))?;
                    let leaf = naming::unique_name(&file, |n| dest_dir.join(n).exists());
                    let to = dest_dir.join(&leaf);
                    if from.exists() {
                        std::fs::rename(&from, &to).map_err(|e| {
                            Error(format!(
                                "Couldn't move {} to {}: {e}",
                                from.display(),
                                to.display()
                            ))
                        })?;
                        moved_files.push((from, to));
                    }
                    Ok(format!("{dir}/{leaf}"))
                };
                let p = relocate(path)?;
                let j = jpeg.as_deref().map(&mut relocate).transpose()?;
                new_paths.push((*id, p, j));
            }

            let tx = self.db.transaction().map_err(db_err)?;
            let target = match target {
                Some(t) => t,
                None => {
                    tx.execute(
                        "INSERT INTO shoots (name, source, imported_at) VALUES (?1, 'moved', ?2)",
                        params![name, super::time::now()],
                    )
                    .map_err(db_err)?;
                    tx.last_insert_rowid()
                }
            };
            for (id, path, jpeg) in &new_paths {
                tx.execute(
                    "UPDATE photos SET shoot_id = ?1, path = ?2, jpeg = ?3 WHERE id = ?4",
                    params![target, path, jpeg, id],
                )
                .map_err(db_err)?;
                tx.execute("DELETE FROM stack_members WHERE photo_id = ?1", [id])
                    .map_err(db_err)?;
                tx.execute(
                    "DELETE FROM best_photos WHERE photo_id = ?1 AND shoot_id != ?2",
                    params![id, target],
                )
                .map_err(db_err)?;
            }
            // A Stack of one isn't a Stack.
            tx.execute(
                "DELETE FROM stack_members WHERE stack_id IN
                 (SELECT stack_id FROM stack_members GROUP BY stack_id HAVING COUNT(*) < 2)",
                [],
            )
            .map_err(db_err)?;
            tx.execute(
                "DELETE FROM stacks WHERE id NOT IN (SELECT stack_id FROM stack_members)",
                [],
            )
            .map_err(db_err)?;
            tx.commit().map_err(db_err)?;
            Ok(target)
        })();
        let target = match result {
            Ok(t) => t,
            Err(e) => {
                for (from, to) in moved_files.iter().rev() {
                    let _ = std::fs::rename(to, from);
                }
                return Err(e);
            }
        };

        // Shoots the move emptied go, with their folder if nothing is left in it.
        let mut removed = Vec::new();
        for s in sources {
            if s == target {
                continue;
            }
            let left: i64 = self
                .db
                .query_row(
                    "SELECT COUNT(*) FROM photos WHERE shoot_id = ?1",
                    [s],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            if left == 0 {
                let tx = self.db.transaction().map_err(db_err)?;
                for t in ["looks", "best_photos", "stacks", "shoots"] {
                    let col = if t == "shoots" { "id" } else { "shoot_id" };
                    tx.execute(&format!("DELETE FROM {t} WHERE {col} = ?1"), [s])
                        .map_err(db_err)?;
                }
                tx.commit().map_err(db_err)?;
                removed.push(s);
            }
        }
        for (from, _) in &moved_files {
            if let Some(dir) = from.parent() {
                let _ = std::fs::remove_dir(dir);
            }
        }
        Ok(PhotoMoveReport {
            shoot_id: target,
            name,
            moved: rows.len(),
            removed_shoots: removed,
        })
    }
}

/// Settings kept per Shoot as `<key>:<shoot id>` (pre_edit's lock, focus's on-open list,
/// preset_rank's cache). A new per-Shoot setting goes here so merging carries it over.
const SHOOT_SETTINGS: [&str; 3] = ["shoot_look_locked", "suggest_on_open", "preset_rank"];

/// What [`Library::merge_shoots`] did.
#[derive(Debug, Clone, Serialize)]
pub struct MergeReport {
    /// The Shoot that holds every Photo now.
    pub shoot_id: ShootId,
    pub name: String,
    /// Photos in the combined Shoot.
    pub photos: usize,
    /// The Shoots folded in; they are gone.
    pub merged_shoots: Vec<ShootId>,
    /// Looks renamed because the combined Shoot already had one with their id, as
    /// `(old id, new id)`; the Photos under them follow.
    pub renamed_looks: Vec<(String, String)>,
}

impl Library {
    /// Combine Shoots into one (Lightroom's Merge): every Photo of `from` joins `into`, with
    /// its Verdict, stars, Recipe Versions, Keywords, Stack and Best Photos rank, and every
    /// Look of `from` comes along (renamed `-2` when `into` already has that id, with the
    /// Photos under it following in every Version, so nothing renders differently). Then
    /// the emptied Shoots go. `into` keeps its name, originals folder and import date.
    ///
    /// Only the database changes, in one transaction: originals stay in the folders Import
    /// put them in, so a quit or crash leaves either the Shoots as they were or the merged
    /// one, never a half-moved file. Every table that points at a Shoot is re-pointed by
    /// its foreign key, so a table added later follows without a change here, and so do
    /// removed Photos waiting in the Library's Trash, so they can still be restored.
    pub fn merge_shoots(&mut self, into: ShootId, from: &[ShootId]) -> Result<MergeReport> {
        let from: BTreeSet<ShootId> = from.iter().copied().filter(|&s| s != into).collect();
        if from.is_empty() {
            return Err(Error("merge_shoots needs at least one other Shoot".into()));
        }
        if self.root.join(super::TRASH_FILE).exists() {
            self.with_trash(|lib| lib.atomic(|lib| lib.merge_rows(into, &from, true)))
        } else {
            self.atomic(|lib| lib.merge_rows(into, &from, false))
        }
    }

    fn merge_rows(
        &mut self,
        into: ShootId,
        from: &BTreeSet<ShootId>,
        trash: bool,
    ) -> Result<MergeReport> {
        let name_of = |lib: &Self, s: ShootId| -> Result<String> {
            lib.db
                .query_row("SELECT name FROM shoots WHERE id = ?1", [s], |r| r.get(0))
                .optional()
                .map_err(db_err)?
                .ok_or_else(|| Error(format!("Shoot {s} is no longer in the Library")))
        };
        let name = name_of(self, into)?;
        let mut titles = Vec::new();
        for &s in from {
            titles.push((s, naming::parse_shoot_name(&name_of(self, s)?).title));
        }
        let all: Vec<ShootId> = std::iter::once(into).chain(from.iter().copied()).collect();
        let ids = super::remove::id_list(&from.iter().copied().collect());

        // Looks: ids are unique within a Shoot, so a clash is renamed in its old Shoot's
        // rows and in every Recipe Version of that Shoot's Photos that names it.
        let mut used: BTreeSet<String> = BTreeSet::new();
        for &s in &all {
            used.extend(self.looks(s)?.into_iter().map(|l| l.id));
        }
        let mut seen: BTreeSet<String> = self.looks(into)?.into_iter().map(|l| l.id).collect();
        let mut renamed_looks = Vec::new();
        for (s, title) in &titles {
            for look in self.looks(*s)? {
                if seen.insert(look.id.clone()) {
                    continue;
                }
                let new_id = (2..)
                    .map(|n| format!("{}-{n}", look.id))
                    .find(|c| !used.contains(c))
                    .expect("a free id");
                used.insert(new_id.clone());
                seen.insert(new_id.clone());
                let new_name = format!("{} ({})", look.name, title.trim());
                self.db
                    .execute(
                        "UPDATE looks SET look = json_set(look, '$.id', ?1, '$.name', ?2)
                         WHERE shoot_id = ?3 AND json_extract(look, '$.id') = ?4",
                        params![new_id, new_name, s, look.id],
                    )
                    .map_err(db_err)?;
                self.db
                    .execute(
                        "UPDATE recipe_versions SET recipe = json_set(recipe, '$.look', ?1)
                         WHERE json_extract(recipe, '$.look') = ?2
                           AND photo_id IN (SELECT id FROM photos WHERE shoot_id = ?3)",
                        params![new_id, look.id, s],
                    )
                    .map_err(db_err)?;
                // Removed Photos waiting in the Trash come back under the renamed Look too.
                let has = |lib: &Self, t: &str| -> Result<bool> {
                    Ok(trash && !super::remove::columns(&lib.db, "trash", t)?.is_empty())
                };
                if has(self, "t_looks")? {
                    self.db
                        .execute(
                            "UPDATE trash.t_looks SET look = json_set(look, '$.id', ?1, '$.name', ?2)
                             WHERE shoot_id = ?3 AND json_extract(look, '$.id') = ?4",
                            params![new_id, new_name, s, look.id],
                        )
                        .map_err(db_err)?;
                }
                if has(self, "t_recipe_versions")? && has(self, "t_photos")? {
                    self.db
                        .execute(
                            "UPDATE trash.t_recipe_versions SET recipe = json_set(recipe, '$.look', ?1)
                             WHERE json_extract(recipe, '$.look') = ?2
                               AND photo_id IN (SELECT id FROM trash.t_photos WHERE shoot_id = ?3)",
                            params![new_id, look.id, s],
                        )
                        .map_err(db_err)?;
                }
                renamed_looks.push((look.id, new_id));
            }
        }

        // Best Photos: one ranking, best of each first, the target winning ties.
        let best: Vec<PhotoId> = {
            let mut q = self
                .db
                .prepare(&format!(
                    "SELECT photo_id FROM best_photos WHERE shoot_id = ?1 OR shoot_id IN ({ids})
                     ORDER BY rank, shoot_id != ?1, shoot_id"
                ))
                .map_err(db_err)?;
            let rows = q.query_map([into], |r| r.get(0)).map_err(db_err)?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(db_err)?
        };

        // Every row that points at a merged Shoot now points at the target.
        for table in super::remove::tables(&self.db, "main")? {
            if table == "shoots" {
                continue;
            }
            for (col, parent, _) in super::remove::foreign_keys(&self.db, &table)? {
                if parent != "shoots" {
                    continue;
                }
                let (t, c) = (super::remove::quote(&table), super::remove::quote(&col));
                self.db
                    .execute(
                        &format!("UPDATE main.{t} SET {c} = ?1 WHERE {c} IN ({ids})"),
                        [into],
                    )
                    .map_err(db_err)?;
                let mirror = format!("t_{table}");
                if trash && super::remove::columns(&self.db, "trash", &mirror)?.contains(&col) {
                    self.db
                        .execute(
                            &format!(
                                "UPDATE trash.{} SET {c} = ?1 WHERE {c} IN ({ids})",
                                super::remove::quote(&mirror)
                            ),
                            [into],
                        )
                        .map_err(db_err)?;
                }
            }
        }
        for (rank, photo) in best.iter().enumerate() {
            self.db
                .execute(
                    "UPDATE best_photos SET rank = ?1 WHERE photo_id = ?2",
                    params![rank as i64 + 1, photo],
                )
                .map_err(db_err)?;
        }

        // Per-Shoot settings (`<key>:<shoot id>`, the keys in SHOOT_SETTINGS): lists join, a
        // yes on either side stays yes, otherwise the target's own wins. A cached Preset
        // ranking is stale either way.
        let keys: Vec<(String, String)> = {
            let mut q = self
                .db
                .prepare("SELECT key, value FROM settings WHERE key LIKE '%:%'")
                .map_err(db_err)?;
            let rows = q
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db_err)?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(db_err)?
        };
        for (key, value) in &keys {
            let Some((prefix, id)) = key.rsplit_once(':') else {
                continue;
            };
            let Ok(id) = id.parse::<ShootId>() else {
                continue;
            };
            if !all.contains(&id) || !SHOOT_SETTINGS.contains(&prefix) {
                continue;
            }
            if prefix == "preset_rank" {
                self.db
                    .execute("DELETE FROM settings WHERE key = ?1", [key])
                    .map_err(db_err)?;
                continue;
            }
            if id == into {
                continue;
            }
            let target = format!("{prefix}:{into}");
            let theirs: serde_json::Value =
                serde_json::from_str(value).unwrap_or(serde_json::Value::Null);
            let merged = match self.setting(&target)? {
                None => theirs,
                Some(serde_json::Value::Array(mut mine)) => {
                    for v in theirs.as_array().into_iter().flatten() {
                        if !mine.contains(v) {
                            mine.push(v.clone());
                        }
                    }
                    serde_json::Value::Array(mine)
                }
                Some(serde_json::Value::Bool(mine)) => {
                    serde_json::Value::Bool(mine || theirs.as_bool() == Some(true))
                }
                Some(mine) => mine,
            };
            self.set_setting(&target, &merged)?;
            self.db
                .execute("DELETE FROM settings WHERE key = ?1", [key])
                .map_err(db_err)?;
        }

        // A Prepare in progress now prepares the merged Shoot.
        if let Some(mut prep) = self.setting("prepare")? {
            if let Some(list) = prep["shoots"].as_array_mut() {
                let mut ids: Vec<serde_json::Value> = Vec::new();
                for v in list.iter() {
                    let id = match v.as_i64() {
                        Some(s) if from.contains(&s) => serde_json::json!(into),
                        _ => v.clone(),
                    };
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                *list = ids;
                self.set_setting("prepare", &prep)?;
            }
        }

        // Queued work for the old Shoots would only fail; the merged Shoot's next pass
        // covers their Photos.
        self.db
            .execute(
                &format!(
                    "UPDATE jobs SET status = 'cancelled' WHERE status = 'queued'
                     AND json_extract(args, '$.shoot_id') IN ({ids})"
                ),
                [],
            )
            .map_err(db_err)?;
        // An Import paused part way carries on into the merged Shoot, in its own copy
        // folder, where the files it copied before the pause wait to be adopted. Its run
        // names the Shoot in JSON (no foreign key), and an "Add to Shoot" request does too.
        for path in ["$.shoot_id", "$.tool.shoot_id"] {
            self.db
                .execute(
                    &format!(
                        "UPDATE runs SET args = json_set(args, '{path}', ?1)
                         WHERE kind = 'import' AND json_extract(args, '{path}') IN ({ids})"
                    ),
                    [into],
                )
                .map_err(db_err)?;
        }
        self.db
            .execute(&format!("DELETE FROM shoots WHERE id IN ({ids})"), [])
            .map_err(db_err)?;
        let photos: i64 = self
            .db
            .query_row(
                "SELECT COUNT(*) FROM photos WHERE shoot_id = ?1",
                [into],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(MergeReport {
            shoot_id: into,
            name,
            photos: photos as usize,
            merged_shoots: from.iter().copied().collect(),
            renamed_looks,
        })
    }
}
