//! Schema versions. A new Library gets `schema.sql` (always the latest) in one step; an
//! older one runs each step after its version, in order, each in its own transaction, so
//! a crash mid-upgrade leaves the Library at the last whole version. Before upgrading an
//! existing Library, a copy of its database goes into `backups/` (ADR 0009).
//!
//! An update puts the new version in place while the old app is still open, and the helper an
//! AI app starts is then ahead of it. The old app can't open an upgraded Library, so only the
//! app itself upgrades one that is open in Argus; everything else waits for the restart.
//!
//! To change the schema: append a step to [`STEPS`] and make the same change in
//! `schema.sql`. `tests/library_safety.rs` checks that an upgraded Library ends up with
//! exactly the tables and columns of a new one.

use super::{backup, db_err, store_path, PhotoId};
use crate::{Error, Result};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// One upgrade, run inside a write transaction. It gets the Library folder for steps that
/// need more than SQL (rewriting paths, say).
type Step = fn(&Transaction, &Path) -> Result<()>;

/// Every schema change, oldest first: `STEPS[i]` takes a Library from v`i+1` to v`i+2`.
const STEPS: &[Step] = &[
    v2_look_batches,
    v3_raw_jpeg_pairs,
    v4_settings_relative_paths,
    v5_ratings_best_photos,
    v6_queue_suggestions,
    v7_facts,
    v8_usage_log,
    v9_exposure,
    v10_keywords,
    v11_albums,
    v12_people,
    v13_cull_rounds,
    v14_resumable_runs,
    v15_job_pid,
    v16_cloud_originals,
    v17_originals_used,
    v18_assistant_proposals,
    v19_drafts,
    v20_inspections,
    v21_briefs,
    v22_new_rendering,
    v23_version_names,
    v24_import_progress,
    v25_draft_plans,
    v26_reviews,
];

/// The schema version this Argus writes.
pub const LATEST: i64 = STEPS.len() as i64 + 1;

fn v2_look_batches(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(
        tx,
        "ALTER TABLE looks ADD COLUMN batch_id INTEGER REFERENCES batches(id);",
    )
}

fn v3_raw_jpeg_pairs(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(tx, "ALTER TABLE photos ADD COLUMN jpeg TEXT;")
}

/// A `settings` table, and originals inside the Library stored relative to it, so the
/// Library folder can move.
fn v4_settings_relative_paths(tx: &Transaction, root: &Path) -> Result<()> {
    sql(
        tx,
        "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )?;
    let rows: Vec<(PhotoId, String, Option<String>)> = {
        let mut q = tx
            .prepare("SELECT id, path, jpeg FROM photos")
            .map_err(db_err)?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>()
            .map_err(db_err)?
    };
    for (id, path, jpeg) in rows {
        let jpeg = jpeg.map(|j| store_path(root, Path::new(&j)));
        tx.execute(
            "UPDATE photos SET path = ?1, jpeg = ?2 WHERE id = ?3",
            params![store_path(root, Path::new(&path)), jpeg, id],
        )
        .map_err(db_err)?;
    }
    Ok(())
}

/// Star Ratings (with their log, for undo) and a Shoot's Best Photos.
fn v5_ratings_best_photos(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(
        tx,
        "CREATE TABLE ratings (
           photo_id INTEGER PRIMARY KEY REFERENCES photos(id),
           stars    INTEGER NOT NULL,
           author   TEXT NOT NULL,
           batch_id INTEGER REFERENCES batches(id),
           at       TEXT NOT NULL
         );
         CREATE TABLE rating_log (
           id       INTEGER PRIMARY KEY,
           photo_id INTEGER NOT NULL REFERENCES photos(id),
           stars    INTEGER NOT NULL,
           author   TEXT NOT NULL,
           batch_id INTEGER REFERENCES batches(id),
           at       TEXT NOT NULL
         );
         CREATE TABLE best_photos (
           photo_id INTEGER PRIMARY KEY REFERENCES photos(id),
           shoot_id INTEGER NOT NULL REFERENCES shoots(id),
           rank     INTEGER NOT NULL
         );",
    )
}

