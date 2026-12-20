//! Health checks and safe repairs (SPEC §15.1). Probes gather plain data into `Check` rows (doctor/checks.rs).

mod checks;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{Duration, Utc};
use serde::Serialize;

use crate::cli::DoctorArgs;
use crate::config::Name;
use crate::hooks::{self, Trust};
use crate::locate::{App, Instance, Space};
use crate::space::plural;
use crate::workspace::{self, Project};
use crate::{brain, config, gh, git, lock, model, paths, sync};
pub use checks::{
    Check, Status, crontab_line, failed, from_result, git_ok, next, parse_git_version, render,
};

pub fn doctor(app: &App, a: &DoctorArgs) -> Result<()> {
    if !a.fix {
        return report(app);
    }
    repair(app, a.trust_hooks)?;
    // The trust prompt wrote the user config; re-read it so the re-run sees the new trust.
    report(&App::new(app.g.clone())?)
}

#[derive(Serialize)]
struct Json<'a> {
    checks: &'a [Check],
    next: Option<String>,
}

fn report(app: &App) -> Result<()> {
    let checks = gather(app);
    let next = next(&checks);
    if app.g.json {
        app.out.json(&Json {
            checks: &checks,
            next: next.clone(),
        })?;
    } else {
        for line in render(&checks, &app.out) {
            app.out.row(&line);
        }
        app.out.next(next.as_deref().unwrap_or("projectash ls"));
    }
    if failed(&checks) {
        let n = checks.iter().filter(|c| c.status == Status::Fail).count();
        bail!("{} failed; fix as shown above", plural(n, "check"));
    }
    Ok(())
}

// ---- What doctor looks at ----

/// Every registered instance with its spaces, plus the load errors (each one a config Fail row).
struct Setup {
    instances: Vec<(Instance, Vec<Space>)>,
    errors: Vec<String>,
}

impl Setup {
    fn load(app: &App) -> Setup {
        let mut s = Setup {
            instances: Vec::new(),
            errors: Vec::new(),
        };
        for (name, path) in &app.user.instances {
            let inst = match paths::expand(path).and_then(|p| Instance::load(name.clone(), p)) {
                Ok(i) => i,
                Err(e) => {
                    s.errors.push(format!("instance {name}: {e:#}"));
                    continue;
                }
            };
            let mut spaces = Vec::new();
            match inst.space_names() {
                Ok(names) => {
                    for n in names {
                        match inst.space(&n) {
                            Ok(sp) => spaces.push(sp),
                            Err(e) => s.errors.push(format!("space {n}: {e:#}")),
                        }
                    }
                }
                Err(e) => s.errors.push(format!("instance {name}: {e:#}")),
            }
            s.instances.push((inst, spaces));
        }
        s
    }

    fn spaces(&self) -> impl Iterator<Item = (&Instance, &Space)> {
        self.instances
            .iter()
            .flat_map(|(i, ss)| ss.iter().map(move |s| (i, s)))
    }

    /// Every registered repo as (`space/repo`, its mirror path).
    fn mirrors(&self) -> Vec<(String, PathBuf)> {
        self.spaces()
            .flat_map(|(_, sp)| {
                sp.cfg
                    .repos
                    .keys()
                    .map(|r| (format!("{}/{r}", sp.name), sp.mirror(r)))
            })
            .collect()
    }

    /// Every project workspace that has a workspace.toml.
    fn workspaces(&self) -> Vec<(&Instance, &Space, Name)> {
        let mut out = Vec::new();
        for (inst, sp) in self.spaces() {
            for p in sp.projects().unwrap_or_default() {
                if sp
                    .workspace(&p)
                    .join(".projectash/workspace.toml")
                    .is_file()
                {
                    out.push((inst, sp, p));
                }
            }
        }
        out
    }
}

