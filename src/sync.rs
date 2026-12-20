//! sync and update (SPEC §7.4, §7.5). Owners: M1 sync, M5 update.

mod update;
mod update_state;
pub use update::update;

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use chrono::{DateTime, SecondsFormat, Utc};

use crate::cli::SyncArgs;
use crate::config::{Name, RepoConfig, WorkspaceToml};
use crate::hooks::{self, Event};
use crate::locate::{App, Instance, Space};
use crate::out::{self, Out};
use crate::space::{self, MirrorReq, plural};
use crate::workspace::{self, Project};
use crate::{brain, config, git, lock, model, paths};

// ---- Fetch times: <state>/fetch.toml, `[fetched]` mirror path → RFC3339 UTC. A cache: no lock. ----

fn fetch_file() -> Result<PathBuf> {
    Ok(paths::state_dir()?.join("fetch.toml"))
}

fn key(mirror: &Path) -> String {
    mirror.display().to_string()
}

/// When `mirror` was last fetched by projectash. A missing or unreadable cache reads as never.
pub fn last_fetch(mirror: &Path) -> Result<Option<DateTime<Utc>>> {
    let text = match std::fs::read_to_string(fetch_file()?) {
        Ok(t) => t,
        Err(_) => return Ok(None),
    };
    let Ok(t) = text.parse::<toml::Table>() else {
        return Ok(None);
    };
    Ok(t.get("fetched")
        .and_then(|f| f.get(key(mirror)))
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc)))
}

/// Record now as the fetch time of every mirror, in one write.
pub fn record_fetch(mirrors: &[PathBuf]) -> Result<()> {
    if mirrors.is_empty() {
        return Ok(());
    }
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    let file = fetch_file()?;
    if std::fs::read_to_string(&file).is_ok_and(|t| t.parse::<toml_edit::DocumentMut>().is_err()) {
        let _ = std::fs::remove_file(&file); // a corrupt cache is rebuilt
    }
    config::edit(&file, |doc| {
        let t = doc
            .entry("fetched")
            .or_insert(toml_edit::table())
            .as_table_like_mut()
            .ok_or_else(|| anyhow::anyhow!("fetched in {} is not a table", file.display()))?;
        for m in mirrors {
            t.insert(&key(m), toml_edit::value(now.as_str()));
        }
        Ok(())
    })
}

/// Fetch, in parallel, the mirrors of `repos` last fetched longer ago than `fetch_ttl_minutes`. Does nothing
/// with --no-fetch or a TTL of 0. Missing mirrors are skipped; failures become warnings.
pub fn fetch_if_stale(app: &App, space: &Space, repos: &[Name]) -> Result<()> {
    if app.g.no_fetch {
        return Ok(());
    }
    fetch_stale(
        app,
        app.instance()?.cfg.sync.fetch_ttl_minutes,
        space,
        repos,
    )
}

