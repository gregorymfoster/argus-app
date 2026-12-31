//! All engine integration tests, in one binary (`--test engine`): one link instead of one per
//! file, which made `just check` after an engine edit mostly linking. Run one file's tests with
//! `cargo test --profile fast --test engine golden::` (the module is the old file).
//! Leave out `-p argus-engine`: on its own the engine resolves fewer dependency features (serde,
//! libc, syn, chrono, tracing) than the workspace, so cargo rebuilds ~90 crates (4-5 min cold).
//! Tests share this process, so anything that sets a process-wide env var takes `env_lock()`.

use std::sync::{Mutex, MutexGuard};

/// Greg's bench JPEGs (`fixtures/bench`) stay in his private repo, so tests on real faces
/// and skies skip where they are missing, as the golden test does without RAWs.
pub fn has_bench() -> bool {
    let ok = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/bench/cull")
        .is_dir();
    if !ok {
        eprintln!("no fixtures/bench, skipping");
    }
    ok
}

/// Serialises tests that set env vars (e.g. `ARGUS_VOLUMES`), which every test thread sees.
pub fn env_lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Look at `edit` at 100% on every one of `ids`, as an AI app does: a call that runs long hands
/// back the Photos it has left (40 s on a busy machine), and the next one takes those.
/// Returns what it said of each.
pub fn look(t: &argus_engine::tools::Tools, ids: &[i64], edit: &str) -> Vec<serde_json::Value> {
    let mut left = ids.to_vec();
    let mut said = Vec::new();
    while !left.is_empty() {
        let args = serde_json::json!({ "photo_ids": left, "edit": edit });
        let mut parts = t.call_agent("inspect_edit", args).unwrap();
        let board = parts.pop();
        let (Some(argus_engine::tools::Part::Jpeg(b)), Some(argus_engine::tools::Part::Json(v))) =
            (board, parts.pop())
        else {
            panic!("a board and its findings")
        };
        assert!(b.len() <= argus_engine::board::MAX_BYTES);
        let now: Vec<i64> = serde_json::from_value(v["left"].clone()).unwrap();
        assert!(now.len() < left.len(), "every call looks at one: {v}");
        said.extend(v["photos"].as_array().unwrap().clone());
        left = now;
    }
    said
}

/// Run `body` in a copy of this program that runs nothing but the test `name` (module and all,
/// as `cargo test` prints it). For a test about what a whole process shares: an env var others
/// read without [`env_lock`], the model's turn, "a cull is running". Beside other tests it broke
/// them, and they broke it, but only on a machine slow enough for the two to overlap (release
/// 0.1.45 on Greg's Mac at load 28, 2026-12-31).
pub fn alone(name: &str, body: impl FnOnce()) {
    if std::env::var("ARGUS_TEST_ALONE").as_deref() == Ok(name) {
        return body();
    }
    let markers = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("ARGUS_TEST_ALONE", name)
        .env("ARGUS_MODEL_LOCK_DIR", markers.path().join("model"))
        .env("ARGUS_FOREGROUND_DIR", markers.path().join("foreground"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && said.contains("1 passed"),
        "{name}, run alone: {}\n{said}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Run `f` on its own thread and fail the test if it hangs: the pattern for any code that goes
/// parallel while sharing a lock, a cache or a one-time init, so a deadlock fails loudly instead
/// of hanging `just check` (docs/agents/concurrency.md). A hung thread is left behind; the test
/// binary exits anyway once the test fails. Five minutes, because a deadlock never ends and a
/// busy machine can take minutes over what usually takes seconds.
pub fn must_finish<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(300);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(LIMIT)
        .unwrap_or_else(|_| panic!("{what} hangs: a deadlock? (docs/agents/concurrency.md)"))
}

mod analyzers;
mod backup_drive;
mod backup_places;
mod briefs;
mod commands;
mod compute;
mod convert;
mod crop_offer;
mod cull;
mod denoise;
mod dng;
mod drafts;
mod edit_head;
mod exemplars;
mod export;
mod framing;
mod golden;
mod google_photos;
mod integrity;
mod jobs;
mod keywords;
mod lens;
mod lens_blur;
mod libraries;
mod library;
mod library_safety;
mod masks;
mod meaning;
mod memory;
mod people;
mod previews;
mod rawcheck;
mod recipe_render;
mod remove;
mod render_fixture;
mod resume;
mod rules;
mod shoots;
mod spots;
mod storage;
mod style;
mod taste;
mod tools;
mod undo_looks;
mod usage;
mod variant;
