//! Folders and files an AI app names. It knows neither the person's user name nor what macOS
//! lets it read, so `~/Pictures` works everywhere and a refusal says what to do next.
use crate::export::expand_home;
use crate::{Error, Result};
use serde_json::{json, Value};
use std::io::ErrorKind;
use std::path::Path;

/// Tools that read photos from a place on disk.
const READERS: &[&str] = &[
    "scan_folder",
    "import_folder",
    "estimate_import",
    "relink_originals",
    "check_raw",
];

/// Writes `~/` out in every argument that names a place, and checks the ones about to be read.
pub(super) fn settle(name: &str, args: &mut Value) -> Result<()> {
    for key in ["folder", "path", "files", "paths"] {
        let named = match args.get_mut(key) {
            Some(Value::Array(all)) => all.iter_mut().collect(),
            Some(one) => vec![one],
            None => vec![],
        };
        for place in named {
            if let Some(path) = place.as_str().map(expand_home) {
                *place = json!(path);
            }
        }
    }
    let read = args["folder"].as_str().or(args["path"].as_str());
    match read.filter(|_| READERS.contains(&name)) {
        Some(place) => readable(Path::new(place)),
        None => Ok(()),
    }
}

fn readable(place: &Path) -> Result<()> {
    let tried = match place.is_dir() {
        true => std::fs::read_dir(place).map(drop),
        false => std::fs::File::open(place).map(drop),
    };
    let shown = place.display();
    tried.map_err(|e| {
        Error(match e.kind() {
            ErrorKind::NotFound => format!(
                "There's nothing at {shown}. Give the whole path, such as ~/Pictures/Boat-trip. If you're guessing, ask the person where the photos are."
            ),
            ErrorKind::PermissionDenied => format!(
                "macOS doesn't let Argus read {shown} from this app. Ask the person to allow it in System Settings › Privacy & Security › Files and Folders, or to import the folder in Argus themselves."
            ),
            _ => format!("Couldn't read {shown}: {e}"),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_written_out_wherever_a_place_is_named() {
        let home = std::env::var("HOME").unwrap();
        let mut args = json!({"folder": "~/Out", "paths": ["~/a.arw", "/b.arw"], "note": "~/kept"});
        settle("open_photos", &mut args).unwrap();
        assert_eq!(
            args,
            json!({"folder": format!("{home}/Out"), "paths": [format!("{home}/a.arw"), "/b.arw"], "note": "~/kept"})
        );
    }

    #[test]
    fn a_folder_that_is_not_there_is_named_before_reading() {
        for name in READERS {
            let mut args = json!({"folder": "~/no-such-folder"});
            let said = settle(name, &mut args).unwrap_err().0;
            assert!(said.contains("There's nothing at /"), "{said}");
        }
        // An Export makes its folder.
        settle("export_photos", &mut json!({"folder": "~/no-such-folder"})).unwrap();
        settle("scan_folder", &mut json!({"folder": std::env::temp_dir()})).unwrap();
        settle("check_raw", &mut json!({"photo_id": 1})).unwrap();
    }
}
