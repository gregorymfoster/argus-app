//! **Prescription** (GLOSSARY): the few techniques a Photo calls for, each with the reading
//! that calls for it, a place to start and what to check after. An editor's judgment is
//! mostly knowing what to leave alone, so a technique with no reading behind it is not
//! prescribed: the chosen style or the person has to ask for it.
//!
//! Pure: it reads measurements ([`Facts`]) gathered by the tool layer (read_light) and never
//! renders. The table it follows is the craft map Greg approved (2027-01-01, "Build all of
//! them"): https://claude.ai/artifact/7ZZg5cmk1iXLB9JLpVoSUr.

use crate::blemish::CLOSE_FACE;
use crate::light_read::Reading;
use crate::quiet::Distraction;
use serde::Serialize;
use serde_json::{json, Value};

/// What is known about one Photo and its current edit.
#[derive(Debug, Clone, Default)]
pub struct Facts<'a> {
    pub reading: Option<&'a Reading>,
    pub iso: Option<u32>,
    /// Number of faces, and the widest one's width as a share of the frame's width.
    pub faces: usize,
    pub face_width: Option<f32>,
    /// Shares of the frame (0..1) that are people and sky.
    pub people: f32,
    pub sky: f32,
    /// How far the scene reaches: the depth map's spread between its 10th and 90th
    /// percentiles (0..1), when there is one.
    pub depth_spread: Option<f32>,
    /// The turn Auto straighten proposes, in degrees.
    pub turn: Option<f64>,
    /// How far parallel verticals converge (Upright), in degrees between the frame's sides.
    pub keystone: Option<f64>,
    pub distractions: &'a [Distraction],
    /// Settings already on the edit, so what is done isn't prescribed again.
    pub set: Option<&'a crate::recipe::Adjust>,
}

/// One technique the Photo calls for.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Prescription {
    /// The technique, as the craft map names it.
    pub technique: &'static str,
    /// The reading that calls for it, in plain words.
    pub why: String,
    /// Where to start: slider values, a Mask with its sliders, or a tool to call.
    pub start: Value,
    /// What to look at afterwards.
    pub check: &'static str,
}

/// ISO at which Denoise comes first.
const NOISY_ISO: u32 = 3200;
/// ISO from which a dark frame is a dim room rather than shade.
const DIM_ISO: u32 = 800;

fn is_set(f: &Facts, key: &str) -> bool {
    f.set.is_some_and(|a| a.more(key) != 0.0)
}

