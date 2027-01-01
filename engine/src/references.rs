//! References: a few pictures the person loves, kept as a playbook an AI editor works to.
//! Argus measures each picture's light and color ([`crate::light_read`]), keeps the range
//! they span as Targets, and a note of how to get there. It never learns their pixels: the
//! same Reference gives a dark kitchen and a white wall different settings, because each
//! Photo is measured and moved toward the range, not painted with a filter.
//!
//! A Reference lives in the Library: its pictures copied into `references/<slug>/`, and its
//! name, note, readings and Targets in the setting `ai.references`.

use crate::edit_check::FaceBox;
use crate::library::Library;
use crate::light_read::{self, Reading, Targets};
use crate::{Error, Result, RgbImage};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};

const KEY: &str = "ai.references";
/// Long edge a Reference picture is kept and read at.
const KEEP_EDGE: u32 = 1536;
const MAX_PICTURES: usize = 24;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Reference {
    pub name: String,
    /// The person's words: whose work, what they love in it.
    #[serde(default)]
    pub note: String,
    /// The kept pictures, relative to the Library folder.
    pub pictures: Vec<String>,
    pub readings: Vec<Reading>,
    pub targets: Targets,
    pub at: String,
}

fn all(lib: &Library) -> Result<Vec<Reference>> {
    Ok(lib
        .setting(KEY)?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

/// The Library's References, in the order they were added.
pub fn list(lib: &Library) -> Result<Vec<Reference>> {
    all(lib)
}

/// One Reference by name, any case.
pub fn find(lib: &Library, name: &str) -> Result<Reference> {
    let refs = all(lib)?;
    let names: Vec<String> = refs.iter().map(|r| r.name.clone()).collect();
    refs.into_iter()
        .find(|r| r.name.eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| Error(format!("no Reference {name:?}; there are {names:?}")))
}

/// Read a picture file as RGB at most [`KEEP_EDGE`] long.
pub fn open_picture(path: &Path) -> Result<RgbImage> {
    let bytes = std::fs::read(path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
    let heic = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("heic") || e.eq_ignore_ascii_case("heif"));
    let img = crate::library::decode_rgb(&bytes, heic).map_err(|e| {
        Error(format!(
            "{} isn't a picture Argus can read: {e}",
            path.display()
        ))
    })?;
    let img = if img.width().max(img.height()) > KEEP_EDGE {
        img.resize(KEEP_EDGE, KEEP_EDGE, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgb = img.into_rgb8();
    Ok(RgbImage {
        width: rgb.width() as usize,
        height: rgb.height() as usize,
        data: rgb.into_raw(),
    })
}

/// Faces on a picture, as [`FaceBox`]es. None found, or no model, is no faces.
fn faces(img: &RgbImage) -> Vec<FaceBox> {
    crate::masks::models::detect_faces(img)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.score >= 0.6)
        .enumerate()
        .map(|(index, f)| FaceBox {
            index,
            x: f.x as f64,
            y: f.y as f64,
            w: f.w as f64,
            h: f.h as f64,
        })
        .collect()
}

/// Read one picture's light, faces included.
pub fn read_picture(img: &RgbImage) -> Reading {
    light_read::read(img, &faces(img))
}

/// Add a Reference from picture files, or replace the one with that name. Each picture is
/// kept in the Library at [`KEEP_EDGE`], so the Reference outlives the files it came from.
pub fn add(lib: &Library, name: &str, note: &str, paths: &[PathBuf]) -> Result<Reference> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(Error("name a Reference in 1 to 40 characters".into()));
    }
    if paths.is_empty() || paths.len() > MAX_PICTURES {
        return Err(Error(format!(
            "a Reference takes 1 to {MAX_PICTURES} pictures; 4 to 10 that share a look work best"
        )));
    }
    let slug = crate::naming::slug(name);
    let rel = PathBuf::from("references").join(&slug);
    let dir = lib.root().join(&rel);
    std::fs::create_dir_all(&dir).map_err(|e| Error(format!("{}: {e}", dir.display())))?;
    let (mut pictures, mut readings) = (Vec::new(), Vec::new());
    for (i, path) in paths.iter().enumerate() {
        let img = open_picture(path)?;
        readings.push(read_picture(&img));
        let file = format!("{:02}.jpg", i + 1);
        let tmp = dir.join(format!(".{file}.tmp"));
        let jpeg = crate::render::encode_jpeg(&img, 92)?;
        std::fs::write(&tmp, jpeg).map_err(|e| Error(format!("{}: {e}", tmp.display())))?;
        std::fs::rename(&tmp, dir.join(&file)).map_err(|e| Error(e.to_string()))?;
        pictures.push(rel.join(&file).to_string_lossy().into_owned());
    }
    // Pictures left from a bigger Reference of the same name.
    for i in paths.len() + 1..=MAX_PICTURES {
        let _ = std::fs::remove_file(dir.join(format!("{i:02}.jpg")));
    }
    let targets = Targets::of(&readings).ok_or_else(|| Error("no pictures read".into()))?;
    let made = Reference {
        name: name.into(),
        note: note.trim().into(),
        pictures,
        readings,
        targets,
        at: crate::library::time::now(),
    };
    let mut refs = all(lib)?;
    refs.retain(|r| !r.name.eq_ignore_ascii_case(name));
    refs.push(made.clone());
    lib.set_setting(KEY, &json!(refs))?;
    Ok(made)
}

/// Forget a Reference and its kept pictures. Photos edited toward it keep their edits.
pub fn remove(lib: &Library, name: &str) -> Result<()> {
    let gone = find(lib, name)?;
    let mut refs = all(lib)?;
    refs.retain(|r| r.name != gone.name);
    lib.set_setting(KEY, &json!(refs))?;
    for p in &gone.pictures {
        let _ = std::fs::remove_file(lib.root().join(p));
    }
    Ok(())
}

/// The kept pictures, read back.
pub fn pictures(lib: &Library, r: &Reference) -> Result<Vec<RgbImage>> {
    r.pictures
        .iter()
        .map(|p| open_picture(&lib.root().join(p)))
        .collect()
}
