//! The brain: init, instances, and the locked write/commit primitives every brain change goes through.

pub mod layer;
#[allow(unused_imports)] // used once the layers and context packets land
pub use layer::{Doc, Layer, LayerId, Workflow};
mod inbox;
#[allow(unused_imports)] // until learn/done/triage/board/doctor call them
pub use inbox::{InboxEntry, inbox, inbox_line, over_budget, parse_inbox, parse_line};
mod layers;
#[allow(unused_imports)] // used once the context packet lands
pub use layers::layers;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;

use crate::cli::{InitArgs, InstanceAddArgs, InstanceUseArgs, SaveArgs};
use crate::config::{self, InstanceConfig, Name, UserConfig};
use crate::error;
use crate::locate::{App, Instance};
use crate::lock::{self, BrainLock};
use crate::{builtin, git, paths};

/// Create the parent dirs, then write atomically. Holding the lock is the caller's proof.
pub fn write(_lock: &BrainLock, path: &Path, text: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    craft_atomic::atomic_write(path, text.as_bytes())
        .with_context(|| format!("cannot write {}", path.display()))
}

/// `git add -A`, then commit if anything is staged. No-op when git.autocommit = false.
/// Refuses while the brain has a rebase or merge in progress.
pub fn commit(_lock: &BrainLock, inst: &Instance, msg: &str) -> Result<bool> {
    if !inst.cfg.git.autocommit {
        return Ok(false);
    }
    commit_all(inst, msg)
}

/// Refuse while the brain has a rebase or merge in progress.
fn check_no_op_in_progress(root: &Path) -> Result<()> {
    let git_dir = root.join(".git");
    for (marker, op) in [
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("MERGE_HEAD", "merge"),
    ] {
        if git_dir.join(marker).exists() {
            bail!(
                "the brain has a {op} in progress; finish it in {} (git status), then: projectash save",
                paths::contract(root)
            );
        }
    }
    Ok(())
}

/// The in-progress check, `git add -A`, then commit if anything is staged.
fn commit_all(inst: &Instance, msg: &str) -> Result<bool> {
    check_no_op_in_progress(&inst.root)?;
    git::run(&inst.root, ["add", "-A"])?;
    if git::ok(&inst.root, ["diff", "--cached", "--quiet"])? {
        return Ok(false);
    }
    git::run(&inst.root, ["commit", "-q", "-m", msg])?;
    Ok(true)
}

/// What `save` did.
#[derive(Debug, Clone, Copy, Default)]
pub struct Saved {
    pub committed: bool,
    pub pushed: bool,
}

/// Commit everything (`save: <msg>`, regardless of autocommit); with git.push and a remote, rebase onto
/// `origin/<branch>` and push to it, naming remote and refspec (SPEC §10.8). A rebase conflict is left in
/// place for the user to resolve.
pub fn save(app: &App, inst: &Instance, msg: Option<&str>) -> Result<Saved> {
    let _lock = lock::brain(&inst.root)?;
    let root = &inst.root;
    // A rebase detaches HEAD; say so before the detached-HEAD check does.
    check_no_op_in_progress(root)?;
    let branch = git::run(root, ["branch", "--show-current"])?;
    if branch.is_empty() {
        bail!(
            "the brain is on a detached HEAD; check out its branch in {} (git switch main), then: projectash save",
            paths::contract(root)
        );
    }
    let committed = commit_all(inst, &format!("save: {}", msg.unwrap_or("projectash save")))?;
    let has_origin = git::run(root, ["remote"])?.lines().any(|r| r == "origin");
    if !inst.cfg.git.push || !has_origin {
        return Ok(Saved {
            committed,
            pushed: false,
        });
    }
    app.out.step("pushing brain…");
    let upstream = git::ok(
        root,
        [
            "rev-parse",
            "--verify",
            "-q",
            "--symbolic-full-name",
            "@{u}",
        ],
    )?;
    // Full ref names, so a tag or branch called `origin/<branch>` can't stand in for the remote's.
    git::fetch(root)?;
    let theirs = format!("refs/remotes/origin/{branch}");
    if git::rev(root, &theirs)?.is_some() {
        rebase(inst, &["rebase", "-q", theirs.as_str()])?;
        if git::count(root, &format!("{theirs}..HEAD"))? == 0 {
            return Ok(Saved {
                committed,
                pushed: false,
            });
        }
    }
    let dest = format!("HEAD:refs/heads/{branch}");
    let mut push = vec!["push", "-q"];
    if !upstream {
        push.push("-u");
    }
    push.extend(["origin", dest.as_str()]);
    git::run(root, &push)?;
    Ok(Saved {
        committed,
        pushed: true,
    })
}

