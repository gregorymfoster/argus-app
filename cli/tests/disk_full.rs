//! An Import onto a full disk stops at once with one failure that says so, instead of trying
//! every file and failing each with "No space left on device (os error 28)" (2026-11-30
//! stress run: 117 failures like that, and half-written copies). A subprocess, so the fake
//! free space (ARGUS_FAKE_FREE_BYTES) can't reach other tests.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

fn write_jpeg(path: &Path, seed: u8) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let data: Vec<u8> = (0..320 * 240 * 3)
        .map(|i| (i as u8).wrapping_mul(7) ^ seed)
        .collect();
    jpeg_encoder::Encoder::new_file(path, 90)
        .unwrap()
        .encode(&data, 320, 240, jpeg_encoder::ColorType::Rgb)
        .unwrap();
}

fn import(card: &Path, lib: &Path, copy: &str) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_argus"))
        .arg("import")
        .arg(card)
        .arg("--library")
        .arg(lib)
        .args([copy, "--camera-previews"])
        .env("ARGUS_QUEUE", "off")
        .env("ARGUS_FAKE_FREE_BYTES", "0")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn an_import_onto_a_full_disk_stops_with_one_failure_that_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card/DCIM");
    for i in 0..12 {
        write_jpeg(&card.join(format!("DSC{i:05}.JPG")), i as u8);
    }
    let lib = tmp.path().join("Library");
    let r = import(&card, &lib, "--copy");
    assert_eq!(r["disk_full"], true, "{r}");
    assert_eq!(r["imported"], 0, "{r}");
    assert!(r["shoot_id"].is_null(), "no empty Shoot: {r}");
    let failed = r["failed"].as_array().unwrap();
    assert_eq!(failed.len(), 1, "{r}");
    let e = failed[0]["error"].as_str().unwrap();
    assert!(
        e.starts_with("The Library's disk is full: Import stopped after 0 of 12 photos."),
        "{e}"
    );
    let copies: Vec<_> = walk(&lib.join("originals"));
    assert!(copies.is_empty(), "nothing half-copied: {copies:?}");

    // Reading in place copies nothing, so it isn't held back by the check.
    let r = import(&card, &lib, "--in-place");
    assert_eq!(
        (r["imported"].clone(), r["disk_full"].clone()),
        (12.into(), Value::Null),
        "{r}"
    );
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push(e.path());
        }
    }
    out
}

/// Export onto a full disk: the first Photo fails as `disk_full` with a sentence, and the
/// rest aren't tried.
#[test]
fn an_export_onto_a_full_disk_stops_at_the_first_photo() {
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("2026-11-30_Walk");
    for i in 0..3 {
        write_jpeg(&card.join(format!("DSC{i:05}.JPG")), i as u8);
    }
    let lib = tmp.path().join("Library");
    let argus = env!("CARGO_BIN_EXE_argus");
    let ok = Command::new(argus)
        .arg("import")
        .arg(&card)
        .arg("--library")
        .arg(&lib)
        .env("ARGUS_QUEUE", "off")
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let out = Command::new(argus)
        .args([
            "export",
            "1",
            "2",
            "3",
            "--expected",
            r#"{"1":"0","2":"0","3":"0"}"#,
            "--library",
        ])
        .arg(&lib)
        .arg("--to")
        .arg(tmp.path().join("out"))
        .env("ARGUS_QUEUE", "off")
        .env("ARGUS_FAKE_FREE_BYTES", "0")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let r: Value = serde_json::from_slice(&out.stdout).unwrap();
    let failed = r["failed"].as_array().unwrap();
    assert_eq!(
        (r["exported"].as_array().unwrap().len(), failed.len()),
        (0, 1),
        "{r}"
    );
    assert_eq!(failed[0]["disk_full"], true, "{r}");
    let e = failed[0]["error"].as_str().unwrap();
    assert!(e.starts_with("The export folder's disk is full ("), "{e}");
    assert!(e.ends_with("Free up space or pick another folder"), "{e}");
}
