//! Cloud originals: originals kept only in a Google Drive place, to free the Mac's disk
//! (ADR 0022, Greg 2026-12-12). The Photo keeps its preview and everything it carries; only
//! the original's file leaves, and comes back from Drive when something needs the RAW.
//!
//! A Photo's original is in one of four states, from two facts: is its file on this Mac,
//! and is there a `cloud_originals` row for it.
//!
//! | file | row | state |
//! |---|---|---|
//! | yes | no  | local, the usual |
//! | no  | yes | a cloud original: Drive holds the only copy, checked when the file left |
//! | yes | yes | both: a free or a download stopped between its two steps; treated as local |
//! | no  | no  | missing (a disk away, or the person moved it); Argus never makes this |
//!
//! Freeing a Photo: its manifest entry in the Drive place says the copy there has this
//! Photo's blake3 and size and an MD5; Drive is asked again, now, for that file's size, MD5
//! and bin state; only then the row is saved and, after it, the file removed. Downloading:
//! into a hidden temporary file beside where the original goes, hashed as it arrives,
//! checked against the Photo's own blake3, renamed into place, and only then the row goes.
//! The two critical steps (row then unlink; rename then row) run under one lock per Library
//! (`cache/cloud-originals.lock`, an OS file lock the kernel drops if Argus dies), so a free
//! and a download of the same Photo in two processes can't interleave into "missing".
//! `formal/CloudOriginals.tla` checks it; skill `cloud-originals`.
//!
//! Only originals Import copied into the Library can leave. A file the Library reads where
//! it is (`elsewhere`) belongs to the person and is never removed.

use super::drive::cache_dir;
use super::*;
use crate::google_drive::{Config, Drive};
use std::collections::BTreeSet;

const LOCK: &str = "cloud-originals.lock";
/// Setting: how many originals stay on this Mac ([`KeepOriginals`]).
pub const KEEP_KEY: &str = "keep_originals";
/// At most this many Photos in one automatic `free_up_space` job.
pub const AUTO_BATCH: usize = 200;

/// Which originals stay on this Mac once a Google Drive place holds them (Greg 2026-12-12:
/// automatic, like Lightroom's local storage).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "keep", rename_all = "snake_case")]
pub enum KeepOriginals {
    /// Every original stays (the default: nothing leaves until the person chooses).
    #[default]
    All,
    /// The originals used most recently, up to `limit_bytes`; the rest live only in Drive.
    Limit { limit_bytes: u64 },
    /// Only previews stay: every original Drive holds leaves.
    Previews,
}
/// Hidden download name beside the original, so a kill leaves nothing that looks like a photo.
const PART: &str = ".argus-download";

/// What a free or a download did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CloudReport {
    /// Photos whose original moved (freed: now only in Drive; downloaded: back on the Mac).
    pub moved: usize,
    pub bytes: u64,
    /// Photos already in the asked-for state.
    pub already: usize,
    /// Photos left as they were, each with why ("not in Google Drive yet", ...).
    pub skipped: Vec<String>,
    pub failed: Vec<String>,
    /// False when the time budget ran out first; the rest is queued.
    pub done: bool,
}

/// Cloud originals in a Library, for Settings and the Status bar.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CloudSummary {
    pub photos: u64,
    /// Disk the Mac got back.
    pub bytes: u64,
    /// Originals that could leave now: copied in, on this Mac, checked in a Drive place.
    pub can_free: u64,
    pub can_free_bytes: u64,
}

/// One cloud original's row.
#[derive(Debug, Clone)]
struct Row {
    place: String,
    file_id: String,
    md5: String,
}

/// The per-Library lock around the two critical steps, held only for a rename or an unlink
/// and two small writes, never across a download or a Drive call.
struct Held(std::fs::File);