/// The techniques `f` calls for, most important first.
pub fn prescribe(f: &Facts) -> Vec<Prescription> {
    let mut out = Vec::new();
    let mut add = |technique, why: String, start: Value, check| {
        out.push(Prescription {
            technique,
            why,
            start,
            check,
        })
    };
    if let Some(iso) = f.iso.filter(|&i| i >= NOISY_ISO) {
        // Argus denoises RAWs by itself unless the edit set Denoise: only a low one is news.
        let low = f
            .set
            .is_some_and(|a| a.other.contains_key("denoise") && a.more("denoise") < 40.0);
        if low {
            add(
                "denoise",
                format!("shot at ISO {iso} with Denoise low: clean the noise before anything adds contrast"),
                json!({ "denoise": if iso >= 8000 { 70 } else { 50 } }),
                "shadows and skin at 100%: grain kept, no plastic skin",
            );
        }
    }
    if let Some(t) = f.turn.filter(|t| t.abs() >= 0.3) {
        add(
            "straighten",
            format!("the horizon or verticals lean {:.1} degrees", t.abs()),
            json!({ "crop": { "angle": (t * 10.0).round() / 10.0 } }),
            "the horizon and door frames look level; nothing important cut at the edges",
        );
    }
    // Past 8 degrees on Greg's edits the lines were misread (or the lean was the picture).
    if let Some(k) = f.keystone.filter(|k| (1.5..=8.0).contains(&k.abs())) {
        add(
            "upright",
            format!(
                "verticals converge by {:.1} degrees, so buildings or walls lean in",
                k.abs()
            ),
            // Most of it: a trace of convergence keeps a tall building looking tall.
            json!({ "upright": round1((k * 0.8).clamp(-15.0, 15.0)) }),
            "walls stand straight; people near the edges aren't stretched",
        );
    }
    if let Some(r) = f.reading {
        // A rival the size of a window or lamp is what a falloff darkens; one covering a
        // quarter of the frame or its middle is the scene's own light (sky, a lit room).
        // Smaller than 3% is a lamp or a bulb: Quiet or Highlights, not a falloff.
        let rival = r
            .rivals
            .iter()
            .find(|v| (3.0..25.0).contains(&v.covers) && v.place != "middle");
        if let Some(v) = rival {
            add(
                "falloff",
                format!(
                    "an area at the {} ({}% of the frame) is brighter than every face",
                    v.place, v.covers
                ),
                {
                    let (ex, ey) = edge_point(v.x + v.w / 2.0, v.y + v.h / 2.0);
                    // Fade out 60% of the way to the middle, so the far side keeps its light.
                    let to = |e: f64| e + (0.5 - e) * 0.6;
                    json!({ "mask": { "kind": "linear", "from": { "x": ex, "y": ey },
                        "to": { "x": round2(to(ex)), "y": round2(to(ey)) } },
                        "adjust": { "exposure": -0.5, "highlights": -30 } })
                },
                "the brightest face leads again; the darkening crosses people and walls alike",
            );
        }
    }
    let loud: Vec<&Distraction> = f.distractions.iter().filter(|d| d.pull >= 0.35).collect();
    if !loud.is_empty() && !is_set(f, "quiet") {
        let mut names: Vec<String> = Vec::new();
        for d in &loud {
            let name = format!("{} thing at the {}", d.why, d.place);
            if names.len() < 4 && !names.contains(&name) {
                names.push(name);
            }
        }
        add(
            "quiet",
            format!("pulls the eye from the subject: {}", names.join("; ")),
            json!({ "quiet": if loud.len() >= 3 { 60 } else { 40 } }),
            "each named thing is calmer and nothing around it went grey; small ones can go with Remove instead",
        );
    }
    let close = f.face_width.is_some_and(|w| w >= CLOSE_FACE);
    if close {
        // The blemish finder reads at full detail, so it is a step to take, not a reading.
        let start =
            json!({ "evenLight": 30, "eyes": 15, "underEye": 25, "then": "find_blemishes" });
        add(
            "portrait retouch",
            format!(
                "a face fills {:.0}% of the frame's width: skin and eyes show at this size",
                f.face_width.unwrap_or(0.0) * 100.0
            ),
            start,
            "pores and fine lines kept at 100%; moles and freckles untouched",
        );
    }
    if f.faces > 0 {
        // Dim means a dark frame shot at a high ISO (a party, a bar); a dark frame at a low
        // ISO is shade in daylight, where deep pools would turn the day to night.
        let dim = f.reading.is_some_and(|r| r.middle < 45.0) && f.iso.is_none_or(|i| i >= DIM_ISO);
        // In a crowd with no face close, the place is the subject: light faces, no pools.
        let crowd = f.faces >= 4 && !close;
        if !is_set(f, "lightPools") && !is_set(f, "faceLight") {
            let mut start = if crowd {
                json!({ "faceLight": 30 })
            } else {
                json!({ "lightPools": if dim { 60 } else { 30 }, "faceLight": 40 })
            };
            if f.faces >= 2 {
                start["skinMatch"] = json!(50);
            }
            add(
                "light on people",
                format!(
                    "{} face{} in {} light",
                    f.faces,
                    if f.faces == 1 { "" } else { "s" },
                    if dim { "dim" } else { "open" }
                ),
                start,
                "faces lead without a lit halo or an outline",
            );
        }
    }
    if let Some(r) = f.reading {
        // Backlight: the frame is full of bright light behind faces that sit low.
        let faces_low = r.faces.iter().any(|fl| fl.above_middle < 5.0);
        if f.faces > 0 && faces_low && r.very_bright >= 12.0 && !is_set(f, "glow") {
            add(
                "glow",
                format!(
                    "backlit: {:.0}% of the frame is near white behind the faces",
                    r.very_bright
                ),
                json!({ "glow": 20, "highlights": -20 }),
                "blacks stay black enough; hair edges bloom softly, not milky",
            );
        }
        if f.faces == 0 && r.spread < 38.0 {
            add(
                "shape",
                format!(
                    "flat light: tones spread only {:.0} L* between dark and bright",
                    r.spread
                ),
                json!({ "contrast": 12, "clarity": 8, "then": "dodge and burn the subject in Deep mode" }),
                "the subject leads; no crushed blacks",
            );
        }
    }
    if let Some(d) = f.depth_spread {
        if d >= 0.45 && f.faces == 0 && f.people < 0.1 {
            add(
                "depth",
                format!(
                    "the scene runs deep ({:.0}% of the depth range) with little in front",
                    d * 100.0
                ),
                json!({ "mask": { "kind": "depth", "lo": 0, "hi": 0.35 },
                    "adjust": { "dehaze": -10, "contrast": -10, "exposure": 0.1, "temp": -4 } }),
                "far layers recede; near layers keep their bite; no halo on the skyline",
            );
        }
    }
    if f.sky >= 0.2 {
        if let Some(r) = f.reading.filter(|r| r.brightest >= 92.0) {
            add(
                "sky",
                format!(
                    "a bright sky covers {:.0}% of the frame (brightest L* {:.0})",
                    f.sky * 100.0,
                    r.brightest
                ),
                json!({ "mask": { "kind": "sky" }, "adjust": { "highlights": -40, "exposure": -0.3 } }),
                "no dark halo along the horizon or round trees",
            );
        }
    }
    out
}

