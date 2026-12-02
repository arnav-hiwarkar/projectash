//! The `update` state machine (SPEC §7.5), pure. Every repo of the run sits in exactly one place:
//!
//! ```text
//!   remaining ──next──▶ current ──ok(true)──▶ done        (updated)
//!                          │    ──ok(false)─▶ unchanged   (already current)
//!                          │    ──skip──────▶ skipped
//!                          └── pause: persist to <ws>/.projectash/update.toml, exit 4
//! ```
//!
//! A run is paused exactly when update.toml exists; `current` names the repo it stopped in. `abort`
//! ends the run and returns the repos whose updates stay. The file is the whole state: `--continue`,
//! `--skip` and `--abort` load it, apply one transition and drive on.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::{Name, Strategy};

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

    #[test]
    fn update_toml_transitions() {
        let mut st = UpdateToml::start(Strategy::Rebase, false, names(&["libs", "app", "web"]));
        assert!(!st.finished());
        assert_eq!(st.next(), Some(n("libs")));
        // next is idempotent while a repo is open (a pause resumes in it).
        assert_eq!(st.next(), Some(n("libs")));
        assert_eq!(st.remaining, names(&["app", "web"]));
        st.ok(true);
        assert_eq!(st.next(), Some(n("app")));
        assert_eq!(st.outcome(&n("app")), Some(Outcome::Conflict));
        st.skip();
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
        st.save(&file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("strategy = \"merge\""), "{text}");
        assert!(text.contains("current = \"libs\""), "{text}");
        assert_eq!(UpdateToml::load(&file).unwrap(), Some(st.clone()));
        st.ok(true);
        st.save(&file).unwrap();
        let back = UpdateToml::load(&file).unwrap().unwrap();
        assert_eq!(back.current, None);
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
