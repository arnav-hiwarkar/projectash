//! The overview workspace `work/main` (SPEC §7.3): every space repo detached at `origin/<default>`.
//! `main` creates it; `sync` moves what is clean and never creates it. Only worktrees of the space's
//! mirrors are ever moved: a symlink or someone else's checkout at a repo's path is left alone.

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

use super::refresh::{guard, refresh_main};
use super::spawn::{links_into, worktree_at};
use crate::config::{Name, RepoConfig};
use crate::locate::{App, Instance, Space};
use crate::lock;
use crate::{error, git, out, paths};

/// What happened to one repo of work/main.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Added,
    Moved(u32),
    UpToDate,
    /// Dirty or holding commits not on `origin/<default>`: left where it was.
    Kept(String),
    /// Not a worktree of the repo's mirror (someone else's checkout): never touched.
    Foreign,
}

/// One result per space repo.
pub type Rows = Vec<(Name, Result<Step>)>;

pub fn main_name() -> Result<Name> {
    "main".parse().map_err(|e: String| anyhow!(e))
}

/// Bring `<root>/work/main` to every repo's `origin/<default>` and regenerate its files, under the brain
/// lock then the workspace lock. Missing repos are added; with `create = false` a missing work/main is
/// left missing (`None`). Per-repo failures are rows, not errors. Refuses (exit 3) before any write when
/// work/main is a symlink or inside a git work tree (`refresh::guard`).
pub fn refresh_overview(
    app: &App,
    inst: &Instance,
    space: &Space,
    create: bool,
) -> Result<Option<Rows>> {
    let _brain = lock::brain(&inst.root)?;
    let space = inst.space(&space.name)?;
    let main = main_name()?;
    let ws = space.workspace(&main);
    if !create && !ws.is_dir() {
        return Ok(None);
    }
    let _ws = lock::workspace(&space.name, &main)?;
    guard(&ws)?;
    let rows = space
        .cfg
        .repos
        .iter()
        .map(|(r, c)| (r.clone(), one(&space, &ws, r, c)))
        .collect();
    refresh_main(app, inst, &space, &main)?;
    Ok(Some(rows))
}

fn one(space: &Space, ws: &Path, r: &Name, cfg: &RepoConfig) -> Result<Step> {
    let mirror = space.mirror(r);
    if !mirror.exists() {
        bail!(
            "no mirror at {} → projectash sync",
            paths::contract(&mirror)
        );
    }
    let target = format!("refs/remotes/origin/{}", cfg.default);
    let Some(sha) = git::rev(&mirror, &target)? else {
        bail!(
            "no origin/{} in {}; fix the default in space.toml → projectash sync",
            cfg.default,
            paths::contract(&mirror)
        );
    };
    let path = ws.join(&**r);
    let Ok(meta) = path.symlink_metadata() else {
        git::run(&mirror, ["worktree", "prune"])?;
        std::fs::create_dir_all(ws).with_context(|| format!("cannot create {}", ws.display()))?;
        git::run(
            &mirror,
            [
                "worktree".as_ref(),
                "add".as_ref(),
                "--detach".as_ref(),
                path.as_os_str(),
                sha.as_ref(),
            ],
        )?;
        return Ok(Step::Added);
    };
    if meta.file_type().is_symlink() {
        return Err(error::safety(format!(
            "{} is a symlink; projectash moves only real worktrees: move the link away, then run the command again",
            paths::contract(&path)
        )));
    }
    // Checked before git runs in it: a folder the mirror didn't make is someone else's.
    let real = mirror
        .canonicalize()
        .with_context(|| format!("cannot resolve {}", mirror.display()))?;
    if !links_into(&path.join(".git"), &[real]) || worktree_at(&mirror, &path)?.is_none() {
        return Ok(Step::Foreign);
    }
    let head = git::rev(&path, "HEAD")?.unwrap_or_default();
    if head == sha {
        return Ok(Step::UpToDate);
    }
    let dirty = git::run(&path, ["status", "--porcelain"])?;
    if !dirty.is_empty() {
        return Ok(Step::Kept(format!("{} dirty files", dirty.lines().count())));
    }
    if !head.is_empty() && !git::ok(&path, ["merge-base", "--is-ancestor", &head, &sha])? {
        return Ok(Step::Kept(format!("commits not on origin/{}", cfg.default)));
    }
    let n = git::count(&path, &format!("{head}..{sha}"))?;
    git::run(&path, ["checkout", "-q", "--detach", &sha])?;
    Ok(Step::Moved(n))
}

/// Print one row per repo (`app  at origin/main`); kept repos also warn. Returns the number of failures.
pub fn report(app: &App, space: &Space, rows: &[(Name, Result<Step>)]) -> usize {
    let mut lines = Vec::new();
    let mut failed = 0;
    for (r, res) in rows {
        let default = space
            .cfg
            .repos
            .get(r)
            .map_or("main", |c| c.default.as_str());
        let what = match res {
            Ok(Step::Added) => format!("added at origin/{default}"),
            Ok(Step::Moved(n)) => format!("moved to origin/{default} (+{n})"),
            Ok(Step::UpToDate) => "up to date".into(),
            Ok(Step::Kept(why)) => {
                app.out.warn(&format!(
                    "work/main/{r}: {why}; left alone (commit or clean it, then: projectash main)"
                ));
                format!("kept ({why})")
            }
            Ok(Step::Foreign) => {
                let mirror = paths::contract(&space.mirror(r));
                app.out.warn(&format!(
                    "work/main/{r} is not a worktree of {mirror}; left alone (move it out of work/main, then: projectash main)"
                ));
                format!("skipped (not a worktree of {mirror})")
            }
            Err(e) => {
                failed += 1;
                format!("failed: {}", git::first_line(e))
            }
        };
        lines.push(vec![r.to_string(), what]);
    }
    for line in out::table(&lines) {
        app.out.say(&line);
    }
    failed
}
