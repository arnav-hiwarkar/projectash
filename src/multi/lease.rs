//! Push leases (SPEC §7.5): `<state>/leases.toml` maps `"<mirror>#<branch>"` to the `origin/<branch>`
//! commit a rebase rewrote. `push` force-pushes a diverged branch only with
//! `--force-with-lease=refs/heads/<b>:<that oid>`, then clears it. Not update.toml.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::paths;

fn file() -> Result<PathBuf> {
    Ok(paths::state_dir()?.join("leases.toml"))
}

fn key(mirror: &Path, branch: &str) -> String {
    format!("{}#{branch}", mirror.display())
}

fn read(file: &Path) -> Result<BTreeMap<String, String>> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", file.display())),
    };
    toml::from_str(&text).with_context(|| {
        format!(
            "invalid {}; fix it by hand (\"<mirror>#<branch>\" = \"<oid>\" lines)",
            file.display()
        )
    })
}

fn write(file: &Path, leases: &BTreeMap<String, String>) -> Result<()> {
    let text = toml::to_string(leases).context("cannot serialize leases")?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    craft_atomic::atomic_write(file, text.as_bytes())
        .with_context(|| format!("cannot write {}", file.display()))
}

/// Remember that `branch` in `mirror` was rewritten from `oid` (its `origin/<branch>` at the time).
pub fn lease_record(mirror: &Path, branch: &str, oid: &str) -> Result<()> {
    lease_record_in(&file()?, mirror, branch, oid)
}

/// The recorded lease, left in place (a failed push keeps it).
pub fn lease_take(mirror: &Path, branch: &str) -> Result<Option<String>> {
    lease_take_in(&file()?, mirror, branch)
}

/// Forget the lease after a successful push.
pub fn lease_clear(mirror: &Path, branch: &str) -> Result<()> {
    lease_clear_in(&file()?, mirror, branch)
}

pub fn lease_record_in(file: &Path, mirror: &Path, branch: &str, oid: &str) -> Result<()> {
    let mut l = read(file)?;
    l.insert(key(mirror, branch), oid.to_string());
    write(file, &l)
}

pub fn lease_take_in(file: &Path, mirror: &Path, branch: &str) -> Result<Option<String>> {
    Ok(read(file)?.remove(&key(mirror, branch)))
}

pub fn lease_clear_in(file: &Path, mirror: &Path, branch: &str) -> Result<()> {
    let mut l = read(file)?;
    if l.remove(&key(mirror, branch)).is_some() {
        write(file, &l)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lease_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("state/leases.toml");
        let m = Path::new("/code/repos/app.git");
        let other = Path::new("/code/repos/libs.git");
        assert_eq!(lease_take_in(&f, m, "fix-x").unwrap(), None);
        lease_clear_in(&f, m, "fix-x").unwrap(); // nothing to clear
        assert!(!f.exists());
        lease_record_in(&f, m, "fix-x", "aaa").unwrap();
        lease_record_in(&f, other, "fix-x", "bbb").unwrap();
        lease_record_in(&f, m, "ash/fix-y", "ccc").unwrap();
        assert_eq!(
            lease_take_in(&f, m, "fix-x").unwrap().as_deref(),
            Some("aaa")
        );
        // take reads without removing.
        assert_eq!(
            lease_take_in(&f, m, "fix-x").unwrap().as_deref(),
            Some("aaa")
        );
        lease_record_in(&f, m, "fix-x", "ddd").unwrap();
        assert_eq!(
            lease_take_in(&f, m, "fix-x").unwrap().as_deref(),
            Some("ddd")
        );
        lease_clear_in(&f, m, "fix-x").unwrap();
        assert_eq!(lease_take_in(&f, m, "fix-x").unwrap(), None);
        assert_eq!(
            lease_take_in(&f, other, "fix-x").unwrap().as_deref(),
            Some("bbb")
        );
        assert_eq!(
            lease_take_in(&f, m, "ash/fix-y").unwrap().as_deref(),
            Some("ccc")
        );
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(
            text.contains("\"/code/repos/libs.git#fix-x\" = \"bbb\""),
            "{text}"
        );
        std::fs::write(&f, "not toml [").unwrap();
        assert!(lease_take_in(&f, m, "fix-x").is_err());
    }
}
