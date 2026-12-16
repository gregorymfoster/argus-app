//! Disk compression for the Library's own originals (ADR 0021, [`crate::disk_compression`]).
//!
//! Only originals that Import copied into the Library are compressed. A file the Library
//! reads where it is (on a card, a disk or anywhere of the person's) is never touched. Each
//! file keeps every byte: the compressed copy replaces it only after reading back the same.
//! A run is safe to kill at any point: an interrupted file is still its original, a leftover
//! temporary copy is removed by the next try, and compressed files are skipped.

use super::{db_err, resolve_path, Library, ShootId};
use crate::compute::{Compute, CpuPlan, CpuPriority};
use crate::disk_compression::{self, Outcome};
use crate::Result;
use serde::Serialize;
use std::path::Path;
use std::time::{Duration, Instant};

/// Camera RAW extensions worth compressing. Camera JPEGs and HEICs are already as small as
/// they get.
const RAW: &[&str] = &[
    "arw", "srf", "sr2", "cr2", "cr3", "crw", "nef", "nrw", "raf", "orf", "rw2", "pef", "dng",
    "3fr", "iiq", "erf", "kdc", "mos", "rwl", "x3f",
];

/// Whether a Photo's stored path is one this pass may compress: inside the Library, a RAW.
pub fn eligible(stored: &str) -> bool {
    let p = Path::new(stored);
    !p.is_absolute()
        && !stored.split('/').any(|s| s == ".." || s.starts_with('.'))
        && p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| RAW.contains(&e.to_ascii_lowercase().as_str()))
}

/// The CPU share for a pass: the Compute level's threads, but never below Utility QoS.
/// Background QoS keeps threads on the efficiency cores with throttled I/O, and there one RAW
/// took 6.7 s against 0.9 s at Utility (Mac, 2026-11-30, load 19); at load 100 with Spotlight
/// indexing a whole pass crawled at 0.4 MB/s. A pass is short bursts of zlib and file reads
/// that Utility still yields to the person's apps.
pub fn plan(compute: Compute, cores: usize) -> CpuPlan {
    let mut plan = compute.cpu_plan(cores);
    if plan.priority == CpuPriority::Background {
        plan.priority = CpuPriority::Utility;
    }
    plan
}

/// What one pass did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CompressReport {
    pub compressed: u64,
    pub saved_bytes: u64,
    pub already: u64,
    pub not_worth_it: u64,
    /// Files left as they were, each with why.
    pub failed: Vec<String>,
    /// False when the time budget ran out; the rest is for the next pass.
    pub done: bool,
}

impl Library {
    /// Compress the Library's RAW originals (one Shoot's, or all), for at most `budget`.
    /// `progress(bytes done, bytes total)`.
    pub fn compress_originals(
        &self,
        shoot: Option<ShootId>,
        compute: Compute,
        budget: Option<Duration>,
        progress: &dyn Fn(u64, u64),
    ) -> Result<CompressReport> {
        let pool = plan(compute, crate::compute::cores()).pool()?;
        self.compress_with(shoot, budget, progress, &|p| {
            disk_compression::compress(p, &pool)
        })
    }

    /// Whether a Shoot (or the Library) holds a RAW this pass would compress, so Import
    /// queues a pass only when there is one.
    pub fn has_compressible(&self, shoot: Option<ShootId>) -> Result<bool> {
        Ok(self
            .photo_paths(shoot)?
            .iter()
            .any(|(_, stored, ..)| eligible(stored)))
    }

    /// Whether the background pass over the whole Library is due: no pass is queued or
    /// running, and none was queued in the last day. Old RAWs get compressed without anyone
    /// asking (Greg, 2026-11-30), while files left as they were (a camera's own lossless
    /// compression, under 3% to gain) aren't retried every few minutes.
    pub fn compression_due(&self) -> Result<bool> {
        let recent: i64 = self
            .db
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE kind = 'compress_originals'
                   AND (status IN ('queued', 'running')
                        OR julianday('now') - julianday(created_at) < 1)",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(recent == 0)
    }

