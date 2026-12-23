//! The brain: init, instances, and the locked write/commit primitives every brain change goes through.

pub mod layer;
pub use layer::{Doc, Layer, LayerId, Workflow};
pub mod topic;
pub use topic::Topic;
mod inbox;
pub(crate) use inbox::parse_line as parse_inbox_line;
pub use inbox::{InboxEntry, inbox, inbox_line, over_budget};
mod layers;
pub use layers::layers;
mod merge;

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

/// Write `path` and commit it alone, leaving whatever else is staged or changed in the brain as it was
/// (SPEC §10.4). Everything that would stop the commit is checked before the write. With
/// git.autocommit = false, or a `path` the brain ignores, it only writes.
pub fn write_and_commit(
    lock: &BrainLock,
    inst: &Instance,
    path: &Path,
    text: &str,
    msg: &str,
) -> Result<()> {
    let root = &inst.root;
    if !inst.cfg.git.autocommit || !check_can_commit(root, path)? {
        return write(lock, path, text);
    }
    write(lock, path, text)?;
    let file = path.as_os_str();
    // `add` makes a new file known to git; `--only` then takes this path and nothing else staged.
    git::run(root, ["add".as_ref(), "--".as_ref(), file])
        .and_then(|_| {
            let args = ["commit", "-q", "--only", "-m", msg, "--"].map(AsRef::as_ref);
            git::run(root, args.into_iter().chain([file]))
        })
        .with_context(|| {
            format!(
                "{} is written but not committed; fix the git error in {}, then: projectash save",
                paths::contract(path),
                paths::contract(root)
            )
        })?;
    Ok(())
}

