//! Backup places in the person's Google Drive (ADR 0020): the same copy as a folder place,
//! `Argus-Backup/<copy name>/` with `library.db`, `backups/`, `originals/`, maybe
//! `previews/` and `argus-backup.json`, uploaded through Drive's API.
//!
//! The rules are the folder place's. A run never deletes or overwrites anything but
//! `library.db` and the manifest (Drive keeps their old versions as revisions), and it only
//! ever moves to the bin what it made itself: an upload whose MD5 came back wrong, and dated
//! database copies past the place's keep. Each original is hashed as it is read (MD5 for
//! Drive, blake3 for the manifest), uploaded, and counts only once Drive reports the same
//! size and MD5. A run killed after an upload but before the manifest was saved finds the
//! file by name next time and adopts it only if size and MD5 match, so nothing is uploaded
//! twice and nothing differing is taken for a copy.

use super::*;
use crate::google_drive::{hashes, Config, Drive, RemoteFile};
use std::collections::HashMap;

/// Where a Drive place's manifest is kept on this Mac between runs (a copy of the one in
/// Drive), and where its database copies are made before they go up.
pub(super) fn cache_dir(root: &Path, place: &str) -> PathBuf {
    root.join("cache").join("backup-drive").join(place)
}

fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / 1e9)
}

/// One run's view of the copy in Drive.
struct Copy<'a> {
    drive: &'a Drive,
    /// The copy's folder id (`Argus-Backup/<copy name>`).
    dir: String,
    /// Folder ids by path inside the copy ("" is the copy itself).
    folders: HashMap<String, String>,
    manifest_id: Option<String>,
    cache: PathBuf,
}

impl Copy<'_> {
    /// The id of the folder at `rel` inside the copy, made as needed.
    fn folder(&mut self, rel: &str) -> Result<String> {
        if let Some(id) = self.folders.get(rel) {
            return Ok(id.clone());
        }
        let (parent, name) = match rel.rsplit_once('/') {
            Some((p, n)) => (self.folder(p)?, n),
            None => (self.dir.clone(), rel),
        };
        let id = self.drive.folder(&parent, name)?;
        self.folders.insert(rel.to_string(), id.clone());
        Ok(id)
    }

    /// Save the manifest here and in Drive.
    fn save(&mut self, m: &mut Manifest) -> Result<()> {
        std::fs::create_dir_all(&self.cache).map_err(|e| io(&self.cache, e))?;
        write_manifest(&self.cache, m)?;
        let local = self.cache.join(MANIFEST);
        let f = match &self.manifest_id {
            Some(id) => self.drive.replace(id, &local)?,
            None => self.drive.upload(&self.dir, MANIFEST, &local, &|_| {})?,
        };
        self.manifest_id = Some(f.id);
        Ok(())
    }

    /// Put `src` at `rel`: adopt an equal file already there, else upload and check it.
    fn put(
        &mut self,
        src: &Path,
        rel: &str,
        expected: Option<&str>,
        progress: &dyn Fn(u64),
    ) -> Result<Entry> {
        if rel.split('/').any(|s| s == ".." || s.is_empty()) {
            return Err(Error(format!("bad path in the Library: {rel}")));
        }
        let (dir, name) = match rel.rsplit_once('/') {
            Some((d, n)) => (self.folder(d)?, n),
            None => (self.dir.clone(), rel),
        };
        let (md5, hash, bytes) = hashes(src).map_err(|e| io(src, e))?;
        if expected.is_some_and(|want| want != hash) {
            return Err(Error(
                "Local original differs from the imported file. Check it before backing up.".into(),
            ));
        }
        let same = |f: &RemoteFile| f.size == bytes && f.md5.as_deref() == Some(md5.as_str());
        if let Some(there) = self.drive.child(&dir, name)? {
            // An earlier run's upload whose manifest was lost: adopt it only if equal.
            if same(&there) {
                return Ok(Entry {
                    bytes,
                    hash,
                    md5: Some(md5),
                    id: Some(there.id),
                });
            }
            return Err(Error(
                "a different file is already there in Google Drive; left it as it is".into(),
            ));
        }
        let up = self.drive.upload(&dir, name, src, progress)?;
        if !same(&up) {
            // Ours and wrong: to the bin, so the next run uploads it again.
            let _ = self.drive.trash(&up.id);
            return Err(Error(format!(
                "Google Drive's copy didn't match ({} bytes, MD5 {}); it went to the bin and is tried again next run",
                up.size,
                up.md5.as_deref().unwrap_or("none")
            )));
        }
        Ok(Entry {
            bytes,
            hash,
            md5: Some(md5),
            id: Some(up.id),
        })
    }
}