/// The point on the frame's edge nearest (x, y): where a falloff starts.
fn edge_point(x: f64, y: f64) -> (f64, f64) {
    let d = [(x, 0.0), (1.0 - x, 1.0), (y, 2.0), (1.0 - y, 3.0)];
    let side = d
        .iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|p| p.1)
        .unwrap_or(0.0);
    let (ex, ey) = match side as u8 {
        0 => (0.0, y),
        1 => (1.0, y),
        2 => (x, 0.0),
        _ => (x, 1.0),
    };
    (round2(ex), round2(ey))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(p: &[Prescription]) -> Vec<&'static str> {
        p.iter().map(|p| p.technique).collect()
    }

    #[test]
    fn nothing_is_prescribed_without_a_reading_behind_it() {
        assert!(prescribe(&Facts::default()).is_empty());
    }

    #[test]
    fn a_noisy_tilted_landscape_gets_denoise_straighten_and_depth() {
        let off: crate::recipe::Adjust = serde_json::from_value(json!({ "denoise": 0 })).unwrap();
        let f = Facts {
            set: Some(&off),
            iso: Some(6400),
            turn: Some(-1.2),
            depth_spread: Some(0.7),
            sky: 0.1,
            ..Default::default()
        };
        let p = prescribe(&f);
        assert_eq!(names(&p), ["denoise", "straighten", "depth"]);
        assert_eq!(p[1].start["crop"]["angle"], -1.2);
        assert_eq!(p[2].start["mask"]["kind"], "depth");
    }

    #[test]
    fn a_close_portrait_gets_retouch_and_light_but_not_depth() {
        let f = Facts {
            faces: 1,
            face_width: Some(0.2),
            people: 0.5,
            depth_spread: Some(0.8),
            ..Default::default()
        };
        assert_eq!(
            names(&prescribe(&f)),
            ["portrait retouch", "light on people"]
        );
    }

    #[test]
    fn what_is_already_set_is_not_prescribed_again() {
        let set: crate::recipe::Adjust =
            serde_json::from_value(json!({ "quiet": 40, "lightPools": 50 })).unwrap();
        let d = [Distraction {
            x: 0.9,
            y: 0.1,
            place: "top-right corner".into(),
            why: "bright",
            pull: 1.0,
        }];
        let f = Facts {
            faces: 2,
            distractions: &d,
            set: Some(&set),
            ..Default::default()
        };
        assert!(prescribe(&f).is_empty());
        let f = Facts { set: None, ..f };
        let p = prescribe(&f);
        assert_eq!(names(&p), ["quiet", "light on people"]);
        assert!(
            p[0].why.contains("bright thing at the top-right corner"),
            "{}",
            p[0].why
        );
        assert_eq!(p[1].start["skinMatch"], 50);
    }

    #[test]
    fn upright_takes_out_most_of_a_keystone_it_trusts() {
        let f = |k| Facts {
            keystone: Some(k),
            ..Default::default()
        };
        assert_eq!(prescribe(&f(-4.6))[0].start, json!({ "upright": -3.7 }));
        assert!(prescribe(&f(1.0)).is_empty(), "too little to notice");
        assert!(prescribe(&f(-10.2)).is_empty(), "more likely a misread");
    }

    #[test]
    fn a_crowd_in_daylight_shade_gets_face_light_but_no_pools() {
        let r = Reading {
            middle: 28.0,
            spread: 60.0,
            ..Default::default()
        };
        let f = Facts {
            reading: Some(&r),
            faces: 5,
            face_width: Some(0.04),
            iso: Some(100),
            ..Default::default()
        };
        let p = prescribe(&f);
        assert_eq!(p[0].start, json!({ "faceLight": 30, "skinMatch": 50 }));
        let f = Facts { faces: 2, ..f };
        assert_eq!(
            prescribe(&f)[0].start["lightPools"],
            30,
            "shade is not a dim room"
        );
        let f = Facts {
            iso: Some(6400),
            ..f
        };
        assert_eq!(prescribe(&f)[0].start["lightPools"], 60);
    }

    #[test]
    fn only_a_lamp_sized_rival_at_the_side_gets_a_falloff() {
        let rival = |covers: f64, place: &str| crate::light_read::Rival {
            x: 0.8,
            y: 0.0,
            w: 0.2,
            h: 0.2,
            covers,
            light: 95.0,
            beyond_face: 10.0,
            place: place.into(),
        };
        let falloff = |v: crate::light_read::Rival| {
            let r = Reading {
                rivals: vec![v],
                spread: 60.0,
                ..Default::default()
            };
            let f = Facts {
                reading: Some(&r),
                faces: 1,
                ..Default::default()
            };
            names(&prescribe(&f)).contains(&"falloff")
        };
        assert!(falloff(rival(8.0, "top right")));
        assert!(
            !falloff(rival(45.0, "top right")),
            "a sky is the scene's light"
        );
        assert!(
            !falloff(rival(8.0, "middle")),
            "darkening from an edge can't reach the middle"
        );
    }

    #[test]
    fn a_falloff_starts_at_the_edge_nearest_the_rival() {
        assert_eq!(edge_point(0.9, 0.5), (1.0, 0.5));
        assert_eq!(edge_point(0.4, 0.05), (0.4, 0.0));
    }
}