fn gather(app: &App) -> Vec<Check> {
    let setup = Setup::load(app);
    let mut c = vec![git_check(&app.cwd), gh_check(app)];
    c.extend(config_checks(&setup));
    let all = setup.mirrors();
    let (present, missing): (Vec<_>, Vec<_>) = all.iter().partition(|(_, m)| m.exists());
    c.push(if missing.is_empty() {
        Check::ok("mirrors", format!("{} present", present.len()))
    } else {
        let names: Vec<&str> = missing.iter().map(|(l, _)| l.as_str()).collect();
        Check::fail("mirrors", format!("missing: {}", names.join(", ")))
            .fix("projectash sync --all")
    });
    let probes = git::par_map(&present, |(_, m)| probe_mirror(m));
    c.push(mirror_config_check(&present, &probes));
    c.push(worktrees_check(&present, &probes));
    c.push(symlinks_check(&setup));
    c.push(hooks_check(app, &setup));
    let many = setup.instances.len() > 1;
    for (inst, _) in &setup.instances {
        let tag = |s: String| {
            if many {
                format!("{}: {s}", inst.name)
            } else {
                s
            }
        };
        c.extend(brain_checks(inst).into_iter().map(|mut ch| {
            ch.detail = tag(ch.detail);
            ch
        }));
    }
    c.extend(topic_checks(&setup));
    c.push(fetch_check(&present));
    c
}

/// Inspect topic metadata everywhere, and scoped paths only where a local checkout exists.
fn topic_checks(setup: &Setup) -> Vec<Check> {
    let mut checks = Vec::new();
    for (inst, spaces) in &setup.instances {
        let all_roots: Vec<&Space> = spaces.iter().collect();
        topic_dir(
            &mut checks,
            &inst.root.join("global/knowledge"),
            None,
            &all_roots,
            None,
        );
        for space in spaces {
            let roots = [space];
            topic_dir(
                &mut checks,
                &space.dir.join("knowledge"),
                None,
                &roots,
                None,
            );
            for repo in space.cfg.repos.keys() {
                topic_dir(
                    &mut checks,
                    &space.dir.join("repos").join(&**repo).join("knowledge"),
                    Some(repo),
                    &roots,
                    None,
                );
            }
            for project in space.projects().unwrap_or_default() {
                topic_dir(
                    &mut checks,
                    &space.project_dir(&project).join("knowledge"),
                    None,
                    &roots,
                    Some(&project),
                );
            }
        }
    }
    if checks.is_empty() {
        checks.push(Check::ok(
            "topics",
            "metadata and available scoped paths checked",
        ));
    }
    checks
}

fn topic_dir(
    checks: &mut Vec<Check>,
    dir: &Path,
    repo: Option<&str>,
    spaces: &[&Space],
    project: Option<&Name>,
) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            checks.push(Check::warn(
                "topics",
                format!("cannot read {}: {e}; check permissions", dir.display()),
            ));
            return;
        }
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|x| x == "md")
                && !p
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        })
        .collect();
    files.sort();
    for path in files {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                checks.push(Check::warn(
                    "topics",
                    format!("cannot read {}: {e}; check permissions", path.display()),
                ));
                continue;
            }
        };
        if text.trim().is_empty() {
            continue;
        }
        let topic = brain::Topic::parse(path.clone(), &text, repo);
        let mut problems = topic.problems;
        for cover in topic.covers.iter().filter(|c| c.repo.is_some()) {
            let Some(repo) = cover.repo.as_deref() else {
                continue;
            };
            let mut checked = false;
            let mut found = false;
            for space in spaces {
                let work = space.root.join("work");
                let workspaces: Vec<PathBuf> = if let Some(project) = project {
                    vec![space.workspace(project)]
                } else {
                    std::fs::read_dir(work)
                        .map(|entries| entries.filter_map(|e| e.ok().map(|e| e.path())).collect())
                        .unwrap_or_default()
                };
                for ws in workspaces {
                    let checkout = ws.join(repo);
                    if !checkout.join(".git").exists() {
                        continue;
                    }
                    checked = true;
                    let mut target = checkout;
                    target.extend(&cover.prefix);
                    found |= target.symlink_metadata().is_ok();
                }
            }
            if checked && !found {
                problems.push(format!(
                    "path '{}' was not found in available checkouts; fix `paths:` if it moved",
                    cover.text
                ));
            }
        }
        for problem in problems {
            checks.push(Check::warn(
                "topics",
                format!("{}: {problem}", path.display()),
            ));
        }
    }
}

