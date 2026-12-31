//! Open Photos uses the same resumable Import as a Card, but the selection is
//! literal. No sibling files, subfolders, Auto or cull. Only new Photos need a Shoot.
use super::import::{import_files, ImportOutcome, ImportRequest};
use crate::library::{is_on_card, open_kind, ImportFailure, Library, PhotoId};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpenPhotos {
    paths: Vec<PathBuf>,
}

#[derive(Serialize, Default)]
pub(super) struct Opened {
    photo_ids: Vec<PhotoId>,
    folder: Option<PathBuf>,
    failed: Vec<ImportFailure>,
}

fn collect(path: &Path, files: &mut BTreeSet<PathBuf>) -> std::result::Result<(), String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    if path.is_dir() {
        let entries = std::fs::read_dir(&path).map_err(|e| e.to_string())?;
        let mut found = false;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.file_name().to_string_lossy().starts_with('.')
                && open_kind(&entry.path()).is_some()
                && entry.file_type().map_err(|e| e.to_string())?.is_file()
            {
                files.insert(entry.path());
                found = true;
            }
        }
        if !found {
            return Err(
                "There are no photos directly in this folder. Import takes its subfolders too."
                    .into(),
            );
        }
    } else if path.is_file() && open_kind(&path).is_some() {
        files.insert(path);
    } else {
        return Err("Choose a supported photo or a folder of photos.".into());
    }
    Ok(())
}

pub(super) fn open_photos(lib: &mut Library, req: OpenPhotos) -> Result<Opened> {
    let mut out = Opened::default();
    let mut files = BTreeSet::new();
    for path in req.paths {
        if let Err(error) = collect(&path, &mut files) {
            out.failed.push(ImportFailure {
                file: path.display().to_string(),
                error,
            });
        }
    }
    let mut folders = BTreeMap::<&Path, Vec<String>>::new();
    for file in &files {
        if let Some(dir) = file.parent() {
            folders
                .entry(dir)
                .or_default()
                .push(file.display().to_string());
        }
    }
    if folders.keys().any(|dir| is_on_card(dir)) {
        return Err(Error(
            "Use Import for a memory card so the originals stay safe when you eject it.".into(),
        ));
    }
    if folders.len() == 1 {
        out.folder = folders.keys().next().map(|p| p.to_path_buf());
    }
    let mut seen = HashSet::new();
    for (folder, files) in folders {
        let req = ImportRequest {
            folder: folder.display().to_string(),
            files: Some(files),
            individual: true,
            copy: Some(false),
            ..Default::default()
        };
        match import_files(lib, req) {
            Ok(ImportOutcome::Imported(report)) => {
                out.photo_ids
                    .extend(report.photo_ids.into_iter().filter(|id| seen.insert(*id)));
                out.failed.extend(report.failed);
                if report.card_gone {
                    out.failed.push(ImportFailure {
                        file: folder.display().to_string(),
                        error: "The folder disconnected.".into(),
                    });
                }
            }
            Ok(ImportOutcome::WaitingForCard { .. }) => unreachable!("only resumed Imports wait"),
            Err(e) => out.failed.push(ImportFailure {
                file: folder.display().to_string(),
                error: e.0,
            }),
        }
    }
    Ok(out)
}
