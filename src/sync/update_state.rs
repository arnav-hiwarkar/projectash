//! The `update` state machine (SPEC §7.5), pure. Every repo of the run sits in exactly one place:
//!
//! ```text
//!   remaining ──next──▶ current ──ok(true)──▶ done        (updated)
//!                          │    ──ok(false)─▶ unchanged   (already current)
//!                          │    ──skip──────▶ skipped
//!                          └── pause: persist to <ws>/.projectash/update.toml, exit 4
//! ```
//!
//! update.toml exists for the whole run and is saved before every git operation that changes a
//! branch, with that operation in `step` (branch, start tip, target base commit, rebase or merge).
//! A pause, an error and a crash all leave the same thing: a run that `--continue`, `--skip` and
//! `--abort` pick up. They first compare `step` with what the worktree shows ([`check`]); then
//! [`resume`] says what `--continue` does with the repo. `abort` ends the run and returns the repos
//! whose updates stay.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::{Name, Strategy};
use crate::model::GitOp;

/// `<ws>/.projectash/update.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateToml {
    pub strategy: Strategy,
    pub autostash: bool,
    /// The repo being updated (the one a pause stopped in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<Name>,
    /// Not reached yet, in dependency order.
    #[serde(default)]
    pub remaining: Vec<Name>,
    /// Rebased or merged onto their base.
    #[serde(default)]
    pub done: Vec<Name>,
    /// Their base hadn't moved.
    #[serde(default)]
    pub unchanged: Vec<Name>,
    /// Skipped after a conflict (`--skip`); their branch is as it was.
    #[serde(default)]
    pub skipped: Vec<Name>,
    /// The git operation started in `current`; `None` while nothing was started there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<RepoStep>,
}

/// One repo's rebase or merge, recorded before git runs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoStep {
    pub op: Strategy,
    /// The project branch it updates.
    pub branch: String,
    /// The branch's tip before the operation.
    pub start: String,
    /// The `origin/<base>` commit it rebases or merges onto.
    pub onto: String,
}

/// What the worktree of `current` shows, gathered by update.rs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub op: Option<GitOp>,
    /// The branch the operation in progress works on (a rebase's `head-name`), else HEAD's branch.
    pub branch: Option<String>,
    /// The commit the operation in progress goes onto (a rebase's `onto`, a merge's `MERGE_HEAD`).
    pub onto: Option<String>,
    pub head: String,
    /// Files with unmerged index entries.
    pub unmerged: Vec<String>,
    /// `step.onto` is an ancestor of HEAD.
    pub has_onto: bool,
}

/// What `--continue` does with `current`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resume {
    /// Unmerged files are left: pause again.
    Conflict(Vec<String>),
    /// The operation is in progress and resolved: `rebase --continue`, or commit the merge.
    Finish,
    /// Nothing happened yet (or it was undone): run the operation again.
    Rerun,
    /// It already finished (say, right before a crash): the repo is updated.
    Done,
}

fn op_of(s: Strategy) -> GitOp {
    match s {
        Strategy::Rebase => GitOp::Rebase,
        Strategy::Merge => GitOp::Merge,
    }
}

/// The reason to refuse when the worktree isn't in a state `step` explains: another operation, the
/// same kind onto another commit, another branch, or a branch that moved. Nothing may act on it then.
pub fn check(step: &RepoStep, seen: &Seen) -> std::result::Result<(), String> {
    let want = op_of(step.op);
    let b = step.branch.as_str();
    if let Some(op) = seen.op {
        if op != want {
            return Err(format!(
                "a {} is in progress, but update started a {}",
                op.name(),
                want.name()
            ));
        }
        if seen.branch.as_deref() != Some(b) {
            return Err(format!(
                "the {} in progress is on {}, not {b}",
                op.name(),
                seen.branch.as_deref().unwrap_or("a detached HEAD")
            ));
        }
        if seen.onto.as_deref() != Some(step.onto.as_str()) {
            return Err(format!(
                "the {} in progress is not the one update started (onto {})",
                op.name(),
                short(&step.onto)
            ));
        }
        return Ok(());
    }
    match seen.branch.as_deref() {
        Some(h) if h == b => Ok(()),
        Some(other) => Err(format!("on branch {other}, not {b}")),
        None => Err(format!("detached HEAD, not on {b}")),
    }
}

