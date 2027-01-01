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
    /// A Draft where `inspect_edit` found a person who looks cut out of the room isn't saved.
    pub no_cut_outs: bool,
    /// In a Brief, nothing is saved until the person has chosen a style.
    pub ask_style: bool,
    /// Every Draft has a Plan: what leads, where the light comes from, what goes quiet.
    pub plan_first: bool,
    /// In a Brief, more than a few Photos are saved only once the person has seen a few
    /// finished ones and said yes.
    pub samples_first: bool,
    /// A Draft is saved only once a second AI, shown the edit fresh with a 100% close up,
    /// said keep (`review_edits`).
    pub fresh_review: bool,
}

impl Default for Rules {
    /// All but the size, which depends on where files go, are on (**Proposed**, 2026-12-30;
    /// `no_cut_outs` is Greg's, 2027-01-01: "save this rule so we don't make this same error
    /// again", "into Argus itself ideally"; `plan_first` and `samples_first` came with his
    /// "Do all of them", 2027-01-01, to the plan that proposed them).
    fn default() -> Self {
        Self {
            no_added_blur: true,
            min_long_edge: None,
            inspect_first: true,
            no_cut_outs: true,
            ask_style: true,
            plan_first: true,
            samples_first: true,
            // Off until it earns trust on more Shoots (**Proposed**, 2027-01-01): it agreed
            // with Greg on 8 of 8 with close ups, on one Shoot.
            fresh_review: false,
        }
    }
}

/// How each refusal starts, so [`Rules::refusal`] can say it in the person's words.
const SMALL: &str = "The person's Rule in Argus: exports are at least";
const BLUR: &str = "the person's Rule in Argus is no added background blur";
const UNSEEN: &str = "The person's Rule in Argus: look at every edit at 100% first";
const CUT_OUT: &str = "The person's Rule in Argus: nobody looks cut out of the picture";
const STYLE: &str = "The person's Rule in Argus: they choose the style first";
const PLAN: &str = "The person's Rule in Argus: plan each edit before touching a slider";
const SAMPLES: &str = "The person's Rule in Argus: they see a few finished Photos first";
const FRESH: &str = "The person's Rule in Argus: a second AI looks at every edit fresh";
/// How many Photos of a Brief can be saved before the person has said yes to finished ones.
pub const SAMPLE_PHOTOS: usize = 5;

