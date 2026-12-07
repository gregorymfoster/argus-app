//! Where compiled Core ML models are kept ([`crate::coreml`]), apart from Core ML itself so
//! the rules for reusing a compile are tested on every platform. A compile is reused only
//! while every file it had is still there at its size: macOS's temp cleaner once emptied a
//! compile kept in `$TMPDIR` but left its folder, and Denoise ran on the CPU for days
//! without saying so (2026-12-05).

use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// Where compiled models are kept: `~/Library/Caches/Argus/coreml`, which the temp cleaner
/// leaves alone (`ARGUS_COREML_CACHE` moves it for tests).
pub fn root() -> PathBuf {
    if let Some(dir) = std::env::var_os("ARGUS_COREML_CACHE") {
        return PathBuf::from(dir);
    }
    match std::env::var_os("HOME") {
        Some(home) => Path::new(&home).join("Library/Caches/Argus/coreml"),
        None => std::env::temp_dir().join("argus-coreml"),
    }
}

/// A package's cache folder name: a hash of its files.
pub fn key(files: &[(&str, &[u8])]) -> String {
    let mut hash = blake3::Hasher::new();
    for (name, bytes) in files {
        hash.update(name.as_bytes());
        hash.update(bytes);
    }
    hash.finalize().to_hex().as_str()[..16].to_string()
}

/// The list kept beside a compile: every file in it and its size, one `size path` a line.
const MANIFEST: &str = "files.txt";

/// The compiled model (`.mlmodelc`) for this package in `dir`, compiling it when there is
/// none or the one there has lost a file.
pub fn compiled(
    dir: &Path,
    files: &[(&str, &[u8])],
    compile: impl Fn(&Path) -> Result<PathBuf>,
) -> Result<PathBuf> {
    let done = dir.join("model.mlmodelc");
    if whole(&done) {
        return Ok(done);
    }
    let io = |e: std::io::Error| Error(format!("Core ML: {e}"));
    if done.exists() {
        crate::debug_log::event(
            "coreml_recompile",
            serde_json::json!({ "path": done.display().to_string(), "error": "files missing" }),
        );
        let _ = std::fs::remove_dir_all(&done);
    }
    // Each process stages its own copy, so two compiling at once never mix files.
    let stage = dir.join(format!("stage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    let package = stage.join("model.mlpackage");
    for (name, bytes) in files {
        let file = package.join(name);
        std::fs::create_dir_all(file.parent().unwrap_or(&package)).map_err(io)?;
        std::fs::write(&file, bytes).map_err(io)?;
    }
    let out = compile(&package)?;
    let mine = stage.join("model.mlmodelc");
    if std::fs::rename(&out, &mine).is_err() {
        copy_dir(&out, &mine).map_err(io)?;
        let _ = std::fs::remove_dir_all(&out);
    }
    std::fs::write(mine.join(MANIFEST), manifest(&mine).map_err(io)?).map_err(io)?;
    // Another process may have finished first: theirs is the same model.
    if std::fs::rename(&mine, &done).is_err() && !whole(&done) {
        return Err(Error(format!(
            "Core ML: could not place {}",
            done.display()
        )));
    }
    let _ = std::fs::remove_dir_all(&stage);
    Ok(done)
}

/// Every file under `dir` but the manifest, with its size, sorted.
fn manifest(dir: &Path) -> std::io::Result<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                walk(root, &path, out)?;
            } else {
                let rel = path.strip_prefix(root).unwrap_or(&path);
                if rel != Path::new(MANIFEST) {
                    out.push(format!("{} {}", entry.metadata()?.len(), rel.display()));
                }
            }
        }
        Ok(())
    }
    let mut lines = Vec::new();
    walk(dir, dir, &mut lines)?;
    lines.sort();
    Ok(lines.join("\n") + "\n")
}

/// True when a compile still has every file its manifest lists, at the listed size. One
/// without a manifest (an older Argus made it) counts as broken and is compiled again.
fn whole(done: &Path) -> bool {
    let Ok(list) = std::fs::read_to_string(done.join(MANIFEST)) else {
        return false;
    };
    let mut any = false;
    for line in list.lines().filter(|l| !l.is_empty()) {
        let Some((size, rel)) = line.split_once(' ') else {
            return false;
        };
        match std::fs::metadata(done.join(rel)) {
            Ok(m) if size.parse() == Ok(m.len()) => any = true,
            _ => return false,
        }
    }
    any
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const FILES: &[(&str, &[u8])] = &[("Manifest.json", b"{}"), ("Data/model.mlmodel", b"m")];

    /// Stands in for Core ML's compiler: a compile with a model file and weights.
    fn fake(made: &Cell<usize>) -> impl Fn(&Path) -> Result<PathBuf> + '_ {
        move |package| {
            made.set(made.get() + 1);
            let out = package.with_file_name(format!("out-{}.mlmodelc", made.get()));
            std::fs::create_dir_all(out.join("weights")).unwrap();
            std::fs::write(out.join("model.mil"), b"mil").unwrap();
            std::fs::write(out.join("weights/weight.bin"), b"weights").unwrap();
            Ok(out)
        }
    }

    #[test]
    fn reuses_a_whole_compile() {
        let dir = tempfile::tempdir().unwrap();
        let made = Cell::new(0);
        let first = compiled(dir.path(), FILES, fake(&made)).unwrap();
        let again = compiled(dir.path(), FILES, fake(&made)).unwrap();
        assert_eq!(first, again);
        assert_eq!(made.get(), 1);
    }

    #[test]
    fn compiles_again_when_the_temp_cleaner_took_the_weights() {
        let dir = tempfile::tempdir().unwrap();
        let made = Cell::new(0);
        let done = compiled(dir.path(), FILES, fake(&made)).unwrap();
        // What macOS left on 2026-12-05: the folders, an empty weights/ and model.mil.
        std::fs::remove_file(done.join("weights/weight.bin")).unwrap();
        let again = compiled(dir.path(), FILES, fake(&made)).unwrap();
        assert_eq!(made.get(), 2);
        assert!(again.join("weights/weight.bin").is_file());
    }

    #[test]
    fn compiles_again_when_a_file_shrank_or_the_list_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let made = Cell::new(0);
        let done = compiled(dir.path(), FILES, fake(&made)).unwrap();
        std::fs::write(done.join("weights/weight.bin"), b"w").unwrap();
        compiled(dir.path(), FILES, fake(&made)).unwrap();
        assert_eq!(made.get(), 2);
        // A compile an older Argus made has no list: it can't be trusted.
        std::fs::remove_file(done.join(MANIFEST)).unwrap();
        compiled(dir.path(), FILES, fake(&made)).unwrap();
        assert_eq!(made.get(), 3);
    }

    #[test]
    fn a_new_model_gets_its_own_folder() {
        assert_ne!(key(FILES), key(&[("Manifest.json", b"{ }")]));
        assert_eq!(key(FILES).len(), 16);
    }
}
