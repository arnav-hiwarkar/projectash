//! Plain data the views, `--json` and the TUI all render (architecture.md "model.rs").
//! Types first; gather fns follow the markers below.

use std::path::PathBuf;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::config::Name;

/// A git operation left in progress in a worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitOp {
    Rebase,
    Merge,
    CherryPick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

/// The rolled-up CI status of a PR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Checks {
    Passing,
    Failing,
    Pending,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pr {
    pub number: u64,
    pub url: String,
    pub state: PrState,
    pub checks: Checks,
    pub head_oid: String,
}

/// One repo's worktree inside a project workspace.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RepoState {
    pub repo: Name,
    pub path: PathBuf,
    pub present: bool,
    /// `None` = detached HEAD.
    pub branch: Option<String>,
    pub tip: String,
    pub base: String,
    pub ahead: u32,
    pub behind: u32,
    /// `None` = no `origin/<branch>`.
    pub unpushed: Option<u32>,
    /// Commits on HEAD not on any origin ref or `refs/projectash/pr/*`.
    pub local_only: u32,
    pub dirty: u32,
    pub diverged: bool,
    pub merged: bool,
    pub op: Option<GitOp>,
    pub pr: Option<Pr>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectSummary {
    pub space: Name,
    pub name: Name,
    pub blueprint: String,
    pub created: NaiveDate,
    pub touched: DateTime<Utc>,
    pub notes_updated: Option<DateTime<Utc>>,
    pub repos: Vec<RepoState>,
    pub issues: Vec<String>,
    pub inbox: u32,
    pub update_paused: Option<Name>,
    pub stale: bool,
    pub merged: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpaceSummary {
    pub name: Name,
    pub root: PathBuf,
    pub synced: Option<DateTime<Utc>>,
    pub repos: u32,
    pub projects: Vec<ProjectSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BrainHealth {
    pub root: PathBuf,
    pub inbox: u32,
    pub inbox_oldest: Option<NaiveDate>,
    pub import_batches: u32,
    pub over_budget: Vec<PathBuf>,
    pub unpushed: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    pub instance: Name,
    pub spaces: Vec<SpaceSummary>,
    pub brain: BrainHealth,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    #[test]
    fn model_json_shape() {
        let t = DateTime::parse_from_rfc3339("2026-03-01T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let s = ProjectSummary {
            space: n("artcraft"),
            name: n("fix-login"),
            blueprint: "fix".into(),
            created: NaiveDate::from_ymd_opt(2026, 2, 27).unwrap(),
            touched: t,
            notes_updated: None,
            repos: vec![RepoState {
                repo: n("web"),
                path: PathBuf::from("/code/work/fix-login/web"),
                present: true,
                branch: Some("ash/fix-login".into()),
                tip: "abc1234".into(),
                base: "main".into(),
                ahead: 2,
                behind: 0,
                unpushed: None,
                local_only: 2,
                dirty: 1,
                diverged: false,
                merged: false,
                op: Some(GitOp::CherryPick),
                pr: Some(Pr {
                    number: 7,
                    url: "https://github.com/o/web/pull/7".into(),
                    state: PrState::Draft,
                    checks: Checks::Pending,
                    head_oid: "abc1234".into(),
                }),
            }],
            issues: vec!["ENG-1".into()],
            inbox: 0,
            update_paused: Some(n("web")),
            stale: false,
            merged: false,
        };
        insta::assert_snapshot!(serde_json::to_string_pretty(&s).unwrap());
    }

    #[test]
    fn pr_round_trip() {
        let pr = Pr {
            number: 42,
            url: "https://github.com/o/r/pull/42".into(),
            state: PrState::Merged,
            checks: Checks::None,
            head_oid: "deadbeef".into(),
        };
        let json = serde_json::to_string(&pr).unwrap();
        assert!(json.contains(r#""state":"merged""#), "{json}");
        assert!(json.contains(r#""checks":"none""#), "{json}");
        let back: Pr = serde_json::from_str(&json).unwrap();
        assert_eq!(back, pr);
    }
}

// --- gather (packet: state)

// --- M6: Board