/// Refuse when a commit of `path` alone would fail or would take in edits that were already there.
/// False when git ignores `path`, so there is nothing to commit.
fn check_can_commit(root: &Path, path: &Path) -> Result<bool> {
    let shown = paths::contract(root);
    check_no_op_in_progress(root)?;
    // git refuses a one-path commit during a cherry-pick, and any commit would conclude a revert.
    for (marker, op) in [
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
    ] {
        if root.join(".git").join(marker).exists() {
            bail!(
                "the brain has a {op} in progress; finish it in {shown} (git status), then run this again"
            );
        }
    }
    if !git::run(root, ["ls-files", "--unmerged"])?.is_empty() {
        bail!(
            "the brain has unresolved conflicts; fix the files in {shown} (git status) and git add them, then run this again"
        );
    }
    let file = path.as_os_str();
    let ignored = git::raw(
        root,
        ["check-ignore".as_ref(), "-q".as_ref(), "--".as_ref(), file],
    )?;
    match ignored.status.code() {
        Some(0) => return Ok(false),
        Some(1) => {}
        _ => bail!(
            "git cannot track {} in the brain: {}; fix that path, then run this again",
            paths::contract(path),
            String::from_utf8_lossy(&ignored.stderr).trim()
        ),
    }
    let args = ["status", "--porcelain", "--untracked-files=all", "--"].map(AsRef::as_ref);
    if !git::run(root, args.into_iter().chain([file]))?.is_empty() {
        return Err(error::safety(format!(
            "{} has uncommitted changes that this would commit too; nothing was written → review them (git status, git diff HEAD in {shown}), then: projectash save, and run this again",
            paths::contract(path)
        )));
    }
    for (var, who) in [
        ("GIT_AUTHOR_IDENT", "author"),
        ("GIT_COMMITTER_IDENT", "committer"),
    ] {
        if !git::ok(root, ["var", var])? {
            bail!(
                "git has no {who} identity to commit the brain with; nothing was written → in {shown} run git config --local user.name \"Your Name\" and git config --local user.email you@example.com, then run this again"
            );
        }
    }
    Ok(true)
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

/// How many times `save` pushes when origin keeps moving between its fetch and its push.
const PUSH_ATTEMPTS: usize = 3;

/// Commit everything (`save: <msg>`, regardless of autocommit); with git.push and a remote, rebase onto
/// `origin/<branch>` and push to it, naming remote and refspec (SPEC §10.8). Union-merged files are
/// re-merged so lines one clone removed stay removed. A conflict undoes the rebase and refuses (exit 3),
/// keeping this clone's commits; a push that lost a race with another clone is retried.
pub fn save(app: &App, inst: &Instance, msg: Option<&str>) -> Result<Saved> {
    let lock = lock::brain(&inst.root)?;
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
    let mut saved = Saved {
        committed,
        pushed: false,
    };
    if !inst.cfg.git.push || !has_origin {
        return Ok(saved);
    }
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
    let theirs = format!("refs/remotes/origin/{branch}");
    let dest = format!("HEAD:refs/heads/{branch}");
    let mut push = vec!["push", "-q"];
    if !upstream {
        push.push("-u");
    }
    push.extend(["origin", dest.as_str()]);
    let fetch = || {
        git::fetch(root).context(
            "cannot fetch the brain's origin; your commits are kept → check the remote, then: projectash save",
        )
    };
    app.out.step("pushing brain…");
    fetch()?;
    let mut attempt = 1;
    loop {
        let tip = git::rev(root, &theirs)?;
        if let Some(tip) = &tip {
            let head = git::run(root, ["rev-parse", "HEAD"])?;
            rebase_onto(root, &theirs)?;
            remerge_union(&lock, root, &head, tip)?;
            if git::count(root, &format!("{theirs}..HEAD"))? == 0 {
                return Ok(saved);
            }
        }
        let Err(e) = git::run(root, &push) else {
            saved.pushed = true;
            return Ok(saved);
        };
        let e = e.context(format!(
            "cannot push the brain to origin; your commits are kept → fix that in {}, then: projectash save",
            paths::contract(root)
        ));
        if attempt == PUSH_ATTEMPTS {
            return Err(e);
        }
        fetch()?;
        if git::rev(root, &theirs)? == tip {
            // Origin didn't move, so this wasn't a race with another clone (access, a hook): say why.
            return Err(e);
        }
        attempt += 1;
        app.out
            .step("another clone pushed first; rebasing and pushing brain again…");
    }
}

/// Rebase onto `theirs`. On a conflict, name the files, undo the rebase (the brain stays usable and
/// unattended syncs never leave conflict markers in memory files) and refuse with the commands to resolve
/// it by hand.
fn rebase_onto(root: &Path, theirs: &str) -> Result<()> {
    let Err(e) = git::run(root, ["rebase", "-q", theirs]) else {
        return Ok(());
    };
    let git_dir = root.join(".git");
    if !git_dir.join("rebase-merge").exists() && !git_dir.join("rebase-apply").exists() {
        return Err(e);
    }
    let files = git::run(root, ["diff", "--name-only", "--diff-filter=U"])?;
    let files: Vec<&str> = files.lines().collect();
    git::run(root, ["rebase", "--abort"])?;
    Err(error::safety(format!(
        "the brain and origin both changed {}; nothing was pushed and your commits are kept → in {}: git rebase {theirs}, fix the files, git add them, git rebase --continue (git rebase --abort backs out), then: projectash save",
        if files.is_empty() {
            "the same lines".to_string()
        } else {
            files.join(", ")
        },
        paths::contract(root),
    )))
}

/// After a rebase of `head` onto origin's `tip`, merge each union file both sides changed with `merge::merge`
/// and commit what git's union got wrong (lines one side removed, brought back by the other's appends).
fn remerge_union(lock: &BrainLock, root: &Path, head: &str, tip: &str) -> Result<()> {
    let out = git::raw(root, ["merge-base", head, tip])?;
    if !out.status.success() {
        return Ok(()); // unrelated histories: nothing to compare against
    }
    let base = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let changed = |to: &str| -> Result<Vec<String>> {
        Ok(git::run(
            root,
            ["diff", "-z", "--no-renames", "--name-only", &base, to],
        )?
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect())
    };
    let ours = changed(tip)?;
    let both: Vec<String> = changed(head)?
        .into_iter()
        .filter(|p| ours.contains(p))
        .collect();
    if both.is_empty() {
        return Ok(());
    }
    let attrs = git::run(
        root,
        ["check-attr", "-z", "merge", "--"]
            .into_iter()
            .chain(both.iter().map(String::as_str)),
    )?;
    let fields: Vec<&str> = attrs.split('\0').collect();
    let union: Vec<&str> = fields
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|c| c[2] == "union")
        .map(|c| c[0])
        .collect();
    let blob = |rev: &str, path: &str| -> Result<Option<String>> {
        let spec = format!("{rev}:{path}");
        let out = git::raw(root, ["cat-file", "blob", spec.as_str()])?;
        Ok(out
            .status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned()))
    };
    let mut fixed = Vec::new();
    for path in union {
        let (Some(b), Some(o), Some(t)) = (blob(&base, path)?, blob(tip, path)?, blob(head, path)?)
        else {
            continue; // deleted on a side: the rebase would have stopped on it
        };
        let Some(want) = merge::merge(&b, &o, &t) else {
            continue;
        };
        let file = root.join(path);
        let got = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", file.display())),
        };
        if !got.lines().eq(want.lines()) {
            write(lock, &file, &want)?;
            fixed.push(path);
        }
    }
    if fixed.is_empty() {
        return Ok(());
    }
    git::run(root, ["add", "--"].into_iter().chain(fixed.iter().copied()))?;
    let msg = format!("save: merge {}", fixed.join(", "));
    git::run(root, ["commit", "-q", "-m", msg.as_str()])?;
    Ok(())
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
        app.out.row("no instances yet");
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
        app.out.row(&line);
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
        let top = toplevel(&root)?;
        if top.is_none() && root.join(".git").exists() {
            // Not "no brain here": git won't read it (say, another user owns the clone). Show git's reason.
            git::run(&root, ["rev-parse", "--show-toplevel"]).with_context(|| {
                format!(
                    "git cannot read the brain {} → fix what git reports, then: projectash instance add {} {}",
                    paths::contract(&root),
                    a.name,
                    a.path
                )
            })?;
        }
        refuse_nested(&root, top.as_deref())?;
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
    let added = edit_user(app, |user, doc| {
        let known = user.instances.get(&a.name);
        // With --default, naming this same brain again just selects it, so scripts can re-run.
        let same = known.is_some_and(|p| {
            paths::expand(p).is_ok_and(|p| p.canonicalize().is_ok_and(|p| p == root))
        });
        if known.is_some() && !(a.default && same) {
            return Err(error::usage(format!(
                "instance '{}' already exists → projectash instance ls",
                a.name
            )));
        }
        if known.is_none() {
            register(user, doc, &a.name, &root)?;
        }
        if a.default {
            doc["default"] = toml_edit::value(a.name.to_string());
        }
        Ok(known.is_none())
    })?;
    if added {
        app.out.say(&format!(
            "added instance {}  {}{}",
            a.name,
            paths::contract(&root),
            if a.default { " (default)" } else { "" }
        ));
    } else {
        app.out.say(&format!("default instance: {}", a.name));
    }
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