impl Library {
    /// Add a Google Drive place for a signed-in account.
    pub(super) fn add_drive_place(&self, mut place: Place) -> Result<Place> {
        let account = place
            .google_drive
            .as_ref()
            .map(|d| d.account.clone())
            .unwrap_or_default();
        let c = Config::from_env();
        if !c.tokens.accounts().contains(&account) {
            return Err(Error(format!("Sign in to Google Drive as {account} first")));
        }
        let mut places = self.backup_places()?;
        if places.iter().any(|p| {
            p.google_drive
                .as_ref()
                .is_some_and(|d| d.account == account)
        }) {
            return Err(Error(format!(
                "Google Drive ({account}) is already a Backup place"
            )));
        }
        place.folder = PathBuf::from(format!("Google Drive ({account})"));
        if place.name.trim().is_empty() {
            place.name = "Google Drive".into();
        }
        let mut id = slug(&place.name).to_lowercase();
        let base = id.clone();
        let mut n = 2;
        while places.iter().any(|p| p.id == id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        place.id = id;
        // Another Library's copy under the same name is found at the first run.
        place.copy_name = slug(
            &self
                .root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "library".into()),
        );
        places.push(place.clone());
        self.save_places(&places)?;
        Ok(place)
    }

    /// Open the place's copy in Drive: its folder, its manifest, and (if another Library
    /// holds that name) the next free name, kept in the place.
    fn open_drive_copy<'a>(&self, drive: &'a Drive, place: &Place) -> Result<(Copy<'a>, Manifest)> {
        let me = self.library_id()?;
        let top = drive.folder("root", FOLDER)?;
        let base = place.copy_name.clone();
        let mut name = base.clone();
        let mut n = 2;
        loop {
            let dir = drive.folder(&top, &name)?;
            let found = drive.child(&dir, MANIFEST)?;
            let manifest = match &found {
                Some(f) => serde_json::from_slice::<Manifest>(&drive.download(&f.id)?)
                    .map_err(|e| Error(format!("{} in Google Drive is damaged: {e}", MANIFEST)))?,
                None => Manifest::default(),
            };
            if !manifest.library_id.is_empty() && manifest.library_id != me {
                name = format!("{base}-{n}");
                n += 1;
                continue;
            }
            if name != place.copy_name {
                let mut places = self.backup_places()?;
                if let Some(p) = places.iter_mut().find(|p| p.id == place.id) {
                    p.copy_name = name.clone();
                }
                self.save_places(&places)?;
            }
            let copy = Copy {
                drive,
                dir,
                folders: HashMap::new(),
                manifest_id: found.map(|f| f.id),
                cache: cache_dir(&self.root, &place.id),
            };
            return Ok((copy, manifest));
        }
    }

    pub(super) fn copy_to_drive(
        &self,
        place: &Place,
        state: &mut State,
        shoot: Option<ShootId>,
        budget: Option<Duration>,
        progress: &dyn Fn(u64, u64),
    ) -> Result<Report> {
        let account = &place.google_drive.as_ref().expect("a Drive place").account;
        let drive = Drive::open(&Config::from_env(), account)?;
        let started = Instant::now();
        let (mut copy, mut manifest) = self.open_drive_copy(&drive, place)?;
        manifest.library_id = self.library_id()?;
        manifest.library = self.root.display().to_string();

        let all = self.backup_items(place, shoot)?;
        // Even a same-size manifest entry cannot vouch for a file that failed verification.
        let valid = |i: &Item| {
            !state.repair.contains(&i.rel)
                && manifest.files.get(&i.rel).is_some_and(|e| {
                    e.bytes == i.bytes && i.hash.as_ref().is_none_or(|h| *h == e.hash)
                })
        };
        let (present, items): (Vec<_>, Vec<_>) = all.into_iter().partition(valid);
        let skipped = present.len() as u64;
        let db_bytes = std::fs::metadata(self.root.join(super::super::DB_FILE))
            .map(|m| m.len())
            .unwrap_or(0);
        let total = items.iter().map(|i| i.bytes).sum::<u64>() + db_bytes;

        let quota = drive.quota()?;
        state.free_bytes = quota.free();
        if let Some(free) = quota.free() {
            if free < total {
                return Err(Error(format!(
                    "Google Drive has {} free and this backup needs about {}: free some space in Drive, or have this place copy Edits only",
                    gb(free),
                    gb(total)
                )));
            }
        }
        progress(0, total);
        let stamp = self.catalog_stamp()?;
        self.drive_database(place, &mut copy, &mut manifest)?;
        state.catalog_stamp = Some(stamp);
        let mut done_bytes = db_bytes;
        progress(done_bytes, total);

        let mut report = Report {
            place: place.id.clone(),
            copy_dir: place.copy_dir(),
            copied_files: 0,
            copied_bytes: 0,
            skipped,
            failed: Vec::new(),
            done: true,
            differ: Vec::new(),
            verified_files: 0,
        };
        let mut repaired = Vec::new();
        let mut last_save = Instant::now();
        for item in items {
            if budget.is_some_and(|b| started.elapsed() >= b) {
                report.done = false;
                break;
            }
            let base = done_bytes;
            match copy.put(&item.src, &item.rel, item.hash.as_deref(), &|n| {
                progress((base + n).min(total), total)
            }) {
                Ok(entry) => {
                    report.copied_files += 1;
                    report.copied_bytes += entry.bytes;
                    repaired.push(item.rel.clone());
                    manifest.files.insert(item.rel.clone(), entry);
                }
                Err(e) => report.failed.push(format!("{}: {}", item.rel, e.0)),
            }
            done_bytes += item.bytes;
            progress(done_bytes.min(total), total);
            if last_save.elapsed() > Duration::from_secs(30) {
                copy.save(&mut manifest)?;
                last_save = Instant::now();
            }
        }
        copy.save(&mut manifest)?;
        for rel in repaired {
            state.repair.remove(&rel);
        }
        if report.done && !state.repair.is_empty() && report.failed.is_empty() {
            report.failed.push(format!(
                "{} originals still need repair. Check this backup before freeing space.",
                state.repair.len()
            ));
        }
        Ok(report)
    }

    /// `library.db` in the copy is always the newest (Drive keeps older ones as revisions);
    /// a dated copy goes into its `backups/` at most once a day, keeping `keep_snapshots`.
    fn drive_database(&self, place: &Place, copy: &mut Copy, m: &mut Manifest) -> Result<()> {
        let cache = copy.cache.clone();
        std::fs::create_dir_all(&cache).map_err(|e| io(&cache, e))?;
        let db = cache.join(super::super::DB_FILE);
        let tmp = cache.join(".library.db.tmp");
        let _ = std::fs::remove_file(&tmp);
        self.db
            .execute("VACUUM INTO ?1", [tmp.to_string_lossy()])
            .map_err(db_err)?;
        std::fs::rename(&tmp, &db).map_err(|e| io(&db, e))?;
        let result = (|| -> Result<()> {
            let (md5, ..) = hashes(&db).map_err(|e| io(&db, e))?;
            let up = match copy.drive.child(&copy.dir, super::super::DB_FILE)? {
                Some(f) => copy.drive.replace(&f.id, &db)?,
                None => copy
                    .drive
                    .upload(&copy.dir, super::super::DB_FILE, &db, &|_| {})?,
            };
            if up.md5.as_deref() != Some(md5.as_str()) {
                return Err(Error(
                    "Google Drive's copy of the database didn't match; try again".into(),
                ));
            }
            let due = place.keep_snapshots > 0
                && (m.snapshot_at.is_empty()
                    || age(&m.snapshot_at).is_none_or(|a| a >= SNAPSHOT_EVERY));
            if due {
                let conn = rusqlite::Connection::open(&db).map_err(db_err)?;
                let snap = backup::snapshot(&conn, &cache, "")?;
                drop(conn);
                let name = snap
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dir = copy.folder(backup::DIR)?;
                let sent = copy.drive.upload(&dir, &name, &snap, &|_| {});
                let _ = std::fs::remove_file(&snap);
                sent?;
                m.snapshot_at = time::now();
                let mut dated: Vec<RemoteFile> = copy
                    .drive
                    .list(&dir)?
                    .into_iter()
                    .filter(|f| f.name.ends_with(".db"))
                    .collect();
                dated.sort_by(|a, b| b.name.cmp(&a.name));
                for old in dated.into_iter().skip(place.keep_snapshots) {
                    let _ = copy.drive.trash(&old.id);
                }
            }
            Ok(())
        })();
        let _ = std::fs::remove_file(&db);
        result
    }

    /// The monthly check: every file in the manifest is still in Drive, not in the bin, at
    /// the same size and MD5. Drive computes the MD5 itself, so nothing is downloaded.
    pub(super) fn verify_drive(
        &self,
        place: &Place,
        state: &mut State,
        progress: &dyn Fn(u64, u64),
    ) -> Result<Report> {
        let account = &place.google_drive.as_ref().expect("a Drive place").account;
        let drive = Drive::open(&Config::from_env(), account)?;
        let (_, manifest) = self.open_drive_copy(&drive, place)?;
        if manifest.files.is_empty() && manifest.library_id.is_empty() {
            return Err(Error(format!("{} has no backup to check yet", place.name)));
        }
        state.free_bytes = drive.quota().ok().and_then(|q| q.free());
        let total: u64 = manifest.files.values().map(|e| e.bytes).sum();
        let mut report = Report {
            place: place.id.clone(),
            copy_dir: place.copy_dir(),
            copied_files: 0,
            copied_bytes: 0,
            skipped: 0,
            failed: Vec::new(),
            done: true,
            differ: Vec::new(),
            verified_files: 0,
        };
        let mut done = 0;
        progress(0, total);
        for (rel, e) in &manifest.files {
            let ok = match &e.id {
                Some(id) => drive.file(id)?.is_some_and(|f| {
                    !f.trashed && f.size == e.bytes && f.md5.is_some() && f.md5 == e.md5
                }),
                None => false,
            };
            if !ok {
                report.differ.push(rel.clone());
            }
            report.verified_files += 1;
            done += e.bytes;
            progress(done, total);
        }
        state
            .repair
            .retain(|path| !manifest.files.contains_key(path));
        state.repair.extend(report.differ.iter().cloned());
        for path in &state.repair {
            if !manifest.files.contains_key(path) {
                report.differ.push(path.clone());
            }
        }
        // Keep the local copy of the manifest in step for Settings.
        let cache = cache_dir(&self.root, &place.id);
        std::fs::create_dir_all(&cache).map_err(|e| io(&cache, e))?;
        let mut m = manifest;
        write_manifest(&cache, &mut m)?;
        Ok(report)
    }
}
