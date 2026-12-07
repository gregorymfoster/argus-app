//! The AI's captions and Keywords: one model call per Photo, on its preview with what
//! Argus already knows (Shoot name, date, camera, faces, the Keywords the person already
//! uses). Everything it says lands as a suggestion ([`Library::suggest_tags`]) that the
//! person keeps or dismisses in the loupe's Info panel. It never names People.

use crate::analyzers;
use crate::chat::{Chat, Msg, Role};
use crate::library::{Library, PhotoFilter, PhotoId, ShootId, Verdict};
use crate::naming::{Keyword, TAGGING_GUIDE};
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

/// Long edge of the preview the model sees: enough to read a sign or a dish.
pub const EDGE: u32 = 768;
/// Most Keywords kept from one reply.
const MAX_KEYWORDS: usize = 15;
/// Most output tokens one reply may run to. A caption and fifteen Keywords are about 250;
/// qwen3-vl 2B under structured output once looped past 6,500 tokens on one Photo (Mac,
/// 2026-11-28) against the 8,192 default, 11 minutes at 10 tokens a second. A reply cut
/// here is skipped as unreadable, never fatal ([`tag`]).
pub const MAX_REPLY_TOKENS: u32 = 600;

const SYSTEM: &str = "You tag photos for a photographer's library, like a careful \
assistant in Lightroom. Look at the photo and reply with a caption and keywords as JSON. \
Only say what is clearly visible or given to you; when unsure, leave it out. Never name \
or guess who a person is, and never describe their attractiveness, ethnicity, religion \
or health. Do not add keywords under People.";

/// The reply's JSON Schema: a caption and a list of Keyword paths.
pub fn schema() -> Value {
    json!({
        "type": "object",
        "required": ["caption", "keywords"],
        "properties": {
            "caption": { "type": "string" },
            "keywords": { "type": "array", "maxItems": MAX_KEYWORDS, "items": { "type": "string" } }
        }
    })
}

#[derive(Deserialize)]
struct Reply {
    #[serde(
        default,
        alias = "description",
        alias = "Caption",
        alias = "Description"
    )]
    caption: String,
    #[serde(default)]
    keywords: Vec<String>,
}

/// The Photos a `tag_photos` run covers: `photo_ids`, or a Shoot's (the newest when none)
/// without its rejects; Photos the AI tagged before are left out unless `redo`.
pub fn photos(
    lib: &Library,
    shoot: Option<ShootId>,
    photo_ids: Option<&[PhotoId]>,
    redo: bool,
) -> Result<Vec<PhotoId>> {
    let ids: Vec<PhotoId> = match photo_ids {
        Some(ids) => ids.to_vec(),
        None => {
            let shoot = match shoot {
                Some(s) => s,
                None => lib
                    .shoots()?
                    .iter()
                    .map(|s| s.id)
                    .max()
                    .ok_or_else(|| Error("the Library has no Shoots".into()))?,
            };
            lib.list_photos(&PhotoFilter {
                shoot: Some(shoot),
                verdict: None,
            })?
            .into_iter()
            .filter(|p| p.verdict != Verdict::Reject)
            .map(|p| p.id)
            .collect()
        }
    };
    let mut out = Vec::new();
    for id in ids {
        if redo || !lib.has_ai_tags(id)? {
            out.push(id);
        }
    }
    Ok(out)
}

/// Ask the model about each Photo and store its suggestions, calling `progress(done,
/// total)` after each. A Photo whose reply can't be read is skipped, not fatal; returns
/// how many Photos got suggestions.
pub fn tag(
    library: &Path,
    chat: &dyn Chat,
    photos: &[PhotoId],
    progress: &dyn Fn(usize, usize),
) -> Result<usize> {
    let mut tagged = 0;
    // A burst's frames show one scene: the first one read is tagged, the rest copy it.
    let mut stacks: std::collections::HashMap<i64, (String, Vec<Keyword>)> = Default::default();
    progress(0, photos.len());
    for (i, &id) in photos.iter().enumerate() {
        // Opened per Photo so the person's edits in between are never held up.
        let lib = Library::open(library)?;
        let photo = lib.find_photo(id)?;
        if let Some((caption, keywords)) = photo.stack.and_then(|s| stacks.get(&s)) {
            let mut lib = lib;
            lib.suggest_tags(id, Some(caption), keywords)?;
            tagged += 1;
            progress(i + 1, photos.len());
            continue;
        }
        let img = crate::render::open_preview(&photo)?
            .thumbnail(EDGE, EDGE)
            .to_rgb8();
        let jpeg = crate::render::encode_preview_jpeg(&img)?;
        let text = ask(&lib, &photo)?;
        drop(lib);
        let reply = match chat.next(
            SYSTEM,
            &[Msg {
                role: Role::User,
                text,
                images: vec![jpeg],
            }],
        ) {
            // A reply cut off at the length cap is one unreadable reply, not a dead model.
            Err(e) if e.kind() == crate::ErrorKind::ReplyCutShort => {
                eprintln!("argus tag: Photo {id}: {e}");
                progress(i + 1, photos.len());
                continue;
            }
            r => r?,
        };
        if let Some((caption, keywords)) = parse(&reply) {
            let mut lib = Library::open(library)?;
            lib.suggest_tags(id, Some(&caption), &keywords)?;
            tagged += 1;
            if let Some(s) = photo.stack {
                stacks.insert(s, (caption, keywords));
            }
        }
        progress(i + 1, photos.len());
    }
    Ok(tagged)
}

