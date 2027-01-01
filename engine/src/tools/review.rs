//! Fresh eyes: `review_edits` shows finished edits to a second AI that hasn't seen the work,
//! each as the whole frame and a 100% close up, and keeps its verdict per exact edit for the
//! `fresh_review` Rule. See `crate::critic`.

use super::drafts::{edit_named, faces_on};
use super::*;
use crate::board;
use crate::critic::{self, Review};
use crate::RgbImage;

/// Photos one call reviews: each is a full-size render, and the reviewer reads two pictures
/// of each, so more would pass an AI app's time limit for one call.
const MOST: usize = 4;

pub(super) fn specs() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "review_edits",
        description: "A second opinion from fresh eyes: another AI, told nothing of your plan, looks at each finished edit (the whole frame and a 100% close up of the main face and its edges) and says keep or redo, what reads as edited, and what to change. Argus keeps the verdict for that exact edit. Use it on the samples and the heroes before you show the person; fix what it names and review again. Takes a minute or two.",
        input_schema: json!({ "type": "object", "required": ["photo_ids", "edit"], "additionalProperties": false, "properties": {
            "photo_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1, "maxItems": MOST },
            "edit": { "type": "string", "description": "A Draft, or saved" } } }),
        read_only: false,
    }]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewEdits {
    photo_ids: Vec<PhotoId>,
    edit: String,
}

impl Tools {
    pub(super) fn call_review(
        &self,
        name: &str,
        args: Value,
        lib: Library,
        _batch: Option<BatchId>,
    ) -> Result<Vec<Part>> {
        match name {
            "review_edits" => self.review_edits(&lib, parse(args)?),
            other => Err(unknown_tool(other)),
        }
    }

    fn review_edits(&self, lib: &Library, a: ReviewEdits) -> Result<Vec<Part>> {
        if a.photo_ids.is_empty() || a.photo_ids.len() > MOST {
            return Err(Error(format!("review 1 to {MOST} Photos a call")));
        }
        let dir =
            tempfile::tempdir().map_err(|e| Error(format!("no room to lay out pictures: {e}")))?;
        // Blind names, so the reviewer can't guess which is which from a Photo id.
        let mut shown = Vec::new();
        for (i, &id) in a.photo_ids.iter().enumerate() {
            let photo = lib.find_photo(id)?;
            let r = edit_named(lib, &photo, &a.edit)?;
            let (full, _) = render::inspected(lib, &photo, &r, None)?;
            let faces = faces_on(lib, &photo, &r)?;
            let name = format!("R{:02}", i + 1);
            let near = critic::close_up(&full, &faces, (0.5, 0.4));
            let frame = board::shrink(&full, critic::FRAME_EDGE);
            write(dir.path(), &format!("{name}.jpg"), frame)?;
            write(dir.path(), &format!("{name}-closeup.jpg"), near)?;
            shown.push((name, id, r));
        }
        let names: Vec<String> = shown.iter().map(|(n, ..)| n.clone()).collect();
        let reply = self.reviewer.review(&critic::prompt(&names), dir.path())?;
        let reviews = critic::parse(&reply)?;
        let mut rows = Vec::new();
        for (name, id, r) in &shown {
            let Some(review) = reviews.iter().find(|v| &v.id == name) else {
                rows.push(json!({ "photo_id": id, "verdict": null, "error": "the reviewer skipped it; review it again" }));
                continue;
            };
            let review = Review {
                id: id.to_string(),
                ..review.clone()
            };
            lib.record_review(*id, r, &review)?;
            rows.push(json!({ "photo_id": id, "verdict": review.verdict,
                "reads_as_edited": review.reads_as_edited, "fix": review.fix }));
        }
        one(json!({ "edit": a.edit, "reviews": rows }))
    }
}

fn write(dir: &std::path::Path, name: &str, img: RgbImage) -> Result<()> {
    std::fs::write(dir.join(name), board::encode(img)?)
        .map_err(|e| Error(format!("couldn't lay out {name}: {e}")))
}
