//! sync and update (SPEC §7.4, §7.5). Owners: M1 sync, M5 update.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use chrono::{DateTime, SecondsFormat, Utc};

use crate::cli::{SyncArgs, UpdateArgs};
use crate::config::{Name, RepoConfig};
use crate::locate::{App, Instance, Space};
use crate::out::{self, Out};
use crate::space::{self, MirrorReq, plural};
use crate::{brain, config, error, git, paths};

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
    let ttl = app.instance()?.cfg.sync.fetch_ttl_minutes;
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
fn sync_space(app: &App, sp: &Space) -> Result<usize> {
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

pub fn sync(app: &App, a: &SyncArgs) -> Result<()> {
    let mut targets: Vec<(Instance, Vec<Space>)> = Vec::new();
    if a.all {
        for (n, p) in &app.user.instances {
            let inst = match paths::expand(p).and_then(|p| Instance::load(n.clone(), p)) {
                Ok(i) => i,
                Err(e) => {
                    app.out.warn(&format!("instance {n} skipped: {e:#}"));
                    continue;
                }
            };
            let spaces = inst
                .space_names()?
                .iter()
                .map(|s| inst.space(s))
                .collect::<Result<Vec<_>>>()?;
            targets.push((inst, spaces));
        }
    } else {
        targets.push((app.instance()?.clone(), vec![app.space()?.clone()]));
    }
    let mut failed = 0;
    for (inst, spaces) in &targets {
        for sp in spaces {
            failed += sync_space(app, sp)?;
        }
        // M2: refresh work/main, regenerate workspace contexts, run the after_sync hook (SPEC §7.4).
        if let Err(e) = brain::save(app, inst, Some("sync")) {
            app.out
                .warn(&format!("brain of instance {}: {e:#}", inst.name));
            failed += 1;
        }
    }
    if failed > 0 {
        app.out.next("fix the errors above, then: projectash sync");
        bail!("{} failed", plural(failed, "step"));
    }
    app.out.next("projectash ls");
    Ok(())
}

pub fn update(_app: &App, _a: &UpdateArgs) -> Result<()> {
    error::todo("update")
}
