//! Rules: what AI apps (Claude, ChatGPT and other MCP clients) must keep to in this Library,
//! whichever one is driving. The person sets them, in Settings or with `argus rules`; a tool
//! can read them but not change them. Argus enforces them where the work happens, so no
//! prompt has to remember them: a [`Library`] opened for an AI app holds the Rules
//! ([`Library::hold_to_rules`]) and refuses an edit that breaks one. The person's own edits
//! and Argus's own never meet them.

use super::{BriefKind, Library, PhotoId};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const KEY: &str = "ai.rules";
/// The longest a file may be made to be: past this an enlarged JPEG is only bigger.
const MAX_EDGE: usize = 16_384;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    /// Lens Blur stays as the person left it: an AI app can't add it or turn it up.
    pub no_added_blur: bool,
    /// Every exported file is at least this long on its long edge, enlarged if need be.
    pub min_long_edge: Option<usize>,
    /// A Draft is saved only once `inspect_edit` has looked at it as it is.
    pub inspect_first: bool,
    /// In a Brief, nothing is saved until the person has chosen a style.
    pub ask_style: bool,
}

impl Default for Rules {
    /// **Proposed** (2026-12-30): all but the size, which depends on where files go, are on.
    fn default() -> Self {
        Self {
            no_added_blur: true,
            min_long_edge: None,
            inspect_first: true,
            ask_style: true,
        }
    }
}

/// How each refusal starts, so [`Rules::refusal`] can say it in the person's words.
const SMALL: &str = "The person's Rule in Argus: exports are at least";
const BLUR: &str = "the person's Rule in Argus is no added background blur";
const UNSEEN: &str = "The person's Rule in Argus: look at every edit at 100% first";
const STYLE: &str = "The person's Rule in Argus: they choose the style first";

impl Rules {
    /// What a Rule turned down, for the person watching. `None` when `e` isn't a Rule's.
    pub(crate) fn refusal(e: &Error) -> Option<&'static str> {
        [
            (BLUR, "Argus turned down a background blur"),
            (SMALL, "Argus turned down a smaller Export"),
            (UNSEEN, "Argus asked for a look at 100% before saving"),
            (STYLE, "Argus held the edits until you choose a style"),
        ]
        .into_iter()
        .find_map(|(rule, said)| e.0.contains(rule).then_some(said))
    }

    /// Put the smallest export size into `settings` (`export_photos`' own arguments). A
    /// smaller size is refused unless `allow_small` says the person asked for it.
    pub(crate) fn hold_export(&self, settings: &mut Value) -> Result<()> {
        let Some(map) = settings.as_object_mut() else {
            return Ok(());
        };
        let small = map.remove("allow_small") == Some(json!(true));
        let Some(least) = self.min_long_edge else {
            return Ok(());
        };
        if small || map.get("format") == Some(&json!("original")) {
            return Ok(());
        }
        let has = |key: &str| map.get(key).is_some_and(|v| !v.is_null());
        let shorter = map
            .get("long_edge")
            .and_then(Value::as_u64)
            .is_some_and(|e| (e as usize) < least);
        if shorter || has("short_edge") || has("megapixels") {
            return Err(Error(format!(
                "{SMALL} {least} px on the long edge. Leave the size out, or pass allow_small true if they asked for this smaller size."
            )));
        }
        let own = map.get("min_long_edge").and_then(Value::as_u64);
        map.insert(
            "min_long_edge".into(),
            json!(own.map_or(least, |o| least.max(o as usize))),
        );
        Ok(())
    }
}