/// Run a rebasing git command; on a conflict, name the files and how to finish.
fn rebase(inst: &Instance, args: &[&str]) -> Result<()> {
    let root = &inst.root;
    let Err(e) = git::run(root, args) else {
        return Ok(());
    };
    let git_dir = root.join(".git");
    if !git_dir.join("rebase-merge").exists() && !git_dir.join("rebase-apply").exists() {
        return Err(e);
    }
    let files = git::run(root, ["diff", "--name-only", "--diff-filter=U"])?;
    let files: Vec<&str> = files.lines().collect();
    bail!(
        "the brain's rebase onto origin stopped on conflicts in: {}; resolve them in {}, then: git rebase --continue && projectash save",
        if files.is_empty() {
            "(see git status)".into()
        } else {
            files.join(", ")
        },
        paths::contract(root)
    )
}

/// Read-modify-write of the user config under its lock, against a fresh read.
fn edit_user<R>(
    app: &App,
    f: impl FnOnce(&UserConfig, &mut toml_edit::DocumentMut) -> Result<R>,
) -> Result<R> {
    let _lock = lock::config(&app.user_path)?;
    let user: UserConfig = if app.user_path.exists() {
        config::read(&app.user_path)?
    } else {
        UserConfig::default()
    };
    let mut out = None;
    config::edit(&app.user_path, |doc| {
        out = Some(f(&user, doc)?);
        Ok(())
    })?;
    out.ok_or_else(|| anyhow!("config edit of {} did not run", app.user_path.display()))
}

fn register(
    user: &UserConfig,
    doc: &mut toml_edit::DocumentMut,
    name: &Name,
    root: &Path,
) -> Result<()> {
    if let Some(p) = user.instances.get(name) {
        return Err(error::usage(format!(
            "instance name '{name}' is already used by {p}; pass --name"
        )));
    }
    let table = doc
        .entry("instances")
        .or_insert(toml_edit::table())
        .as_table_like_mut()
        .ok_or_else(|| {
            anyhow!("instances in the user config is not a table; fix the file by hand")
        })?;
    table.insert(name, toml_edit::value(paths::contract(root)));
    if user.default.is_none() {
        doc["default"] = toml_edit::value(name.to_string());
    }
    Ok(())
}

/// The registered instance whose path is `root`, if any.
fn registered_at(user: &UserConfig, root: &Path) -> Option<Name> {
    user.instances.iter().find_map(|(n, p)| {
        let p = paths::expand(p).ok()?.canonicalize().ok()?;
        (p == root).then(|| n.clone())
    })
}

fn absolute(app: &App, raw: &str) -> Result<PathBuf> {
    let p = paths::expand(raw)?;
    Ok(if p.is_relative() { app.cwd.join(p) } else { p })
}

/// The canonical top level of the git repo holding `dir`; None when `dir` isn't in one (or doesn't exist).
fn toplevel(dir: &Path) -> Result<Option<PathBuf>> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let out = git::raw(dir, ["rev-parse", "--show-toplevel"])?;
    if !out.status.success() {
        return Ok(None);
    }
    let top = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n'));
    Ok(Some(top.canonicalize().unwrap_or(top)))
}

/// A brain folder must be its own repo, not a folder inside another one.
fn refuse_nested(root: &Path, top: Option<&Path>) -> Result<()> {
    match top {
        Some(top) if top != root => bail!(
            "{} is inside the git repo {}; a brain must be the top of its own repo → pick a folder outside it",
            paths::contract(root),
            paths::contract(top)
        ),
        _ => Ok(()),
    }
}

/// A brain is the top level of its own git repo, with a projectash.toml that parses and at least one commit.
fn is_complete_brain(root: &Path) -> Result<bool> {
    let Ok(root) = root.canonicalize() else {
        return Ok(false);
    };
    Ok(toplevel(&root)?.as_deref() == Some(root.as_path())
        && config::read::<InstanceConfig>(&root.join("projectash.toml")).is_ok()
        && git::ok(&root, ["rev-parse", "--verify", "-q", "HEAD"])?)
}

