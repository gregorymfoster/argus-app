//! `argus speed`: how fast Argus is on real camera files, per Photo, and what that means for
//! a card of a few hundred 61 MP RAWs. Compares against `bench/speed-baseline.json` (one
//! entry per machine) so a slowdown shows up; `--save` records the current numbers.

use argus_engine::compute::Compute;
use argus_engine::library::{ImportOptions, Library, PhotoFilter};
use argus_engine::tools::Tools;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::ms;

type BoxError = Box<dyn std::error::Error>;

/// Greg's test card from his A7R V (2026-10-18): 266 RAWs.
const CARD_PHOTOS: f64 = 266.0;
/// A metric this much slower than its baseline is a regression.
const TOLERANCE: f64 = 1.3;

fn round(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// The machine a baseline belongs to: timings only compare on the same kind of box.
fn machine() -> String {
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    format!(
        "{}-{}-{cores}cores",
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

pub fn run(folders: &[PathBuf], baseline: &Path, save: bool) -> Result<bool, BoxError> {
    let mut raws = Vec::new();
    for f in folders {
        for e in std::fs::read_dir(f)?.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")) {
                raws.push(p.canonicalize()?);
            }
        }
    }
    raws.sort();
    if raws.is_empty() {
        return Err(
            "no .ARW files in the given folders (see CLAUDE.md for fetching samples)".into(),
        );
    }
    let n = raws.len() as f64;
    let mut m = Map::new();

    // Decode alone, per camera.
    let mut decode = Map::new();
    for p in &raws {
        let t = Instant::now();
        let raw = argus_engine::decode(p)?;
        let e = decode.entry(raw.model.clone()).or_insert(json!([]));
        e.as_array_mut().unwrap().push(json!(ms(t)));
    }
    let shot_on = |v: &Value| json!(v.as_array().map_or(0, Vec::len));
    m.insert(
        "raws".into(),
        decode
            .iter()
            .map(|(k, v)| (k.clone(), shot_on(v)))
            .collect(),
    );
    for (model, v) in &decode {
        let v: Vec<f64> = v
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        m.insert(
            format!("decode_ms[{model}]"),
            json!(round(v.iter().sum::<f64>() / v.len() as f64)),
        );
    }

    // Import (hash, metadata and the camera's preview, as the grid first sees them), then
    // Argus's own previews at Full and at Gentle (what runs while Greg works). Each level
    // gets a fresh Library so both start from camera previews.
    let card = tempfile::tempdir()?;
    for p in &raws {
        std::os::unix::fs::symlink(p, card.path().join(p.file_name().unwrap()))?;
    }
    let mut lib_dir = None;
    for (name, compute) in [("gentle", Compute::Gentle), ("full", Compute::Full)] {
        let dir = tempfile::tempdir()?;
        let mut lib = Library::open(dir.path())?;
        let t = Instant::now();
        let report = lib.import(card.path(), &ImportOptions::default())?;
        let shoot = report.shoot_id.ok_or("nothing imported")?;
        if name == "full" {
            m.insert("import_ms_per_photo".into(), json!(round(ms(t) / n)));
        }
        let t = Instant::now();
        let r = lib.render_previews(Some(shoot), compute, &|_, _| {})?;
        if r.rendered != raws.len() {
            return Err(format!("rendered {} of {} previews", r.rendered, raws.len()).into());
        }
        m.insert(
            format!("previews_ms_per_photo[{name}]"),
            json!(round(ms(t) / n)),
        );
        lib_dir = Some(dir);
    }
    let lib_dir = lib_dir.unwrap();

    // Edit: opening a Photo renders it from the RAW; each slider change after re-renders.
    let tools = Tools::new(lib_dir.path());
    let photos = Library::open(lib_dir.path())?.list_photos(&PhotoFilter::default())?;
    let (mut open, mut slide) = (Vec::new(), Vec::new());
    for p in &photos {
        let call = |exposure: f64| -> Result<f64, BoxError> {
            let t = Instant::now();
            tools.call(
                "render_photo",
                json!({ "photo_id": p.id, "long_edge": 1536,
                        "recipe": { "global": { "exposure": exposure } } }),
            )?;
            Ok(ms(t))
        };
        open.push(call(0.0)?);
        for e in [0.2, 0.4, 0.6] {
            slide.push(call(e)?);
        }
    }
    let mean = |v: &[f64]| round(v.iter().sum::<f64>() / v.len() as f64);
    m.insert("edit_open_ms".into(), json!(mean(&open)));
    m.insert("edit_slider_ms".into(), json!(mean(&slide)));

    // Export: a full-size JPEG at the Recommended preset, and a 2048 px one (Greg 2026-11-02:
    // "exports should be super efficient and fast"). One Photo per call, as the app does.
    let out = tempfile::tempdir()?;
    for (key, size) in [("full", json!({})), ("2048", json!({ "long_edge": 2048 }))] {
        let mut took = Vec::new();
        for p in &photos {
            let mut args = json!({ "photo_ids": [p.id], "folder": out.path(), "quality": 85,
                                   "shoot_folder": false, "record": false, "learn": false });
            args.as_object_mut()
                .unwrap()
                .extend(size.as_object().unwrap().clone());
            let t = Instant::now();
            tools.call("export_photos", args)?;
            took.push(ms(t));
        }
        m.insert(format!("export_ms_per_photo[{key}]"), json!(mean(&took)));
    }

    // Grid: what each tile's preview costs to load.
    let bytes: u64 = photos
        .iter()
        .filter_map(|p| std::fs::metadata(&p.preview).ok())
        .map(|md| md.len())
        .sum();
    m.insert(
        "preview_kb".into(),
        json!(round(bytes as f64 / 1024.0 / photos.len() as f64)),
    );

    let get = |k: &str| m[k].as_f64().unwrap_or(0.0);
    let card = json!({
        "photos": CARD_PHOTOS,
        "import_s": round(get("import_ms_per_photo") * CARD_PHOTOS / 1000.0),
        "previews_full_s": round(get("previews_ms_per_photo[full]") * CARD_PHOTOS / 1000.0),
        "previews_gentle_s": round(get("previews_ms_per_photo[gentle]") * CARD_PHOTOS / 1000.0),
    });

    let machine = machine();
    let mut all: Map<String, Value> = std::fs::read_to_string(baseline)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let found = match all.get(&machine) {
        Some(Value::Object(base)) => regressions(base, &m),
        _ => Ok(vec![]),
    };
    let out = json!({
        "machine": machine,
        "metrics": m,
        "card_estimate": card,
        "baseline": all.contains_key(&machine),
        "regressions": found.as_deref().unwrap_or_default(),
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    if save {
        all.insert(machine, Value::Object(m));
        std::fs::write(baseline, serde_json::to_string_pretty(&all)? + "\n")?;
        return Ok(true);
    }
    Ok(found?.is_empty())
}

/// The timings that got slower than the baseline. An error when it was timed on other RAWs:
/// a few of them can't fill many cores and cameras differ, so the numbers don't compare (on
/// 2026-12-31 three RAWs against a baseline of more read as previews at half the speed).
fn regressions(base: &Map<String, Value>, now: &Map<String, Value>) -> Result<Vec<Value>, String> {
    if base.get("raws") != now.get("raws") {
        let raws = |m: &Map<String, Value>| m.get("raws").map_or("others".into(), Value::to_string);
        return Err(format!(
            "this machine's baseline was timed on other RAWs ({}, now {}). Run it on those, or record these with --save",
            raws(base),
            raws(now)
        ));
    }
    // Only timings regress; sizes are informational.
    let timing = |k: &str| k.ends_with("_ms") || k.contains("_ms[") || k.contains("_ms_");
    Ok(now
        .iter()
        .filter_map(|(k, v)| Some((k, v.as_f64()?, base.get(k)?.as_f64()?)))
        .filter(|(k, now, was)| timing(k) && *now > was * TOLERANCE && now - was > 5.0)
        .map(|(k, now, was)| json!({ "metric": k, "baseline": was, "now": now }))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timed(raws: u32, open: f64) -> Map<String, Value> {
        let m = json!({ "raws": { "ILCE-7RM5": raws }, "edit_open_ms": open, "preview_kb": open });
        m.as_object().unwrap().clone()
    }

    #[test]
    fn only_the_same_raws_compare() {
        let slower = regressions(&timed(3, 20.0), &timed(3, 40.0)).unwrap();
        assert_eq!(slower.len(), 1, "the timing, not the size: {slower:?}");
        assert!(regressions(&timed(3, 20.0), &timed(3, 24.0))
            .unwrap()
            .is_empty());
        assert!(regressions(&timed(9, 20.0), &timed(3, 40.0)).is_err());
        let mut old = timed(3, 20.0);
        old.remove("raws");
        assert!(regressions(&old, &timed(3, 20.0)).is_err());
    }
}
