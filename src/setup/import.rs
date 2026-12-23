//! `repo import DIR` (SPEC §9.2): register the clones under DIR as mirrors and copy their memory files into
//! the brain for triage. DIR is only read, never written.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::brain::{self, InboxEntry};
use crate::cli::RepoImportArgs;
use crate::config::{Name, RepoConfig};
use crate::locate::{App, Space};
use crate::lock::{self, BrainLock};
use crate::space::{self, MirrorReq};
use crate::{error, git, paths, sync};

pub fn run(app: &App, a: &RepoImportArgs) -> Result<()> {
    let inst = app.instance()?;
    let space = app.space()?;
    let dir = import_dir(&app.cwd, &a.dir)?;
    let shown = paths::contract(&dir);

    // Gather: direct subdirs that are clones, in name order. Read-only git calls.
    let mut subdirs: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .with_context(|| format!("cannot list {shown}; check its permissions"))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(_, p)| {
            p.join(".git").exists() && git::ok(p, ["rev-parse", "--git-dir"]).unwrap_or(false)
        })
        .collect();
    subdirs.sort();

    let mut skipped: Vec<String> = Vec::new();
    let mut reqs: Vec<MirrorReq> = Vec::new();
    for (folder, sub) in &subdirs {
        let url = match git::run(sub, ["config", "--get", "remote.origin.url"]) {
            Ok(u) if !u.is_empty() => origin_url(sub, &u),
            _ => {
                skipped.push(format!("{folder} (no origin remote)"));
                continue;
            }
        };
        let Ok(name) = Name::slug(folder).parse::<Name>() else {
            skipped.push(format!("{folder} (not a valid repo name)"));
            continue;
        };
        if space.cfg.repos.contains_key(&name) {
            skipped.push(format!("{folder} (already registered)"));
        } else if reqs.iter().any(|r| r.name == name) {
            skipped.push(format!("{folder} (same name as another folder: {name})"));
        } else {
            // A partial or shallow clone lacks objects, so it can't lend them: clone from the URL instead,
            // and keep a partial source partial.
            let partial = is_partial(sub);
            let borrow = !partial && !is_shallow(sub);
            reqs.push(MirrorReq {
                name,
                url,
                partial,
                reference: borrow.then(|| sub.clone()),
            });
        }
    }

    let mut ok: Vec<(Name, RepoConfig)> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    if !reqs.is_empty() {
        app.out.step(&format!(
            "cloning {} from {shown} into {}…",
            space::plural(reqs.len(), "repo"),
            paths::contract(&space.root.join("repos"))
        ));
        let out = &app.out;
        let results = git::par_map(&reqs, |r| {
            let mirror = space.mirror(&r.name);
            let res = space::ensure_one(out, r, &mirror).or_else(|e| {
                if r.reference.is_none() {
                    return Err(e);
                }
                // Safety net: the old clone couldn't lend every object; clone from the URL alone.
                out.warn(&format!(
                    "{}: cloning with objects from the old clone failed ({}); retrying from the URL",
                    r.name,
                    git::first_line(&e)
                ));
                let plain = MirrorReq {
                    name: r.name.clone(),
                    url: r.url.clone(),
                    partial: r.partial,
                    reference: None,
                };
                space::ensure_one(out, &plain, &mirror)
            });
            (r.name.clone(), res)
        });
        for ((name, res), req) in results.into_iter().zip(&reqs) {
            match res {
                Ok(default) => ok.push((
                    name,
                    RepoConfig {
                        url: req.url.clone(),
                        default,
                        deps: Vec::new(),
                        partial: req.partial,
                        submodules: true,
                    },
                )),
                Err(e) => failed.push(format!("{name} ({})", git::first_line(&e))),
            }
        }
    }

    let repo_dirs: Vec<String> = subdirs.iter().map(|(f, _)| f.clone()).collect();
    let memory = if a.no_memory {
        Vec::new()
    } else {
        let mut all = Vec::new();
        list_files(&dir, Path::new(""), &mut all)?;
        super::memory_files(&all, &repo_dirs)
    };

    let mut registered: Vec<Name> = Vec::new();
    if !ok.is_empty() || !memory.is_empty() {
        let l = lock::brain(&inst.root)?;
        let fresh = inst.space(&space.name)?;
        for (name, cfg) in &ok {
            if fresh.cfg.repos.contains_key(name) {
                skipped.push(format!("{name} (already registered)"));
                continue;
            }
            space::register_repo(&l, &fresh, name, cfg)?;
            registered.push(name.clone());
        }
        let mirrors: Vec<PathBuf> = registered.iter().map(|n| fresh.mirror(n)).collect();
        sync::record_fetch(&mirrors)?;
        if !memory.is_empty() {
            copy_memory(&l, inst, &fresh, &dir, &memory)?;
        }
        brain::commit(
            &l,
            inst,
            &format!(
                "repo({}): import {} from {shown}",
                space.name,
                registered.len()
            ),
        )?;
    }

    let names: Vec<String> = registered.iter().map(|n| n.to_string()).collect();
    if names.is_empty() && skipped.is_empty() && failed.is_empty() {
        app.out.say(&format!("no git clones found in {shown}"));
    }
    for (label, items) in [
        ("registered", &names),
        ("skipped", &skipped),
        ("failed", &failed),
    ] {
        if !items.is_empty() {
            app.out.say(&format!("{label}: {}", items.join(", ")));
        }
    }
    if !memory.is_empty() {
        app.out.say(&format!(
            "{} waiting for triage",
            space::plural(memory.len(), "memory file")
        ));
    }
    app.out.next(if memory.is_empty() {
        "projectash main"
    } else {
        "projectash triage"
    });
    if !failed.is_empty() {
        bail!(
            "{} of {} failed; fix the errors above, then: projectash repo import {}",
            failed.len(),
            space::plural(reqs.len(), "repo"),
            a.dir
        );
    }
    Ok(())
}

