//! `gc [--apply]` (SPEC §15.2): report what can be cleaned up; `--apply` does only the safe part
//! (prune worktree records, delete branches already in `origin/<base>`, drop stale review refs,
//! `git gc --auto`). It never removes a workspace, a worktree or an archive ref, and it changes nothing in
//! a mirror it could not fetch first.

mod report;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow, bail};
use serde::Serialize;

use crate::cli::GcArgs;
use crate::config::Name;
use crate::locate::{App, Space};
use crate::workspace::Project;
use crate::{git, model, paths};
use report::{BranchItem, DiskItem, GcReport, big_children, dir_size, next, render};

/// A direct child of a repo worktree this big is listed under its workspace (`target/`, `node_modules/`).
const BIG: u64 = 100 * 1024 * 1024;
const REVIEW_REFS: &str = "refs/projectash/pr/";

#[derive(Serialize)]
struct Json<'a> {
    gc: &'a GcReport,
    /// What `--apply` did, one line each; empty without it.
    applied: &'a [String],
    next: String,
}

/// One configured repo whose mirror exists.
struct Mirror {
    repo: Name,
    path: PathBuf,
    default: String,
}

pub fn gc(app: &App, a: &GcArgs) -> Result<()> {
    let space = app.space()?;
    let mirrors: Vec<Mirror> = space
        .cfg
        .repos
        .iter()
        .map(|(r, c)| Mirror {
            repo: r.clone(),
            path: space.mirror(r),
            default: c.default.clone(),
        })
        .filter(|m| m.path.is_dir())
        .collect();
    // Ancestry is checked against the freshest origin/<base> (SPEC §7.6): a mirror that can't be fetched
    // is reported, but --apply changes nothing in it.
    let mut unfetched: BTreeSet<Name> = BTreeSet::new();
    if a.apply {
        for m in &mirrors {
            app.out.step(&format!("fetching {}…", m.repo));
            if let Err(e) = git::fetch(&m.path) {
                app.out.warn(&format!(
                    "{}: {}; nothing in it is cleaned up",
                    m.repo,
                    git::first_line(&e)
                ));
                unfetched.insert(m.repo.clone());
            }
        }
    }
    let r = gather(app, space, &mirrors)?;
    let applied = if a.apply {
        let fetched: Vec<&Mirror> = mirrors
            .iter()
            .filter(|m| !unfetched.contains(&m.repo))
            .collect();
        let mut done = apply(space, &fetched, &r)?;
        done.extend(
            unfetched
                .iter()
                .map(|n| format!("skipped {n}: its fetch failed")),
        );
        done
    } else {
        Vec::new()
    };
    let after = GcReport {
        branches: r
            .branches
            .iter()
            .filter(|b| !a.apply || unfetched.iter().any(|n| **n == b.mirror))
            .cloned()
            .collect(),
        ..r.clone()
    };
    let next = next(&after).unwrap_or_else(|| "projectash ls".into());
    if app.g.json {
        app.out.json(&Json {
            gc: &r,
            applied: &applied,
            next,
        })?;
    } else {
        let lines = render(&for_text(&r));
        if lines.is_empty() {
            app.out.row("nothing to clean up");
        }
        for l in lines.iter().chain(&applied) {
            app.out.row(l);
        }
        app.out.next(&next);
    }
    if !unfetched.is_empty() {
        let list: Vec<String> = unfetched.iter().map(|n| n.to_string()).collect();
        bail!(
            "could not fetch {}; nothing was cleaned up there. Check the network or the remote, then: projectash gc --apply",
            list.join(", ")
        );
    }
    Ok(())
}

/// Paths under HOME shown as `~/…` (the text view only; `--json` keeps them absolute).
fn for_text(r: &GcReport) -> GcReport {
    let short = |s: &String| paths::contract(Path::new(s));
    GcReport {
        worktrees: r.worktrees.iter().map(short).collect(),
        disk: r
            .disk
            .iter()
            .map(|d| DiskItem {
                path: short(&d.path),
                ..d.clone()
            })
            .collect(),
        ..r.clone()
    }
}

// ---- Gathering ----

/// What the live projects hold in one repo: their branches, review PR numbers and workspaces.
#[derive(Default)]
struct Live {
    branches: BTreeSet<String>,
    prs: BTreeSet<u64>,
}

