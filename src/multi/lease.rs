//! Push leases (SPEC §7.5): `<state>/leases.toml` has one table per `"<mirror>#<branch>"`.
//!
//! ```text
//!   update, before a rebase that drops origin/<b> from the branch ──begin──▶ pending = <origin oid>
//!   the rebase finished ──promote(<rewritten tip>)──▶ expect = <origin oid>, tip = <rewritten tip>
//!   --skip / --abort ──discard──▶ pending dropped (an earlier promoted lease stays)
//!   push succeeded ──clear──▶ entry removed
//! ```
//!
//! `push` force-pushes a diverged branch only with `--force-with-lease=refs/heads/<b>:<expect>`, and
//! only while the local tip is `tip` or a descendant of it. Every read-modify-write holds
//! `leases.lock`. Not update.toml.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{git, lock, paths};

/// One branch's lease.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    /// The `origin/<b>` commit the last finished rewrite replaced: what push expects on the remote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<String>,
    /// The tip that rewrite produced. Push uses the lease only from it or a descendant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    /// The `origin/<b>` commit a rewrite that hasn't finished yet is replacing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<String>,
}

impl Lease {
    /// `(expect, tip)` of the last finished rewrite.
    pub fn promoted(&self) -> Option<(&str, &str)> {
        Some((self.expect.as_deref()?, self.tip.as_deref()?))
    }

    fn is_empty(&self) -> bool {
        self.expect.is_none() && self.tip.is_none() && self.pending.is_none()
    }
}

type Leases = BTreeMap<String, Lease>;

fn file() -> Result<PathBuf> {
    Ok(paths::state_dir()?.join("leases.toml"))
}

fn key(mirror: &Path, branch: &str) -> String {
    format!("{}#{branch}", mirror.display())
}

fn read(file: &Path) -> Result<Leases> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", file.display())),
    };
    toml::from_str(&text).with_context(|| {
        format!(
            "invalid {}; delete it (push then refuses rewritten branches until you push them by hand)",
            file.display()
        )
    })
}

fn write(file: &Path, leases: &Leases) -> Result<()> {
    let text = toml::to_string(leases).context("cannot serialize leases")?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    craft_atomic::atomic_write(file, text.as_bytes())
        .with_context(|| format!("cannot write {}", file.display()))
}

/// Apply `f` to the lease of `mirror#branch` under `leases.lock`; write back (atomic replace) only
/// when it changed. An emptied lease is removed.
fn edit(file: &Path, mirror: &Path, branch: &str, f: impl FnOnce(&mut Lease)) -> Result<()> {
    let _lock = lock::leases(file)?;
    let mut all = read(file)?;
    let k = key(mirror, branch);
    let before = all.get(&k).cloned().unwrap_or_default();
    let mut l = before.clone();
    f(&mut l);
    if l == before {
        return Ok(());
    }
    if l.is_empty() {
        all.remove(&k);
    } else {
        all.insert(k, l);
    }
    write(file, &all)
}

/// A rebase is about to drop `expect` (origin/<branch>) from `branch`: remember it as pending.
pub fn lease_begin(mirror: &Path, branch: &str, expect: &str) -> Result<()> {
    lease_begin_in(&file()?, mirror, branch, expect)
}

/// The rebase finished at `tip`: a pending lease becomes the one push uses.
pub fn lease_promote(mirror: &Path, branch: &str, tip: &str) -> Result<()> {
    lease_promote_in(&file()?, mirror, branch, tip)
}

/// The rebase was skipped or aborted: drop the pending lease, keep an earlier promoted one.
pub fn lease_discard(mirror: &Path, branch: &str) -> Result<()> {
    lease_discard_in(&file()?, mirror, branch)
}

/// The recorded lease, left in place (a failed push keeps it).
pub fn lease_take(mirror: &Path, branch: &str) -> Result<Option<Lease>> {
    lease_take_in(&file()?, mirror, branch)
}

/// Forget the lease after a successful push.
pub fn lease_clear(mirror: &Path, branch: &str) -> Result<()> {
    lease_clear_in(&file()?, mirror, branch)
}

/// The lease's expected remote commit, when `update` finished the rewrite it records and `tip` (HEAD of
/// the worktree at `dir`) is that rewrite or builds on it. A pending lease, or one from a branch rewritten
/// since, is no lease. push uses it; status and resume use it to say "rewritten by update".
pub fn usable_lease(dir: &Path, mirror: &Path, branch: &str, tip: &str) -> Result<Option<String>> {
    let Some(l) = lease_take(mirror, branch)? else {
        return Ok(None);
    };
    let Some((expect, leased_tip)) = l.promoted() else {
        return Ok(None);
    };
    if tip.is_empty() {
        return Ok(None);
    }
    let descends = git::ok(dir, ["merge-base", "--is-ancestor", leased_tip, tip])?;
    Ok(descends.then(|| expect.to_string()))
}