fn ask(lib: &Library, photo: &crate::library::Photo) -> Result<String> {
    let shoot = lib
        .shoots()?
        .into_iter()
        .find(|s| s.id == photo.shoot_id)
        .map(|s| crate::naming::parse_shoot_name(&s.name).title)
        .unwrap_or_default();
    let faces = analyzers::facts(lib, photo, &["faces"])
        .map(|f| analyzers::caption(&f))
        .unwrap_or_default();
    let known: Vec<String> = lib
        .keyword_counts(None, 40)?
        .into_iter()
        .filter(|k| !k.keyword.starts_with("People|"))
        .map(|k| k.keyword)
        .collect();
    // No camera: small models echo it back as a Keyword (bench, 2026-11-28).
    let mut text = format!("{TAGGING_GUIDE}\n\nThis photo: taken {}", photo.captured_at);
    if !shoot.is_empty() {
        text += &format!(", in a shoot the photographer named \"{shoot}\"");
    }
    if !faces.is_empty() {
        text += &format!(". Argus sees: {faces}");
    }
    text += ".";
    if !known.is_empty() {
        text += &format!(
            "\nKeywords already in this library (reuse their exact names when they fit): {}.",
            known.join(", ")
        );
    }
    text += "\nReply with a caption (one or two plain sentences: what is happening, and \
where when it is evident) and five to fifteen keywords someone would search for: the \
scene, a named place, the event, the activity and the main subjects. Skip clothing and \
small objects unless they are the point of the photo. Places are named places only \
(country, city, landmark), never words like indoor or beach. Give one path per idea: \
not both a parent and its child.";
    Ok(text)
}

/// Words small models add to every photo that nobody searches for (qwen3-vl 2B and 4B,
/// 2026-11-28): the photo itself, its setting in one word, the time it was taken.
const EMPTY_WORDS: &[&str] = &[
    "photo",
    "photos",
    "photograph",
    "photo shoot",
    "photoshoot",
    "image",
    "picture",
    "shot",
    "indoor",
    "indoors",
    "outdoor",
    "outdoors",
    "inside",
    "outside",
    "night",
    "nighttime",
    "daytime",
    "day",
    "lighting",
    "light",
    "scene",
    "none",
    "null",
    "n/a",
    "unknown",
    "other",
    // qwen3-vl 2B on Greg's Shoots (2026-11-29): moods and the act of taking the photo.
    "photography",
    "warmth",
    "mild",
    "season",
    "natural",
];
const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
/// Camera makers a model reads off the prompt or the photo and offers as a Keyword.
const CAMERA_WORDS: &[&str] = &[
    "sony",
    "ilce",
    "canon",
    "nikon",
    "leica",
    "fujifilm",
    "panasonic",
    "olympus",
    "iphone",
];

/// A Keyword that says nothing about what is in the photo: a placeholder level ("none"),
/// a word every photo would get, a year or month, or the camera.
fn says_nothing(k: &Keyword) -> bool {
    let leaf = k.leaf().to_lowercase();
    let placeholder = k.levels.iter().any(|l| {
        matches!(
            l.to_lowercase().as_str(),
            "none" | "null" | "n/a" | "unknown"
        )
    });
    let year = leaf.len() == 4 && leaf.chars().all(|c| c.is_ascii_digit());
    let camera = k
        .levels
        .iter()
        .any(|l| CAMERA_WORDS.iter().any(|w| l.to_lowercase().contains(w)));
    placeholder
        || year
        || camera
        || EMPTY_WORDS.contains(&leaf.as_str())
        || MONTHS.contains(&leaf.as_str())
}