impl Library {
    /// The Rules for AI apps in this Library.
    pub fn rules(&self) -> Result<Rules> {
        Ok(self
            .setting(KEY)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    /// Change the Rules. Only for the person: no tool reaches this.
    pub fn set_rules(&self, rules: &Rules) -> Result<()> {
        if let Some(e) = rules.min_long_edge {
            if !(1024..=MAX_EDGE).contains(&e) {
                return Err(Error(format!(
                    "The smallest export size is between 1024 and {MAX_EDGE} px."
                )));
            }
        }
        self.set_setting(KEY, &json!(rules))
    }

    /// Hold this handle to the Rules: an AI app is behind it.
    pub(crate) fn hold_to_rules(&mut self) -> Result<Rules> {
        let rules = self.rules()?;
        self.rules = Some(rules.clone());
        Ok(rules)
    }

    /// Refuse `recipe` for `photo` when it has more Lens Blur than the saved edit and an AI
    /// app is asking.
    pub(super) fn check_blur(&self, photo: PhotoId, recipe: &Value) -> Result<()> {
        if !self.rules.as_ref().is_some_and(|r| r.no_added_blur) {
            return Ok(());
        }
        let blur = |v: &Value| v["lensBlur"]["amount"].as_f64().unwrap_or(0.0);
        let now = blur(&self.current_recipe(photo)?.to_value());
        if blur(recipe) > now {
            return Err(Error(format!(
                "Photo {photo}: {BLUR}. Leave lensBlur.amount at {now}. Only they can change that, in Settings › AI apps."
            )));
        }
        Ok(())
    }

    /// Refuse to save an edit in a Brief before the person has chosen a style, when an AI app
    /// is asking.
    pub(super) fn check_style(&self, photo: PhotoId) -> Result<()> {
        if !self.rules.as_ref().is_some_and(|r| r.ask_style) {
            return Ok(());
        }
        let Some(b) = self.open_brief()? else {
            return Ok(());
        };
        if b.kind == BriefKind::Custom
            || !b.photo_ids.contains(&photo)
            || self.chosen_style(b.id)?.is_some()
        {
            return Ok(());
        }
        let next = match self.open_ask()? {
            Some(a) => format!(
                "They have yours in front of them and haven't answered: call read_answer with ask_id {}, and save once they choose.",
                a.id
            ),
            None => "save_draft a few distinct ones on about 3 of these Photos, ask_person to choose, and save once they have.".into(),
        };
        Err(Error(format!("Nothing was saved. {STYLE}. {next}")))
    }

    /// Refuse to save Drafts nobody has looked at, when an AI app is asking.
    pub(super) fn check_inspected(&self, drafts: &[super::Draft]) -> Result<()> {
        if !self.rules.as_ref().is_some_and(|r| r.inspect_first) {
            return Ok(());
        }
        let unseen: Vec<PhotoId> = drafts
            .iter()
            .filter(|d| !d.inspected)
            .map(|d| d.photo_id)
            .collect();
        if unseen.is_empty() {
            return Ok(());
        }
        Err(Error(format!(
            "Nothing was saved. {UNSEEN}. inspect_edit hasn't seen the Drafts on Photos {unseen:?} as they are now. Pass it these photo_ids and the Draft as edit, fix what it shows, then commit again."
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(least: Option<usize>, mut settings: Value) -> Result<Value> {
        Rules {
            min_long_edge: least,
            ..Default::default()
        }
        .hold_export(&mut settings)?;
        Ok(settings)
    }

    #[test]
    fn an_export_gets_the_smallest_size_and_a_smaller_one_needs_a_word_from_the_person() {
        let least = Some(8000);
        assert_eq!(
            held(least, json!({ "folder": "/x" })).unwrap(),
            json!({ "folder": "/x", "min_long_edge": 8000 })
        );
        for size in [
            json!({ "long_edge": 2048 }),
            json!({ "short_edge": 1080 }),
            json!({ "megapixels": 12 }),
        ] {
            assert!(held(least, size.clone()).unwrap_err().0.contains("8000"));
            let mut asked = size.clone();
            asked["allow_small"] = json!(true);
            assert_eq!(held(least, asked).unwrap(), size);
        }
        assert_eq!(
            held(least, json!({ "long_edge": 9000 })).unwrap()["min_long_edge"],
            8000
        );
        let original = json!({ "format": "original" });
        assert_eq!(held(least, original.clone()).unwrap(), original);
    }

    #[test]
    fn without_a_smallest_size_an_export_is_left_alone() {
        assert_eq!(
            held(None, json!({ "long_edge": 1080, "allow_small": true })).unwrap(),
            json!({ "long_edge": 1080 })
        );
    }
}