    fn compress_with(
        &self,
        shoot: Option<ShootId>,
        budget: Option<Duration>,
        progress: &dyn Fn(u64, u64),
        compress: &dyn Fn(&Path) -> Result<Outcome>,
    ) -> Result<CompressReport> {
        let started = Instant::now();
        let files: Vec<(String, u64)> = self
            .photo_paths(shoot)?
            .into_iter()
            .filter(|(_, stored, ..)| eligible(stored))
            .map(|(_, stored, bytes, _)| (stored, bytes))
            .collect();
        let total: u64 = files.iter().map(|f| f.1).sum();
        let mut done = 0;
        let mut r = CompressReport {
            done: true,
            ..Default::default()
        };
        progress(0, total);
        for (stored, bytes) in files {
            if budget.is_some_and(|b| started.elapsed() >= b) {
                r.done = false;
                break;
            }
            let path = resolve_path(&self.root, &stored);
            if !path.exists() {
                // A cloud original (only in Google Drive) or a missing one: nothing to do.
                done += bytes;
                continue;
            }
            match compress(&path) {
                Ok(Outcome::Compressed { saved }) => {
                    r.compressed += 1;
                    r.saved_bytes += saved;
                }
                Ok(Outcome::Already) => r.already += 1,
                Ok(Outcome::NotWorthIt) => r.not_worth_it += 1,
                Err(e) => r.failed.push(format!("{stored}: {}", e.0)),
            }
            done += bytes;
            progress(done.min(total), total);
        }
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_never_runs_at_background_priority() {
        for c in [Compute::Gentle, Compute::Balanced, Compute::Full] {
            let p = plan(c, 16);
            assert_ne!(p.priority, CpuPriority::Background, "{c:?}");
            assert_eq!(
                p.threads,
                c.cpu_plan(16).threads,
                "{c:?} keeps its share of cores"
            );
        }
        assert_eq!(plan(Compute::Full, 16).priority, CpuPriority::Normal);
    }

    #[test]
    fn only_raws_inside_the_library() {
        assert!(eligible("originals/2026-11-02_Boat-Trip/DSC08005.ARW"));
        assert!(eligible("originals/x/a.cr3"));
        assert!(
            !eligible("/Volumes/Card/DCIM/DSC08005.ARW"),
            "read in place: never touched"
        );
        assert!(!eligible("originals/x/a.jpg"));
        assert!(!eligible("originals/x/a.HEIC"));
        assert!(!eligible("originals/../x/a.arw"));
        assert!(!eligible("originals/x/.a.arw.argus-compress"));
        assert!(!eligible("originals/x/noext"));
    }
}

#[cfg(test)]
mod due_tests {
    use super::*;

    #[test]
    fn a_background_pass_is_due_once_a_day() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lib = Library::open(tmp.path()).unwrap();
        assert!(lib.compression_due().unwrap(), "never ran");
        crate::jobs::enqueue(
            &mut lib,
            "compress_originals",
            &serde_json::json!({}),
            None,
            None,
        )
        .unwrap();
        assert!(!lib.compression_due().unwrap(), "one is queued");
        lib.db
            .execute(
                // created_at as the Queue wrote it (ISO 8601 with Z), so julianday must read it.
                "UPDATE jobs SET status = 'done'",
                [],
            )
            .unwrap();
        assert!(!lib.compression_due().unwrap(), "ran within the day");
        lib.db
            .execute(
                "UPDATE jobs SET created_at = datetime('now', '-25 hours')",
                [],
            )
            .unwrap();
        assert!(lib.compression_due().unwrap(), "a day later");
    }
}

#[cfg(test)]
mod pass_tests {
    use super::*;
    use crate::library::ImportOptions;
    use std::sync::Mutex;

    /// A Library with the sample RAWs copied in and one read where it is; a fake compressor
    /// records what the pass asks for, so the walk is tested on any system.
    #[test]
    fn compresses_only_copied_in_raws_and_stops_at_its_budget() {
        let raws = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw");
        let mut found: Vec<_> = std::fs::read_dir(&raws)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
            .collect();
        found.sort();
        if found.len() < 2 {
            eprintln!("skipped: fixtures/raw has no sample RAWs");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let card = tmp.path().join("card");
        let loose = tmp.path().join("loose");
        std::fs::create_dir_all(&card).unwrap();
        std::fs::create_dir_all(&loose).unwrap();
        std::fs::copy(&found[0], card.join("a.ARW")).unwrap();
        std::fs::copy(&found[1], loose.join("b.ARW")).unwrap();
        let root = tmp.path().join("library");
        let mut lib = Library::open(&root).unwrap();
        lib.import(
            &card,
            &ImportOptions {
                copy: true,
                ..Default::default()
            },
        )
        .unwrap();
        lib.import(&loose, &ImportOptions::default()).unwrap();
        // Import queues a pass only for the Shoot it copied in.
        let shoots = lib.shoots().unwrap();
        assert_eq!(shoots.len(), 2);
        let has: Vec<bool> = shoots
            .iter()
            .map(|s| lib.has_compressible(Some(s.id)).unwrap())
            .collect();
        assert_eq!(has.iter().filter(|&&h| h).count(), 1, "{has:?}");
        assert!(lib.has_compressible(None).unwrap());

        let asked = Mutex::new(Vec::new());
        let fake = |p: &Path| -> Result<Outcome> {
            asked.lock().unwrap().push(p.to_path_buf());
            Ok(Outcome::Compressed { saved: 10 })
        };
        let r = lib.compress_with(None, None, &|_, _| {}, &fake).unwrap();
        let asked: Vec<_> = asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1, "{asked:?}");
        // macOS may spell the temporary directory /var or /private/var.
        let copy = asked[0].canonicalize().unwrap();
        assert!(
            copy.starts_with(root.join("originals").canonicalize().unwrap())
                && copy.ends_with("a.ARW"),
            "only the Library's own copy: {asked:?}"
        );
        assert_eq!((r.compressed, r.saved_bytes, r.done), (1, 10, true));

        let none = lib
            .compress_with(None, Some(Duration::ZERO), &|_, _| {}, &fake)
            .unwrap();
        assert!(!none.done && none.compressed == 0);

        let failing = |_: &Path| -> Result<Outcome> { Err(crate::Error("nope".into())) };
        let f = lib.compress_with(None, None, &|_, _| {}, &failing).unwrap();
        assert_eq!(f.failed.len(), 1);
    }
}
