//! find_tools' search: which tools do these words mean? A person's AI looks for "crop tighter"
//! or "remove a stranger", so every word counts for itself, a rare one more than a common one.
use argus_engine::tools::ToolSpec;
use serde_json::{json, Value};
use std::collections::HashSet;

const MOST: usize = 8;

/// Words that say nothing about which tool is meant.
const FILLER: &str = "a an the of on in to for and or my me i it its is this that these those from with by at as \
     do all other another some one make want please how can you be so up into photo photos picture pictures image images \
     what which did does are was show get got them they their there out off ones shot shots \
     only her his him she he our us just really very more bit little how much many too everything have use";

/// Words that start many tools' names (`add_spot`, `add_backup_place`), so they say little about
/// which one: "add a vignette" isn't about backups.
const VERBS: &str =
    "add remove delete save set list find read run start apply copy go back bring give fix show";

/// What people call a job, where the tool's own text says it another way.
const SAID: &[(&str, &str)] = &[
    (
        "add_spot",
        "remove erase person people stranger object distraction sign wire pimple trash power line take guy",
    ),
    ("propose_framing", "crop tighter level tilt crooked"),
    (
        "edit_recipe",
        "monochrome black white dark bright brighten darken reset warm cool golden film moody noise denoise vignette",
    ),
    ("add_mask", "subject pop sky cloud dramatic face eyes stand"),
    (
        "export_photos",
        "resize instagram web files name rename share email friend print",
    ),
    (
        "list_versions",
        "revert restore original go back start over yesterday changed",
    ),
    ("run_backup", "back copy"),
    (
        "cull_shoot",
        "blurry blur soft focus bad rid worst sharp sharpest",
    ),
    ("compare_faces", "eyes closed blink best burst smile"),
    ("best_photos", "favorite favourite keeper"),
    ("save_album", "collection group"),
    ("match_to_photo", "same consistent alike first look like"),
    ("paste_settings", "copy edit look others"),
    ("stack_bursts", "duplicate similar"),
    ("set_verdict", "delete trash reject"),
    ("list_photos", "pick reject unflagged"),
    ("list_people", "who"),
    ("library_storage", "disk space"),
    ("search_photos", "find file name"),
    ("render_proofs", "before after compare try"),
    ("move_photos", "put split"),
    ("import_folder", "import card"),
];

/// Singular, plural, -ing and -ed all come down to one word.
fn stem(word: &str) -> String {
    let mut w = word;
    for end in ["ing", "ed", "es", "s", "er"] {
        if let Some(short) = w.strip_suffix(end).filter(|s| s.len() >= 3) {
            w = short;
            break;
        }
    }
    let w = w.strip_suffix('e').filter(|s| s.len() >= 3).unwrap_or(w);
    let b = w.as_bytes();
    let doubled = b.len() > 3 && b[b.len() - 1] == b[b.len() - 2] && !w.ends_with(['s', 'l']);
    w[..w.len() - usize::from(doubled)].to_string()
}

fn words(text: &str) -> HashSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty() && !FILLER.split_whitespace().any(|f| f == *w))
        .map(stem)
        .collect()
}

/// A tool's first sentence, which says what it is for.
fn opening(description: &str) -> String {
    let first = description.split(". ").next().unwrap_or_default();
    if first.chars().count() <= 160 {
        return first.trim_end_matches('.').to_string();
    }
    let cut: String = first.chars().take(160).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |c| c.0))
}

/// The tools these words fit, best first.
pub fn find<'a>(query: &str, specs: &'a [ToolSpec]) -> Vec<&'a ToolSpec> {
    let texts: Vec<[HashSet<String>; 4]> = specs
        .iter()
        .map(|s| {
            let said = SAID.iter().find(|x| x.0 == s.name).map_or("", |x| x.1);
            [
                words(said),
                words(s.name),
                words(&opening(s.description)),
                words(&format!("{} {}", s.description, s.input_schema)),
            ]
        })
        .collect();
    let verbs = words(VERBS);
    let mut scores = vec![0.0; specs.len()];
    for word in words(query) {
        let in_part = |t: &[HashSet<String>; 4]| t.iter().position(|part| part.contains(&word));
        let having = texts.iter().filter(|t| in_part(t).is_some()).count();
        let rare = (1.0 + specs.len() as f64 / (1.0 + having as f64)).ln();
        let says = if verbs.contains(&word) { 0.3 } else { 1.0 };
        for (score, t) in scores.iter_mut().zip(&texts) {
            *score += in_part(t).map_or(0.0, |part| says * rare * (4 - part) as f64);
        }
    }
    let mut found: Vec<(f64, &ToolSpec)> = scores.into_iter().zip(specs).collect();
    found.retain(|f| f.0 > 0.0);
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(MOST).map(|f| f.1).collect()
}

/// find_tools' answer. With no match it gives every name, so the search never ends in nothing.
pub fn answer(query: &str, specs: &[ToolSpec]) -> Value {
    let found = find(query, specs);
    if found.is_empty() {
        let names: Vec<_> = specs.iter().map(|s| s.name).collect();
        return json!({"tools": [], "all_names": names,
            "note": "No tool matches those words. These are the names of all of them. To find photos of someone or something, use search_photos. If none fits, Argus can't do it: say so."});
    }
    json!({"tools": found.iter().map(|s| json!({"name": s.name, "what": opening(s.description), "readOnly": s.read_only})).collect::<Vec<_>>(),
        "next": "Call find_tools with one name for its full instructions."})
}

#[cfg(test)]
mod tests {
    use super::*;
    use argus_engine::tools::agent;