impl Rules {
    /// What a Rule turned down, for the person watching. `None` when `e` isn't a Rule's.
    pub(crate) fn refusal(e: &Error) -> Option<&'static str> {
        [
            (BLUR, "Argus turned down a background blur"),
            (SMALL, "Argus turned down a smaller Export"),
            (UNSEEN, "Argus asked for a look at 100% before saving"),
            (
                CUT_OUT,
                "Argus turned down an edit that left an outline around someone",
            ),
            (STYLE, "Argus held the edits until you choose a style"),
            (PLAN, "Argus asked for a plan before editing"),
            (
                SAMPLES,
                "Argus held the edits until you see a few finished ones",
            ),
            (FRESH, "Argus asked for a second look before saving"),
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

    /// Refuse a Draft without a Plan, when an AI app is asking: one given now, or the one
    /// this Draft was made to before.
    pub(super) fn check_plan(
        &self,
        photo: PhotoId,
        name: &str,
        plan: Option<&super::Plan>,
    ) -> Result<()> {
        if plan.is_some() || !self.rules.as_ref().is_some_and(|r| r.plan_first) {
            return Ok(());
        }
        let had = self
            .drafts(Some(photo), None)?
            .into_iter()
            .any(|d| d.name == name && d.plan.is_some());
        if had {
            return Ok(());
        }
        Err(Error(format!(
            "Photo {photo}: nothing was saved. {PLAN}. Look at it first (read_light measures what its light does), then pass plan in save_draft: leads (what the eye lands on), light_from (where the light comes from), quiet (what must go quiet; a list), feel, and middle (how dark the frame sits, L* 5-80) if you know it. Photos that share one look can share one plan; a hero gets its own in plans, keyed by photo id."
        )))
    }

    /// Refuse to save more than [`SAMPLE_PHOTOS`] Photos of a Brief before the person has
    /// seen finished ones and said yes, when an AI app is asking.
    pub(super) fn check_samples(&self, photos: &[PhotoId]) -> Result<()> {
        if !self.rules.as_ref().is_some_and(|r| r.samples_first) {
            return Ok(());
        }
        let Some(b) = self.open_brief()? else {
            return Ok(());
        };
        // Counted with what the AI app already saved in this Brief, so five at a time
        // doesn't get round it.
        let mut mine: Vec<PhotoId> = photos
            .iter()
            .copied()
            .filter(|p| b.photo_ids.contains(p))
            .collect();
        for &p in &b.photo_ids {
            let saved = self
                .read_recipe(p)?
                .is_some_and(|r| r.author == super::Author::Ai && r.version > b.version_before(p));
            if saved && !mine.contains(&p) {
                mine.push(p);
            }
        }
        if mine.len() <= SAMPLE_PHOTOS || self.samples_approved(b.id)? {
            return Ok(());
        }
        let next = match self.open_ask()? {
            Some(a) => format!(
                "They have yours in front of them: call read_answer with ask_id {}, and save once they say yes.",
                a.id
            ),
            None => format!(
                "Save up to {SAMPLE_PHOTOS} finished ones now, or ask_person with one edit on 3 to {SAMPLE_PHOTOS} finished Photos, the hard ones among them, and save the rest once they say yes."
            ),
        };
        Err(Error(format!(
            "Nothing was saved. {SAMPLES}: that would make {} of this Brief's Photos saved, more than {SAMPLE_PHOTOS}. {next}",
            mine.len()
        )))
    }

    /// Refuse to save Drafts a fresh reviewer hasn't passed, when an AI app is asking.
    pub(super) fn check_reviewed(&self, drafts: &[super::Draft]) -> Result<()> {
        if !self.rules.as_ref().is_some_and(|r| r.fresh_review) {
            return Ok(());
        }
        let (mut unseen, mut redo) = (Vec::new(), Vec::new());
        for d in drafts {
            match self.review(d.photo_id, &d.recipe)? {
                None => unseen.push(d.photo_id),
                Some(r) if !r.keep() => redo.push(format!("Photo {}: {}", d.photo_id, r.fix)),
                Some(_) => {}
            }
        }
        if unseen.is_empty() && redo.is_empty() {
            return Ok(());
        }
        let mut why = Vec::new();
        if !unseen.is_empty() {
            why.push(format!(
                "review_edits hasn't seen the Drafts on Photos {unseen:?} as they are now"
            ));
        }
        if !redo.is_empty() {
            why.push(format!("it asked for another go on {}", redo.join("; ")));
        }
        Err(Error(format!(
            "Nothing was saved. {FRESH}. {}. Fix what it names, review_edits again, then commit.",
            why.join(", and ")
        )))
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

    /// Refuse to save Drafts whose last look found someone cut out of the picture, when an AI
    /// app is asking. A Draft nobody has looked at is [`Self::check_inspected`]'s.
    pub(super) fn check_cut_outs(&self, drafts: &[super::Draft]) -> Result<()> {
        if !self.rules.as_ref().is_some_and(|r| r.no_cut_outs) {
            return Ok(());
        }
        let mut cut = Vec::new();
        for d in drafts {
            let found = self.inspection(d.photo_id, &d.recipe)?.unwrap_or_default();
            let layers: Vec<&str> = found
                .as_array()
                .into_iter()
                .flatten()
                .filter(|f| f["kind"] == "cut_out")
                .filter_map(|f| f["local_id"].as_str())
                .collect();
            if !layers.is_empty() {
                cut.push(format!("Photo {} ({})", d.photo_id, layers.join(", ")));
            }
        }
        if cut.is_empty() {
            return Ok(());
        }
        Err(Error(format!(
            "Nothing was saved. {CUT_OUT}. These local adjustments light someone apart from what is beside them: {}. Set the mood with the whole frame's tone, and let light fall off across people and walls alike with wide linear or radial Masks; keep any edge at a person under about half a stop. Then inspect_edit and commit again.",
            cut.join("; ")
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
    fn plans_and_samples_are_on_by_default() {
        let r = Rules::default();
        assert!(r.plan_first && r.samples_first);
        // A Library saved before these Rules existed gets them on.
        let old: Rules = serde_json::from_value(json!({ "no_added_blur": false })).unwrap();
        assert!(old.plan_first && old.samples_first && !old.no_added_blur);
        assert!(
            !r.fresh_review,
            "a second AI review stays off until it earns trust"
        );
    }

    #[test]
    fn without_a_smallest_size_an_export_is_left_alone() {
        assert_eq!(
            held(None, json!({ "long_edge": 1080, "allow_small": true })).unwrap(),
            json!({ "long_edge": 1080 })
        );
    }
}