/// `fetch_if_stale` for a space of an instance whose `fetch_ttl_minutes` is `ttl` (board shows every
/// instance's spaces).
pub fn fetch_stale(app: &App, ttl: u32, space: &Space, repos: &[Name]) -> Result<()> {
    if app.g.no_fetch || ttl == 0 {
        return Ok(());
    }
    let now = Utc::now();
    let mut stale = Vec::new();
    for r in repos {
        let m = space.mirror(r);
        if m.exists()
            && last_fetch(&m)?.is_none_or(|t| now - t > chrono::Duration::minutes(i64::from(ttl)))
        {
            stale.push((r.clone(), m));
        }
    }
    if stale.is_empty() {
        return Ok(());
    }
    app.out.step(&format!(
        "fetching {} in {}…",
        plural(stale.len(), "repo"),
        space.name
    ));
    let res = git::par_map(&stale, |(_, m)| git::fetch(m));
    let mut done = Vec::new();
    for ((r, m), res) in stale.into_iter().zip(res) {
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

// ---- sync ----

enum Synced {
    Cloned,
    Fetched { new: u32 },
}

fn sync_repo(out: &Out, sp: &Space, name: &Name, cfg: &RepoConfig) -> Result<Synced> {
    let mirror = sp.mirror(name);
    if !mirror.exists() {
        let req = MirrorReq {
            name: name.clone(),
            url: cfg.url.clone(),
            partial: cfg.partial,
            reference: None,
        };
        let default = space::ensure_one(out, &req, &mirror)?;
        warn_default(out, name, &default, cfg);
        return Ok(Synced::Cloned);
    }
    let tracking = format!("refs/remotes/origin/{}", cfg.default);
    let before = git::rev(&mirror, &tracking)?;
    git::fetch(&mirror)?;
    let after = git::rev(&mirror, &tracking)?;
    let new = match (before, after) {
        (Some(b), Some(a)) if b != a => git::count(&mirror, &format!("{b}..{a}"))?,
        (None, Some(a)) => git::count(&mirror, &a)?,
        _ => 0,
    };
    // Re-detect the default; an unreachable or HEAD-less remote keeps the configured one.
    if let Ok(Some(d)) = git::default_branch(&mirror, "origin") {
        warn_default(out, name, &d, cfg);
    }
    Ok(Synced::Fetched { new })
}

fn warn_default(out: &Out, name: &Name, detected: &str, cfg: &RepoConfig) {
    if detected != cfg.default {
        out.warn(&format!(
            "{name}: default branch is now '{detected}' (space.toml says '{}'); edit space.toml",
            cfg.default
        ));
    }
}

/// Fetch (or clone) every mirror of one space and print its block. Returns the number of failures.
pub(crate) fn sync_space(app: &App, sp: &Space) -> Result<usize> {
    app.out.say(&sp.name);
    let repos: Vec<(Name, RepoConfig)> = sp
        .cfg
        .repos
        .iter()
        .map(|(n, c)| (n.clone(), c.clone()))
        .collect();
    if repos.is_empty() {
        app.out.say("  no repos");
        return Ok(0);
    }
    app.out.step(&format!(
        "fetching {} in {}…",
        plural(repos.len(), "repo"),
        sp.name
    ));
    let out = &app.out;
    let results = git::par_map(&repos, |(n, c)| sync_repo(out, sp, n, c));
    let mut rows = Vec::new();
    let mut done = Vec::new();
    let mut failed = 0;
    for ((name, cfg), res) in repos.iter().zip(results) {
        let status = match res {
            Ok(s) => {
                done.push(sp.mirror(name));
                match s {
                    Synced::Cloned => "cloned".to_string(),
                    Synced::Fetched { new: 0 } => "up to date".to_string(),
                    Synced::Fetched { new } => format!("+{new} on {}", cfg.default),
                }
            }
            Err(e) => {
                failed += 1;
                format!("failed: {}", git::first_line(&e))
            }
        };
        rows.push(vec![name.to_string(), status]);
    }
    record_fetch(&done)?;
    for m in &done {
        if let Err(e) = git::run(m, ["worktree", "prune"]) {
            app.out
                .warn(&format!("{}: {}", paths::contract(m), git::first_line(&e)));
        }
    }
    for line in out::table(&rows) {
        app.out.say(&format!("  {line}"));
    }
    Ok(failed)
}

/// After one space's fetch (SPEC §7.4): move work/main if it exists, regenerate every workspace's context
/// (warn and go on), report projects that fell behind or merged, run the after_sync hook. Returns the
/// number of work/main repos that failed.
fn after_fetch(app: &App, inst: &Instance, sp: &Space) -> Result<usize> {
    let main = workspace::main_name()?;
    let mut failed = 0;
    match workspace::refresh_overview(app, inst, sp, false) {
        Ok(Some(rows)) => {
            app.out.say("  work/main");
            failed += workspace::report_overview(app, sp, &rows);
        }
        Ok(None) => {}
        Err(e) => app.out.warn(&format!("work/main not refreshed: {e:#}")),
    }

    for (ws, wt) in workspaces(&sp.root.join("work")) {
        if wt.project == main || wt.space != sp.name || wt.instance != inst.name {
            continue;
        }
        let res = Project::load(sp, &wt.project).and_then(|p| {
            let _lock = lock::workspace(&sp.name, &p.name)?;
            workspace::refresh(app, inst, sp, &p)
        });
        if let Err(e) = res {
            app.out.warn(&format!(
                "{}: context not regenerated: {e:#}",
                paths::contract(&ws)
            ));
        }
    }

    let ps = model::projects(app, sp, true).unwrap_or_else(|e| {
        app.out
            .warn(&format!("projects of {} not checked: {e:#}", sp.name));
        Vec::new()
    });
    for p in ps.iter().filter(|p| !p.merged) {
        let behind: Vec<String> = p
            .repos
            .iter()
            .filter(|r| r.behind > 0)
            .map(|r| format!("{} {}", r.repo, r.behind))
            .collect();
        if !behind.is_empty() {
            app.out
                .say(&format!("  behind: {} ({})", p.name, behind.join(", ")));
        }
    }
    for p in ps.iter().filter(|p| p.merged) {
        app.out
            .say(&format!("  merged: {0} → projectash done {0}", p.name));
    }

    let repos: Vec<Name> = sp.cfg.repos.keys().cloned().collect();
    let ws = sp.workspace(&main);
    let ws = if ws.is_dir() { ws } else { sp.root.clone() };
    hooks::run(app, sp, Event::AfterSync, &ws, &main, &repos);
    Ok(failed)
}

/// `(folder, workspace.toml)` of every `<work>/*` that has a readable `.projectash/workspace.toml`, sorted.
fn workspaces(work: &Path) -> Vec<(PathBuf, WorkspaceToml)> {
    let Ok(rd) = std::fs::read_dir(work) else {
        return Vec::new();
    };
    let mut out: Vec<(PathBuf, WorkspaceToml)> = rd
        .filter_map(|e| {
            let dir = e.ok()?.path();
            let wt = config::read(&dir.join(".projectash/workspace.toml")).ok()?;
            Some((dir, wt))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn sync(app: &App, a: &SyncArgs) -> Result<()> {
    // Per instance: its name, brain root and the spaces to sync (None: all of them, listed after the pull).
    let mut targets: Vec<(Name, PathBuf, Option<Name>)> = Vec::new();
    if a.all {
        for (n, p) in &app.user.instances {
            match paths::expand(p).and_then(|p| Instance::load(n.clone(), p)) {
                Ok(i) => targets.push((i.name, i.root, None)),
                Err(e) => app.out.warn(&format!("instance {n} skipped: {e:#}")),
            }
        }
    } else {
        let inst = app.instance()?;
        targets.push((
            inst.name.clone(),
            inst.root.clone(),
            Some(app.space()?.name.clone()),
        ));
    }
    let mut failed = 0;
    for (name, root, only) in targets {
        // Reconcile the brain first, so this run renders what other clones pushed (SPEC §7.4). On failure
        // the brain is left as it was (save never leaves conflict markers), so rendering from it is safe.
        let pulled = brain_save(app, &name, &root, &mut failed);
        // Read config again: the pull may have changed projectash.toml, space.toml or the set of spaces.
        let (inst, spaces) = match load(&name, &root, only.as_ref()) {
            Ok(x) => x,
            Err(e) => {
                app.out.warn(&format!("instance {name} skipped: {e:#}"));
                failed += 1;
                continue;
            }
        };
        let before = brain_state(&inst.root).ok();
        for sp in &spaces {
            failed += sync_space(app, sp)?;
            failed += after_fetch(app, &inst, sp)?;
        }
        // A hook or a refresh that wrote to the brain: save that too.
        if pulled && brain_state(&inst.root).ok() != before {
            brain_save(app, &name, &inst.root, &mut failed);
        }
    }
    if failed > 0 {
        app.out.next("fix the errors above, then: projectash sync");
        bail!("{} failed", plural(failed, "step"));
    }
    app.out.next("projectash ls");
    Ok(())
}

/// `brain::save` for sync: a failure is a warning naming the instance and counts as a failed step.
fn brain_save(app: &App, name: &Name, root: &Path, failed: &mut usize) -> bool {
    let res = Instance::load(name.clone(), root.to_path_buf())
        .and_then(|inst| brain::save(app, &inst, Some("sync")));
    if let Err(e) = res {
        app.out.warn(&format!("brain of instance {name}: {e:#}"));
        *failed += 1;
        return false;
    }
    true
}

/// The instance and its spaces as they are on disk now: `only` that one, else every space.
fn load(name: &Name, root: &Path, only: Option<&Name>) -> Result<(Instance, Vec<Space>)> {
    let inst = Instance::load(name.clone(), root.to_path_buf())?;
    let names = match only {
        Some(n) => vec![n.clone()],
        None => inst.space_names()?,
    };
    let spaces = names
        .iter()
        .map(|s| inst.space(s))
        .collect::<Result<Vec<_>>>()?;
    Ok((inst, spaces))
}

/// The brain's HEAD and uncommitted changes, to tell whether anything wrote to it.
fn brain_state(root: &Path) -> Result<(Option<String>, String)> {
    Ok((
        git::rev(root, "HEAD")?,
        git::run(root, ["status", "--porcelain"])?,
    ))
}
