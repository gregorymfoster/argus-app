//! Harness variants: a JSON file named by `ARGUS_VARIANT` (or `Tools::with_variant`) that swaps the AI's prompts, the
//! takes of a fresh Suggestion and the review rounds without a rebuild, so one binary can
//! run several experiments back to back (`bench/score.py --variant`, see
//! `docs/agents/experiments.md`). Every field is optional; what a file leaves out keeps the
//! built-in harness. Unset, nothing changes.

use crate::{Error, Result};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    /// A name for the run, shown in bench reports.
    pub name: Option<String>,
    /// Notes for whoever reads the run later: what this variant tries.
    pub notes: Option<String>,
    /// Replaces the fresh Suggestions system prompt (`{count}` is filled in).
    pub fresh: Option<String>,
    /// Replaces the review-round prompt (`{before}` is filled in).
    pub review: Option<String>,
    /// Replaces the settings reference appended to both.
    pub settings: Option<String>,
    /// Replaces the takes of a fresh Suggestion, in order.
    pub takes: Option<Vec<TakeSpec>>,
    /// Review rounds at every Compute level (ARGUS_REFINE_ROUNDS still wins).
    pub rounds: Option<usize>,
    /// The first take keeps Auto's Exposure and Highlights (default true).
    pub keep_brightness: Option<bool>,
    /// Takes start with the Adaptive layer of presence and Masks (default true).
    pub adaptive: Option<bool>,
    /// Replaces the style profile learned from the usage log: moves added to every fresh
    /// take after the model's settings, e.g. {"exposure": 0.3}. {} turns it off.
    pub style: Option<BTreeMap<String, f64>>,
    /// How many of the person's own edits of similar scenes a fresh Suggestion shows the
    /// model (`exemplars::DEFAULT` unless set; 0 turns them off).
    pub exemplars: Option<usize>,
    /// Long edge in pixels of the images a Suggestion shows the model (768 unless set):
    /// smaller images are fewer prompt tokens to read.
    pub see_edge: Option<u32>,
    /// Replaces the cull system prompt.
    pub cull: Option<String>,
    /// Who rates taste in a cull: "signals" (the model checks technical failures only) or
    /// "model" (the whole cull). Unset: "model" when `cull` is set, else "signals".
    pub cull_taste: Option<crate::cull::Taste>,
    /// Lets a thinking model (Qwen through Ollama) reason before it answers, in the cull,
    /// Suggestions and the Agent (ARGUS_OLLAMA_THINK=1 does the same for Suggestions and the
    /// Agent). Unset, the cull leaves it to Ollama and the rest don't think.
    pub think: Option<bool>,
    /// Overrides Auto's dials (crate::auto::Params); fields left out keep the built-in value.
    pub auto: Option<crate::auto::Params>,
    /// "Apply to the rest" leads with the Shoot match, the matched take worked out from the
    /// Shoot's hand edits without a model call (crate::shoot_match; default true).
    pub shoot_match: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeSpec {
    pub name: String,
    pub brief: String,
    /// Starting moves on top of Auto, in suggest.rs setting paths.
    #[serde(default)]
    pub start: BTreeMap<String, f64>,
}

/// The variant `ARGUS_VARIANT` names, or the built-in harness (the cull's; Suggestions go
/// through `Tools::variant`). A file that can't be read or
/// parsed is an error, so an experiment never silently runs the default.
pub fn current() -> Result<Variant> {
    match std::env::var("ARGUS_VARIANT") {
        Ok(path) if !path.is_empty() => load(&path),
        _ => Ok(Variant::default()),
    }
}

pub fn load(path: &str) -> Result<Variant> {
    let text =
        std::fs::read_to_string(path).map_err(|e| Error(format!("ARGUS_VARIANT {path}: {e}")))?;
    let v: Variant =
        serde_json::from_str(&text).map_err(|e| Error(format!("ARGUS_VARIANT {path}: {e}")))?;
    if v.takes.as_ref().is_some_and(|t| t.is_empty()) {
        return Err(Error(format!("ARGUS_VARIANT {path}: takes is empty")));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fields_are_refused() {
        // Removed when `tmp` drops, so the test leaves nothing in the per-user temp folder.
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("v.json");
        std::fs::write(&path, r#"{"name":"x","frsh":"typo"}"#).unwrap();
        assert!(load(path.to_str().unwrap()).is_err());
        std::fs::write(
            &path,
            r#"{"name":"x","takes":[{"name":"Natural","brief":"b","start":{"contrast":5}}]}"#,
        )
        .unwrap();
        let v = load(path.to_str().unwrap()).unwrap();
        assert_eq!(v.takes.unwrap()[0].start["contrast"], 5.0);
        // Auto's dials: the ones named change, the rest keep the built-in value; a typo fails.
        std::fs::write(&path, r#"{"auto":{"target_mean":0.5,"vibrance_max":9}}"#).unwrap();
        let a = load(path.to_str().unwrap()).unwrap().auto.unwrap();
        assert_eq!((a.target_mean, a.vibrance_max), (0.5, 9.0));
        assert_eq!(a.wb_temp, crate::auto::Params::default().wb_temp);
        std::fs::write(&path, r#"{"auto":{"target_maen":0.5}}"#).unwrap();
        assert!(load(path.to_str().unwrap()).is_err());
    }
}
