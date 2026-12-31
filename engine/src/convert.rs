//! Photos edited before the new rendering, moved onto it one by one in the background (ADR
//! 0023, the `convert_edits` job). A Photo only Auto has touched gets today's Auto. Any other
//! gets the Basic sliders that make it look the way it did, searched for on the Photo itself,
//! since the two renderings share slider names and not what they do. The old Version stays in
//! History, marked as made on the old rendering ([`Process`]), so it still looks as it did.
//!
//! Which Photos wait, and saving over nobody's edit, is [`crate::library`]'s part
//! (`formal/Convert.tla`). All of this goes with the old rendering.

use crate::develop::Process;
use crate::library::{Author, Library, Photo, PhotoId, VersionInfo};
use crate::recipe::{Adjust, Recipe};
use crate::render::{masks_for, render_photo};
use crate::{auto, fit, Error, Result};
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};

/// Temp and Tint became physics: a step of the old Temp is half a step of today's.
const TEMP: f64 = 0.5;

/// What one pass did.
#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub converted: usize,
    /// "<file>: why", for Photos left as they were.
    pub failed: Vec<String>,
    /// False when the time ran out; the rest is for the next pass.
    pub done: bool,
}

/// Move the Photos that wait, for at most `budget`, one saved before the next is begun: a
/// quit costs the one it was on. `progress(done, total)`.
pub fn run(lib: &mut Library, budget: Duration, progress: &dyn Fn(usize, usize)) -> Result<Report> {
    let started = Instant::now();
    let ids = lib.to_convert()?;
    let mut report = Report::default();
    for (i, &id) in ids.iter().enumerate() {
        if started.elapsed() >= budget {
            return Ok(report);
        }
        progress(i, ids.len());
        match one(lib, id) {
            Ok(saved) => report.converted += usize::from(saved),
            Err(e) => {
                let name = lib.find_photo(id).map(|p| p.file_name).unwrap_or_default();
                report.failed.push(format!("{name}: {e}"));
            }
        }
    }
    progress(ids.len(), ids.len());
    report.done = true;
    Ok(report)
}

/// False when the Photo was edited while its new Recipe was worked out: the next pass takes
/// it from there.
fn one(lib: &mut Library, id: PhotoId) -> Result<bool> {
    let photo = lib.find_photo(id)?;
    let Some(old) = lib.versions(id)?.pop() else {
        return Ok(false);
    };
    let new = converted(lib, &photo, &old)?;
    lib.save_converted(id, old.version, &new)
}

/// The Recipe that takes `old`'s place on today's rendering.
fn converted(lib: &Library, photo: &Photo, old: &VersionInfo) -> Result<Recipe> {
    let own = Recipe::from_value(&old.recipe)?;
    let label = old.label.as_deref().unwrap_or_default();
    if old.author == Author::Ai && label.starts_with("Auto") && own.look.is_none() {
        return auto::auto_from(photo, &auto::auto_input(lib, photo, &carried(&own))?);
    }
    today(lib, photo, &own)
}

/// `own` as today's rendering needs it: itself, unless its values were made for the old one.
pub fn today(lib: &Library, photo: &Photo, own: &Recipe) -> Result<Recipe> {
    // The Look's sliders fold into the Photo's own: what a Look does differs by rendering too.
    let whole = lib.with_look(photo, own)?;
    if Process::of(&whole.global).is_new() {
        return Ok(own.clone());
    }
    like(
        lib,
        photo,
        &Recipe {
            look: None,
            ..whole
        },
    )
}

/// `old` with the Basic sliders that bring the Photo closest to how `old` looks.
fn like(lib: &Library, photo: &Photo, old: &Recipe) -> Result<Recipe> {
    let masks = masks_for(lib, photo, old);
    let draw = |r: &Recipe| {
        let img = render_photo(photo, r, Some(auto::MEASURE_EDGE), masks.clone())?;
        Ok::<_, Error>(fit::blocks(&img))
    };
    let target = draw(old)?;
    let mut base = carried(old);
    // Corrected where it was, so the frame and what was drawn on it don't move.
    let lens = base.global.other.entry("lensCorrections");
    lens.or_insert_with(|| "camera".into());
    let with = |global: &Adjust| Recipe {
        global: global.clone(),
        ..base.clone()
    };
    let mut failed = None;
    let apart = |global: &Adjust| match draw(&with(global)) {
        Ok(img) => fit::distance(&img, &target),
        Err(e) => {
            failed.get_or_insert(e);
            f64::INFINITY
        }
    };
    let (mut global, _) = fit::nearest(&base.global, apart);
    if let Some(e) = failed {
        return Err(e);
    }
    for (name, ..) in fit::SLIDERS {
        let v = fit::slot(&mut global, name);
        let per = if name == "exposure" { 100.0 } else { 1.0 };
        *v = (*v * per).round() / per;
    }
    Ok(with(&global))
}

/// `old` on today's rendering, its Basic sliders still to be found: the settings that mean
/// the same on both stay, and Temp keeps its strength.
fn carried(old: &Recipe) -> Recipe {
    let mut r = old.clone();
    r.global.process = None;
    r.global.temp *= TEMP;
    for l in &mut r.local {
        l.adjust.temp *= TEMP;
    }
    // What a Preset added comes off again by what it added.
    let presets = r.other.get_mut("presets").and_then(Value::as_array_mut);
    for value in presets.into_iter().flatten() {
        for side in ["before", "after"] {
            carry_temp(value.get_mut(side));
        }
    }
    r
}

/// The person's own Presets (their JSON, as saved) on today's rendering, where all but Temp
/// add what they added before.
pub(crate) fn presets(list: &mut Value) {
    for p in list.as_array_mut().into_iter().flatten() {
        carry_temp(p.get_mut("global"));
        let local = p.get_mut("local").and_then(Value::as_array_mut);
        for l in local.into_iter().flatten() {
            carry_temp(l.get_mut("adjust"));
        }
    }
}

fn carry_temp(sliders: Option<&mut Value>) {
    if let Some(temp) = sliders.and_then(|s| s.get_mut("temp")) {
        *temp = temp.as_f64().map_or(Value::Null, |t| (t * TEMP).into());
    }
}
