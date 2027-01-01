//! Fresh eyes: a second AI that hasn't seen the work reviews an edit before it is saved.
//! It gets no plan and no reasons, only the edited picture and a close up at 100%, and
//! the person's taste in `critic.md`. Its verdict is kept per exact edit, like an
//! inspection, and the `fresh_review` Rule can hold a Draft until it says keep.
//!
//! The close up matters. On the nine New Year's Eve edits Greg called cut out and their
//! corrected versions (2027-01-01), a blind reviewer given only the frame at 860 px agreed
//! with him on 6 of 18; given a 100% close up of a face and its edges as well, on 8 of 8.

use crate::edit_check::FaceBox;
use crate::{Error, Result, RgbImage};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the reviewer is told: the person's taste and the reply's form.
pub const PROMPT: &str = include_str!("critic.md");
/// Long edge of the whole frame it sees, and the most a close up shows, in pixels.
pub const FRAME_EDGE: usize = 1024;
pub const CLOSE_EDGE: usize = 1024;

/// One picture's review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub id: String,
    /// "keep" or "redo".
    pub verdict: String,
    #[serde(default)]
    pub reads_as_edited: Vec<String>,
    #[serde(default)]
    pub fix: String,
}

impl Review {
    pub fn keep(&self) -> bool {
        self.verdict == "keep"
    }
}

/// Who reviews: runs `prompt` in `dir`, where the pictures are, and returns its reply.
pub trait Reviewer: Send + Sync {
    fn review(&self, prompt: &str, dir: &Path) -> Result<String>;
}

/// Claude Code on this Mac (`claude -p`), on the person's own Claude plan: the same way
/// Argus's own cull reaches Claude, so no key and no bill (ADR 0006).
pub struct ClaudeCodeReviewer;

impl Reviewer for ClaudeCodeReviewer {
    fn review(&self, prompt: &str, dir: &Path) -> Result<String> {
        let v = crate::providers::ClaudeCode::from_env().run(prompt, dir, &[])?;
        Ok(v["result"].as_str().unwrap_or_default().to_string())
    }
}

/// The prompt for pictures `ids`, each `<id>.jpg` with `<id>-closeup.jpg` beside it.
pub fn prompt(ids: &[String]) -> String {
    let list: Vec<String> = ids
        .iter()
        .map(|id| format!("{id}.jpg with its close up {id}-closeup.jpg"))
        .collect();
    format!(
        "{PROMPT}\nThe pictures are in this folder: {}. Open every one with Read, the close ups too.",
        list.join("; ")
    )
}

/// The reviews in a reply of JSON lines; lines that aren't one are skipped.
pub fn parse(reply: &str) -> Result<Vec<Review>> {
    let reviews: Vec<Review> = reply
        .lines()
        .filter_map(|l| {
            let (a, b) = (l.find('{')?, l.rfind('}')?);
            serde_json::from_str::<Review>(&l[a..=b]).ok()
        })
        .filter(|r| r.verdict == "keep" || r.verdict == "redo")
        .collect();
    if reviews.is_empty() {
        return Err(Error(format!(
            "the reviewer gave no verdicts: {}",
            reply.chars().take(200).collect::<String>()
        )));
    }
    Ok(reviews)
}

/// A close up at 100% of `full`: around the biggest face with room on every side, so its
/// outline and the wall beside it show; without faces, at `fallback` (0..1).
pub fn close_up(full: &RgbImage, faces: &[FaceBox], fallback: (f64, f64)) -> RgbImage {
    let (w, h) = (full.width, full.height);
    let big = faces
        .iter()
        .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
    let (cx, cy, side) = match big {
        Some(f) => (
            f.x + f.w / 2.0,
            f.y + f.h / 2.0,
            (f.w * w as f64 * 3.0) as usize,
        ),
        None => (fallback.0, fallback.1, CLOSE_EDGE),
    };
    let side = side.clamp(256, CLOSE_EDGE).min(w).min(h);
    let x0 = ((cx * w as f64) as usize)
        .saturating_sub(side / 2)
        .min(w - side);
    let y0 = ((cy * h as f64) as usize)
        .saturating_sub(side / 2)
        .min(h - side);
    let mut data = Vec::with_capacity(side * side * 3);
    for row in full.data.chunks_exact(w * 3).skip(y0).take(side) {
        data.extend_from_slice(&row[x0 * 3..(x0 + side) * 3]);
    }
    RgbImage {
        width: side,
        height: side,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_of_json_lines_becomes_reviews() {
        let reply = "Here you go:\n{\"id\": \"R01\", \"verdict\": \"redo\", \"reads_as_edited\": [\"glow along his shoulder\"], \"fix\": \"stop darkening the wall around him\"}\nnoise\n{\"id\": \"R02\", \"verdict\": \"keep\", \"reads_as_edited\": [], \"fix\": \"\"}\n{\"id\": \"R03\", \"verdict\": \"maybe\"}";
        let r = parse(reply).unwrap();
        assert_eq!(r.len(), 2);
        assert!(!r[0].keep() && r[1].keep());
        assert_eq!(r[0].reads_as_edited, ["glow along his shoulder"]);
        assert!(parse("I can't see any pictures").is_err());
    }

    #[test]
    fn a_close_up_is_full_size_around_the_biggest_face() {
        let full = RgbImage {
            width: 4000,
            height: 3000,
            data: vec![0; 4000 * 3000 * 3],
        };
        let faces = [
            FaceBox {
                index: 0,
                x: 0.1,
                y: 0.1,
                w: 0.02,
                h: 0.03,
            },
            FaceBox {
                index: 1,
                x: 0.7,
                y: 0.5,
                w: 0.05,
                h: 0.07,
            },
        ];
        let c = close_up(&full, &faces, (0.5, 0.5));
        assert_eq!((c.width, c.height), (600, 600));
        let none = close_up(&full, &[], (0.99, 0.99));
        assert_eq!(none.width, CLOSE_EDGE);
    }
}