/// After [`check`] passed: what `--continue` does. Refuses (the reason) when the branch moved
/// somewhere the step doesn't explain: neither its start nor on top of its target.
pub fn resume(step: &RepoStep, seen: &Seen) -> std::result::Result<Resume, String> {
    if seen.op.is_none() && seen.head != step.start && !seen.has_onto {
        return Err(format!(
            "{} moved since update started there (now {}: neither {} nor on top of {})",
            step.branch,
            short(&seen.head),
            short(&step.start),
            short(&step.onto)
        ));
    }
    Ok(if !seen.unmerged.is_empty() {
        Resume::Conflict(seen.unmerged.clone())
    } else if seen.op.is_some() {
        Resume::Finish
    } else if seen.head == step.start {
        Resume::Rerun
    } else {
        Resume::Done
    })
}

/// After [`check`] passed and an operation in progress was aborted (`--skip`, `--abort`): did the
/// operation already finish, so its result stays, rather than leave the branch at `start`?
pub fn finished(step: &RepoStep, head: &str, has_onto: bool) -> bool {
    head != step.start && has_onto
}

fn short(oid: &str) -> &str {
    oid.get(..12).unwrap_or(oid)
}

/// How one repo ended, for the summary rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Updated,
    Current,
    Skipped,
    Conflict,
    Waiting,
}

impl Outcome {
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Updated => "updated",
            Outcome::Current => "already current",
            Outcome::Skipped => "skipped",
            Outcome::Conflict => "conflict",
            Outcome::Waiting => "not reached",
        }
    }
}

impl UpdateToml {
    /// A fresh run over `order` (dependency order).
    pub fn start(strategy: Strategy, autostash: bool, order: Vec<Name>) -> UpdateToml {
        UpdateToml {
            strategy,
            autostash,
            current: None,
            remaining: order,
            done: Vec::new(),
            unchanged: Vec::new(),
            skipped: Vec::new(),
            step: None,
        }
    }

    /// The repo to work on: `current` if one is open, else the head of `remaining`, moved into `current`.
    pub fn next(&mut self) -> Option<Name> {
        if self.current.is_none() && !self.remaining.is_empty() {
            self.current = Some(self.remaining.remove(0));
        }
        self.current.clone()
    }

    /// `current` finished: `changed` → done (updated), else unchanged (already current).
    pub fn ok(&mut self, changed: bool) {
        self.step = None;
        if let Some(r) = self.current.take() {
            if changed {
                self.done.push(r);
            } else {
                self.unchanged.push(r);
            }
        }
    }

    /// `current` → skipped.
    pub fn skip(&mut self) {
        self.step = None;
        if let Some(r) = self.current.take() {
            self.skipped.push(r);
        }
    }

    /// End the run; the repos already updated keep their updates.
    pub fn abort(self) -> Vec<Name> {
        self.done
    }

    pub fn finished(&self) -> bool {
        self.current.is_none() && self.remaining.is_empty()
    }

    /// Where `repo` stands in this run; `None` when it isn't part of it.
    pub fn outcome(&self, repo: &Name) -> Option<Outcome> {
        if self.done.contains(repo) {
            Some(Outcome::Updated)
        } else if self.unchanged.contains(repo) {
            Some(Outcome::Current)
        } else if self.skipped.contains(repo) {
            Some(Outcome::Skipped)
        } else if self.current.as_ref() == Some(repo) {
            Some(Outcome::Conflict)
        } else if self.remaining.contains(repo) {
            Some(Outcome::Waiting)
        } else {
            None
        }
    }