pub fn lease_begin_in(file: &Path, mirror: &Path, branch: &str, expect: &str) -> Result<()> {
    edit(file, mirror, branch, |l| {
        l.pending = Some(expect.to_string())
    })
}

pub fn lease_promote_in(file: &Path, mirror: &Path, branch: &str, tip: &str) -> Result<()> {
    edit(file, mirror, branch, |l| {
        if let Some(e) = l.pending.take() {
            l.expect = Some(e);
            l.tip = Some(tip.to_string());
        }
    })
}

pub fn lease_discard_in(file: &Path, mirror: &Path, branch: &str) -> Result<()> {
    edit(file, mirror, branch, |l| l.pending = None)
}

pub fn lease_take_in(file: &Path, mirror: &Path, branch: &str) -> Result<Option<Lease>> {
    let _lock = lock::leases(file)?;
    Ok(read(file)?.remove(&key(mirror, branch)))
}

pub fn lease_clear_in(file: &Path, mirror: &Path, branch: &str) -> Result<()> {
    edit(file, mirror, branch, |l| *l = Lease::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn promoted(f: &Path, m: &Path, b: &str) -> Option<(String, String)> {
        lease_take_in(f, m, b)
            .unwrap()
            .and_then(|l| l.promoted().map(|(e, t)| (e.to_string(), t.to_string())))
    }

    fn pair(e: &str, t: &str) -> Option<(String, String)> {
        Some((e.to_string(), t.to_string()))
    }

    #[test]
    fn lease_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("state/leases.toml");
        let m = Path::new("/code/repos/app.git");
        let other = Path::new("/code/repos/libs.git");
        assert_eq!(lease_take_in(&f, m, "fix-x").unwrap(), None);
        lease_clear_in(&f, m, "fix-x").unwrap(); // nothing to clear
        lease_discard_in(&f, m, "fix-x").unwrap();
        lease_promote_in(&f, m, "fix-x", "t0").unwrap(); // nothing pending: no lease appears
        assert!(!f.exists());

        // Pending is not usable until promoted.
        lease_begin_in(&f, m, "fix-x", "aaa").unwrap();
        assert_eq!(promoted(&f, m, "fix-x"), None);
        lease_promote_in(&f, m, "fix-x", "t1").unwrap();
        assert_eq!(promoted(&f, m, "fix-x"), pair("aaa", "t1"));
        // take reads without removing.
        assert_eq!(promoted(&f, m, "fix-x"), pair("aaa", "t1"));

        // A second rewrite that is discarded keeps the first one.
        lease_begin_in(&f, m, "fix-x", "aaa").unwrap();
        lease_discard_in(&f, m, "fix-x").unwrap();
        assert_eq!(
            lease_take_in(&f, m, "fix-x").unwrap(),
            Some(Lease {
                expect: Some("aaa".into()),
                tip: Some("t1".into()),
                pending: None
            })
        );
        // One that finishes replaces it.
        lease_begin_in(&f, m, "fix-x", "bbb").unwrap();
        lease_promote_in(&f, m, "fix-x", "t2").unwrap();
        assert_eq!(promoted(&f, m, "fix-x"), pair("bbb", "t2"));

        // A discarded first rewrite leaves nothing.
        lease_begin_in(&f, other, "fix-x", "ccc").unwrap();
        lease_discard_in(&f, other, "fix-x").unwrap();
        assert_eq!(lease_take_in(&f, other, "fix-x").unwrap(), None);

        lease_begin_in(&f, m, "ash/fix-y", "ddd").unwrap();
        lease_promote_in(&f, m, "ash/fix-y", "t3").unwrap();
        lease_clear_in(&f, m, "fix-x").unwrap();
        assert_eq!(lease_take_in(&f, m, "fix-x").unwrap(), None);
        assert_eq!(promoted(&f, m, "ash/fix-y"), pair("ddd", "t3"));
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(
            text.contains("[\"/code/repos/app.git#ash/fix-y\"]\nexpect = \"ddd\"\ntip = \"t3\""),
            "{text}"
        );
        assert!(
            f.with_file_name("leases.lock").exists(),
            "edits hold the lock"
        );
        std::fs::write(&f, "not toml [").unwrap();
        assert!(lease_take_in(&f, m, "fix-x").is_err());
    }
}