fn git_check(cwd: &Path) -> Check {
    from_result(
        "git",
        git::run(cwd, ["--version"]),
        |v| match parse_git_version(&v) {
            Some(ver) if git_ok(ver) => Check::ok("git", format!("{}.{}.{}", ver.0, ver.1, ver.2)),
            Some(ver) => Check::fail(
                "git",
                format!(
                    "{}.{}.{} is too old; install git 2.38 or newer",
                    ver.0, ver.1, ver.2
                ),
            ),
            None => Check::warn("git", format!("unrecognised version '{v}'")),
        },
    )
}

const GH_FEATURES: &str = "pr, review and repo create need it";

fn gh_check(app: &App) -> Check {
    if !gh::available() {
        return Check::warn("gh", format!("not installed; {GH_FEATURES}"));
    }
    app.out.step("checking gh auth…");
    match gh::run(&app.cwd, ["auth", "status"]) {
        Ok(_) => Check::ok("gh", "logged in"),
        Err(_) => Check::warn("gh", format!("not logged in; {GH_FEATURES}")).fix("gh auth login"),
    }
}

fn config_checks(setup: &Setup) -> Vec<Check> {
    if setup.instances.is_empty() && setup.errors.is_empty() {
        return vec![Check::warn("config", "no instance registered").fix("projectash setup")];
    }
    if setup.errors.is_empty() {
        let spaces = setup.spaces().count();
        return vec![Check::ok(
            "config",
            format!(
                "{}, {}",
                plural(setup.instances.len(), "instance"),
                plural(spaces, "space")
            ),
        )];
    }
    setup
        .errors
        .iter()
        .map(|e| Check::fail("config", e.clone()))
        .collect()
}

/// What one existing mirror needs: config keys that are off, and stale worktree lines.
struct MirrorProbe {
    bad_keys: Vec<&'static str>,
    stale: usize,
}