    /// Summary rows `repo  outcome`, in `order`.
    pub fn rows(&self, order: &[Name]) -> Vec<Vec<String>> {
        order
            .iter()
            .filter_map(|r| Some(vec![r.to_string(), self.outcome(r)?.word().to_string()]))
            .collect()
    }

    /// The paused run in `file`, or `None` when there is none.
    pub fn load(file: &Path) -> Result<Option<UpdateToml>> {
        let text = match std::fs::read_to_string(file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", file.display())),
        };
        toml::from_str(&text).map(Some).with_context(|| {
            format!(
                "invalid {}; finish or abort any rebase/merge in the repos by hand, then delete the file",
                file.display()
            )
        })
    }

    pub fn save(&self, file: &Path) -> Result<()> {
        let text = toml::to_string(self).context("cannot serialize update.toml")?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("cannot create {}", dir.display()))?;
        }
        craft_atomic::atomic_write(file, text.as_bytes())
            .with_context(|| format!("cannot write {}", file.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn names(v: &[&str]) -> Vec<Name> {
        v.iter().map(|s| n(s)).collect()
    }

    fn step(op: Strategy) -> RepoStep {
        RepoStep {
            op,
            branch: "fix-x".into(),
            start: "s0".into(),
            onto: "o1".into(),
        }
    }

    /// A rebase of fix-x onto o1 stopped on a conflict in a.rs.
    fn rebasing() -> Seen {
        Seen {
            op: Some(GitOp::Rebase),
            branch: Some("fix-x".into()),
            onto: Some("o1".into()),
            head: "x".into(),
            unmerged: vec!["a.rs".into()],
            has_onto: true,
        }
    }

    /// No operation, HEAD on fix-x at `head`.
    fn idle(head: &str, has_onto: bool) -> Seen {
        Seen {
            op: None,
            branch: Some("fix-x".into()),
            onto: None,
            head: head.into(),
            unmerged: Vec::new(),
            has_onto,
        }
    }

    #[test]
    fn check_and_resume_table() {
        let rb = step(Strategy::Rebase);
        let mg = step(Strategy::Merge);
        let refuse = |st: &RepoStep, seen: Seen| check(st, &seen).unwrap_err();
        let go = |st: &RepoStep, seen: Seen| {
            check(st, &seen).unwrap();
            resume(st, &seen).unwrap()
        };

        assert_eq!(go(&rb, rebasing()), Resume::Conflict(vec!["a.rs".into()]));
        let resolved = Seen {
            unmerged: Vec::new(),
            ..rebasing()
        };
        assert_eq!(go(&rb, resolved.clone()), Resume::Finish);
        assert_eq!(go(&rb, idle("s0", false)), Resume::Rerun, "not started");
        assert_eq!(go(&rb, idle("new", true)), Resume::Done, "finished");
        // An autostash that conflicted after a finished rebase: unmerged, no op.
        let stash = Seen {
            unmerged: vec!["b.rs".into()],
            ..idle("new", true)
        };
        assert_eq!(go(&rb, stash), Resume::Conflict(vec!["b.rs".into()]));
        let merging = Seen {
            op: Some(GitOp::Merge),
            ..resolved.clone()
        };
        assert_eq!(go(&mg, merging.clone()), Resume::Finish);

        assert_eq!(
            refuse(&rb, merging),
            "a merge is in progress, but update started a rebase"
        );
        assert_eq!(
            refuse(
                &rb,
                Seen {
                    branch: Some("other".into()),
                    ..resolved.clone()
                }
            ),
            "the rebase in progress is on other, not fix-x"
        );
        assert_eq!(
            refuse(
                &rb,
                Seen {
                    onto: Some("o2".into()),
                    ..resolved.clone()
                }
            ),
            "the rebase in progress is not the one update started (onto o1)"
        );
        assert_eq!(
            refuse(
                &rb,
                Seen {
                    branch: Some("other".into()),
                    ..idle("s0", false)
                }
            ),
            "on branch other, not fix-x"
        );
        assert_eq!(
            refuse(
                &rb,
                Seen {
                    branch: None,
                    ..idle("s0", false)
                }
            ),
            "detached HEAD, not on fix-x"
        );
        // Moved by hand: --continue refuses; --skip/--abort (only `check`) may still leave it as is.
        let moved = idle("elsewhere", false);
        check(&rb, &moved).unwrap();
        assert_eq!(
            resume(&rb, &moved).unwrap_err(),
            "fix-x moved since update started there (now elsewhere: neither s0 nor on top of o1)"
        );

        assert!(finished(&rb, "new", true));
        assert!(!finished(&rb, "s0", false), "aborted back to the start");
        assert!(!finished(&rb, "s0", true));
    }

    #[test]
    fn update_toml_transitions() {
        let mut st = UpdateToml::start(Strategy::Rebase, false, names(&["libs", "app", "web"]));
        assert!(!st.finished());
        assert_eq!(st.next(), Some(n("libs")));
        // next is idempotent while a repo is open (a pause resumes in it).
        assert_eq!(st.next(), Some(n("libs")));
        assert_eq!(st.remaining, names(&["app", "web"]));
        st.step = Some(step(Strategy::Rebase));
        st.ok(true);
        assert_eq!(st.step, None, "ok closes the step");
        assert_eq!(st.next(), Some(n("app")));
        assert_eq!(st.outcome(&n("app")), Some(Outcome::Conflict));
        st.step = Some(step(Strategy::Rebase));
        st.skip();
        assert_eq!(st.step, None, "skip closes the step");
        assert_eq!(st.next(), Some(n("web")));
        st.ok(false);
        assert_eq!(st.next(), None);
        assert!(st.finished());
        assert_eq!(st.done, names(&["libs"]));
        assert_eq!(st.skipped, names(&["app"]));
        assert_eq!(st.unchanged, names(&["web"]));
        assert_eq!(
            st.rows(&names(&["libs", "app", "web", "other"])),
            vec![
                vec!["libs".to_string(), "updated".into()],
                vec!["app".to_string(), "skipped".into()],
                vec!["web".to_string(), "already current".into()],
            ]
        );
        // ok/skip with nothing open change nothing.
        let before = st.clone();
        st.ok(true);
        st.skip();
        assert_eq!(st, before);

        // abort keeps only the updated repos.
        let mut st = UpdateToml::start(Strategy::Merge, true, names(&["a", "b", "c"]));
        st.next();
        st.ok(true);
        st.next();
        st.ok(false);
        st.next();
        assert_eq!(st.outcome(&n("c")), Some(Outcome::Conflict));
        assert_eq!(st.abort(), names(&["a"]));
    }

    #[test]
    fn update_toml_serde_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".projectash/update.toml");
        assert_eq!(UpdateToml::load(&file).unwrap(), None);
        let mut st = UpdateToml::start(Strategy::Merge, true, names(&["libs", "app"]));
        st.next();
        st.step = Some(step(Strategy::Merge));
        st.save(&file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("strategy = \"merge\""), "{text}");
        assert!(text.contains("current = \"libs\""), "{text}");
        assert!(
            text.contains(
                "[step]\nop = \"merge\"\nbranch = \"fix-x\"\nstart = \"s0\"\nonto = \"o1\""
            ),
            "{text}"
        );
        assert_eq!(UpdateToml::load(&file).unwrap(), Some(st.clone()));
        st.ok(true);
        st.save(&file).unwrap();
        let back = UpdateToml::load(&file).unwrap().unwrap();
        assert_eq!(back.current, None);
        assert_eq!(back.step, None);
        assert_eq!(back.done, names(&["libs"]));
        // A hand-trimmed file (only the brief's keys) still loads.
        std::fs::write(
            &file,
            "strategy = \"rebase\"\nautostash = false\ncurrent = \"app\"\n",
        )
        .unwrap();
        let back = UpdateToml::load(&file).unwrap().unwrap();
        assert_eq!(back.current, Some(n("app")));
        std::fs::write(&file, "nonsense").unwrap();
        assert!(UpdateToml::load(&file).is_err());
    }
}
