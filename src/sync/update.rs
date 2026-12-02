//! `update [--continue|--skip|--abort] [--merge] [--autostash]` (SPEC §7.5): rebase (or merge) every repo
//! of the project onto its base, dependency order first. The run's state is [`UpdateToml`], saved before
//! every git operation that changes a branch; this file gathers, checks and runs git around its
//! transitions.

use std::path::{Path, PathBuf};
use std::process::Output;

use anyhow::{Context, Result, bail};

use super::record_fetch;
use super::update_state::{RepoStep, Resume, Seen, UpdateToml, check, finished, resume};
use crate::cli::UpdateArgs;
use crate::config::{Name, Strategy};
use crate::locate::{App, Space};
use crate::model::{self, GitOp, RepoState};
use crate::multi::{lease_begin, lease_discard, lease_promote, lease_take, topo};
use crate::space::plural;
use crate::workspace::Project;
use crate::{error, git, lock, out};

const RESUME: &str = "projectash update --continue   (or --skip this repo, or --abort)";

/// How one step of the run ended.
enum Step {
    Updated,
    Current,
    /// Stopped and recoverable: `what` happened, `why` is git's reason. Saved, exit 4.
    Paused {
        what: String,
        why: Vec<String>,
    },
    /// The worktree isn't what update.toml recorded; nothing was touched (exit 3).
    Refused(String),
}

/// How `--skip`/`--abort` left the current repo.
enum Unwound {
    /// Its operation had already finished: the update stays.
    Kept,
    /// Back where it started (or never started).
    Undone,
    Refused(String),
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
            drive(app, space, &p, &mut st, &file, &order)
        }
        // --abort first checks only the repo it stopped in: the repos not reached yet don't matter.
        (Some(st), true) if a.abort => abort(app, space, &p, st, &file),
        (Some(mut st), true) => {
            let rest = st.remaining.clone();
            preflight(space, &p, &rest, st.autostash)?;
            if a.skip {
                if let (Some(r), Some(rec)) = (st.current.clone(), st.step.clone()) {
                    match unwind(space, &p, &r, &rec)? {
                        Unwound::Kept => st.ok(true),
                        Unwound::Undone => st.skip(),
                        Unwound::Refused(why) => return Err(refused(&r, &why)),
                    }
                } else {
                    st.skip();
                }
                st.save(&file)?;
            }
            drive(app, space, &p, &mut st, &file, &order)
        }
    }
}

fn abort(app: &App, space: &Space, p: &Project, mut st: UpdateToml, file: &Path) -> Result<()> {
    if let (Some(r), Some(rec)) = (st.current.clone(), st.step.clone()) {
        match unwind(space, p, &r, &rec)? {
            Unwound::Kept => st.ok(true),
            Unwound::Undone => {}
            Unwound::Refused(why) => return Err(refused(&r, &why)),
        }
    }
    std::fs::remove_file(file).with_context(|| format!("cannot delete {}", file.display()))?;
    let kept = st.abort();
    app.out.say(&if kept.is_empty() {
        "update aborted; no repo was updated".to_string()
    } else {
        format!("update aborted; kept updates in: {}", join(&kept))
    });
    app.out.next("projectash status");
    Ok(())
}

