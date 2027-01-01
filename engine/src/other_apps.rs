//! The one way Argus reaches into the person's other apps: Finder, their browser, Claude,
//! ChatGPT and Apple Photos.
//!
//! Only the Argus they installed may. Tests, checks and dev builds run this same code on the
//! person's own Mac, and one that ran `argus connect claude` put an Install window in front of
//! Greg for a file it had already deleted (2026-12-31). So it isn't left to each test to
//! remember a switch: a program outside an `.app`, or one told to keep its settings elsewhere
//! (`ARGUS_CONFIG`), is refused here.

use crate::{Error, Result};
use std::path::Path;
use std::process::Command;

/// macOS's `open` (`xdg-open` elsewhere), for a file, a folder, a link or an app.
pub(crate) fn open() -> Result<Command> {
    allowed(if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    })
}

/// AppleScript, which drives another app.
pub(crate) fn applescript() -> Result<Command> {
    allowed("/usr/bin/osascript")
}

fn allowed(program: &str) -> Result<Command> {
    let exe = std::env::current_exe().and_then(|p| p.canonicalize());
    let own_config = std::env::var_os("ARGUS_CONFIG").is_some();
    if exe.is_ok_and(|exe| installed(&exe, own_config)) {
        return Ok(Command::new(program));
    }
    Err(Error(
        "Only the installed Argus opens other apps, and this is a test or development copy.".into(),
    ))
}

/// The app, or the helper inside it, with the person's own settings.
fn installed(exe: &Path, own_config: bool) -> bool {
    !own_config
        && exe
            .ancestors()
            .any(|p| p.extension() == Some("app".as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installed_argus_opens_other_apps() {
        for (exe, own_config, may) in [
            (
                "/Applications/Argus.app/Contents/MacOS/argus-app",
                false,
                true,
            ),
            (
                "/Applications/Argus.app/Contents/Resources/bin/argus",
                false,
                true,
            ),
            // The app itself, driven by a check with a Library of its own.
            (
                "/Applications/Argus.app/Contents/MacOS/argus-app",
                true,
                false,
            ),
            ("/hydra/apps/mac/argus/target/fast/argus", false, false),
            (
                "/hydra/apps/mac/argus/target/fast/deps/engine-9707",
                false,
                false,
            ),
        ] {
            assert_eq!(installed(Path::new(exe), own_config), may, "{exe}");
        }
        assert!(open().is_err() && applescript().is_err(), "this is a test");
    }

    /// Anything that starts another app goes through here.
    #[test]
    fn nothing_else_starts_another_app() {
        let argus = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut dirs: Vec<_> = ["engine/src", "cli/src", "app/src"]
            .map(|d| argus.join(d))
            .into();
        let (mut read, mut found) = (0, Vec::new());
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension() == Some("rs".as_ref()) && !path.ends_with(file!()) {
                    read += 1;
                    let code = std::fs::read_to_string(&path).unwrap();
                    for starts in ["bin/open\"", "new(\"open\"", "xdg-open", "osascript\""] {
                        if code.contains(starts) {
                            found.push(format!("{}: {starts}", path.display()));
                        }
                    }
                }
            }
        }
        assert!(read > 100, "read {read} files");
        assert!(found.is_empty(), "use crate::other_apps: {found:#?}");
    }
}
