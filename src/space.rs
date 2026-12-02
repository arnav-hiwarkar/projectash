//! Spaces, repo registration and bare mirrors (SPEC §4.3, §7.1).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;

use crate::cli::{RepoAddArgs, RepoLsArgs, RepoRmArgs, SpaceNewArgs};
use crate::config::{self, Name, ProjectConfig, RepoConfig, UserConfig};
use crate::locate::{App, Instance, Space};
use crate::lock::{self, BrainLock};
use crate::out::{self, Out};
use crate::{blueprint, brain, error, git, paths, sync};

/// One mirror to make or refresh.
#[derive(Debug, Clone)]
pub struct MirrorReq {
    pub name: Name,
    pub url: String,
    pub partial: bool,
    /// An existing clone to borrow objects from (repo import).
    pub reference: Option<PathBuf>,
}

/// `1 repo`, `3 repos`.
pub fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

// ---- Paths ----

/// `raw` with `~` expanded, made absolute against `cwd`, with `.` and `..` resolved lexically.
fn abs_path(cwd: &Path, raw: &str) -> Result<PathBuf> {
    let p = paths::expand(raw)?;
    let p = if p.is_relative() { cwd.join(p) } else { p };
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Canonical form of `p` even when it doesn't exist yet: the deepest existing ancestor, canonicalized,
/// plus the rest.
fn canon_lenient(p: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut cur = p;
    loop {
        if let Ok(c) = cur.canonicalize() {
            return rest.iter().rev().fold(c, |acc, part| acc.join(part));
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                cur = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// Equal, or one inside the other.
fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

// ---- Pure helpers for repo add ----

/// A URL contains `://`, or `@` together with `:`, or starts with `/`, `.` or `~` (a local path).
fn is_url(src: &str) -> bool {
    src.contains("://")
        || (src.contains('@') && src.contains(':'))
        || src.starts_with('/')
        || src.starts_with('.')
        || src.starts_with('~')
}

fn is_local(src: &str) -> bool {
    src.starts_with('/') || src.starts_with('.') || src.starts_with('~')
}

/// The URL `repo add NAME` and `repo create NAME` register: ssh, `git@github.com:<owner>/<name>.git`.
pub fn url_for(owner: &str, name: &str) -> String {
    format!("git@github.com:{owner}/{name}.git")
}

/// The repo name for a URL: its last segment minus `.git`, slugged (with a note) when invalid.
fn name_from_url(url: &str) -> Result<(Name, Option<String>)> {
    let last = url
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default();
    let last = last.strip_suffix(".git").unwrap_or(last);
    if let Ok(n) = last.parse::<Name>() {
        return Ok((n, None));
    }
    let slug = Name::slug(last);
    let n: Name = slug.parse().map_err(|_| {
        error::usage(format!(
            "cannot make a repo name from '{url}'; register it with a URL ending in a valid name"
        ))
    })?;
    Ok((
        n.clone(),
        Some(format!("'{last}' is not a valid name; using '{n}'")),
    ))
}

/// A dependency cycle in `graph` (repo → its deps), as the path that closes it (`a, b, a`).
fn find_cycle(graph: &BTreeMap<Name, Vec<Name>>) -> Option<Vec<Name>> {
    fn visit(
        n: &Name,
        graph: &BTreeMap<Name, Vec<Name>>,
        stack: &mut Vec<Name>,
        done: &mut BTreeSet<Name>,
    ) -> Option<Vec<Name>> {
        if let Some(i) = stack.iter().position(|s| s == n) {
            let mut cycle = stack[i..].to_vec();
            cycle.push(n.clone());
            return Some(cycle);
        }
        if done.contains(n) {
            return None;
        }
        stack.push(n.clone());
        for d in graph.get(n).into_iter().flatten() {
            if let Some(c) = visit(d, graph, stack, done) {
                return Some(c);
            }
        }
        stack.pop();
        done.insert(n.clone());
        None
    }
    let mut done = BTreeSet::new();
    graph
        .keys()
        .find_map(|n| visit(n, graph, &mut Vec::new(), &mut done))
}

/// Paths of linked worktrees in `git worktree list --porcelain -z` output (records without `bare`).
fn linked_worktrees(out: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut path: Option<&str> = None;
    let mut bare = false;
    for field in out.split('\0') {
        if field.is_empty() {
            if let Some(p) = path.take()
                && !bare
            {
                found.push(p.to_string());
            }
            bare = false;
        } else if let Some(p) = field.strip_prefix("worktree ") {
            path = Some(p);
        } else if field == "bare" {
            bare = true;
        }
    }
    if let Some(p) = path
        && !bare
    {
        found.push(p.to_string());
    }
    found
}

fn names(v: &[Name]) -> String {
    if v.is_empty() {
        return "none".into();
    }
    v.iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

// ---- Library API (setup calls these) ----

/// The brain roots of every instance in `user` plus `inst`, and the code root of each of their spaces.
fn taken_roots(user: &UserConfig, inst: &Instance) -> Result<Vec<(String, PathBuf)>> {
    let mut insts = vec![inst.clone()];
    for (n, p) in &user.instances {
        if n == &inst.name {
            continue;
        }
        let Ok(p) = paths::expand(p) else { continue };
        if p.exists()
            && let Ok(i) = Instance::load(n.clone(), p)
        {
            insts.push(i);
        }
    }
    let mut out = Vec::new();
    for i in &insts {
        out.push((
            format!("the brain of instance '{}'", i.name),
            i.root.clone(),
        ));
        for s in i.space_names()? {
            if let Ok(sp) = i.space(&s) {
                out.push((
                    format!("the root of space '{s}' (instance '{}')", i.name),
                    canon_lenient(&sp.root),
                ));
            }
        }
    }
    Ok(out)
}

/// Create space `name` with code root `root` (absolute) from space blueprint `blueprint` (SPEC §4.3, §9.3).
pub fn create(
    app: &App,
    inst: &Instance,
    name: &Name,
    root: &Path,
    owner: &str,
    blueprint: &str,
) -> Result<Space> {
    let dir = inst.root.join("spaces").join(&**name);
    let exists = || -> Result<()> {
        if dir.exists() {
            bail!(
                "space '{name}' already exists in instance '{}' → projectash space ls",
                inst.name
            );
        }
        Ok(())
    };
    exists()?;
    let bp = blueprint::find(inst, None, blueprint)?;
    if bp.kind != "space" {
        return Err(error::usage(format!(
            "blueprint '{blueprint}' is a {} blueprint; pass a space blueprint (kind = \"space\")",
            bp.kind
        )));
    }
    let shown = paths::contract(root);
    // The config lock serializes root claims across instances; re-read the registry under it.
    let _cfg = lock::config(&app.user_path)?;
    let user: UserConfig = if app.user_path.exists() {
        config::read(&app.user_path)?
    } else {
        UserConfig::default()
    };
    let canon = canon_lenient(root);
    for (what, other) in taken_roots(&user, inst)? {
        if overlaps(&canon, &other) {
            bail!(
                "{shown} overlaps {what} ({}); pick a --root outside it",
                paths::contract(&other)
            );
        }
    }
    let l = lock::brain(&inst.root)?;
    exists()?;
    blueprint::apply_space(
        &l,
        &bp,
        &dir,
        &[("name", name), ("root", &shown), ("owner", owner)],
    )?;
    for sub in ["repos", "work"] {
        let d = root.join(sub);
        std::fs::create_dir_all(&d).with_context(|| format!("cannot create {}", d.display()))?;
    }
    config::edit(&inst.root.join("projectash.toml"), |doc| {
        let unset = doc
            .get("default_space")
            .and_then(|v| v.as_str())
            .is_none_or(str::is_empty);
        if unset {
            doc["default_space"] = toml_edit::value(name.to_string());
        }
        Ok(())
    })?;
    brain::commit(&l, inst, &format!("space({name}): new"))?;
    inst.space(name)
}

/// Write `[repos.<name>]` into space.toml (one edit, checked to still parse as a space.toml). The caller
/// holds the brain lock and has re-read space.toml.
pub fn register_repo(_l: &BrainLock, space: &Space, name: &Name, cfg: &RepoConfig) -> Result<()> {
    let file = space.dir.join("space.toml");
    config::edit_as::<config::SpaceConfig>(&file, |doc| {
        let repos = doc
            .entry("repos")
            .or_insert_with(|| {
                let mut t = toml_edit::Table::new();
                t.set_implicit(true);
                toml_edit::Item::Table(t)
            })
            .as_table_mut()
            .ok_or_else(|| {
                anyhow!(
                    "repos in {} is not a table; fix the file by hand",
                    file.display()
                )
            })?;
        let mut t = toml_edit::Table::new();
        t.decor_mut().set_prefix("\n");
        t["url"] = toml_edit::value(&cfg.url);
        t["default"] = toml_edit::value(&cfg.default);
        if !cfg.deps.is_empty() {
            let deps: toml_edit::Array = cfg.deps.iter().map(|d| d.to_string()).collect();
            t["deps"] = toml_edit::value(deps);
        }
        if cfg.partial {
            t["partial"] = toml_edit::value(true);
        }
        if !cfg.submodules {
            t["submodules"] = toml_edit::value(false);
        }
        repos.insert(name, toml_edit::Item::Table(t));
        Ok(())
    })
}

/// Make or refresh one mirror at `mirror`; returns the remote's default branch.
pub(crate) fn ensure_one(out: &Out, req: &MirrorReq, mirror: &Path) -> Result<String> {
    let parent = mirror.parent().unwrap_or(mirror);
    std::fs::create_dir_all(parent)
        .with_context(|| format!("cannot create {}", parent.display()))?;
    let default = match git::default_branch(parent, &req.url)? {
        Some(b) => b,
        None => {
            out.warn(&format!(
                "{}: the remote has no default branch (is it empty?); using main",
                req.name
            ));
            "main".into()
        }
    };
    if mirror.exists() {
        let shown = paths::contract(mirror);
        let bare = git::run(mirror, ["rev-parse", "--is-bare-repository"]).unwrap_or_default();
        if bare != "true" {
            bail!(
                "{shown} is not a bare mirror; move it away, then: projectash repo add {}",
                req.url
            );
        }
        let origin = git::run(mirror, ["config", "--get", "remote.origin.url"]).unwrap_or_default();
        if origin != req.url {
            bail!(
                "{shown} mirrors '{origin}', not '{}'; remove it or register the matching URL",
                req.url
            );
        }
        git::mirror_config(mirror)?;
        git::fetch(mirror)?;
    } else {
        git::clone_mirror(&req.url, mirror, req.partial, req.reference.as_deref())?;
    }
    Ok(default)
}

/// Make (fresh clone) or verify and fetch each mirror, in parallel (SPEC §7.1). Each result is the
/// remote's default branch. Never deletes refs in an existing mirror.
pub fn ensure_mirrors(
    app: &App,
    space: &Space,
    repos: &[MirrorReq],
) -> Vec<(Name, Result<String>)> {
    let out = &app.out;
    git::par_map(repos, |r| {
        (r.name.clone(), ensure_one(out, r, &space.mirror(&r.name)))
    })
}

// ---- Handlers ----

pub fn space_new(app: &App, a: &SpaceNewArgs) -> Result<()> {
    let inst = app.instance()?;
    let root = abs_path(&app.cwd, &a.root)?;
    let space = create(
        app,
        inst,
        &a.name,
        &root,
        a.owner.as_deref().unwrap_or(""),
        a.blueprint.as_deref().unwrap_or("default"),
    )?;
    app.out.say(&format!(
        "created space {} (root {})",
        a.name,
        paths::contract(&root)
    ));
    // A blueprint's repos are registered without mirrors: sync clones them. `-s` unless the new space
    // became the default (create sets it when none was set).
    let is_default = inst.cfg.default_space.as_ref().is_none_or(|d| *d == a.name);
    app.out
        .next(&match (space.cfg.repos.is_empty(), is_default) {
            (true, _) => "projectash repo add URL|NAME".to_string(),
            (false, true) => "projectash sync".to_string(),
            (false, false) => format!("projectash -s {} sync", a.name),
        });
    Ok(())
}

#[derive(Serialize)]
struct SpaceRow {
    name: Name,
    root: PathBuf,
    default: bool,
    repos: usize,
    projects: usize,
}

#[derive(Serialize)]
struct SpaceList {
    spaces: Vec<SpaceRow>,
    next: String,
}

pub fn space_ls(app: &App) -> Result<()> {
    let inst = app.instance()?;
    let mut spaces = Vec::new();
    for n in inst.space_names()? {
        let sp = inst.space(&n)?;
        spaces.push(SpaceRow {
            default: inst.cfg.default_space.as_ref() == Some(&n),
            root: sp.root.clone(),
            repos: sp.cfg.repos.len(),
            projects: sp.projects()?.len(),
            name: n,
        });
    }
    let next = if spaces.is_empty() {
        "projectash space new NAME --root DIR"
    } else {
        "projectash new NAME REPO"
    };
    if app.out.json {
        return app.out.json(&SpaceList {
            spaces,
            next: next.into(),
        });
    }
    if spaces.is_empty() {
        app.out.row("no spaces yet");
    }
    let rows: Vec<Vec<String>> = spaces
        .iter()
        .map(|s| {
            vec![
                format!("{} {}", if s.default { "*" } else { " " }, s.name),
                paths::contract(&s.root),
                plural(s.repos, "repo"),
                plural(s.projects, "project"),
            ]
        })
        .collect();
    for line in out::table(&rows) {
        app.out.row(&line);
    }
    app.out.next(next);
    Ok(())
}

pub fn repo_add(app: &App, a: &RepoAddArgs) -> Result<()> {
    let inst = app.instance()?;
    let space = app.space()?;

    // Resolve sources to (name, url), skipping what's already registered. No network yet.
    let mut batch: Vec<(Name, String)> = Vec::new();
    for src in &a.srcs {
        let url = if is_url(src) {
            if is_local(src) {
                let p = abs_path(&app.cwd, src)?;
                p.canonicalize().unwrap_or(p).display().to_string()
            } else {
                src.clone()
            }
        } else {
            if space.cfg.owner.is_empty() {
                return Err(error::usage(format!(
                    "space {} has no owner; pass a full URL or set owner in space.toml",
                    space.name
                )));
            }
            url_for(&space.cfg.owner, src)
        };
        let (name, note) = name_from_url(&url)?;
        if let Some(note) = note {
            app.out.warn(&note);
        }
        if space.cfg.repos.contains_key(&name) {
            app.out.say(&format!("{name} already registered"));
            continue;
        }
        if !batch.iter().any(|(n, _)| n == &name) {
            batch.push((name, url));
        }
    }
    for d in &a.deps {
        if batch.iter().any(|(n, _)| n == d) {
            return Err(error::usage(format!("repo '{d}' cannot depend on itself")));
        }
        if !space.cfg.repos.contains_key(d) {
            let known: Vec<Name> = space.cfg.repos.keys().cloned().collect();
            return Err(error::usage(format!(
                "unknown dep '{d}' (registered: {}); add it first: projectash repo add {d}",
                names(&known)
            )));
        }
    }
    let first = batch
        .first()
        .map(|(n, _)| n.clone())
        .or_else(|| space.cfg.repos.keys().next().cloned());
    let next = format!("projectash new NAME {}", first.as_deref().unwrap_or("REPO"));
    if batch.is_empty() {
        app.out.next(&next);
        return Ok(());
    }

    let reqs: Vec<MirrorReq> = batch
        .iter()
        .map(|(name, url)| MirrorReq {
            name: name.clone(),
            url: url.clone(),
            partial: a.partial,
            reference: None,
        })
        .collect();
    app.out.step(&format!(
        "cloning {} into {}…",
        plural(reqs.len(), "repo"),
        paths::contract(&space.root.join("repos"))
    ));
    let results = ensure_mirrors(app, space, &reqs);

    let mut rows = Vec::new();
    let mut ok: Vec<(Name, RepoConfig)> = Vec::new();
    let mut failed = 0;
    for ((name, res), req) in results.into_iter().zip(&reqs) {
        match res {
            Ok(default) => {
                rows.push(vec![
                    name.to_string(),
                    default.clone(),
                    paths::contract(&space.mirror(&name)),
                ]);
                ok.push((
                    name,
                    RepoConfig {
                        url: req.url.clone(),
                        default,
                        deps: a.deps.clone(),
                        partial: a.partial,
                        submodules: true,
                    },
                ));
            }
            Err(e) => {
                failed += 1;
                rows.push(vec![
                    name.to_string(),
                    format!("failed: {}", git::first_line(&e)),
                ]);
            }
        }
    }

    if !ok.is_empty() {
        let l = lock::brain(&inst.root)?;
        let fresh = inst.space(&space.name)?;
        for (name, cfg) in &mut ok {
            cfg.deps.retain(|d| {
                let known = fresh.cfg.repos.contains_key(d);
                if !known {
                    app.out.warn(&format!(
                        "{name}: dep '{d}' is no longer registered; skipped"
                    ));
                }
                known
            });
        }
        let mut graph: BTreeMap<Name, Vec<Name>> = fresh
            .cfg
            .repos
            .iter()
            .map(|(n, c)| (n.clone(), c.deps.clone()))
            .collect();
        for (name, cfg) in &ok {
            graph.insert(name.clone(), cfg.deps.clone());
        }
        if let Some(cycle) = find_cycle(&graph) {
            bail!(
                "dependency cycle: {}; fix deps in {} (nothing was registered)",
                cycle
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(" → "),
                paths::contract(&fresh.dir.join("space.toml"))
            );
        }
        for (name, cfg) in &ok {
            register_repo(&l, &fresh, name, cfg)?;
        }
        let mirrors: Vec<PathBuf> = ok.iter().map(|(n, _)| fresh.mirror(n)).collect();
        sync::record_fetch(&mirrors)?;
        let added: Vec<Name> = ok.iter().map(|(n, _)| n.clone()).collect();
        brain::commit(
            &l,
            inst,
            &format!("repo({}): add {}", space.name, names(&added)),
        )?;
    }

    for line in out::table(&rows) {
        app.out.say(&line);
    }
    app.out.next(&next);
    if failed > 0 {
        bail!(
            "{} of {} failed; fix the errors above, then: projectash repo add {}",
            failed,
            plural(reqs.len(), "repo"),
            a.srcs.join(" ")
        );
    }
    Ok(())
}

#[derive(Serialize)]
struct RepoRow {
    name: Name,
    url: String,
    default: String,
    deps: Vec<Name>,
    partial: bool,
    submodules: bool,
    mirror: bool,
}

#[derive(Serialize)]
struct RepoList {
    repos: Vec<RepoRow>,
    next: String,
}

pub fn repo_ls(app: &App, a: &RepoLsArgs) -> Result<()> {
    let space = app.space()?;
    let repos: Vec<RepoRow> = space
        .cfg
        .repos
        .iter()
        .map(|(n, c)| RepoRow {
            name: n.clone(),
            url: c.url.clone(),
            default: c.default.clone(),
            deps: c.deps.clone(),
            partial: c.partial,
            submodules: c.submodules,
            mirror: space.mirror(n).exists(),
        })
        .collect();
    let next = match repos.first() {
        Some(r) => format!("projectash new NAME {}", r.name),
        None => "projectash repo add URL|NAME".into(),
    };
    if a.names {
        if app.out.json {
            let names: Vec<&Name> = repos.iter().map(|r| &r.name).collect();
            return app
                .out
                .json(&serde_json::json!({ "repos": names, "next": null }));
        }
        for r in &repos {
            app.out.row(&r.name);
        }
        return Ok(());
    }
    if app.out.json {
        return app.out.json(&RepoList { repos, next });
    }
    if repos.is_empty() {
        app.out.row(&format!("no repos in {} yet", space.name));
    }
    let rows: Vec<Vec<String>> = repos
        .iter()
        .map(|r| {
            vec![
                r.name.to_string(),
                r.default.clone(),
                if r.deps.is_empty() {
                    String::new()
                } else {
                    format!(
                        "deps:{}",
                        r.deps
                            .iter()
                            .map(|d| d.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                },
                if r.mirror { "ok" } else { "no mirror" }.into(),
                r.url.clone(),
            ]
        })
        .collect();
    for line in out::table(&rows) {
        app.out.row(&line);
    }
    app.out.next(&next);
    Ok(())
}

pub fn repo_rm(app: &App, a: &RepoRmArgs) -> Result<()> {
    let inst = app.instance()?;
    let name = &a.name;
    let unknown = |sp: &Space| {
        let known: Vec<Name> = sp.cfg.repos.keys().cloned().collect();
        anyhow!(
            "unknown repo '{name}' in space {} (known: {}) → projectash repo ls",
            sp.name,
            names(&known)
        )
    };
    let space = app.space()?;
    if !space.cfg.repos.contains_key(name) {
        return Err(unknown(space));
    }
    let l = lock::brain(&inst.root)?;
    let space = inst.space(&space.name)?;
    if !space.cfg.repos.contains_key(name) {
        return Err(unknown(&space));
    }

    let mut users = Vec::new();
    for p in space.projects()? {
        let file = space.project_dir(&p).join("project.toml");
        if !file.is_file() {
            continue;
        }
        let cfg: ProjectConfig = config::read(&file)?;
        if cfg.repos.contains_key(name) {
            users.push(p);
        }
    }
    if !users.is_empty() {
        return Err(error::safety(format!(
            "repo {name} is used by: {}; drop it from those projects first (projectash drop {name})",
            names(&users)
        )));
    }

    let mirror = space.mirror(name);
    if mirror.exists() {
        git::run(&mirror, ["worktree", "prune"])?;
        let list = git::run(&mirror, ["worktree", "list", "--porcelain", "-z"])?;
        let linked = linked_worktrees(&list);
        if !linked.is_empty() {
            return Err(error::safety(format!(
                "repo {name} still has worktrees: {}; remove them (git worktree remove PATH), then retry",
                linked.join(", ")
            )));
        }
    }
    let dependents: Vec<Name> = space
        .cfg
        .repos
        .iter()
        .filter(|(_, c)| c.deps.contains(name))
        .map(|(n, _)| n.clone())
        .collect();
    if !dependents.is_empty() {
        bail!(
            "{} depend on {name}; remove it from their deps in {} first",
            names(&dependents),
            paths::contract(&space.dir.join("space.toml"))
        );
    }

    config::edit(&space.dir.join("space.toml"), |doc| {
        if let Some(t) = doc.get_mut("repos").and_then(|i| i.as_table_like_mut()) {
            t.remove(name);
        }
        Ok(())
    })?;
    let shown = paths::contract(&mirror);
    if mirror.exists() {
        let heads = git::run(
            &mirror,
            ["for-each-ref", "--format=%(refname:short)", "refs/heads/"],
        )?;
        if heads.is_empty() {
            std::fs::remove_dir_all(&mirror).with_context(|| format!("cannot remove {shown}"))?;
        } else {
            let branches: Vec<&str> = heads.lines().collect();
            app.out.say(&format!(
                "kept {shown}: it holds local branches {}",
                branches.join(", ")
            ));
        }
    }
    brain::commit(&l, inst, &format!("repo({}): rm {name}", space.name))?;
    app.out.say(&format!("removed {name} from {}", space.name));
    app.out.next("projectash repo ls");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    #[test]
    fn url_detection_and_names() {
        for u in [
            "https://github.com/a/b.git",
            "git@github.com:a/b.git",
            "file:///x/b.git",
            "/abs/b",
            "./rel",
            "../up",
            "~/b",
        ] {
            assert!(is_url(u), "{u}");
        }
        for name in ["craft-libs", "b", "a@b"] {
            assert!(!is_url(name), "{name}");
        }
        assert_eq!(url_for("me", "b"), "git@github.com:me/b.git");
        assert_eq!(
            name_from_url("git@github.com:a/craft-libs.git").unwrap().0,
            n("craft-libs")
        );
        assert_eq!(name_from_url("https://x/a/b/").unwrap().0, n("b"));
        assert_eq!(name_from_url("git@host:repo.git").unwrap().0, n("repo"));
        let (name, note) = name_from_url("https://x/a/My Repo.git").unwrap();
        assert_eq!(name, n("my-repo"));
        assert!(note.unwrap().contains("using 'my-repo'"));
        assert!(name_from_url("https://x/a/!!!").is_err());
    }

    #[test]
    fn cycles_are_found() {
        let g = |edges: &[(&str, &[&str])]| -> BTreeMap<Name, Vec<Name>> {
            edges
                .iter()
                .map(|(k, v)| (n(k), v.iter().map(|d| n(d)).collect()))
                .collect()
        };
        assert_eq!(
            find_cycle(&g(&[("a", &[]), ("b", &["a"]), ("c", &["a", "b"])])),
            None
        );
        let c = find_cycle(&g(&[("a", &["b"]), ("b", &["c"]), ("c", &["a"])])).unwrap();
        assert_eq!(c, vec![n("a"), n("b"), n("c"), n("a")]);
        assert!(find_cycle(&g(&[("a", &["a"])])).is_some());
        assert_eq!(find_cycle(&g(&[("a", &["missing"])])), None);
    }

    #[test]
    fn linked_worktrees_skip_the_bare_record() {
        let out = "worktree /m/x.git\0bare\0\0worktree /w/p/x\0HEAD abc\0branch refs/heads/p\0\0\
                   worktree /w/q/x\0HEAD def\0detached\0\0";
        assert_eq!(linked_worktrees(out), vec!["/w/p/x", "/w/q/x"]);
        assert!(linked_worktrees("worktree /m/x.git\0bare\0\0").is_empty());
        assert!(linked_worktrees("").is_empty());
    }

    #[test]
    fn paths_normalize_and_overlap() {
        let cwd = Path::new("/home/me/src");
        assert_eq!(
            abs_path(cwd, "../code/./a").unwrap(),
            PathBuf::from("/home/me/code/a")
        );
        assert_eq!(abs_path(cwd, "/x/y/").unwrap(), PathBuf::from("/x/y"));
        assert!(overlaps(Path::new("/a/b"), Path::new("/a")));
        assert!(overlaps(Path::new("/a"), Path::new("/a/b")));
        assert!(overlaps(Path::new("/a"), Path::new("/a")));
        assert!(!overlaps(Path::new("/a/bc"), Path::new("/a/b")));
        let tmp = tempfile::tempdir().unwrap();
        let canon = tmp.path().canonicalize().unwrap();
        assert_eq!(
            canon_lenient(&tmp.path().join("no/such")),
            canon.join("no/such")
        );
    }
}
