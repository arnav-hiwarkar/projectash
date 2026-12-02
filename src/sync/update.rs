//! `update [--continue|--skip|--abort] [--merge] [--autostash]` (SPEC §7.5): rebase (or merge) every repo
//! of the project onto its base, dependency order first. The run's state is [`UpdateToml`]; this file
//! only gathers, checks and runs git around its transitions.

use std::path::Path;
use std::process::Output;

use anyhow::{Context, Result, anyhow, bail};

use super::record_fetch;
use super::update_state::UpdateToml;
use crate::cli::UpdateArgs;
use crate::config::{Name, Strategy};
use crate::locate::{App, Space};
use crate::model::{self, GitOp, RepoState};
use crate::multi::{lease_record, lease_take, topo};
use crate::space::plural;
use crate::workspace::Project;
use crate::{error, git, lock, out};

const RESUME: &str = "projectash update --continue   (or --skip this repo, or --abort)";

/// How one step of the run ended.
enum Step {
    Updated,
    Current,
    Conflict(Vec<String>),
}

pub fn update(app: &App, a: &UpdateArgs) -> Result<()> {
    let name = app.project_name(None)?;
    let inst = app.instance()?;
    let space = app.space()?;
    let p = Project::load(space, &name)?;
    let _lock = lock::workspace(&space.name, &p.name)?;
    let file = p.ws.join(".projectash/update.toml");
    let all: Vec<Name> = p.cfg.repos.keys().cloned().collect();
    let order = topo(space, &all)?;
    let flag = a.cont || a.skip || a.abort;
    match (UpdateToml::load(&file)?, flag) {
        (Some(st), false) => {
            let at = st
                .current
                .clone()
                .or_else(|| st.remaining.first().cloned())
                .map_or_else(|| p.name.to_string(), |r| r.to_string());
            Err(error::paused(format!(
                "update paused in {at} → projectash update --continue (or --skip, --abort)"
            )))
        }
        (None, true) => Err(error::usage(format!(
            "no paused update in {}; start one with: projectash update",
            p.name
        ))),
        (None, false) => {
            let strategy = if a.merge {
                Strategy::Merge
            } else {
                inst.cfg.update.strategy
            };
            let autostash = a.autostash || inst.cfg.update.autostash;
            fetch(app, space, &order)?;
            preflight(space, &p, &order, autostash)?;
            let mut st = UpdateToml::start(strategy, autostash, order.clone());
            drive(app, space, &p, &mut st, &file, &order, false)
        }
        (Some(mut st), true) => {
            let rest = st.remaining.clone();
            preflight(space, &p, &rest, st.autostash)?;
            let current = st.current.clone();
            if a.cont {
                return drive(app, space, &p, &mut st, &file, &order, true);
            }
            if let Some(r) = &current {
                abort_op(space, &p, r)?;
            }
            if a.skip {
                st.skip();
                return drive(app, space, &p, &mut st, &file, &order, false);
            }
            std::fs::remove_file(&file)
                .with_context(|| format!("cannot delete {}", file.display()))?;
            let kept = st.abort();
            app.out.say(&if kept.is_empty() {
                "update aborted; no repo was updated".to_string()
            } else {
                format!("update aborted; kept updates in: {}", join(&kept))
            });
            app.out.next("projectash status");
            Ok(())
        }
    }
}

/// `git fetch` every mirror of the run, ignoring the TTL (`--no-fetch` still skips it). A failure warns
/// and leaves that repo on its last fetched state.
fn fetch(app: &App, space: &Space, repos: &[Name]) -> Result<()> {
    if app.g.no_fetch {
        return Ok(());
    }
    let mirrors: Vec<(Name, std::path::PathBuf)> = repos
        .iter()
        .map(|r| (r.clone(), space.mirror(r)))
        .filter(|(_, m)| m.exists())
        .collect();
    if mirrors.is_empty() {
        return Ok(());
    }
    app.out.step(&format!(
        "fetching {} in {}…",
        plural(mirrors.len(), "repo"),
        space.name
    ));
    let res = git::par_map(&mirrors, |(_, m)| git::fetch(m));
    let mut done = Vec::new();
    for ((r, m), res) in mirrors.into_iter().zip(res) {
        match res {
            Ok(()) => done.push(m),
            Err(e) => app.out.warn(&format!(
                "{r}: fetch failed ({}); using the last fetched state",
                git::first_line(&e)
            )),
        }
    }
    record_fetch(&done)
}

