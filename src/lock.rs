//! Locks (SPEC §14): `std::fs::File::lock`, released on drop. Read commands never lock.
//! Lock files live where nothing deletes them while another process waits: the brain's `.git`, the state
//! dir for workspaces (a workspace folder is disposable), and the config dir for config.toml.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::config::Name;
use crate::paths;

/// Held while writing the brain. Taking it as a parameter proves the caller holds it.
#[derive(Debug)]
pub struct BrainLock {
    _file: File,
    pub path: PathBuf,
}

/// Held for workspace operations on one project.
#[derive(Debug)]
pub struct WorkspaceLock {
    _file: File,
    pub path: PathBuf,
}

/// Held around a read-modify-write of the user config.
#[derive(Debug)]
pub struct ConfigLock {
    _file: File,
    pub path: PathBuf,
}

fn take(path: &Path) -> Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .with_context(|| format!("cannot open lock {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            eprintln!("waiting for another projectash (lock {})…", path.display());
            file.lock()
                .with_context(|| format!("cannot lock {}", path.display()))?;
        }
        Err(TryLockError::Error(e)) => {
            return Err(e).with_context(|| format!("cannot lock {}", path.display()));
        }
    }
    Ok(file)
}

/// `<brain>/.git/projectash.lock`
pub fn brain(root: &Path) -> Result<BrainLock> {
    let path = root.join(".git/projectash.lock");
    Ok(BrainLock {
        _file: take(&path)?,
        path,
    })
}

/// `<state_dir>/locks/<space>-<project>.lock`
pub fn workspace(space: &Name, project: &Name) -> Result<WorkspaceLock> {
    let path = paths::state_dir()?
        .join("locks")
        .join(format!("{space}-{project}.lock"));
    Ok(WorkspaceLock {
        _file: take(&path)?,
        path,
    })
}

/// `config.lock` next to the user config file, held around every user-config write.
/// Re-read the config after taking it.
pub fn config() -> Result<ConfigLock> {
    let path = paths::config_file()?.with_file_name("config.lock");
    Ok(ConfigLock {
        _file: take(&path)?,
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_lock_is_exclusive() {
        let dir = tempfile::tempdir().unwrap();
        let held = brain(dir.path()).unwrap();
        let other = File::open(&held.path).unwrap();
        assert!(matches!(other.try_lock(), Err(TryLockError::WouldBlock)));
        drop(held);
        assert!(other.try_lock().is_ok());

        let ws = take(&dir.path().join("locks/s-p.lock")).unwrap();
        let other = File::open(dir.path().join("locks/s-p.lock")).unwrap();
        assert!(matches!(other.try_lock(), Err(TryLockError::WouldBlock)));
        drop(ws);
    }
}