fn gather(app: &App, space: &Space, mirrors: &[Mirror]) -> Result<GcReport> {
    let summaries = model::projects(app, space, false)?;
    let mut r = GcReport {
        merged: summaries
            .iter()
            .filter(|p| p.merged)
            .map(|p| p.name.to_string())
            .collect(),
        stale: summaries
            .iter()
            .filter(|p| p.stale && !p.merged)
            .map(|p| p.name.to_string())
            .collect(),
        ..Default::default()
    };

    // Every project in the brain counts as live, even one whose summary failed: gc only ever
    // deletes what ancestry proves, but it leaves a live project's branch to `done`.
    let names = space.projects()?;
    let projects: Vec<Project> = names
        .iter()
        .filter_map(|n| Project::load(space, n).ok())
        .collect();
    let mut kept: Vec<PathBuf> = names.iter().map(|n| real(&space.workspace(n))).collect();
    kept.push(real(&space.root.join("work/main")));

    let per = git::par_map(mirrors, |m| {
        let mut live = Live::default();
        for p in &projects {
            if let Some(pr) = p.cfg.repos.get(&m.repo) {
                live.branches.insert(model::branch_of(p, &m.repo));
                live.prs.extend(pr.pr);
            }
        }
        scan_mirror(m, &live, &kept)
    });
    for (m, res) in mirrors.iter().zip(per) {
        match res {
            Ok((wts, branches)) => {
                r.worktrees.extend(wts);
                r.branches.extend(branches);
            }
            Err(e) => app.out.warn(&format!("skipping mirror {}: {e:#}", m.repo)),
        }
    }
    r.disk = disk(space);
    Ok(r)
}

/// A path with symlinks resolved when it exists (git reports worktree paths resolved).
fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// One record of `git worktree list --porcelain -z`.
#[derive(Default)]
struct Worktree {
    path: PathBuf,
    branch: Option<String>,
    bare: bool,
    prunable: bool,
}

fn worktrees(mirror: &Path) -> Result<Vec<Worktree>> {
    let out = git::run(mirror, ["worktree", "list", "--porcelain", "-z"])?;
    let mut all = Vec::new();
    let mut cur: Option<Worktree> = None;
    for field in out.split('\0') {
        if let Some(p) = field.strip_prefix("worktree ") {
            all.extend(cur.take());
            cur = Some(Worktree {
                path: PathBuf::from(p),
                ..Default::default()
            });
        } else if let Some(w) = cur.as_mut() {
            if let Some(b) = field.strip_prefix("branch ") {
                w.branch = Some(b.to_string());
            } else if field == "bare" {
                w.bare = true;
            } else if field == "prunable" || field.starts_with("prunable ") {
                w.prunable = true;
            }
        }
    }
    all.extend(cur);
    Ok(all)
}

/// One mirror's leftover worktrees and the refs `--apply` may delete: local branches not checked
/// out, not a live project's, whose tip is in `origin/<default>`; and review refs no live project uses.
fn scan_mirror(
    m: &Mirror,
    live: &Live,
    kept: &[PathBuf],
) -> Result<(Vec<String>, Vec<BranchItem>)> {
    let wts = worktrees(&m.path)?;
    let orphans = wts
        .iter()
        .filter(|w| !w.bare && !w.prunable && w.path.exists())
        .filter(|w| !kept.iter().any(|k| real(&w.path).starts_with(k)))
        .map(|w| w.path.display().to_string())
        .collect();
    let checked_out: BTreeSet<&str> = wts.iter().filter_map(|w| w.branch.as_deref()).collect();

    let mut items = Vec::new();
    let base_ref = format!("refs/remotes/origin/{}", m.default);
    let has_base = git::rev(&m.path, &base_ref)?.is_some();
    let heads = git::run(
        &m.path,
        ["for-each-ref", "--format=%(refname)", "refs/heads/"],
    )?;
    for rf in heads.lines() {
        let Some(b) = rf.strip_prefix("refs/heads/") else {
            continue;
        };
        if !has_base || checked_out.contains(rf) || live.branches.contains(b) {
            continue;
        }
        if git::ok(&m.path, ["merge-base", "--is-ancestor", rf, &base_ref])? {
            items.push(BranchItem {
                mirror: m.repo.to_string(),
                branch: b.to_string(),
                reason: format!("in origin/{}", m.default),
            });
        }
    }
    let reviews = git::run(
        &m.path,
        ["for-each-ref", "--format=%(refname)", REVIEW_REFS],
    )?;
    for rf in reviews.lines() {
        let n = rf.strip_prefix(REVIEW_REFS).and_then(|n| n.parse().ok());
        if !n.is_some_and(|n| live.prs.contains(&n)) {
            items.push(BranchItem {
                mirror: m.repo.to_string(),
                branch: rf.to_string(),
                reason: "no project reviews it".into(),
            });
        }
    }
    Ok((orphans, items))
}