pub fn init(app: &App, a: &InitArgs) -> Result<()> {
    let path = absolute(app, a.path.as_deref().unwrap_or("~/projectash"))?;
    let shown = paths::contract(&path);
    let toml = path.join("projectash.toml");
    let has_toml = toml.is_file();
    let top = toplevel(&path)?;
    let own_repo = top.is_some() && top == path.canonicalize().ok();
    if !has_toml && path.exists() {
        // Empty, or only the .git an earlier init made before it stopped.
        let fresh_git = own_repo && !git::ok(&path, ["rev-parse", "--verify", "-q", "HEAD"])?;
        let empty = path.is_dir()
            && std::fs::read_dir(&path)
                .with_context(|| format!("cannot list {shown}"))?
                .all(|e| fresh_git && e.is_ok_and(|e| e.file_name() == ".git"));
        if !empty {
            bail!("{shown} exists and is not a projectash brain; pick an empty folder");
        }
    }
    if has_toml {
        refuse_nested(&path.canonicalize()?, top.as_deref())?;
    }
    let name: Name = match (&a.name, has_toml) {
        (Some(n), _) => n.clone(),
        (None, true) => config::read::<InstanceConfig>(&toml)?.name,
        (None, false) => "main".parse().map_err(|e: String| anyhow!(e))?,
    };
    let complete = has_toml && is_complete_brain(&path)?;
    // Every starter file not yet on disk, written under the lock; returns their paths relative to the brain.
    let write_missing = |lock: &BrainLock, root: &Path| -> Result<Vec<String>> {
        // projectash.toml first: a folder holding it is what a re-run recognises as a brain to finish.
        let mut files: Vec<_> = builtin::dir("brain").collect();
        files.sort_by_key(|(rel, _)| *rel != "projectash.toml");
        let mut added = Vec::new();
        for (rel, text) in files {
            let rel = if rel == "gitattributes" {
                ".gitattributes"
            } else {
                rel
            };
            let dest = root.join(rel);
            if dest.symlink_metadata().is_err() {
                write(lock, &dest, &text.replace("{{name}}", &name))?;
                added.push(rel.to_string());
            }
        }
        Ok(added)
    };
    let mut added = 0;
    if complete {
        // An existing brain: add starter files it lacks (e.g. workflows shipped later), never overwrite.
        let root = path
            .canonicalize()
            .with_context(|| format!("cannot resolve {shown}"))?;
        let lock = lock::brain(&root)?;
        check_no_op_in_progress(&root)?;
        let new = write_missing(&lock, &root)?;
        let inst = Instance::load(name.clone(), root.clone())?;
        if !new.is_empty() && inst.cfg.git.autocommit {
            // Commit only the new files, leaving anything else the user has staged or changed alone.
            git::run(
                &root,
                ["add", "--"]
                    .into_iter()
                    .chain(new.iter().map(String::as_str)),
            )?;
            let msg = format!("init({name}): add starter files");
            let args = ["commit", "-q", "-m", msg.as_str(), "--"];
            git::run(
                &root,
                args.into_iter().chain(new.iter().map(String::as_str)),
            )?;
        }
        added = new.len();
    }
    let say_added = |shown: &str| {
        app.out
            .say(&format!("added {added} starter files to {shown}"))
    };
    if complete && let Some(n) = registered_at(&app.user, &path.canonicalize()?) {
        if added > 0 {
            say_added(&shown);
        } else {
            app.out
                .say(&format!("brain {shown} already registered as {n}"));
        }
        return Ok(());
    }
    if let Some(p) = app.user.instances.get(&name) {
        return Err(error::usage(format!(
            "instance name '{name}' is already used by {p}; pass --name"
        )));
    }

    if !complete {
        // Fresh, or an earlier init stopped part-way: finish the missing steps, keeping existing files.
        std::fs::create_dir_all(&path).with_context(|| format!("cannot create {shown}"))?;
        if !own_repo {
            git::run(&path, ["init", "-q", "-b", "main"])?;
        }
        let root = path
            .canonicalize()
            .with_context(|| format!("cannot resolve {shown}"))?;
        let lock = lock::brain(&root)?;
        write_missing(&lock, &root)?;
        let claude = root.join("CLAUDE.md");
        if claude.symlink_metadata().is_err() {
            // Relative, so the brain works on any machine (SPEC §16.3).
            std::os::unix::fs::symlink("AGENTS.md", &claude)
                .with_context(|| format!("cannot create {}", claude.display()))?;
        }
        let mut inst = Instance::load(name.clone(), root)?;
        // The first commit is always made, whatever git.autocommit says.
        inst.cfg.git.autocommit = true;
        commit(&lock, &inst, &format!("init({name}): create brain"))?;
    }

    let root = path
        .canonicalize()
        .with_context(|| format!("cannot resolve {shown}"))?;
    let shown = paths::contract(&root);
    let already = edit_user(app, |user, doc| match registered_at(user, &root) {
        Some(n) => Ok(Some(n)),
        None => register(user, doc, &name, &root).map(|()| None),
    })?;
    match (complete, already) {
        (true, Some(_)) if added > 0 => say_added(&shown),
        (true, Some(n)) => app
            .out
            .say(&format!("brain {shown} already registered as {n}")),
        (true, None) => {
            app.out
                .say(&format!("registered brain {shown} (instance {name})"));
            if added > 0 {
                say_added(&shown);
            }
        }
        (false, _) => app
            .out
            .say(&format!("created brain {shown} (instance {name})")),
    }
    app.out.next("projectash space new NAME --root DIR");
    Ok(())
}