/// The background Queue and Suggestions (ADR 0016): the end of `schema.sql`.
fn v6_queue_suggestions(tx: &Transaction, _root: &Path) -> Result<()> {
    let schema = include_str!("schema.sql");
    sql(
        tx,
        &schema[schema
            .find("-- The background queue")
            .expect("queue in schema")
            ..schema.find("-- Facts: what").expect("facts in schema")],
    )
}

fn v7_facts(tx: &Transaction, _root: &Path) -> Result<()> {
    let schema = include_str!("schema.sql");
    sql(
        tx,
        &schema[schema.find("-- Facts: what").expect("facts in schema")
            ..schema.find("-- Usage log").expect("usage log in schema")],
    )
}

fn v8_usage_log(tx: &Transaction, _root: &Path) -> Result<()> {
    let schema = include_str!("schema.sql");
    sql(
        tx,
        &schema[schema.find("-- Usage log").expect("usage log in schema")
            ..schema
                .find("-- Keywords and captions")
                .expect("keywords in schema")],
    )
}

/// Shutter, aperture, ISO, focal length and lens on each Photo, read from the start of
/// every original that is online (a few hundred KB each; an offline one stays blank).
fn v9_exposure(tx: &Transaction, root: &Path) -> Result<()> {
    sql(
        tx,
        "ALTER TABLE photos ADD COLUMN shutter REAL;
         ALTER TABLE photos ADD COLUMN aperture REAL;
         ALTER TABLE photos ADD COLUMN iso INTEGER;
         ALTER TABLE photos ADD COLUMN focal REAL;
         ALTER TABLE photos ADD COLUMN lens TEXT;",
    )?;
    let rows: Vec<(PhotoId, String)> = {
        let mut q = tx.prepare("SELECT id, path FROM photos").map_err(db_err)?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db_err)?;
        rows.collect::<std::result::Result<_, _>>()
            .map_err(db_err)?
    };
    for (id, path) in rows {
        let e = super::scan::read_exif_prefix(&super::resolve_path(root, &path)).exposure;
        tx.execute(
            "UPDATE photos SET shutter = ?1, aperture = ?2, iso = ?3, focal = ?4, lens = ?5
             WHERE id = ?6",
            params![e.shutter, e.aperture, e.iso, e.focal, e.lens, id],
        )
        .map_err(db_err)?;
    }
    Ok(())
}

/// Keywords and captions on each Photo.
fn v10_keywords(tx: &Transaction, _root: &Path) -> Result<()> {
    let schema = include_str!("schema.sql");
    sql(
        tx,
        &schema[schema
            .find("-- Keywords and captions")
            .expect("keywords in schema")
            ..schema.find("-- Albums: saved").expect("albums in schema")],
    )
}

/// Albums (saved searches).
fn v11_albums(tx: &Transaction, _root: &Path) -> Result<()> {
    let schema = include_str!("schema.sql");
    sql(
        tx,
        &schema[schema.find("-- Albums: saved").expect("albums in schema")
            ..schema
                .find("-- People (the People")
                .expect("people in schema")],
    )
}

/// People: `schema.sql` from People up to the next step's tables.
fn v12_people(tx: &Transaction, _root: &Path) -> Result<()> {
    let schema = include_str!("schema.sql");
    let from = schema
        .find("-- People (the People")
        .expect("people in schema");
    let to = schema
        .find("-- Cull Rounds (repeat")
        .expect("cull rounds in schema");
    sql(tx, &schema[from..to])
}

/// Cull Rounds: the end of `schema.sql`.
fn v13_cull_rounds(tx: &Transaction, _root: &Path) -> Result<()> {
    let schema = include_str!("schema.sql");
    sql(
        tx,
        &schema[schema
            .find("-- Cull Rounds (repeat")
            .expect("cull rounds in schema")
            ..schema.find("-- Resumable runs").expect("runs in schema")],
    )
}

/// Resumable runs, and why a queued job stopped part way: the end of `schema.sql`.
fn v14_resumable_runs(tx: &Transaction, _root: &Path) -> Result<()> {
    let schema = include_str!("schema.sql");
    // An older Library's `jobs` came from an earlier step's slice of `schema.sql`, which now
    // has the column already.
    if !has_column(tx, "jobs", "interrupted")? {
        sql(tx, "ALTER TABLE jobs ADD COLUMN interrupted TEXT")?;
    }
    // Earlier steps that take `schema.sql` to its end may have made these already.
    sql(
        tx,
        &schema[schema.find("-- Resumable runs").expect("runs in schema")..]
            .replace("CREATE TABLE ", "CREATE TABLE IF NOT EXISTS "),
    )
}