/// DIR expanded, made absolute against `cwd` and canonicalized; it must be an existing folder.
fn import_dir(cwd: &Path, raw: &str) -> Result<PathBuf> {
    let p = paths::expand(raw)?;
    let p = if p.is_relative() { cwd.join(p) } else { p };
    match p.canonicalize() {
        Ok(c) if c.is_dir() => Ok(c),
        _ => Err(error::usage(format!(
            "{raw} is not a folder; pass the folder that holds your existing clones"
        ))),
    }
}

/// A partial clone (`--filter=…`): origin is a promisor remote or `extensions.partialClone` is set.
fn is_partial(sub: &Path) -> bool {
    let get = |k: &str| git::run(sub, ["config", "--get", k]).unwrap_or_default();
    get("remote.origin.promisor") == "true" || !get("extensions.partialClone").is_empty()
}

/// A shallow clone (`--depth …`).
fn is_shallow(sub: &Path) -> bool {
    git::run(sub, ["rev-parse", "--is-shallow-repository"]).is_ok_and(|s| s == "true")
}

/// A clone's origin URL as the mirror should see it: a relative local path is resolved against the clone.
fn origin_url(sub: &Path, url: &str) -> String {
    let local = !url.contains("://") && !url.contains(':');
    if local && Path::new(url).is_relative() {
        let p = sub.join(url);
        return p.canonicalize().unwrap_or(p).display().to_string();
    }
    url.to_string()
}

/// Every regular file under `root/rel`, as paths relative to `root`. Doesn't follow symlinks.
fn list_files(root: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let here = root.join(rel);
    let entries = std::fs::read_dir(&here)
        .with_context(|| format!("cannot list {}; check its permissions", here.display()))?;
    for e in entries.filter_map(|e| e.ok()) {
        let Ok(t) = e.file_type() else { continue };
        let child = rel.join(e.file_name());
        if t.is_dir() {
            // Repo folders hold no import candidates (memory_files drops them); don't walk them.
            if rel.as_os_str().is_empty() && e.path().join(".git").exists() {
                continue;
            }
            list_files(root, &child, out)?;
        } else if t.is_file() {
            out.push(child);
        }
    }
    Ok(())
}

/// The first free batch folder under `imported`: `<date>`, then `<date>-2`, `<date>-3`, …, created
/// empty. The caller holds the brain lock, so two imports never get the same one.
fn new_batch(imported: &Path, date: &str) -> Result<String> {
    std::fs::create_dir_all(imported)
        .with_context(|| format!("cannot create {}", imported.display()))?;
    for n in 1u32.. {
        let name = if n == 1 {
            date.to_string()
        } else {
            format!("{date}-{n}")
        };
        match std::fs::create_dir(imported.join(&name)) {
            Ok(()) => return Ok(name),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("cannot create {}", imported.join(&name).display()));
            }
        }
    }
    bail!("no free batch folder in {}", imported.display())
}

/// Copy `files` (relative to `dir`) into a new batch folder `spaces/<s>/imported/<date>[-N]/`, then add
/// one inbox line for it. A failed copy removes the batch and adds no line.
fn copy_memory(
    l: &BrainLock,
    inst: &crate::locate::Instance,
    space: &Space,
    dir: &Path,
    files: &[PathBuf],
) -> Result<()> {
    let today = chrono::Local::now().date_naive();
    let imported_rel = format!("spaces/{}/imported", space.name);
    let batch = new_batch(
        &inst.root.join(&imported_rel),
        &today.format("%Y-%m-%d").to_string(),
    )?;
    let rel_dest = format!("{imported_rel}/{batch}");
    let dest = inst.root.join(&rel_dest);
    let copied = files.iter().try_for_each(|f| {
        let src = dir.join(f);
        let bytes = std::fs::read(&src)
            .with_context(|| format!("cannot read {}; check its permissions", src.display()))?;
        let to = dest.join(f);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        craft_atomic::atomic_write(&to, &bytes)
            .with_context(|| format!("cannot write {}", to.display()))
    });
    if let Err(e) = copied {
        let _ = std::fs::remove_dir_all(&dest);
        return Err(e);
    }

    let line = brain::inbox_line(&InboxEntry {
        date: today,
        to: format!("space:{}", space.name),
        by: None,
        from: "import".parse::<Name>().ok(),
        text: format!(
            "{} from {} in {rel_dest}/; file them into layers",
            space::plural(files.len(), "file"),
            paths::contract(dir)
        ),
    });
    let path = inst.inbox();
    let mut text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "# Inbox\n".to_string(),
        Err(e) => {
            return Err(e).with_context(|| {
                format!(
                    "cannot read {}; check its permissions",
                    paths::contract(&path)
                )
            });
        }
    };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&line);
    text.push('\n');
    brain::write(l, &path, &text)
}