fn probe_mirror(m: &Path) -> Result<MirrorProbe> {
    let mut bad_keys = Vec::new();
    for (k, want) in git::MIRROR_CONFIG {
        let out = git::raw(m, ["config", "--get-all", k])?;
        if String::from_utf8_lossy(&out.stdout).trim() != want {
            bad_keys.push(k);
        }
    }
    let out = git::raw(m, ["worktree", "prune", "--dry-run", "-v"])?;
    if !out.status.success() {
        bail!(
            "git worktree prune --dry-run failed in {}: {}",
            paths::contract(m),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let text = [out.stdout, out.stderr].concat();
    let stale = String::from_utf8_lossy(&text)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    Ok(MirrorProbe { bad_keys, stale })
}

fn mirror_config_check(mirrors: &[&(String, PathBuf)], probes: &[Result<MirrorProbe>]) -> Check {
    let mut bad = Vec::new();
    for ((label, _), p) in mirrors.iter().zip(probes) {
        match p {
            Ok(p) if !p.bad_keys.is_empty() => {
                bad.push(format!("{label} ({})", p.bad_keys.join(", ")))
            }
            Ok(_) => {}
            Err(e) => return Check::fail("mirror config", format!("{e:#}")),
        }
    }
    if bad.is_empty() {
        Check::ok("mirror config", "refspec, prune and reflog set")
    } else {
        Check::warn("mirror config", bad.join("; ")).fixable()
    }
}

fn worktrees_check(mirrors: &[&(String, PathBuf)], probes: &[Result<MirrorProbe>]) -> Check {
    let mut stale = Vec::new();
    for ((label, _), p) in mirrors.iter().zip(probes) {
        match p {
            Ok(p) if p.stale > 0 => stale.push(format!("{label} ({})", p.stale)),
            Ok(_) => {}
            Err(e) => return Check::fail("worktrees", format!("{e:#}")),
        }
    }
    if stale.is_empty() {
        Check::ok("worktrees", "none stale")
    } else {
        Check::warn("worktrees", format!("stale: {}", stale.join(", "))).fixable()
    }
}

/// The generated links of a workspace that are missing or point nowhere, relative to the workspace.
fn dangling_links(inst: &Instance, ws: &Path) -> Vec<String> {
    let mut out: Vec<String> = [".projectash/notes.md", ".projectash/brain", "CLAUDE.md"]
        .into_iter()
        .filter(|l| !ws.join(l).exists())
        .map(String::from)
        .collect();
    for dir in &inst.cfg.agents.skills_dirs {
        let Ok(entries) = std::fs::read_dir(ws.join(dir)) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_symlink() && !p.exists() {
                out.push(format!("{dir}/{}", e.file_name().to_string_lossy()));
            }
        }
    }
    out
}

fn symlinks_check(setup: &Setup) -> Check {
    let workspaces = setup.workspaces();
    let bad: Vec<String> = workspaces
        .iter()
        .filter_map(|(inst, sp, p)| {
            let links = dangling_links(inst, &sp.workspace(p));
            (!links.is_empty()).then(|| format!("{}/{p}: {}", sp.name, links.join(", ")))
        })
        .collect();
    if bad.is_empty() {
        Check::ok(
            "symlinks",
            format!("{} intact", plural(workspaces.len(), "workspace")),
        )
    } else {
        Check::warn("symlinks", bad.join("; ")).fixable()
    }
}

fn hooks_check(app: &App, setup: &Setup) -> Check {
    let mut trusted = 0;
    let mut bad = Vec::new();
    let mut missing = Vec::new();
    for (_, sp) in setup.spaces() {
        for (event, _, t) in hooks::trust_status(app, sp) {
            let at = format!("{} {}", sp.name, event.key());
            match t {
                Trust::Trusted => trusted += 1,
                Trust::Untrusted => bad.push(format!("{at} (untrusted)")),
                Trust::Changed => bad.push(format!("{at} (changed)")),
                Trust::Missing => missing.push(at),
            }
        }
    }
    if !missing.is_empty() {
        return Check::warn(
            "hooks",
            format!(
                "file missing: {}; fix [hooks] in space.toml",
                missing.join(", ")
            ),
        );
    }
    if !bad.is_empty() {
        // Without a TTY only the flag can trust them; agents ask the user before running it.
        return Check::warn("hooks", bad.join(", ")).fix("projectash doctor --fix --trust-hooks");
    }
    if trusted == 0 {
        Check::ok("hooks", "none set")
    } else {
        Check::ok("hooks", format!("{trusted} trusted"))
    }
}

fn brain_checks(inst: &Instance) -> Vec<Check> {
    let mut c = Vec::new();
    c.push(from_result("budget", brain::over_budget(inst), |over| {
        if over.is_empty() {
            return Check::ok("budget", "rules and learnings within budget");
        }
        let files: Vec<String> = over
            .iter()
            .map(|(p, bytes, kb)| {
                let rel = p.strip_prefix(&inst.root).unwrap_or(p);
                format!("{} ({} KB > {kb} KB)", rel.display(), bytes.div_ceil(1024))
            })
            .collect();
        Check::warn("budget", files.join(", ")).fix("projectash triage")
    }));
    c.push(from_result("inbox", brain::inbox(inst), |entries| {
        let today = chrono::Local::now().date_naive();
        match entries.iter().map(|e| e.date).min() {
            Some(oldest) if (today - oldest).num_days() > 14 => Check::warn(
                "inbox",
                format!(
                    "{}, oldest {} days old",
                    entries_n(entries.len()),
                    (today - oldest).num_days()
                ),
            )
            .fix("projectash triage"),
            _ => Check::ok("inbox", entries_n(entries.len())),
        }
    }));
    c.push(from_result(
        "imports",
        crate::memory::imported_dirs(&inst.root),
        |dirs| {
            if dirs.is_empty() {
                Check::ok("imports", "none to triage")
            } else {
                Check::warn("imports", format!("{} untriaged", batches_n(dirs.len())))
                    .fix("projectash triage")
            }
        },
    ));
    if inst.cfg.git.push {
        c.push(from_result(
            "brain",
            model::brain_unpushed(&inst.root),
            |n| match n {
                0 => Check::ok("brain", "pushed"),
                n => Check::warn(
                    "brain",
                    format!("{} unpushed", plural(n as usize, "commit")),
                )
                .fix("projectash save"),
            },
        ));
    }
    c
}

fn fetch_check(mirrors: &[&(String, PathBuf)]) -> Check {
    if mirrors.is_empty() {
        return Check::ok("fetch", "no mirrors yet");
    }
    let latest = mirrors
        .iter()
        .filter_map(|(_, m)| sync::last_fetch(m).ok().flatten())
        .max();
    let now = Utc::now();
    match latest {
        Some(t) if now - t <= Duration::hours(24) => {
            Check::ok("fetch", format!("fetched {}", ago(now - t)))
        }
        _ => {
            let when = latest.map_or_else(
                || "never fetched".to_string(),
                |t| format!("fetched {}", ago(now - t)),
            );
            Check::warn(
                "fetch",
                format!("{when}; for background sync add to crontab -e: {}", cron()),
            )
            .fix("projectash sync --all")
        }
    }
}

fn cron() -> String {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("projectash"));
    let state = paths::state_dir().unwrap_or_else(|_| PathBuf::from("~/.local/state/projectash"));
    crontab_line(&exe, &state)
}