/// Every folder in `work/` with its big repo children, then every mirror in `repos/`.
fn disk(space: &Space) -> Vec<DiskItem> {
    let ws = dirs(&space.root.join("work"));
    let mut out = git::par_map(&ws, |w| workspace_disk(w));
    let mirrors = dirs(&space.root.join("repos"));
    out.extend(git::par_map(&mirrors, |m| DiskItem {
        path: m.display().to_string(),
        bytes: dir_size(m),
        big: Vec::new(),
    }));
    out
}

fn dirs(parent: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// One workspace's size, walking each file once: a repo worktree (a child with `.git`) is sized
/// child by child, so its big children come out of the same walk.
fn workspace_disk(ws: &Path) -> DiskItem {
    let mut bytes = 0;
    let mut big = Vec::new();
    for (child, n) in big_children(ws, 0) {
        let is_repo = child.join(".git").exists() && !child.is_symlink();
        if !is_repo {
            bytes += n;
            continue;
        }
        let repo = child.file_name().map(|s| s.to_string_lossy().into_owned());
        let repo = repo.unwrap_or_default();
        bytes += n;
        for (g, gn) in big_children(&child, BIG) {
            let name = g.file_name().map(|s| s.to_string_lossy().into_owned());
            big.push((format!("{repo}/{}", name.unwrap_or_default()), gn));
        }
    }
    DiskItem {
        path: ws.display().to_string(),
        bytes,
        big,
    }
}

// ---- --apply ----

/// The safe part, one line per action: prune worktree records, delete the listed refs (branches
/// only through `model::delete_merged_branch`), `git gc --auto`. Never a workspace or a worktree.
fn apply(space: &Space, mirrors: &[&Mirror], r: &GcReport) -> Result<Vec<String>> {
    let mut done = Vec::new();
    for m in mirrors {
        let n = worktrees(&m.path)?.iter().filter(|w| w.prunable).count();
        git::run(&m.path, ["worktree", "prune"])?;
        if n > 0 {
            done.push(format!(
                "pruned {} in {}",
                crate::space::plural(n, "worktree record"),
                m.repo
            ));
        }
        for b in r.branches.iter().filter(|b| b.mirror == *m.repo) {
            done.push(delete(space, m, &b.branch)?);
        }
        git::run(&m.path, ["gc", "--auto", "--quiet"])?;
    }
    if !mirrors.is_empty() {
        done.push(format!(
            "ran git gc --auto in {}",
            crate::space::plural(mirrors.len(), "mirror")
        ));
    }
    Ok(done)
}

fn delete(space: &Space, m: &Mirror, branch: &str) -> Result<String> {
    if branch.starts_with(REVIEW_REFS) {
        // Origin's PR head, fetched for review: `review` fetches it again. Deleted only at the
        // commit gc saw.
        return Ok(match git::rev(&m.path, branch)? {
            Some(oid) => {
                git::run(&m.path, ["update-ref", "-d", branch, &oid])?;
                format!("deleted {branch} in {}", m.repo)
            }
            None => format!("{branch} in {} is already gone", m.repo),
        });
    }
    let project = owner(space, branch)?;
    Ok(
        if model::delete_merged_branch(&m.path, &project, &m.repo, branch, &m.default)? {
            format!("deleted branch {branch} in {}", m.repo)
        } else {
            format!(
                "kept branch {branch} in {}: it moved or is checked out",
                m.repo
            )
        },
    )
}

/// The archive name for commits only `branch`'s reflog reaches: the project it was made for
/// (`branch` without the space's prefix), else `gc`.
fn owner(space: &Space, branch: &str) -> Result<Name> {
    let b = branch
        .strip_prefix(space.cfg.branch_prefix.as_str())
        .unwrap_or(branch);
    Name::slug(b)
        .parse()
        .or_else(|_| "gc".parse())
        .map_err(|e: String| anyhow!(e))
}