/// Which process runs each job, so a second Argus on the Library never requeues a live
/// one's job (formal/Queue.tla). An older Library's `jobs` may have it from `schema.sql`.
fn v15_job_pid(tx: &Transaction, _root: &Path) -> Result<()> {
    if has_column(tx, "jobs", "pid")? {
        return Ok(());
    }
    sql(tx, "ALTER TABLE jobs ADD COLUMN pid INTEGER")
}

/// Cloud originals: originals freed from the Mac, kept only in a Google Drive place (ADR 0022).
fn v16_cloud_originals(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(
        tx,
        "CREATE TABLE IF NOT EXISTS cloud_originals (
           photo_id INTEGER PRIMARY KEY REFERENCES photos(id),
           place    TEXT NOT NULL,
           file_id  TEXT NOT NULL,
           md5      TEXT NOT NULL,
           at       TEXT NOT NULL
         )",
    )
}

/// When each original was last used, for the space limit on originals (ADR 0022).
fn v17_originals_used(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(
        tx,
        "CREATE TABLE IF NOT EXISTS originals_used (
           photo_id INTEGER PRIMARY KEY REFERENCES photos(id),
           at       TEXT NOT NULL
         )",
    )
}

fn v18_assistant_proposals(tx: &Transaction, _root: &Path) -> Result<()> {
    // Pre-v6 Libraries create Suggestions from today's schema in v6.
    if has_column(tx, "suggestions", "proposal")? {
        return Ok(());
    }
    sql(
        tx,
        "ALTER TABLE suggestions ADD COLUMN proposal INTEGER;
             ALTER TABLE suggestions ADD COLUMN base_revision TEXT;",
    )
}

/// Drafts: named edits an assistant keeps beside a Photo's Recipe.
fn v19_drafts(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(
        tx,
        "CREATE TABLE IF NOT EXISTS drafts (
           id        INTEGER PRIMARY KEY,
           photo_id  INTEGER NOT NULL REFERENCES photos(id),
           name      TEXT NOT NULL,
           recipe    TEXT NOT NULL,
           bases     TEXT NOT NULL,
           parent    TEXT NOT NULL,
           note      TEXT NOT NULL DEFAULT '',
           inspected TEXT,
           at        TEXT NOT NULL,
           UNIQUE (photo_id, name)
         )",
    )
}

/// Close looks are kept per edit, so a Draft stays seen once it is saved. An old Library's
/// v14 made both tables as they are today.
fn v20_inspections(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(
        tx,
        "CREATE TABLE IF NOT EXISTS inspections (
           photo_id INTEGER NOT NULL REFERENCES photos(id),
           edit     TEXT NOT NULL,
           findings TEXT NOT NULL,
           at       TEXT NOT NULL,
           PRIMARY KEY (photo_id, edit)
         )",
    )?;
    if has_column(tx, "drafts", "inspected")? {
        sql(tx, "ALTER TABLE drafts DROP COLUMN inspected")?;
    }
    Ok(())
}

fn v21_briefs(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(
        tx,
        "CREATE TABLE IF NOT EXISTS briefs (
           id       INTEGER PRIMARY KEY,
           shoot_id INTEGER NOT NULL REFERENCES shoots(id),
           app      TEXT NOT NULL,
           kind     TEXT NOT NULL,
           started  TEXT NOT NULL,
           photos   TEXT NOT NULL,
           note     TEXT NOT NULL,
           at       TEXT NOT NULL,
           paused   INTEGER NOT NULL DEFAULT 0,
           begun    INTEGER NOT NULL DEFAULT 0,
           ended    TEXT
         );
         CREATE TABLE IF NOT EXISTS asks (
           id        INTEGER PRIMARY KEY,
           brief_id  INTEGER REFERENCES briefs(id),
           shoot_id  INTEGER NOT NULL REFERENCES shoots(id),
           app       TEXT NOT NULL,
           photos    TEXT NOT NULL,
           offers    TEXT NOT NULL,
           suggested TEXT,
           note      TEXT NOT NULL,
           at        TEXT NOT NULL,
           answer    TEXT,
           answered  TEXT,
           read      INTEGER NOT NULL DEFAULT 0,
           withdrawn INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS ai_steps (
           id       INTEGER PRIMARY KEY,
           brief_id INTEGER NOT NULL REFERENCES briefs(id),
           kind     TEXT NOT NULL,
           text     TEXT NOT NULL,
           at       TEXT NOT NULL
         );",
    )
}