/// `git fetch` every mirror of the run, ignoring the TTL (`--no-fetch` still skips it). A failure warns
/// and leaves that repo on its last fetched state.
fn fetch(app: &App, space: &Space, repos: &[Name]) -> Result<()> {
    if app.g.no_fetch {
        return Ok(());
    }
    let mirrors: Vec<(Name, PathBuf)> = repos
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

/// Refuse, before touching anything, when a repo of `repos` is missing, mid-operation, detached or on
/// another branch than the project's, or dirty with its base moved and no autostash (exit 3).
fn preflight(space: &Space, p: &Project, repos: &[Name], autostash: bool) -> Result<()> {
    let states = git::par_map(repos, |r| model::repo_state(space, p, r, None));
    let mut why = Vec::new();
    let mut dirty = false;
    for (r, s) in repos.iter().zip(states) {
        let s = s.with_context(|| format!("cannot read {r} in project {}", p.name))?;
        why.extend(refusals(&s, &model::branch_of(p, r), autostash)?);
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

/// Why `s` can't be updated as the project branch `want`.
fn refusals(s: &RepoState, want: &str, autostash: bool) -> Result<Vec<String>> {
    let r = &s.repo;
    if !s.present {
        return Ok(vec![format!("{r}: worktree missing (→ projectash open)")]);
    }
    if let Some(op) = s.op {
        return Ok(vec![format!("{r}: {} in progress", op.name())]);
    }
    match s.branch.as_deref() {
        None => return Ok(vec![format!("{r}: detached HEAD")]),
        Some(b) if b != want => {
            return Ok(vec![format!(
                "{r}: on branch {b}, not {want} (→ git switch {want})"
            )]);
        }
        Some(_) => {}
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

/// Run the state machine to the end or the next pause. update.toml is saved after every repo and
/// before every git operation, so whatever stops the run leaves it resumable.
fn drive(
    app: &App,
    space: &Space,
    p: &Project,
    st: &mut UpdateToml,
    file: &Path,
    order: &[Name],
) -> Result<()> {
    while let Some(repo) = st.next() {
        let res = match st.step.clone() {
            None => fresh(app, space, p, &repo, st, file),
            Some(rec) => resumed(app, space, p, &repo, &rec, st.autostash),
        };
        match res {
            Ok(Step::Updated) => st.ok(true),
            Ok(Step::Current) => st.ok(false),
            Ok(Step::Paused { what, why }) => {
                return pause(app, st, file, order, &repo, &what, &why);
            }
            Ok(Step::Refused(why)) => return Err(refused(&repo, &why)),
            Err(e) => {
                let why = format!("{e:#}");
                let why: Vec<String> = why.lines().map(str::to_string).collect();
                return pause(
                    app,
                    st,
                    file,
                    order,
                    &repo,
                    &format!("{repo}: stopped"),
                    &why,
                );
            }
        }
        st.save(file)?;
    }
    if file.exists() {
        std::fs::remove_file(file).with_context(|| format!("cannot delete {}", file.display()))?;
    }
    summary(app, st, order);
    let mut leased = false;
    for r in order {
        leased |= lease_take(&space.mirror(r), &model::branch_of(p, r))?
            .is_some_and(|l| l.promoted().is_some());
    }
    app.out.next(if leased {
        "projectash push"
    } else {
        "projectash status"
    });
    Ok(())
}

/// Save the pause and exit 4: the summary, what stopped, git's reason, then the `→` line.
fn pause(
    app: &App,
    st: &UpdateToml,
    file: &Path,
    order: &[Name],
    repo: &Name,
    what: &str,
    why: &[String],
) -> Result<()> {
    st.save(file)?;
    summary(app, st, order);
    app.out.say(what);
    for l in why {
        app.out.say(&format!("  {l}"));
    }
    app.out.next(RESUME);
    let what = what.strip_prefix(&format!("{repo}: ")).unwrap_or(what);
    Err(error::paused(format!("update paused in {repo}: {what}")))
}

fn refused(repo: &Name, why: &str) -> anyhow::Error {
    error::safety(format!(
        "{repo}: {why}; update changed nothing\n→ put it back by hand, then: projectash update --continue (or --skip, --abort)"
    ))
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

/// A repo the run hasn't started anything in: if its base moved, record the step (checkpoint), then
/// rebase/merge onto the `origin/<base>` commit captured here.
fn fresh(
    app: &App,
    space: &Space,
    p: &Project,
    repo: &Name,
    st: &mut UpdateToml,
    file: &Path,
) -> Result<Step> {
    let s = model::repo_state(space, p, repo, None)?;
    let b = model::branch_of(p, repo);
    let why = refusals(&s, &b, st.autostash)?;
    if !why.is_empty() {
        bail!("{}", why.join("; "));
    }
    if s.behind == 0 {
        return Ok(Step::Current);
    }
    let onto = git::rev(&s.path, &format!("refs/remotes/origin/{}", s.base))?
        .with_context(|| format!("origin/{} is missing in {}", s.base, s.path.display()))?;
    let rec = RepoStep {
        op: st.strategy,
        branch: b,
        start: s.tip.clone(),
        onto,
    };
    st.step = Some(rec.clone());
    st.save(file)?;
    run_op(app, space, repo, &s.path, &s.base, &rec, st.autostash)
}

/// The repo a pause (or a crash) left the run in: check the worktree against the step, then finish,
/// rerun or accept what git did.
fn resumed(
    app: &App,
    space: &Space,
    p: &Project,
    repo: &Name,
    rec: &RepoStep,
    autostash: bool,
) -> Result<Step> {
    let s = model::repo_state(space, p, repo, None)?;
    if !s.present {
        bail!("{repo}: worktree missing; projectash open, or projectash update --skip");
    }
    let seen = seen(&s.path, s.op, &rec.onto)?;
    if let Err(why) = check(rec, &seen) {
        return Ok(Step::Refused(why));
    }
    match resume(rec, &seen) {
        Err(why) => Ok(Step::Refused(why)),
        Ok(Resume::Conflict(files)) => Ok(Step::Paused {
            what: format!("{repo}: conflict in {}", files.join(", ")),
            why: Vec::new(),
        }),
        Ok(Resume::Finish) => {
            let args: &[&str] = match rec.op {
                Strategy::Rebase => &["rebase", "--continue"],
                Strategy::Merge => &["commit", "--no-edit"],
            };
            let out = git_quiet(&s.path, args)?;
            settle(space, repo, &s.path, rec, args, &out)
        }
        Ok(Resume::Rerun) => run_op(app, space, repo, &s.path, &s.base, rec, autostash),
        Ok(Resume::Done) => done(space, repo, &s.path, rec),
    }
}

/// Rebase/merge `dir` onto `rec.onto`. A rebase that drops pushed commits records a pending lease first.
fn run_op(
    app: &App,
    space: &Space,
    repo: &Name,
    dir: &Path,
    base: &str,
    rec: &RepoStep,
    autostash: bool,
) -> Result<Step> {
    let mirror = space.mirror(repo);
    if rec.op == Strategy::Rebase
        && let Some(expect) = lease_expect(dir, &mirror, &rec.branch, &rec.start)?
    {
        lease_begin(&mirror, &rec.branch, &expect)?;
    }
    app.out.step(&format!(
        "{repo}: {}ing {} onto origin/{base}…",
        verb(rec.op).trim_end_matches('e'),
        rec.branch
    ));
    let msg = format!("Merge origin/{base} into {}", rec.branch);
    let mut args: Vec<&str> = match rec.op {
        Strategy::Rebase => vec!["rebase"],
        Strategy::Merge => vec!["merge", "--no-edit", "-m", &msg],
    };
    if autostash {
        args.push("--autostash");
    }
    args.push(&rec.onto);
    let out = git_quiet(dir, &args)?;
    settle(space, repo, dir, rec, &args, &out)
}

/// The `origin/<branch>` commit a rebase of `start` drops, read once: the remote branch when `start`
/// contains it, or the lease of an earlier rewrite not pushed yet that `start` still builds on. `None`:
/// no pushed commit is dropped.
fn lease_expect(dir: &Path, mirror: &Path, b: &str, start: &str) -> Result<Option<String>> {
    let Some(pushed) = git::rev(dir, &format!("refs/remotes/origin/{b}"))? else {
        return Ok(None);
    };
    if is_ancestor(dir, &pushed, start)? {
        return Ok(Some(pushed));
    }
    let carried = match lease_take(mirror, b)?.as_ref().and_then(|l| l.promoted()) {
        Some((expect, tip)) => expect == pushed && is_ancestor(dir, tip, start)?,
        None => false,
    };
    Ok(carried.then_some(pushed))
}

/// What a rebase/merge/continue that git ran left: updated, or a pause with git's reason. Exit 0 with
/// unmerged files is an autostash that didn't apply cleanly.
fn settle(
    space: &Space,
    repo: &Name,
    dir: &Path,
    rec: &RepoStep,
    args: &[&str],
    out: &Output,
) -> Result<Step> {
    let files = conflicted(dir)?;
    let what = if out.status.success() {
        if files.is_empty() {
            return done(space, repo, dir, rec);
        }
        format!(
            "{repo}: git {} finished, but restoring the autostash left conflicts in {}",
            args[0],
            files.join(", ")
        )
    } else if files.is_empty() {
        format!("{repo}: git {} stopped", args[0])
    } else {
        format!("{repo}: conflict in {}", files.join(", "))
    };
    Ok(Step::Paused {
        what,
        why: git_reason(out),
    })
}

/// The operation finished: a rebase's pending lease becomes usable, for the tip it produced.
fn done(space: &Space, repo: &Name, dir: &Path, rec: &RepoStep) -> Result<Step> {
    if rec.op == Strategy::Rebase {
        let tip = git::rev(dir, "HEAD")?
            .with_context(|| format!("{} has no HEAD commit", dir.display()))?;
        lease_promote(&space.mirror(repo), &rec.branch, &tip)?;
    }
    Ok(Step::Updated)
}

/// `--skip`/`--abort` on the repo the run stopped in: check it against the step, abort the operation in
/// progress, then keep a finished one or drop the pending lease.
fn unwind(space: &Space, p: &Project, repo: &Name, rec: &RepoStep) -> Result<Unwound> {
    let s = model::repo_state(space, p, repo, None)?;
    let mirror = space.mirror(repo);
    if !s.present {
        lease_discard(&mirror, &rec.branch)?;
        return Ok(Unwound::Undone);
    }
    let seen = seen(&s.path, s.op, &rec.onto)?;
    if let Err(why) = check(rec, &seen) {
        return Ok(Unwound::Refused(why));
    }
    if let Some(op) = seen.op {
        abort_op(&s.path, op)?;
    }
    let head = git::rev(&s.path, "HEAD")?.unwrap_or_default();
    if finished(rec, &head, is_ancestor(&s.path, &rec.onto, &head)?) {
        done(space, repo, &s.path, rec)?;
        return Ok(Unwound::Kept);
    }
    lease_discard(&mirror, &rec.branch)?;
    Ok(Unwound::Undone)
}

/// What the worktree at `dir` shows, for comparing with a recorded step whose target is `onto`.
fn seen(dir: &Path, op: Option<GitOp>, onto: &str) -> Result<Seen> {
    let git_dir = PathBuf::from(git::run(dir, ["rev-parse", "--absolute-git-dir"])?);
    let read = |f: &str| {
        std::fs::read_to_string(git_dir.join(f))
            .ok()
            .and_then(|t| t.lines().next().map(|l| l.trim().to_string()))
    };
    let (branch, at) = match op {
        Some(GitOp::Rebase) => {
            let d = ["rebase-merge", "rebase-apply"]
                .into_iter()
                .find(|d| git_dir.join(d).is_dir())
                .unwrap_or("rebase-merge");
            let head = read(&format!("{d}/head-name"))
                .map(|h| h.strip_prefix("refs/heads/").unwrap_or(&h).to_string());
            (head, read(&format!("{d}/onto")))
        }
        Some(GitOp::Merge) => (head_branch(dir)?, read("MERGE_HEAD")),
        _ => (head_branch(dir)?, None),
    };
    let head = git::rev(dir, "HEAD")?.unwrap_or_default();
    Ok(Seen {
        op,
        branch,
        onto: at,
        has_onto: is_ancestor(dir, onto, &head)?,
        head,
        unmerged: conflicted(dir)?,
    })
}

fn head_branch(dir: &Path) -> Result<Option<String>> {
    let out = git::raw(dir, ["symbolic-ref", "-q", "--short", "HEAD"])?;
    Ok(out
        .status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

/// `a` is `b` or an ancestor of it. A commit git doesn't have counts as no.
fn is_ancestor(dir: &Path, a: &str, b: &str) -> Result<bool> {
    if a.is_empty() || b.is_empty() {
        return Ok(false);
    }
    git::ok(dir, ["merge-base", "--is-ancestor", a, b])
}

/// git's reason for stopping: its `error:`/`fatal:`/`CONFLICT` lines (with the indented lines under
/// them) when it printed any, else everything but hints.
fn git_reason(out: &Output) -> Vec<String> {
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with("hint:"))
        .collect();
    let key = |l: &str| {
        ["error:", "fatal:", "CONFLICT"]
            .iter()
            .any(|k| l.starts_with(k))
    };
    let picked: Vec<&str> = if lines.iter().any(|l| key(l)) {
        let mut keep = false;
        lines
            .into_iter()
            .filter(|l| {
                keep = key(l) || (keep && l.starts_with(char::is_whitespace));
                keep
            })
            .collect()
    } else {
        lines
    };
    picked.into_iter().map(|l| l.trim().to_string()).collect()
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

/// Abort the rebase or merge in progress in `dir` (for --skip and --abort, after [`check`]).
fn abort_op(dir: &Path, op: GitOp) -> Result<()> {
    let args: &[&str] = match op {
        GitOp::Rebase => &["rebase", "--abort"],
        GitOp::Merge => &["merge", "--abort"],
        GitOp::CherryPick => return Ok(()),
    };
    let out = git_quiet(dir, args)?;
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
