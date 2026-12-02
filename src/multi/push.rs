//! `push` (SPEC §8.2): publish project branches that are ahead, in dependency order. A rewritten branch is
//! force-pushed only with the lease `update` recorded (§7.5), and only from that rewrite or a descendant;
//! never a base or default branch (configured, or advertised by the remote), never a detached worktree
//! or one that isn't from the space's mirror. Every push goes to the repo's registered URL with an
//! explicit `<tip>:refs/heads/<b>`, so no `origin` pushurl can redirect it.

use std::path::Path;

use anyhow::{Result, bail};

use super::lease::{lease_clear, lease_take};
use super::topo;
use crate::cli::PushArgs;
use crate::config::Name;
use crate::locate::{App, Space};
use crate::model::{self, RepoState};
use crate::out;
use crate::workspace::Project;
use crate::{error, git, lock};

/// What `push` does with one repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushAction {
    Skip(String),
    UpToDate,
    /// `git push --no-follow-tags <url> <tip>:refs/heads/<b>`; `upstream` = first push (then set
    /// `branch.<b>.remote/merge`, as `-u` would).
    Push {
        upstream: bool,
    },
    /// The same push with `--force-with-lease=refs/heads/<b>:<oid>`.
    ForceWithLease(String),
    Refuse(String),
}

/// How one repo's push went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushResult {
    Pushed,
    UpToDate,
    Refused(String),
    Failed(String),
    Skipped(String),
}

