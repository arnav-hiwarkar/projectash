//! The overview workspace `work/main` (SPEC §7.3): every space repo detached at `origin/<default>`.
//! `main` creates it; `sync` moves what is clean and never creates it.

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

use super::refresh::refresh_main;
use crate::config::{Name, RepoConfig};
use crate::locate::{App, Instance, Space};
use crate::lock;
use crate::{git, out, paths};

/// What happened to one repo of work/main.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Added,
    Moved(u32),
    UpToDate,
    /// Dirty or holding commits not on `origin/<default>`: left where it was.
    Kept(String),
}

/// One result per space repo.
pub type Rows = Vec<(Name, Result<Step>)>;

pub fn main_name() -> Result<Name> {
    "main".parse().map_err(|e: String| anyhow!(e))
}

/// Bring `<root>/work/main` to every repo's `origin/<default>` and regenerate its files, under the brain
/// lock then the workspace lock. Missing repos are added; with `create = false` a missing work/main is
/// left missing (`None`). Per-repo failures are rows, not errors.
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
    if path.symlink_metadata().is_err() {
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
