//! Where a Photo's original is: on this Mac, only in Google Drive (a cloud original, ADR 0022)
//! or nowhere Argus can reach (a drive that is offline, a file moved by hand). One rule, here,
//! for every reader: a render, Denoise, an Analyzer, an Export and the Library's own scans.

use super::Photo;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// Where a Photo's original is right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Original {
    /// On this Mac, at this path.
    Here(PathBuf),
    /// Only in a Google Drive Backup place: `download_originals` brings it back.
    InDrive,
    /// Not where the Library expects it, and not in Drive.
    Missing(PathBuf),
}

impl Original {
    /// The rule: a file at `path` wins; without one, a cloud original is in Drive.
    pub fn of(path: &Path, in_drive: bool) -> Self {
        if path.is_file() {
            Original::Here(path.to_path_buf())
        } else if in_drive {
            Original::InDrive
        } else {
            Original::Missing(path.to_path_buf())
        }
    }
}

impl Photo {
    /// Where this Photo's original is now.
    pub fn original(&self) -> Original {
        Original::of(Path::new(&self.path), self.in_drive)
    }

    /// The original's path, for a reader that needs the file. A cloud original fails with
    /// [`crate::ErrorKind::OriginalInDrive`], so callers can offer the download.
    pub fn original_file(&self) -> Result<PathBuf> {
        match self.original() {
            Original::Here(p) => Ok(p),
            Original::InDrive => Err(Error::original_in_drive(&self.file_name)),
            Original::Missing(p) => Err(Error(format!(
                "the original of {} is not reachable at {} (drive offline?)",
                self.file_name,
                p.display()
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Original;

    #[test]
    fn a_file_here_wins_then_drive_then_missing() {
        let dir = tempfile::tempdir().unwrap();
        let here = dir.path().join("a.ARW");
        std::fs::write(&here, b"raw").unwrap();
        let gone = dir.path().join("b.ARW");
        // Downloaded again: the file is here, whatever the Drive row says.
        assert_eq!(Original::of(&here, true), Original::Here(here.clone()));
        assert_eq!(Original::of(&here, false), Original::Here(here));
        assert_eq!(Original::of(&gone, true), Original::InDrive);
        assert_eq!(Original::of(&gone, false), Original::Missing(gone));
    }
}