fn entries_n(n: usize) -> String {
    format!("{n} {}", if n == 1 { "entry" } else { "entries" })
}

fn batches_n(n: usize) -> String {
    format!("{n} import {}", if n == 1 { "batch" } else { "batches" })
}

/// `just now`, `12 min ago`, `5 h ago`, `3 days ago`.
fn ago(d: Duration) -> String {
    if d < Duration::minutes(1) {
        "just now".to_string()
    } else if d < Duration::hours(1) {
        format!("{} min ago", d.num_minutes().max(0))
    } else if d < Duration::hours(48) {
        format!("{} h ago", d.num_hours())
    } else {
        format!("{} days ago", d.num_days())
    }
}

// ---- --fix ----

/// The safe repairs (SPEC §15.1); each failure is a warning, never an abort.
fn repair(app: &App, trust_hooks: bool) -> Result<()> {
    let setup = Setup::load(app);
    let mirrors: Vec<(String, PathBuf)> = setup
        .mirrors()
        .into_iter()
        .filter(|(_, m)| m.exists())
        .collect();
    let res = git::par_map(&mirrors, |(_, m)| -> Result<()> {
        git::run(m, ["worktree", "prune"])?;
        git::run(m, ["worktree", "repair"])?;
        git::mirror_config(m)
    });
    let mut fixed = 0;
    for ((label, _), r) in mirrors.iter().zip(res) {
        match r {
            Ok(()) => fixed += 1,
            Err(e) => app.out.warn(&format!("{label}: {}", git::first_line(&e))),
        }
    }
    if fixed > 0 {
        report_fix(
            app,
            &format!(
                "fixed: pruned and repaired worktrees, set mirror config ({})",
                plural(fixed, "mirror")
            ),
        );
    }

    let mut refreshed = 0;
    for (inst, sp, p) in setup.workspaces() {
        let r = Project::load(sp, &p).and_then(|proj| {
            let _lock = lock::workspace(&sp.name, &p)?;
            workspace::refresh(app, inst, sp, &proj)
        });
        match r {
            Ok(()) => refreshed += 1,
            Err(e) => app.out.warn(&format!("{}/{p}: {e:#}", sp.name)),
        }
    }
    if refreshed > 0 {
        report_fix(
            app,
            &format!(
                "fixed: recreated links and contexts ({})",
                plural(refreshed, "workspace")
            ),
        );
    }

    redetect_defaults(app, &setup);

    // Hooks are trusted only with --trust-hooks, or one by one at an interactive prompt.
    for (_, sp) in setup.spaces() {
        let r = if trust_hooks {
            // What was trusted always shows, even with -q; on stderr with --json.
            hooks::trust_all(app, sp).map(|lines| {
                for l in lines {
                    if app.g.json {
                        eprintln!("{l}");
                    } else {
                        app.out.row(&l);
                    }
                }
            })
        } else if app.ask.interactive {
            hooks::review(app, sp)
        } else {
            Ok(())
        };
        if let Err(e) = r {
            app.out.warn(&format!("hooks of {}: {e:#}", sp.name));
        }
    }
    Ok(())
}