/// Every edit so far was made for the rendering before `crate::develop` (ADR 0023).
fn v22_new_rendering(tx: &Transaction, _root: &Path) -> Result<()> {
    super::convert::mark_old(tx)
}

/// A Version saved from a Draft or a Suggestion keeps its name.
fn v23_version_names(tx: &Transaction, _root: &Path) -> Result<()> {
    if has_column(tx, "recipe_versions", "name")? {
        return Ok(());
    }
    sql(tx, "ALTER TABLE recipe_versions ADD COLUMN name TEXT")
}

/// An Import's Run says how many of its files are in.
fn v24_import_progress(tx: &Transaction, _root: &Path) -> Result<()> {
    if has_column(tx, "runs", "files_done")? {
        return Ok(());
    }
    sql(
        tx,
        "ALTER TABLE runs ADD COLUMN files_done INTEGER NOT NULL DEFAULT 0",
    )
}

/// A Draft keeps the Plan it was made to.
fn v25_draft_plans(tx: &Transaction, _root: &Path) -> Result<()> {
    if has_column(tx, "drafts", "plan")? {
        return Ok(());
    }
    sql(
        tx,
        "ALTER TABLE drafts ADD COLUMN plan TEXT NOT NULL DEFAULT ''",
    )
}

/// A second AI's verdict on an edit is kept, like an inspection.
fn v26_reviews(tx: &Transaction, _root: &Path) -> Result<()> {
    sql(
        tx,
        "CREATE TABLE IF NOT EXISTS reviews (
           photo_id INTEGER NOT NULL REFERENCES photos(id),
           edit     TEXT NOT NULL,
           review   TEXT NOT NULL,
           at       TEXT NOT NULL,
           PRIMARY KEY (photo_id, edit)
         )",
    )
}

fn has_column(tx: &Transaction, table: &str, column: &str) -> Result<bool> {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        [table, column],
        |r| r.get(0),
    )
    .map_err(db_err)
}

fn sql(tx: &Transaction, sql: &str) -> Result<()> {
    tx.execute_batch(sql).map_err(db_err)
}

pub fn user_version(db: &Connection) -> Result<i64> {
    db.query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db_err)
}

static THE_APP: AtomicBool = AtomicBool::new(false);

/// This program is the app, not a helper or a command: it's the restart the others wait for.
pub fn this_is_the_app() {
    THE_APP.store(true, Ordering::Relaxed);
}

/// Bring the Library's database to [`LATEST`]. Safe to race: each step re-reads the
/// version under the write lock, so two processes opening an old Library never both
/// apply a step.
pub fn run(db: &mut Connection, root: &Path) -> Result<()> {
    let found = user_version(db)?;
    if found > LATEST {
        return Err(Error(format!(
            "this Library was written by a newer Argus (schema v{found}; this one knows v{LATEST}). Update Argus to open it. If Argus is up to date, quit the app that asked and open it again."
        )));
    }
    if found == LATEST {
        return Ok(());
    }
    if found > 0 {
        let open_in_argus = crate::jobs::worker_present(root) == Some(true);
        if open_in_argus && !THE_APP.load(Ordering::Relaxed) {
            return Err(Error(
                "Argus was updated, but the one that's open is still the version before. Click Restart to update at the bottom right of Argus, then try again.".into(),
            ));
        }
        backup::snapshot(db, root, &format!("pre-v{LATEST}"))?;
    }
    loop {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let v = user_version(&tx)?;
        let next = match v {
            0 => {
                sql(&tx, include_str!("schema.sql"))?;
                LATEST
            }
            v if v < LATEST => {
                STEPS[(v - 1) as usize](&tx, root)
                    .map_err(|e| Error(format!("upgrading the Library to v{}: {e}", v + 1)))?;
                v + 1
            }
            _ => return Ok(()),
        };
        tx.pragma_update(None, "user_version", next)
            .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
    }
}
