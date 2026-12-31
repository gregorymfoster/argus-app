//! Puts edit_recipe's settings on a Photo's Recipe, for every tool that takes them.
//!
//! A Recipe takes every setting itself but one: `crop.aspect` ("4:5") needs the Photo's own shape
//! and where its faces are.

use super::*;
use crate::framing::compose::{hold_heads, Rect, Subject};
use crate::geometry::Crop;

type Settings = BTreeMap<String, Value>;

const SIDES: [&str; 4] = ["x", "y", "w", "h"];

pub(super) fn put(
    lib: &Library,
    photo: &Photo,
    recipe: &mut Recipe,
    set: &Settings,
    relative: bool,
) -> Result<()> {
    for (path, value) in set {
        match (path.as_str(), value.as_object()) {
            ("crop.aspect", _) => {}
            ("crop", Some(parts)) => {
                let mut parts = parts.clone();
                parts.remove("aspect");
                recipe.set_value(path, &parts.into(), relative)?;
            }
            _ => recipe.set_value(path, value, relative)?,
        }
    }
    let Some(aspect) = part(set, "aspect") else {
        return Ok(());
    };
    let ratio = ratio(aspect).ok_or_else(|| {
        Error("crop.aspect: width to height, like \"1:1\", \"4:5\" or \"16:9\"".into())
    })?;
    if SIDES.iter().any(|side| part(set, side).is_some()) {
        recipe.crop = recipe.crop.shaped(photo.width, photo.height, ratio);
        return Ok(());
    }
    let whole = Crop {
        turns: recipe.crop.turns,
        angle: recipe.crop.angle,
        ..Crop::default()
    };
    let Crop { x, y, w, h, .. } = whole.shaped(photo.width, photo.height, ratio);
    let held = hold_heads(Rect { x, y, w, h }, heads(lib, photo, whole.turns)?);
    recipe.crop = Crop {
        x: held.x,
        y: held.y,
        w,
        h,
        ..whole
    };
    Ok(())
}

/// Finds the faces a crop by shape has to hold. Before the write begins, because the model can
/// take a second. Without them (the original is offline, say) the crop is centred.
pub(super) fn read_heads(lib: &Library, ids: &[PhotoId], set: &Settings) {
    if part(set, "aspect").is_none() {
        return;
    }
    let photos: Vec<_> = ids
        .iter()
        .filter_map(|&id| lib.find_photo(id).ok())
        .collect();
    let _ = crate::analyzers::facts_for(lib, &photos, &["faces"]);
}

/// The faces on the turned frame. A straighten moves them too little to matter here.
fn heads(lib: &Library, photo: &Photo, turns: u8) -> Result<Vec<Rect>> {
    let Some(found) = lib.fact(photo.id, "faces")? else {
        return Ok(Vec::new());
    };
    let faces = serde_json::from_value::<Vec<crate::masks::Face>>(found.value).unwrap_or_default();
    let turned = |r: Rect| {
        let Rect { x, y, w, h } = r;
        let Crop { x, y, w, h, .. } = Crop {
            x,
            y,
            w,
            h,
            ..Crop::default()
        }
        .on_turned(turns);
        Rect { x, y, w, h }
    };
    Ok(Subject::from_faces(&faces)
        .into_iter()
        .map(turned)
        .collect())
}

/// One part of the crop, whichever way it was passed: `crop.w` or `crop: {w}`.
fn part<'a>(set: &'a Settings, name: &str) -> Option<&'a Value> {
    set.get(&format!("crop.{name}"))
        .or_else(|| set.get("crop")?.get(name))
}

/// Width over height of "4:5", "4x5", "4/5" or 0.8.
fn ratio(v: &Value) -> Option<f64> {
    let ratio = match v.as_str() {
        None => v.as_f64()?,
        Some(s) => {
            let (w, h) = s.split_once([':', 'x', '/'])?;
            w.trim().parse::<f64>().ok()? / h.trim().parse::<f64>().ok()?
        }
    };
    (0.2..=5.0).contains(&ratio).then_some(ratio)
}