/// A word with its plural or adjective ending taken off, so `trees` and `foggy` meet `tree`
/// and `fog`: small models offer both (qwen3-vl 2B, 2026-11-29).
fn stem(word: &str) -> String {
    let w = word.to_lowercase();
    let w = w.strip_suffix("ies").map(|b| format!("{b}y")).unwrap_or(w);
    let w = match w.strip_suffix('s') {
        Some(b) if b.len() > 2 && !b.ends_with('s') => b.to_string(),
        _ => w,
    };
    match w.strip_suffix('y') {
        Some(b) if b.len() > 2 => {
            let c = b.as_bytes();
            // "foggy" -> "fogg" -> "fog"; "sunny" -> "sun".
            if c[c.len() - 1] == c[c.len() - 2] {
                b[..b.len() - 1].to_string()
            } else {
                b.to_string()
            }
        }
        _ => w,
    }
}

/// Whether two Keywords sit under the same parent and differ only by [`stem`].
fn same_idea(a: &Keyword, b: &Keyword) -> bool {
    a.facet == b.facet
        && a.levels.len() == b.levels.len()
        && a.levels[..a.levels.len() - 1]
            .iter()
            .zip(&b.levels[..b.levels.len() - 1])
            .all(|(x, y)| x.eq_ignore_ascii_case(y))
        && stem(a.leaf()) == stem(b.leaf())
}

/// The caption and Keywords from a reply, or None when it isn't the JSON asked for.
/// People Keywords are dropped here as well as in the Library.
fn parse(reply: &str) -> Option<(String, Vec<Keyword>)> {
    let start = reply.find('{')?;
    let end = reply.rfind('}')?;
    let r: Reply = serde_json::from_str(&reply[start..=end]).ok()?;
    let mut keywords: Vec<Keyword> = Vec::new();
    for k in r.keywords.iter().filter_map(|k| Keyword::parse(k)) {
        if says_nothing(&k) {
            continue;
        }
        // A Place is a proper noun; "indoor" or "beach" isn't one.
        let unnamed_place = k.facet == crate::naming::Facet::Places
            && !k.levels[0].starts_with(|c: char| c.is_uppercase());
        if k.facet != crate::naming::Facet::People
            && !unnamed_place
            && !keywords.iter().any(|x| same_idea(x, &k))
        {
            keywords.push(k);
        }
    }
    // A parent says nothing its child doesn't: `Subjects|boat` beside `Subjects|boat|bow`.
    let paths: Vec<String> = keywords
        .iter()
        .map(|k| k.path().to_lowercase() + "|")
        .collect();
    keywords.retain(|k| {
        let me = k.path().to_lowercase() + "|";
        !paths
            .iter()
            .any(|p| p.len() > me.len() && p.starts_with(&me))
    });
    keywords.truncate(MAX_KEYWORDS);
    Some((r.caption.trim().to_string(), keywords))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_becomes_keywords_without_people_or_repeats() {
        let (caption, ks) = parse(
            r#"Sure: {"caption":" Two friends on a ferry. ","keywords":["Places|Portugal|Lisbon","People|Anna","ferry","Subjects|ferry","Activities|travel","Places|indoor","Subjects|boat","Subjects|boat|bow"]}"#,
        )
        .unwrap();
        assert_eq!(caption, "Two friends on a ferry.");
        let paths: Vec<String> = ks.iter().map(Keyword::path).collect();
        assert_eq!(
            paths,
            [
                "Places|Portugal|Lisbon",
                "Subjects|ferry",
                "Activities|travel",
                "Subjects|boat|bow"
            ]
        );
        assert!(parse("no json here").is_none());
        // What qwen3-vl 2B and 4B added to Halloween photos (2026-11-28).
        let (_, ks) = parse(
            r#"{"caption":"A party.","keywords":["Events|Halloween","Subjects|Animals|none","photo shoot","indoor","Sony ILCE-7RM5","2026","October","Subjects|Mario","People","Activities|party"]}"#,
        )
        .unwrap();
        let paths: Vec<String> = ks.iter().map(Keyword::path).collect();
        assert_eq!(
            paths,
            ["Events|Halloween", "Subjects|Mario", "Activities|party"]
        );
        let (caption, _) = parse(r#"{"description":"A dog.","keywords":[]}"#).unwrap();
        assert_eq!(caption, "A dog.");
    }

    #[test]
    fn near_repeats_and_filler_are_dropped() {
        // What qwen3-vl 2B wrote on Greg's foggy hike and dinner (bench, 2026-11-29).
        let (_, ks) = parse(
            r#"{"caption":"A hike.","keywords":["Subjects|fog","Subjects|foggy","Subjects|tree","Subjects|trees","Subjects|Gifts","Subjects|gift","Subjects|Warmth","Subjects|mild","Activities|Photography","Subjects|hiking","Activities|hiking"]}"#,
        )
        .unwrap();
        let paths: Vec<String> = ks.iter().map(Keyword::path).collect();
        assert_eq!(
            paths,
            [
                "Subjects|fog",
                "Subjects|tree",
                "Subjects|Gifts",
                "Subjects|hiking",
                "Activities|hiking"
            ]
        );
    }
}