#[derive(Serialize)]
struct InstanceRow {
    name: Name,
    path: String,
    default: bool,
    exists: bool,
}

#[derive(Serialize)]
struct InstanceList {
    instances: Vec<InstanceRow>,
    next: String,
}

pub fn instance_ls(app: &App) -> Result<()> {
    let instances: Vec<InstanceRow> = app
        .user
        .instances
        .iter()
        .map(|(n, p)| InstanceRow {
            name: n.clone(),
            path: p.clone(),
            default: app.user.default.as_ref() == Some(n),
            exists: paths::expand(p).is_ok_and(|p| p.exists()),
        })
        .collect();
    let next = if instances.is_empty() {
        "projectash setup"
    } else {
        "projectash instance use NAME"
    };
    if app.out.json {
        // JSON paths are absolute; `~/…` is for the text view only.
        let instances = instances
            .into_iter()
            .map(|r| InstanceRow {
                path: paths::expand(&r.path).map_or(r.path, |p| p.display().to_string()),
                ..r
            })
            .collect();
        return app.out.json(&InstanceList {
            instances,
            next: next.into(),
        });
    }
    if instances.is_empty() {
        app.out.say("no instances yet");
    }
    let rows: Vec<Vec<String>> = instances
        .iter()
        .map(|r| {
            vec![
                format!("{} {}", if r.default { "*" } else { " " }, r.name),
                r.path.clone(),
                if r.exists {
                    String::new()
                } else {
                    "missing".into()
                },
            ]
        })
        .collect();
    for line in crate::out::table(&rows) {
        app.out.say(&line);
    }
    app.out.next(next);
    Ok(())
}

pub fn instance_use(app: &App, a: &InstanceUseArgs) -> Result<()> {
    edit_user(app, |user, doc| {
        if !user.instances.contains_key(&a.name) {
            let known: Vec<&str> = user.instances.keys().map(|n| &**n).collect();
            bail!(
                "unknown instance '{}' (known: {}) → projectash instance ls",
                a.name,
                if known.is_empty() {
                    "none".into()
                } else {
                    known.join(", ")
                }
            );
        }
        doc["default"] = toml_edit::value(a.name.to_string());
        Ok(())
    })?;
    app.out.say(&format!("default instance: {}", a.name));
    Ok(())
}

pub fn instance_add(app: &App, a: &InstanceAddArgs) -> Result<()> {
    let path = absolute(app, &a.path)?;
    if let Ok(root) = path.canonicalize() {
        refuse_nested(&root, toplevel(&root)?.as_deref())?;
        let toml = root.join("projectash.toml");
        if toml.is_file() {
            config::read::<InstanceConfig>(&toml)?;
        }
    }
    if !is_complete_brain(&path)? {
        bail!(
            "{} is not a brain → projectash init {}",
            paths::contract(&path),
            a.path
        );
    }
    let root = path
        .canonicalize()
        .with_context(|| format!("cannot resolve {}", path.display()))?;
    edit_user(app, |user, doc| {
        if user.instances.contains_key(&a.name) {
            return Err(error::usage(format!(
                "instance '{}' already exists → projectash instance ls",
                a.name
            )));
        }
        register(user, doc, &a.name, &root)
    })?;
    app.out.say(&format!(
        "added instance {}  {}",
        a.name,
        paths::contract(&root)
    ));
    Ok(())
}

pub fn save_cmd(app: &App, a: &SaveArgs) -> Result<()> {
    let s = save(app, app.instance()?, a.message.as_deref())?;
    match (s.committed, s.pushed) {
        (false, false) => app.out.say("nothing to save"),
        (true, _) => app.out.say("saved brain (committed)"),
        (false, true) => {}
    }
    if s.pushed {
        app.out.say("pushed to origin");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_stages_everything_and_refuses_mid_merge() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        git::run(&root, ["init", "-q", "-b", "main"]).unwrap();
        git::run(&root, ["config", "user.name", "t"]).unwrap();
        git::run(&root, ["config", "user.email", "t@t"]).unwrap();
        std::fs::write(root.join("projectash.toml"), "name = \"main\"\n").unwrap();
        let inst = Instance::load("main".parse().unwrap(), root.clone()).unwrap();
        let lock = lock::brain(&root).unwrap();
        write(&lock, &root.join("global/rules.md"), "# Rules\n").unwrap();
        assert!(commit(&lock, &inst, "init(main): create brain").unwrap());
        assert!(!commit(&lock, &inst, "nothing").unwrap());

        std::fs::write(root.join(".git/MERGE_HEAD"), "x\n").unwrap();
        std::fs::write(root.join("inbox.md"), "# Inbox\n").unwrap();
        let e = commit(&lock, &inst, "note").unwrap_err().to_string();
        assert!(e.contains("has a merge in progress"), "{e}");
    }
}