impl Held {
    fn take(root: &Path) -> Result<Held> {
        let dir = root.join("cache");
        std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
        let path = dir.join(LOCK);
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| io(&path, e))?;
        f.lock().map_err(|e| io(&path, e))?;
        Ok(Held(f))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Library {
    fn cloud_row(&self, photo: PhotoId) -> Result<Option<Row>> {
        use rusqlite::OptionalExtension;
        self.db
            .query_row(
                "SELECT place, file_id, md5 FROM cloud_originals WHERE photo_id = ?1",
                [photo],
                |r| {
                    Ok(Row {
                        place: r.get(0)?,
                        file_id: r.get(1)?,
                        md5: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    /// Photos whose original is (or may be, mid-step) only in Google Drive.
    pub fn cloud_photos(&self) -> Result<BTreeSet<PhotoId>> {
        let mut q = self
            .db
            .prepare("SELECT photo_id FROM cloud_originals")
            .map_err(db_err)?;
        let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(db_err)
    }

    /// Whether this Photo's original is only in Drive now (its file not on this Mac).
    pub fn is_cloud_original(&self, photo: PhotoId) -> Result<bool> {
        Ok(match self.cloud_row(photo)? {
            Some(_) => {
                let stored: String = self
                    .db
                    .query_row("SELECT path FROM photos WHERE id = ?1", [photo], |r| {
                        r.get(0)
                    })
                    .map_err(db_err)?;
                !resolve_path(&self.root, &stored).exists()
            }
            None => false,
        })
    }

    /// (id, stored path, bytes, blake3) of these Photos, in order.
    fn cloud_candidates(&self, photos: &[PhotoId]) -> Result<Vec<(PhotoId, String, u64, String)>> {
        let mut out = Vec::new();
        let mut q = self
            .db
            .prepare("SELECT path, bytes, hash FROM photos WHERE id = ?1")
            .map_err(db_err)?;
        for &id in photos {
            let row = q
                .query_row([id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get(2)?))
                })
                .map_err(|_| Error(format!("no Photo with id {id}")))?;
            out.push((id, row.0, row.1.max(0) as u64, row.2));
        }
        Ok(out)
    }

    /// Google Drive places that copy originals, with their manifest as last saved here.
    fn drive_manifests(&self) -> Result<Vec<(Place, Manifest)>> {
        Ok(self
            .backup_places()?
            .into_iter()
            .filter(|p| p.google_drive.is_some() && p.copies != Copies::Edits)
            .filter_map(|p| {
                let m = read_manifest(&cache_dir(&self.root, &p.id))?;
                Some((p, m))
            })
            .collect())
    }

    /// The Drive copy of an original as its place's manifest records it: the same blake3
    /// and size as the Photo, with an MD5 and a Drive id.
    fn drive_entry<'a>(
        places: &'a [(Place, Manifest)],
        stored: &str,
        bytes: u64,
        hash: &str,
    ) -> Option<(&'a Place, &'a Entry)> {
        places.iter().find_map(|(p, m)| {
            m.files
                .get(stored)
                .filter(|e| e.bytes == bytes && e.hash == hash && e.md5.is_some() && e.id.is_some())
                .map(|e| (p, e))
        })
    }

    pub fn cloud_summary(&self) -> Result<CloudSummary> {
        let mut s = CloudSummary::default();
        let cloud = self.cloud_photos()?;
        let places = self.drive_manifests()?;
        let mut q = self
            .db
            .prepare("SELECT id, path, bytes, hash FROM photos")
            .map_err(db_err)?;
        let rows: Vec<(PhotoId, String, i64, String)> = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(db_err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(db_err)?;
        for (id, stored, bytes, hash) in rows {
            let bytes = bytes.max(0) as u64;
            let here = resolve_path(&self.root, &stored).exists();
            if cloud.contains(&id) && !here {
                s.photos += 1;
                s.bytes += bytes;
            } else if here
                && eligible(&stored)
                && Self::drive_entry(&places, &stored, bytes, &hash).is_some()
            {
                s.can_free += 1;
                s.can_free_bytes += bytes;
            }
        }
        Ok(s)
    }

    /// Free these Photos' originals from the Mac: each one whose copy in a Google Drive
    /// place checks out, now, against Drive. Never touches anything in Drive.
    pub fn free_up_space(
        &self,
        photos: &[PhotoId],
        budget: Option<Duration>,
        progress: &dyn Fn(u64, u64),
    ) -> Result<CloudReport> {
        let started = Instant::now();
        let places = self.drive_manifests()?;
        let mut drives: BTreeMap<String, Drive> = BTreeMap::new();
        let mut r = CloudReport {
            done: true,
            ..Default::default()
        };
        let items = self.cloud_candidates(photos)?;
        let total = items.len() as u64;
        progress(0, total);
        for (n, (id, stored, bytes, hash)) in items.into_iter().enumerate() {
            if budget.is_some_and(|b| started.elapsed() >= b) {
                r.done = false;
                break;
            }
            progress(n as u64, total);
            let path = resolve_path(&self.root, &stored);
            let row = self.cloud_row(id)?;
            if row.is_some() && !path.exists() {
                r.already += 1;
                continue;
            }
            if !eligible(&stored) {
                r.skipped.push(format!(
                    "{stored}: read where it is, so Argus leaves it alone"
                ));
                continue;
            }
            if !path.exists() {
                r.skipped.push(format!("{stored}: not on this Mac"));
                continue;
            }
            let Some((place, entry)) = Self::drive_entry(&places, &stored, bytes, &hash) else {
                r.skipped.push(format!(
                    "{stored}: not in Google Drive yet; back it up first"
                ));
                continue;
            };
            let account = &place.google_drive.as_ref().expect("a Drive place").account;
            if !drives.contains_key(&place.id) {
                match Drive::open(&Config::from_env(), account) {
                    Ok(d) => {
                        drives.insert(place.id.clone(), d);
                    }
                    Err(e) => {
                        r.failed.push(format!("{stored}: {}", e.0));
                        continue;
                    }
                }
            }
            let drive = &drives[&place.id];
            let (file_id, md5) = (
                entry.id.clone().unwrap_or_default(),
                entry.md5.clone().unwrap_or_default(),
            );
            // Ask Drive now, not the manifest: the person may have binned it since.
            match drive.file(&file_id) {
                Ok(Some(f)) if !f.trashed && f.size == bytes && f.md5.as_deref() == Some(&md5) => {}
                Ok(_) => {
                    r.failed.push(format!(
                        "{stored}: the copy in Google Drive is gone or changed, so the original stays; the next backup uploads it again"
                    ));
                    continue;
                }
                Err(e) => {
                    r.failed.push(format!("{stored}: {}", e.0));
                    continue;
                }
            }
            let _held = Held::take(&self.root)?;
            if !path.exists() {
                // Another process freed it meanwhile (or the person moved it).
                if self.cloud_row(id)?.is_some() {
                    r.already += 1;
                } else {
                    r.skipped.push(format!("{stored}: not on this Mac"));
                }
                continue;
            }
            // Under the lock: the row first, then the file. A kill between leaves both,
            // which reads as local; the next free finishes it.
            self.db
                .execute(
                    "INSERT INTO cloud_originals (photo_id, place, file_id, md5, at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(photo_id) DO UPDATE SET place = ?2, file_id = ?3, md5 = ?4, at = ?5",
                    rusqlite::params![id, place.id, file_id, md5, time::now()],
                )
                .map_err(db_err)?;
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    r.moved += 1;
                    r.bytes += bytes;
                }
                Err(e) => r.failed.push(format!("{stored}: {e}")),
            }
        }
        progress(total, total);
        Ok(r)
    }

    /// Bring these Photos' originals back from Google Drive, each checked against the
    /// Photo's own blake3 before it takes the original's place.
    pub fn download_originals(
        &self,
        photos: &[PhotoId],
        budget: Option<Duration>,
        progress: &dyn Fn(u64, u64),
    ) -> Result<CloudReport> {
        let started = Instant::now();
        let mut r = CloudReport {
            done: true,
            ..Default::default()
        };
        let items = self.cloud_candidates(photos)?;
        let mut todo = Vec::new();
        for (id, stored, bytes, hash) in items {
            let path = resolve_path(&self.root, &stored);
            match self.cloud_row(id)? {
                None => r.already += 1,
                Some(_) if path.exists() => {
                    // Both: a download or a free stopped halfway. The file is the original
                    // (renamed in only once checked, or never removed): the row goes.
                    let _held = Held::take(&self.root)?;
                    if path.exists() {
                        self.forget_cloud_row(id)?;
                    }
                    r.already += 1;
                }
                Some(row) => todo.push((id, stored, bytes, hash, path, row)),
            }
        }
        let total: u64 = todo.iter().map(|t| t.2).sum();
        let mut done = 0u64;
        progress(0, total);
        let mut drives: BTreeMap<String, Drive> = BTreeMap::new();
        for (id, stored, bytes, hash, path, row) in todo {
            if budget.is_some_and(|b| started.elapsed() >= b) {
                r.done = false;
                break;
            }
            let base = done;
            let got = (|| -> Result<()> {
                if !drives.contains_key(&row.place) {
                    let place = self.backup_place(&row.place).map_err(|_| {
                        Error(format!(
                            "its Google Drive place {:?} was removed; add it again to download",
                            row.place
                        ))
                    })?;
                    let account = place
                        .google_drive
                        .as_ref()
                        .map(|d| d.account.clone())
                        .unwrap_or_default();
                    drives.insert(
                        row.place.clone(),
                        Drive::open(&Config::from_env(), &account)?,
                    );
                }
                let drive = &drives[&row.place];
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dir = path.parent().unwrap_or(&self.root).to_path_buf();
                std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
                let part = dir.join(format!(".{name}{PART}"));
                let got = drive.download_to(&row.file_id, &part, &|n| {
                    progress((base + n).min(total), total)
                });
                let (md5, b3, n) = match got {
                    Ok(x) => x,
                    Err(e) => {
                        let _ = std::fs::remove_file(&part);
                        return Err(e);
                    }
                };
                if n != bytes || b3 != hash || md5 != row.md5 {
                    let _ = std::fs::remove_file(&part);
                    return Err(Error(format!(
                        "the copy in Google Drive doesn't match this Photo ({n} bytes); nothing changed. Check the backup in Settings › Storage and backup"
                    )));
                }
                let _held = Held::take(&self.root)?;
                // Under the lock: the file first, then the row.
                if path.exists() {
                    let _ = std::fs::remove_file(&part);
                } else {
                    std::fs::rename(&part, &path).map_err(|e| io(&path, e))?;
                }
                self.forget_cloud_row(id)
            })();
            match got {
                Ok(()) => {
                    r.moved += 1;
                    r.bytes += bytes;
                    // Wanted back: the space limit keeps it a while.
                    let _ = self.touch_original(id);
                }
                Err(e) => r.failed.push(format!("{stored}: {}", e.0)),
            }
            done += bytes;
            progress(done.min(total), total);
        }
        progress(total, total);
        Ok(r)
    }

    /// Every Photo's id, or one Shoot's, for a free or a download of a whole Shoot.
    pub fn photo_ids_in(&self, shoot: Option<ShootId>) -> Result<Vec<PhotoId>> {
        Ok(self.photo_paths(shoot)?.into_iter().map(|p| p.0).collect())
    }

    pub fn keep_originals(&self) -> Result<KeepOriginals> {
        Ok(self
            .setting(KEEP_KEY)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    pub fn set_keep_originals(&self, k: KeepOriginals) -> Result<()> {
        let v = serde_json::to_value(k).map_err(|e| Error(format!("{KEEP_KEY}: {e}")))?;
        self.set_setting(KEEP_KEY, &v)
    }

    /// Note that the person used this Photo's original now (opened it in Edit, downloaded
    /// it), so the space limit keeps it on the Mac.
    pub fn touch_original(&self, photo: PhotoId) -> Result<()> {
        self.db
            .execute(
                "INSERT INTO originals_used (photo_id, at) VALUES (?1, ?2)
                 ON CONFLICT(photo_id) DO UPDATE SET at = ?2",
                rusqlite::params![photo, time::now()],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// The Photos whose originals should leave now under [`KeepOriginals`]: those on this
    /// Mac that a Drive place holds, least recently used first, past the limit. Used means
    /// the latest of its Import, any edit, flag, star or Export (the Usage log), and
    /// [`Library::touch_original`].
    pub fn originals_to_free(&self) -> Result<Vec<PhotoId>> {
        let keep = self.keep_originals()?;
        if keep == KeepOriginals::All {
            return Ok(Vec::new());
        }
        let places = self.drive_manifests()?;
        if places.is_empty() {
            return Ok(Vec::new());
        }
        let mut q = self
            .db
            .prepare(
                "SELECT p.id, p.path, p.bytes, p.hash,
                   MAX(p.imported_at,
                       COALESCE((SELECT MAX(at) FROM usage_events u WHERE u.photo_id = p.id), ''),
                       COALESCE((SELECT at FROM originals_used o WHERE o.photo_id = p.id), '')),
                   COALESCE((SELECT at FROM originals_used o WHERE o.photo_id = p.id), '')
                 FROM photos p",
            )
            .map_err(db_err)?;
        type Use = (PhotoId, String, i64, String, String, String);
        let rows: Vec<Use> = q
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(db_err)?;
        // Newest use first; the limit counts every original still here, even ones Drive
        // doesn't hold yet, since they take the same disk.
        // Times are to the second: within one, a Photo the person opened beats its Import.
        let mut here: Vec<(PhotoId, u64, bool, (String, String))> = rows
            .into_iter()
            .filter(|(_, stored, ..)| eligible(stored) && resolve_path(&self.root, stored).exists())
            .map(|(id, stored, bytes, hash, used, touched)| {
                let bytes = bytes.max(0) as u64;
                let held = Self::drive_entry(&places, &stored, bytes, &hash).is_some();
                (id, bytes, held, (used, touched))
            })
            .collect();
        here.sort_by(|a, b| b.3.cmp(&a.3).then(b.0.cmp(&a.0)));
        let limit = match keep {
            KeepOriginals::Limit { limit_bytes } => limit_bytes,
            _ => 0,
        };
        // Strictly by recency: once the limit is reached, every older original goes, so a
        // small old one never stays while a newer big one leaves.
        let mut kept = 0u64;
        let mut full = false;
        let mut out = Vec::new();
        for (id, bytes, held, _) in here {
            full = full || kept + bytes > limit;
            if full && held {
                out.push(id);
            } else {
                kept += bytes;
            }
        }
        Ok(out)
    }

    fn forget_cloud_row(&self, id: PhotoId) -> Result<()> {
        self.db
            .execute("DELETE FROM cloud_originals WHERE photo_id = ?1", [id])
            .map(|_| ())
            .map_err(db_err)
    }

    /// A Drive place can't be removed while it holds the only copy of an original.
    pub(super) fn cloud_originals_in(&self, place: &str) -> Result<u64> {
        self.db
            .query_row(
                "SELECT COUNT(*) FROM cloud_originals WHERE place = ?1",
                [place],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n as u64)
            .map_err(db_err)
    }
}

/// Whether an original may leave the Mac: one Import copied into the Library.
pub fn eligible(stored: &str) -> bool {
    !Path::new(stored).is_absolute() && !stored.split('/').any(|s| s == ".." || s.is_empty())
}
