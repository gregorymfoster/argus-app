//! A lock on a file that ends when its owner is dropped, or when the process dies.
//!
//! Closing the file isn't enough. A program being started at that moment holds a copy of every
//! open file until it runs, and the lock with it, so the next owner finds it taken (90 of
//! 20,000 tries with eight threads starting programs, none with the lock let go first). Every
//! file lock goes through here; clippy.toml refuses the ones on `File`.
#![allow(clippy::disallowed_methods)]
use std::fs::{File, TryLockError};
use std::io::Result;
use std::path::Path;

pub(crate) struct FileLock(File);

impl FileLock {
    /// The only owner, or None while someone else holds it.
    pub fn try_take(path: &Path) -> Result<Option<Self>> {
        let file = open(path)?;
        held(file.try_lock(), file)
    }

    /// One of several owners, or None while someone has it alone.
    pub fn try_share(path: &Path) -> Result<Option<Self>> {
        let file = open(path)?;
        held(file.try_lock_shared(), file)
    }

    /// The only owner, once everyone before has let go.
    pub fn wait(path: &Path) -> Result<Self> {
        let file = open(path)?;
        file.lock()?;
        Ok(Self(file))
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn open(path: &Path) -> Result<File> {
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn held(tried: std::result::Result<(), TryLockError>, file: File) -> Result<Option<FileLock>> {
    match tried {
        Ok(()) => Ok(Some(FileLock(file))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_lock_is_free_while_a_starting_program_still_has_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.lock");
        let alone = || FileLock::try_take(&path).unwrap();
        let shared = || FileLock::try_share(&path).unwrap();

        let owner = alone().unwrap();
        let inherited = owner.0.try_clone().unwrap();
        assert!(alone().is_none() && shared().is_none());
        drop(owner);
        let (one, two) = (shared().unwrap(), shared().unwrap());
        let also_inherited = one.0.try_clone().unwrap();
        assert!(alone().is_none());
        drop((one, two));
        assert!(alone().is_some());
        drop(FileLock::wait(&path).unwrap());
        drop((inherited, also_inherited));
    }
}