/// Refuse, before touching anything, when a repo of `repos` is missing, mid-operation or detached, or
/// dirty with its base moved and no autostash (exit 3).
fn preflight(space: &Space, p: &Project, repos: &[Name], autostash: bool) -> Result<()> {
    let states = git::par_map(repos, |r| model::repo_state(space, p, r, None));
    let mut why = Vec::new();
    let mut dirty = false;
    for (r, s) in repos.iter().zip(states) {
        let s = s.with_context(|| format!("cannot read {r} in project {}", p.name))?;
        why.extend(refusals(&s, autostash)?);
        dirty |= !autostash && s.dirty > 0 && s.behind > 0;
    }
    if why.is_empty() {
        return Ok(());
    }
    let fix = if dirty {
        "commit or stash them, or pass --autostash"
    } else {
        "resolve them by hand"
    };
    Err(error::safety(format!(
        "update refused; nothing was changed:\n  {}\n→ {fix}, then: projectash update",
        why.join("\n  ")
    )))
}

fn refusals(s: &RepoState, autostash: bool) -> Result<Vec<String>> {
    let r = &s.repo;
    if !s.present {
        return Ok(vec![format!("{r}: worktree missing (→ projectash open)")]);
    }
    if let Some(op) = s.op {
        return Ok(vec![format!("{r}: {} in progress", op.name())]);
    }
    if s.branch.is_none() {
        return Ok(vec![format!("{r}: detached HEAD")]);
    }
    if s.dirty > 0 && s.behind > 0 && !autostash {
        return Ok(dirty_files(&s.path)?
            .into_iter()
            .map(|f| format!("{r}: {f}"))
            .collect());
    }
    Ok(Vec::new())
}

fn dirty_files(dir: &Path) -> Result<Vec<String>> {
    let st = git::run(dir, ["status", "--porcelain=v1", "--untracked-files=all"])?;
    Ok(st
        .lines()
        .filter_map(|l| l.get(3..))
        .map(str::to_string)
        .collect())
}

/// Run the state machine to the end or the next pause. `resumed`: the first repo is the one a pause
/// stopped in (`--continue`).
fn drive(
    app: &App,
    space: &Space,
    p: &Project,
    st: &mut UpdateToml,
    file: &Path,
    order: &[Name],
    mut resumed: bool,
) -> Result<()> {
    while let Some(repo) = st.next() {
        match step(app, space, p, &repo, st.strategy, st.autostash, resumed) {
            Ok(Step::Updated) => st.ok(true),
            Ok(Step::Current) => st.ok(false),
            Ok(Step::Conflict(files)) => {
                st.save(file)?;
                summary(app, st, order);
                app.out.say(&if files.is_empty() {
                    format!("{repo}: stopped mid-{}", verb(st.strategy))
                } else {
                    format!("{repo}: conflict in {}", files.join(", "))
                });
                app.out.say(&format!("fix it, then: {RESUME}"));
                return Err(error::paused(format!("update paused in {repo}")));
            }
            Err(e) => {
                st.save(file)?;
                return Err(e.context(format!("update stopped in {repo}; fix it, then: {RESUME}")));
            }
        }
        resumed = false;
    }
    if file.exists() {
        std::fs::remove_file(file).with_context(|| format!("cannot delete {}", file.display()))?;
    }
    summary(app, st, order);
    let mut leased = false;
    for r in order {
        leased |= lease_take(&space.mirror(r), &model::branch_of(p, r))?.is_some();
    }
    app.out.next(if leased {
        "projectash push"
    } else {
        "projectash status"
    });
    Ok(())
}

fn summary(app: &App, st: &UpdateToml, order: &[Name]) {
    for line in out::table(&st.rows(order)) {
        app.out.say(&line);
    }
}

fn verb(s: Strategy) -> &'static str {
    match s {
        Strategy::Rebase => "rebase",
        Strategy::Merge => "merge",
    }
}