/// A repair line: stdout, or stderr with --json so stdout stays one JSON object.
fn report_fix(app: &App, s: &str) {
    if app.g.json {
        eprintln!("{s}");
    } else {
        app.out.say(s);
    }
}

/// Ask each remote for its default branch and write changes into space.toml.
fn redetect_defaults(app: &App, setup: &Setup) {
    for (inst, sp) in setup.spaces() {
        let repos: Vec<(&Name, PathBuf)> = sp
            .cfg
            .repos
            .keys()
            .map(|r| (r, sp.mirror(r)))
            .filter(|(_, m)| m.exists())
            .collect();
        if repos.is_empty() {
            continue;
        }
        app.out
            .step(&format!("checking default branches in {}…", sp.name));
        let found = git::par_map(&repos, |(_, m)| git::default_branch(m, "origin"));
        let mut changes = Vec::new();
        for ((r, _), d) in repos.iter().zip(found) {
            match d {
                Ok(Some(d)) if sp.cfg.repos.get(*r).is_some_and(|c| c.default != d) => {
                    changes.push(((*r).clone(), d));
                }
                Ok(_) => {}
                Err(e) => app
                    .out
                    .warn(&format!("{}/{r}: {}", sp.name, git::first_line(&e))),
            }
        }
        if changes.is_empty() {
            continue;
        }
        match write_defaults(inst, sp, &changes) {
            Ok(()) => {
                for (r, d) in &changes {
                    let old = sp.cfg.repos.get(r).map_or("", |c| c.default.as_str());
                    report_fix(
                        app,
                        &format!("fixed: {}/{r} default branch {old} → {d}", sp.name),
                    );
                }
            }
            Err(e) => app.out.warn(&format!("{e:#}")),
        }
    }
}

fn write_defaults(inst: &Instance, sp: &Space, changes: &[(Name, String)]) -> Result<()> {
    let l = lock::brain(&inst.root)?;
    let file = sp.dir.join("space.toml");
    config::edit(&file, |doc| {
        for (r, d) in changes {
            let t = doc
                .get_mut("repos")
                .and_then(|t| t.get_mut(&**r))
                .and_then(|t| t.as_table_like_mut())
                .with_context(|| {
                    format!(
                        "[repos.{r}] in {} is not a table; set default = \"{d}\" by hand",
                        paths::contract(&file)
                    )
                })?;
            t.insert("default", toml_edit::value(d.as_str()));
        }
        Ok(())
    })?;
    brain::commit(&l, inst, "doctor: re-detect default branches")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ago_units() {
        assert_eq!(ago(Duration::seconds(5)), "just now");
        assert_eq!(ago(Duration::minutes(12)), "12 min ago");
        assert_eq!(ago(Duration::hours(5)), "5 h ago");
        assert_eq!(ago(Duration::hours(47)), "47 h ago");
        assert_eq!(ago(Duration::days(3)), "3 days ago");
    }
}