    #[test]
    fn everyday_words_find_the_tool() {
        let specs = agent::specs();
        let mut missed = Vec::new();
        for (said, tool) in [
            ("mask", "add_mask"),
            ("black and white", "edit_recipe"),
            ("crop tighter", "propose_framing"),
            ("straighten the horizon", "propose_framing"),
            ("remove a person in the background", "add_spot"),
            ("rename files", "export_photos"),
            ("size for Instagram", "export_photos"),
            ("smooth skin", "edit_recipe"),
            ("whiten teeth", "edit_recipe"),
            ("copy the look of another photo", "paste_settings"),
            ("import my card", "import_folder"),
            ("add keywords", "set_keywords"),
            ("make the sky more blue", "edit_recipe"),
            ("go back to the original", "list_versions"),
            ("send to Google Photos", "send_to_photos"),
            ("settings", "library_settings"),
            ("find my beach photos", "search_photos"),
            ("find a photo by file name", "search_photos"),
            ("blurry photos", "cull_shoot"),
            ("which ones are out of focus", "cull_shoot"),
            ("get rid of the bad shots", "cull_shoot"),
            ("show my favorites", "best_photos"),
            ("what did I export", "export_plan"),
            ("make a collection", "save_album"),
            ("blur the background", "edit_recipe"),
            ("make the subject pop", "add_mask"),
            ("red eye", "add_mask"),
            ("grain", "edit_recipe"),
            ("vintage film look", "list_presets"),
            ("fix white balance", "white_balance"),
            ("make them all look the same", "match_to_photo"),
            ("duplicate photos", "stack_bursts"),
            ("delete photos", "set_verdict"),
            ("who is in this photo", "list_people"),
            ("how much disk space", "library_storage"),
            ("back up my photos", "run_backup"),
            ("share with a friend", "export_photos"),
            ("denoise", "edit_recipe"),
            ("sharpen", "edit_recipe"),
            ("undo", "undo_batch"),
            ("start over", "list_versions"),
            ("rotate", "rotate_photos"),
            ("make the eyes brighter", "edit_recipe"),
            ("make the sky more dramatic", "add_mask"),
            ("bring out the clouds", "add_mask"),
            ("make it look like golden hour", "edit_recipe"),
            ("warm it up a little", "edit_recipe"),
            ("make it black and white", "edit_recipe"),
            ("brighten her face", "edit_recipe"),
            ("remove the trash can", "add_spot"),
            ("remove the power lines", "add_spot"),
            ("reduce the noise", "edit_recipe"),
            ("make all the photos match", "match_to_photo"),
            ("copy this edit to the others", "paste_settings"),
            ("which photos are the sharpest", "cull_shoot"),
            ("find the photos of my dog", "search_photos"),
            ("find duplicates", "stack_bursts"),
            ("show me only the picks", "list_photos"),
            ("rename the shoot", "rename_shoot"),
            ("move these photos to another shoot", "move_photos"),
            ("delete the rejects", "set_verdict"),
            ("make a square version for Instagram", "export_photos"),
            ("export for print", "export_photos"),
            ("export small jpegs for the web", "export_photos"),
            ("group photos by person", "list_people"),
            ("undo everything you did today", "undo_batch"),
            ("go back to how it looked yesterday", "list_versions"),
            ("rate these five stars", "set_rating"),
            ("straighten the building", "propose_framing"),
            ("fix the lens distortion", "edit_recipe"),
            ("remove the vignette", "edit_recipe"),
            ("add a vignette", "edit_recipe"),
            ("add grain", "edit_recipe"),
            ("tone down the green grass", "edit_recipe"),
            ("save this look as a preset", "save_preset"),
            ("how much disk space is this using", "library_storage"),
            ("email these to my mom", "export_photos"),
            ("print these", "export_photos"),
            ("fix the red eyes", "add_mask"),
            ("compare before and after", "render_proofs"),
            ("put the photos from my wedding in one shoot", "move_photos"),
            ("split this shoot by day", "move_photos"),
            ("reset this photo", "edit_recipe"),
            ("whiten her teeth", "add_mask"),
            ("back up my library now", "run_backup"),
            ("compare the faces in this burst", "compare_faces"),
            ("which one has everyone's eyes open", "compare_faces"),
            ("pick the best one of each burst", "compare_faces"),
            ("the faces are too dark", "edit_recipe"),
            ("everything is too bright", "edit_recipe"),
            ("take out the guy on the left", "add_spot"),
            ("make the eyes stand out", "add_mask"),
            ("make it look like the first photo", "match_to_photo"),
            ("show me what you changed", "list_versions"),
            ("clean up the dust spots", "add_spot"),
            ("undo just the last one", "undo_batch"),
            ("cancel the export", "cancel_job"),
        ] {
            let names: Vec<_> = find(said, &specs).iter().map(|s| s.name).collect();
            if !names[..names.len().min(3)].contains(&tool) {
                missed.push(format!("{said:?} found {names:?}, not {tool}"));
            }
        }
        assert!(missed.is_empty(), "{}", missed.join("\n"));
    }

    #[test]
    fn words_no_tool_knows_give_every_name() {
        let specs = agent::specs();
        let a = answer("slideshow", &specs);
        assert_eq!(a["tools"], json!([]));
        assert_eq!(a["all_names"].as_array().unwrap().len(), specs.len());
    }

    #[test]
    fn what_people_call_a_job_names_real_tools() {
        let specs = agent::specs();
        for (tool, _) in SAID {
            assert!(specs.iter().any(|s| s.name == *tool), "{tool}");
        }
    }
}