/// One repo: finish the paused operation when `resumed`, then rebase/merge onto `origin/<base>` if
/// the base still moved. A branch that was pushed gets its lease recorded before a rebase rewrites it.
fn step(
    app: &App,
    space: &Space,
    p: &Project,
    repo: &Name,
    strategy: Strategy,
    autostash: bool,
    resumed: bool,
) -> Result<Step> {
    let mut s = model::repo_state(space, p, repo, None)?;
    if resumed {
        if !s.present {
            bail!("{repo}: worktree missing; projectash open, or projectash update --skip");
        }
        let files = conflicted(&s.path)?;
        if !files.is_empty() {
            return Ok(Step::Conflict(files));
        }
        let finish: Option<&[&str]> = match s.op {
            Some(GitOp::Rebase) => Some(&["rebase", "--continue"]),
            Some(GitOp::Merge) => Some(&["commit", "--no-edit"]),
            Some(GitOp::CherryPick) => {
                bail!("{repo}: a cherry-pick is in progress; finish or abort it by hand")
            }
            None => None,
        };
        if let Some(args) = finish {
            let out = git_quiet(&s.path, args)?;
            if !out.status.success() {
                return stopped(&s.path, args, &out);
            }
            s = model::repo_state(space, p, repo, None)?;
        }
    }
    if s.behind == 0 {
        return Ok(if resumed {
            Step::Updated
        } else {
            Step::Current
        });
    }
    let Some(b) = s.branch.clone() else {
        bail!("{repo}: detached HEAD; check out the project branch, then: {RESUME}");
    };
    let onto = format!("refs/remotes/origin/{}", s.base);
    if strategy == Strategy::Rebase {
        let pushed = format!("refs/remotes/origin/{b}");
        if let Some(oid) = git::rev(&s.path, &pushed)?
            && git::ok(
                &s.path,
                ["merge-base", "--is-ancestor", pushed.as_str(), "HEAD"],
            )?
        {
            lease_record(&space.mirror(repo), &b, &oid)?;
        }
    }
    app.out.step(&format!(
        "{repo}: {}ing {b} onto origin/{}…",
        verb(strategy).trim_end_matches('e'),
        s.base
    ));
    let mut args: Vec<&str> = match strategy {
        Strategy::Rebase => vec!["rebase"],
        Strategy::Merge => vec!["merge", "--no-edit"],
    };
    if autostash {
        args.push("--autostash");
    }
    args.push(&onto);
    let out = git_quiet(&s.path, &args)?;
    if !out.status.success() {
        return stopped(&s.path, &args, &out);
    }
    Ok(Step::Updated)
}

/// A rebase/merge/commit that exited non-zero: a conflict (or any stop that left the operation in
/// progress) pauses; anything else is an error.
fn stopped(dir: &Path, args: &[&str], out: &Output) -> Result<Step> {
    let files = conflicted(dir)?;
    if !files.is_empty() || in_progress(dir)? {
        return Ok(Step::Conflict(files));
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let msg = if stderr.trim().is_empty() {
        stdout.trim().to_string()
    } else {
        stderr.trim().to_string()
    };
    Err(anyhow!(
        "git {} failed in {}: {msg}",
        args.join(" "),
        dir.display()
    ))
}

/// git with `GIT_EDITOR=:` (git's built-in no-op editor; needs no `true` on PATH), so no step ever
/// waits for an editor.
fn git_quiet(dir: &Path, args: &[&str]) -> Result<Output> {
    git::raw_env(dir, &[("GIT_EDITOR", ":")], args)
}

fn conflicted(dir: &Path) -> Result<Vec<String>> {
    let out = git::run(dir, ["diff", "--name-only", "--diff-filter=U"])?;
    Ok(out.lines().map(str::to_string).collect())
}

fn in_progress(dir: &Path) -> Result<bool> {
    let git_dir = git::run(dir, ["rev-parse", "--absolute-git-dir"])?;
    let g = Path::new(&git_dir);
    Ok(["rebase-merge", "rebase-apply", "MERGE_HEAD"]
        .iter()
        .any(|f| g.join(f).exists()))
}

/// Abort whatever operation `repo` has in progress (for --skip and --abort).
fn abort_op(space: &Space, p: &Project, repo: &Name) -> Result<()> {
    let dir = p.ws.join(&**repo);
    if !dir.is_dir() {
        return Ok(());
    }
    let s = model::repo_state(space, p, repo, None)?;
    let args: &[&str] = match s.op {
        Some(GitOp::Rebase) => &["rebase", "--abort"],
        Some(GitOp::Merge) => &["merge", "--abort"],
        _ => return Ok(()),
    };
    let out = git_quiet(&dir, args)?;
    if !out.status.success() {
        bail!(
            "git {} failed in {}: {}; resolve it by hand",
            args.join(" "),
            dir.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

fn join(v: &[Name]) -> String {
    v.iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}