impl PushResult {
    /// The summary cell: `pushed`, `up to date`, `refused: …`, `failed: …`, `skipped: …`.
    pub fn describe(&self) -> String {
        match self {
            PushResult::Pushed => "pushed".into(),
            PushResult::UpToDate => "up to date".into(),
            PushResult::Refused(m) => format!("refused: {m}"),
            PushResult::Failed(m) => format!("failed: {m}"),
            PushResult::Skipped(m) => format!("skipped: {m}"),
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(self, PushResult::Refused(_) | PushResult::Failed(_))
    }
}

/// Decide one repo's push from its state, the repo's default branch and the recorded lease (§8.2, §7.8).
pub fn push_action(s: &RepoState, default: &str, lease: Option<&str>) -> PushAction {
    let Some(b) = s.branch.as_deref().filter(|_| s.present) else {
        return PushAction::Skip(
            if s.present {
                "detached HEAD"
            } else {
                "no worktree"
            }
            .into(),
        );
    };
    if b == s.base || b == default {
        return PushAction::Skip(format!("{b} is a base branch; never pushed"));
    }
    if let Some(op) = s.op {
        return PushAction::Skip(format!("{} in progress", op.name()));
    }
    match s.unpushed {
        None if s.ahead > 0 => PushAction::Push { upstream: true },
        None => PushAction::Skip("nothing to push".into()),
        Some(_) if s.diverged => match lease {
            Some(oid) => PushAction::ForceWithLease(oid.to_string()),
            None => PushAction::Refuse(format!(
                "origin/{b} was rewritten by someone else; resolve by hand"
            )),
        },
        Some(n) if n > 0 => PushAction::Push { upstream: false },
        Some(_) => PushAction::UpToDate,
    }
}

/// Push the project's repos (all, or `only`) in dependency order. The caller holds the workspace lock.
/// One `step` line per push; a failed push keeps its lease and doesn't stop the others.
pub fn push_repos(
    app: &App,
    space: &Space,
    p: &Project,
    only: &[Name],
) -> Result<Vec<(Name, PushResult)>> {
    let mut out = Vec::new();
    for r in picked(space, p, only)? {
        let res = push_one(app, space, p, &r)?;
        out.push((r, res));
    }
    Ok(out)
}

/// The project's repos (all, or `only`) in dependency order; a name not in the project is a usage error.
pub(super) fn picked(space: &Space, p: &Project, only: &[Name]) -> Result<Vec<Name>> {
    let all: Vec<Name> = p.cfg.repos.keys().cloned().collect();
    if let Some(bad) = only.iter().find(|n| !all.contains(n)) {
        return Err(error::usage(format!(
            "no repo '{bad}' in project {} (repos: {}); fix --repos",
            p.name,
            all.iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let all: Vec<Name> = all
        .into_iter()
        .filter(|n| only.is_empty() || only.contains(n))
        .collect();
    topo(space, &all)
}

fn push_one(app: &App, space: &Space, p: &Project, r: &Name) -> Result<PushResult> {
    let s = model::repo_state(space, p, r, None)?;
    let b = model::branch_of(p, r);
    if s.present && s.branch.as_deref().is_some_and(|h| h != b) {
        return Ok(PushResult::Skipped(format!(
            "on branch {}, not {b}",
            s.branch.as_deref().unwrap_or_default()
        )));
    }
    let Some(reg) = space.cfg.repos.get(r) else {
        return Ok(PushResult::Refused(format!(
            "{r} is not registered in space {}; projectash repo add it, or drop it from the project",
            space.name
        )));
    };
    let mirror = space.mirror(r);
    let lease = usable_lease(&s, &mirror, &b)?;
    let (upstream, force) = match push_action(&s, &reg.default, lease.as_deref()) {
        PushAction::Skip(why) => return Ok(PushResult::Skipped(why)),
        PushAction::UpToDate => return Ok(PushResult::UpToDate),
        PushAction::Refuse(why) => return Ok(PushResult::Refused(why)),
        PushAction::Push { upstream } => (upstream, None),
        PushAction::ForceWithLease(oid) => (false, Some(oid)),
    };
    if let Some(why) = foreign_worktree(&s.path, &mirror)? {
        return Ok(PushResult::Refused(why));
    }
    let url = reg.url.as_str();
    app.out.step(&format!("pushing {r} ({b}) to {url}…"));
    if let Some(why) = remote_default_refusal(&s.path, url, &b)? {
        return Ok(PushResult::Refused(why));
    }
    // Push the tip checked above, to the registered URL: never `origin`, whose pushurl could send it
    // elsewhere, and never tags.
    let mut args: Vec<String> = vec!["push".into(), "-q".into(), "--no-follow-tags".into()];
    if let Some(oid) = &force {
        args.push(format!("--force-with-lease=refs/heads/{b}:{oid}"));
    }
    args.extend([url.to_string(), format!("{}:refs/heads/{b}", s.tip)]);
    if let Err(e) = git::run(&s.path, &args) {
        return Ok(PushResult::Failed(git::first_line(&e)));
    }
    lease_clear(&mirror, &b)?;
    // What `-u origin` would have done: the tracking ref, and the upstream on a first push.
    let tracking = format!("refs/remotes/origin/{b}");
    git::run(&s.path, ["update-ref", tracking.as_str(), s.tip.as_str()])?;
    if upstream {
        git::run(&s.path, ["config", &format!("branch.{b}.remote"), "origin"])?;
        git::run(
            &s.path,
            [
                "config",
                &format!("branch.{b}.merge"),
                &format!("refs/heads/{b}"),
            ],
        )?;
    }
    Ok(PushResult::Pushed)
}

/// The lease's expected remote commit, when `update` finished the rewrite it records and the local tip
/// is that rewrite or builds on it. A pending lease, or one from a branch rewritten since, is no lease.
fn usable_lease(s: &RepoState, mirror: &Path, b: &str) -> Result<Option<String>> {
    let Some(l) = lease_take(mirror, b)? else {
        return Ok(None);
    };
    let Some((expect, tip)) = l.promoted() else {
        return Ok(None);
    };
    if !s.present || s.tip.is_empty() {
        return Ok(None);
    }
    let descends = git::ok(
        &s.path,
        ["merge-base", "--is-ancestor", tip, s.tip.as_str()],
    )?;
    Ok(descends.then(|| expect.to_string()))
}

/// Why the worktree at `dir` isn't one of `mirror` (its git common dir is elsewhere), if it isn't.
fn foreign_worktree(dir: &Path, mirror: &Path) -> Result<Option<String>> {
    let common = git::run(
        dir,
        ["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    Ok((!same(Path::new(&common), mirror)).then(|| {
        format!(
            "{} is not a worktree of {} (its git dir is {common}); recreate it with projectash open",
            dir.display(),
            mirror.display()
        )
    }))
}

/// Why `b` must not be pushed to `url` after asking the remote for its default branch: it is that
/// default, or the default can't be read.
fn remote_default_refusal(dir: &Path, url: &str, b: &str) -> Result<Option<String>> {
    Ok(match git::default_branch(dir, url) {
        Ok(Some(d)) if d == b => Some(format!("{b} is the default branch of {url}; never pushed")),
        Ok(Some(_)) => None,
        Ok(None) => Some(format!(
            "{url} advertises no default branch (HEAD); set one on the remote, then: projectash push"
        )),
        Err(e) => Some(format!(
            "cannot read the default branch of {url} ({}); check the URL and your access, then: projectash push",
            git::first_line(&e)
        )),
    })
}

pub fn push(app: &App, a: &PushArgs) -> Result<()> {
    let name = app.project_name(None)?;
    let space = app.space()?;
    let p = Project::load(space, &name)?;
    let _lock = lock::workspace(&space.name, &p.name)?;
    let results = push_repos(app, space, &p, &a.repos)?;
    let rows: Vec<Vec<String>> = results
        .iter()
        .map(|(r, res)| vec![r.to_string(), res.describe()])
        .collect();
    for line in out::table(&rows) {
        app.out.say(&line);
    }
    let bad: Vec<&str> = results
        .iter()
        .filter(|(_, r)| r.is_error())
        .map(|(n, _)| &**n)
        .collect();
    if !bad.is_empty() {
        app.out
            .next("fix the repos above by hand, then: projectash push");
        bail!("push did not finish in {}", bad.join(", "));
    }
    app.out.next("projectash status");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::model::GitOp;

    fn state() -> RepoState {
        RepoState {
            repo: "app".parse().unwrap(),
            path: PathBuf::from("/code/work/fix-x/app"),
            present: true,
            branch: Some("fix-x".into()),
            tip: "abc".into(),
            base: "main".into(),
            ahead: 1,
            behind: 0,
            unpushed: Some(1),
            local_only: 1,
            in_review_ref: false,
            dirty: 0,
            blockers: Vec::new(),
            diverged: false,
            merged: false,
            op: None,
            pr: None,
        }
    }

    #[test]
    fn push_action_table() {
        let skip = |s: &str| PushAction::Skip(s.into());
        let cases: Vec<(&str, RepoState, &str, Option<&str>, PushAction)> = vec![
            (
                "missing",
                RepoState {
                    present: false,
                    ..state()
                },
                "main",
                None,
                skip("no worktree"),
            ),
            (
                "detached",
                RepoState {
                    branch: None,
                    ..state()
                },
                "main",
                None,
                skip("detached HEAD"),
            ),
            (
                "base",
                RepoState {
                    branch: Some("release".into()),
                    base: "release".into(),
                    ..state()
                },
                "main",
                None,
                skip("release is a base branch; never pushed"),
            ),
            (
                "default",
                RepoState {
                    branch: Some("main".into()),
                    base: "release".into(),
                    ..state()
                },
                "main",
                Some("lease"),
                skip("main is a base branch; never pushed"),
            ),
            (
                "op in progress",
                RepoState {
                    op: Some(GitOp::Merge),
                    ..state()
                },
                "main",
                None,
                skip("merge in progress"),
            ),
            (
                "no remote branch, ahead",
                RepoState {
                    unpushed: None,
                    ..state()
                },
                "main",
                None,
                PushAction::Push { upstream: true },
            ),
            (
                "no remote branch, nothing ahead",
                RepoState {
                    unpushed: None,
                    ahead: 0,
                    ..state()
                },
                "main",
                None,
                skip("nothing to push"),
            ),
            (
                "unpushed",
                state(),
                "main",
                None,
                PushAction::Push { upstream: false },
            ),
            (
                "diverged with lease",
                RepoState {
                    diverged: true,
                    ..state()
                },
                "main",
                Some("abc123"),
                PushAction::ForceWithLease("abc123".into()),
            ),
            (
                "diverged without lease",
                RepoState {
                    diverged: true,
                    ..state()
                },
                "main",
                None,
                PushAction::Refuse(
                    "origin/fix-x was rewritten by someone else; resolve by hand".into(),
                ),
            ),
            (
                "up to date",
                RepoState {
                    unpushed: Some(0),
                    ..state()
                },
                "main",
                None,
                PushAction::UpToDate,
            ),
        ];
        for (what, s, default, lease, want) in cases {
            assert_eq!(push_action(&s, default, lease), want, "{what}");
        }
    }

    #[test]
    fn push_result_words() {
        assert_eq!(PushResult::Pushed.describe(), "pushed");
        assert_eq!(PushResult::UpToDate.describe(), "up to date");
        assert!(PushResult::Refused("x".into()).is_error());
        assert!(PushResult::Failed("x".into()).is_error());
        assert!(!PushResult::Skipped("x".into()).is_error());
    }
}
