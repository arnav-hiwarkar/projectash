//! Worktree lifecycle (SPEC §7.2, §9.3, §14): `new`, `open`, `add`, and the `spawn` / `create` steps that
//! fork and review reuse. Locks: brain first (re-read space.toml after taking it), then the workspace lock;
//! worktrees are created and the workspace refreshed under both; the after_workspace hook runs after both
//! are released.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use chrono::Local;

use super::{Project, cmdline, refresh};
use crate::blueprint::{self, Blueprint};
use crate::cli::{AddArgs, NewArgs, OpenArgs};
use crate::config::{self, Name, ProjectConfig, ProjectRepo, RepoStart};
use crate::hooks::{self, Event};
use crate::locate::{App, Instance, Space};
use crate::lock::{self, BrainLock};
use crate::multi::with_deps;
use crate::space::{MirrorReq, ensure_mirrors, plural};
use crate::sync::fetch_if_stale;
use crate::{brain, error, git, out, paths};

/// Where a repo's new branch starts when neither a local nor an origin branch of that name exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// `origin/<base>` (new, add, open of an ordinary project).
    Base,
    /// A revision in the mirror, e.g. the parent's branch (fork).
    At(String),
    /// `refs/pull/<n>/head` from origin, fetched to `refs/projectash/pr/<n>` (review).
    Pr(u64),
    /// Rebuild of a fork: the branch must already exist, locally or on origin.
    Existing,
}

/// Everything `spawn` needs to make a project (steps 3–6 of `new`, SPEC §7.2).
#[derive(Debug, Clone)]
pub struct NewSpec {
    pub name: Name,
    /// In creation order, without their deps (see `deps`).
    pub repos: Vec<Name>,
    /// Add the repos' dependency closure, computed from space.toml under the brain lock.
    pub deps: bool,
    pub blueprint: Blueprint,
    /// Unprefixed branch; None → the blueprint's branch template.
    pub branch: Option<String>,
    /// Remote branch per repo; missing → the repo's default.
    pub bases: BTreeMap<Name, String>,
    /// Missing → `Start::Base`.
    pub starts: BTreeMap<Name, Start>,
    pub forked_from: Option<Name>,
    /// Extra blueprint variables (review: pr, pr_title, pr_author, pr_url).
    pub extra_vars: Vec<(String, String)>,
    pub reuse_branch: bool,
    /// The command making it, so its refusals suggest only flags that command has.
    pub via: Via,
}

/// Which command a `NewSpec` comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    New,
    Fork,
    Review,
}

impl Via {
    /// How to go on when the branch already exists locally.
    fn taken_fix(self) -> &'static str {
        match self {
            Via::New => "pass --reuse-branch or choose --branch",
            Via::Fork => "pick another name: projectash fork NEW",
            Via::Review => "run projectash review again; it picks the next free name",
        }
    }

    /// How to go on when the branch name is not a valid branch.
    fn invalid_fix(self) -> &'static str {
        match self {
            Via::New => "pass --branch NAME",
            Via::Fork => "pick another name: projectash fork NEW",
            Via::Review => "fix branch_prefix in space.toml or the review blueprint's branch",
        }
    }
}

/// `add` has --reuse-branch but no --branch: its branch is the project's.
const ADD_TAKEN_FIX: &str = "pass --reuse-branch";
const ADD_INVALID_FIX: &str = "fix branch in the project's project.toml";

/// What `create` did for one repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Made {
    /// New branch from this start point (`origin/main`, a rev, `pull/7`).
    New(String),
    /// New local branch tracking `origin/<branch>`.
    Tracking,
    /// The existing local branch was checked out.
    Reused,
    /// `<ws>/<repo>` already existed and was left alone.
    Existed,
}

impl Made {
    pub fn describe(&self, branch: &str) -> String {
        match self {
            Made::New(from) => format!("new from {from}"),
            Made::Tracking => format!("tracking origin/{branch}"),
            Made::Reused => "reused local branch".into(),
            Made::Existed => "already there".into(),
        }
    }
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

fn unknown_repo(space: &Space, r: &Name) -> anyhow::Error {
    let known: Vec<Name> = space.cfg.repos.keys().cloned().collect();
    error::usage(format!(
        "unknown repo '{r}' in space {} (known: {}) → projectash repo ls",
        space.name,
        names(&known)
    ))
}

/// `main` is reserved; a project dir or workspace folder that exists is taken.
fn check_free(space: &Space, name: &Name) -> Result<()> {
    if &**name == "main" {
        return Err(error::usage(
            "'main' is the overview workspace; pick another project name (or run projectash main)",
        ));
    }
    if space.project_dir(name).exists() {
        return Err(error::usage(format!(
            "project '{name}' already exists in space {} → projectash open {name}",
            space.name
        )));
    }
    let ws = space.workspace(name);
    if ws.symlink_metadata().is_ok() {
        return Err(error::usage(format!(
            "{} already exists; move it away or pick another name",
            paths::contract(&ws)
        )));
    }
    Ok(())
}

/// `name` is a plain branch name: not `@`, no revision syntax (`~ ^ : ? * [ \`, `@{`), and
/// `git check-ref-format --branch` (run in `dir`) returns it unchanged, which refuses `@{-1}`.
fn plain_ref(dir: &Path, name: &str) -> Result<bool> {
    if name.is_empty()
        || name == "@"
        || name.contains(['~', '^', ':', '?', '*', '[', '\\'])
        || name.contains("@{")
    {
        return Ok(false);
    }
    let out = git::raw(dir, ["check-ref-format", "--branch", name])?;
    Ok(out.status.success()
        && String::from_utf8_lossy(&out.stdout).strip_suffix('\n') == Some(name))
}

/// `refs/remotes/origin/<b>` exists in `mirror`, exactly (no revision syntax, no tag of that name).
fn remote_branch(mirror: &Path, b: &str) -> Result<bool> {
    let full = format!("refs/remotes/origin/{b}");
    git::ok(mirror, ["show-ref", "--verify", "--quiet", full.as_str()])
}

/// `<prefix><branch>`, a plain branch name (`plain_ref`); else a usage error ending in `fix`.
fn full_branch(space: &Space, branch: &str, fix: &str) -> Result<String> {
    let b = format!("{}{branch}", space.cfg.branch_prefix);
    if branch.is_empty() || !plain_ref(&space.dir, &b)? {
        return Err(error::usage(format!(
            "'{b}' is not a valid branch name; {fix}"
        )));
    }
    Ok(b)
}

/// Project `name` can't be made over `repos` without meeting something that exists: its project
/// folder or workspace folder, or its branch (`<prefix><name>`) locally or on origin in one of the
/// repos' mirrors. fork and review use it to pick a free default name. An invalid name or a mirror that
/// can't be read doesn't count, so that search ends and the caller or `spawn` reports the problem.
pub fn name_taken(space: &Space, repos: &[Name], name: &str) -> bool {
    let Ok(n) = name.parse::<Name>() else {
        return false;
    };
    if &*n == "main"
        || space.project_dir(&n).exists()
        || space.workspace(&n).symlink_metadata().is_ok()
    {
        return true;
    }
    let b = format!("{}{name}", space.cfg.branch_prefix);
    repos.iter().any(|r| {
        let mirror = space.mirror(r);
        mirror.exists()
            && (git::rev(&mirror, &format!("refs/heads/{b}")).is_ok_and(|o| o.is_some())
                || remote_branch(&mirror, &b).unwrap_or(false))
    })
}

/// `base` is a plain branch name and, after the fetch, exactly `refs/remotes/origin/<base>` exists. A repo
/// without a mirror is left to `create`, which reports it.
fn check_base(space: &Space, r: &Name, base: &str) -> Result<()> {
    if !plain_ref(&space.dir, base)? {
        return Err(error::usage(format!(
            "{r}: base '{base}' is not a branch name; use a remote branch such as main (no ~ ^ : ? * [ \\ or @{{)"
        )));
    }
    let mirror = space.mirror(r);
    if !mirror.exists() {
        return Ok(());
    }
    if !remote_branch(&mirror, base)? {
        bail!(
            "{r}: no branch origin/{base} in {}; check the name, or fetch it → projectash sync",
            paths::contract(&mirror)
        );
    }
    Ok(())
}

/// Refuse a branch that already exists locally in the mirror (SPEC §7.2), unless reusing.
fn check_collision(space: &Space, r: &Name, branch: &str, reuse: bool, fix: &str) -> Result<()> {
    let mirror = space.mirror(r);
    if reuse || !mirror.exists() {
        return Ok(());
    }
    if git::rev(&mirror, &format!("refs/heads/{branch}"))?.is_some() {
        return Err(collision(branch, &mirror, fix));
    }
    Ok(())
}

fn collision(branch: &str, mirror: &Path, fix: &str) -> anyhow::Error {
    error::safety(format!(
        "branch {branch} already exists in {}; {fix}",
        paths::contract(mirror)
    ))
}

/// Take the brain lock and re-read space.toml.
fn lock_space(inst: &Instance, space: &Space) -> Result<(BrainLock, Space)> {
    let l = lock::brain(&inst.root)?;
    let space = inst.space(&space.name)?;
    Ok((l, space))
}

/// Make project `spec.name` in `space`: resolve and record each repo's base and branch, write the
/// project folder from the blueprint, create the worktrees, refresh the workspace and commit the brain.
/// Prints a row per repo and the workspace path. Any failed repo → Err after the rows (nothing is rolled
/// back; `open` repairs). Runs the after_workspace hook on success.
pub fn spawn(app: &App, inst: &Instance, space: &Space, spec: &NewSpec) -> Result<Project> {
    check_blueprint(&spec.blueprint)?;
    let wanted = select(space, &spec.repos, spec.deps);
    fetch_if_stale(app, space, &wanted)?;
    let (l, space) = lock_space(inst, space)?;
    let space = &space;
    check_free(space, &spec.name)?;
    // Re-read under the lock: a concurrent `repo rm` may have removed one, or changed deps.
    for r in &spec.repos {
        if !space.cfg.repos.contains_key(r) {
            return Err(unknown_repo(space, r));
        }
    }
    let repos_in = select(space, &spec.repos, spec.deps);
    let added: Vec<Name> = repos_in
        .iter()
        .filter(|r| !wanted.contains(r))
        .cloned()
        .collect();
    ensure(app, space, &added);

    let date = Local::now().date_naive();
    let date_s = date.format("%Y-%m-%d").to_string();
    let repo_list = names(&repos_in);
    let mut vars: Vec<(&str, &str)> = vec![
        ("name", &*spec.name),
        ("space", &*space.name),
        ("date", date_s.as_str()),
        ("repos", repo_list.as_str()),
        ("owner", space.cfg.owner.as_str()),
    ];
    vars.extend(
        spec.extra_vars
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str())),
    );
    let short = match &spec.branch {
        Some(b) => b.clone(),
        None => blueprint::substitute(&spec.blueprint.branch(), &vars),
    };
    let branch = full_branch(space, &short, spec.via.invalid_fix())?;

    let mut repos = BTreeMap::new();
    let mut plan = Vec::new();
    for r in &repos_in {
        let base = match spec.bases.get(r) {
            Some(b) => b.clone(),
            None => space
                .cfg
                .repos
                .get(r)
                .ok_or_else(|| unknown_repo(space, r))?
                .default
                .clone(),
        };
        check_base(space, r, &base)?;
        check_collision(space, r, &branch, spec.reuse_branch, spec.via.taken_fix())?;
        let start = spec.starts.get(r).cloned().unwrap_or(Start::Base);
        let pr = match start {
            Start::Pr(n) => Some(n),
            _ => None,
        };
        let inherited = matches!(start, Start::At(_) | Start::Existing);
        repos.insert(
            r.clone(),
            ProjectRepo {
                base,
                branch: branch.clone(),
                pr,
                start: inherited.then_some(RepoStart::Existing),
            },
        );
        plan.push((r.clone(), start));
    }

    let cfg = ProjectConfig {
        name: spec.name.clone(),
        created: date,
        blueprint: spec.blueprint.name.clone(),
        branch: short,
        forked_from: spec.forked_from.clone(),
        issues: Vec::new(),
        repos,
    };
    let p = Project {
        name: spec.name.clone(),
        dir: space.project_dir(&spec.name),
        ws: space.workspace(&spec.name),
        cfg,
    };
    let ws_lock = lock::workspace(&space.name, &p.name)?;
    refresh::guard(&p.ws)?;
    let text = toml::to_string(&p.cfg).context("cannot serialize project.toml")?;
    brain::write(&l, &p.dir.join("project.toml"), &text)?;
    vars.push(("branch", branch.as_str()));
    blueprint::apply(&l, &spec.blueprint, &p.dir, &vars)?;
    let notes = p.dir.join("notes.md");
    if !notes.exists() {
        brain::write(&l, &notes, &format!("# {}\n", p.name))?;
    }
    let results = create(
        app,
        space,
        &p,
        &plan,
        spec.reuse_branch,
        spec.via.taken_fix(),
    );
    refresh(app, inst, space, &p)?;
    brain::commit(
        &l,
        inst,
        &format!(
            "new({}): {}, {}",
            p.name,
            spec.blueprint.name,
            plural(repos_in.len(), "repo")
        ),
    )?;
    drop(ws_lock);
    drop(l);

    let failed = report(app, &p, &results, true);
    app.out
        .say(&format!("workspace {}", paths::contract(&p.ws)));
    if failed > 0 {
        app.out.next(&format!(
            "fix the errors above, then: projectash open {}",
            p.name
        ));
        bail!("{} failed", plural(failed, "repo"));
    }
    hooks::run(app, space, Event::AfterWorkspace, &p.ws, &p.name, &repos_in);
    Ok(p)
}

/// A project blueprint may not carry project.toml or `.projectash/`: projectash writes those itself.
fn check_blueprint(bp: &Blueprint) -> Result<()> {
    for (rel, _) in &bp.files {
        if rel == Path::new("project.toml") || rel.starts_with(".projectash") {
            return Err(error::usage(format!(
                "blueprint '{}' contains {}, which projectash writes itself; remove it from the blueprint",
                bp.name,
                rel.display()
            )));
        }
    }
    Ok(())
}

/// `repos`, plus their dependency closure from `space`'s space.toml when `deps`.
fn select(space: &Space, repos: &[Name], deps: bool) -> Vec<Name> {
    if deps {
        with_deps(&space.cfg.repos, repos)
    } else {
        repos.to_vec()
    }
}

/// Clone or fetch the mirrors of `repos`: deps that only the re-read of space.toml under the brain lock
/// selected. A failure is a warning; `create` then reports that repo.
fn ensure(app: &App, space: &Space, repos: &[Name]) {
    let reqs: Vec<MirrorReq> = repos
        .iter()
        .filter_map(|r| {
            space.cfg.repos.get(r).map(|c| MirrorReq {
                name: r.clone(),
                url: c.url.clone(),
                partial: c.partial,
                reference: None,
            })
        })
        .collect();
    if reqs.is_empty() {
        return;
    }
    app.out
        .step(&format!("fetching {} added by --deps…", names(repos)));
    for (r, res) in ensure_mirrors(app, space, &reqs) {
        if let Err(e) = res {
            app.out.warn(&format!("{r}: {}", git::first_line(&e)));
        }
    }
}

/// One row per repo (`app  fix-x  new from origin/main`); with `all = false`, repos that already existed
/// are not listed. Returns the number of failures.
fn report(app: &App, p: &Project, results: &[(Name, Result<Made>)], all: bool) -> usize {
    let mut rows = Vec::new();
    let mut failed = 0;
    for (r, res) in results {
        let branch = p.cfg.repos.get(r).map_or("", |x| x.branch.as_str());
        let what = match res {
            Ok(Made::Existed) if !all => continue,
            Ok(m) => m.describe(branch),
            Err(e) => {
                failed += 1;
                format!("failed: {}", fatal_line(e))
            }
        };
        rows.push(vec![r.to_string(), branch.to_string(), what]);
    }
    for line in out::table(&rows) {
        app.out.say(&line);
    }
    failed
}

/// Create the worktree of each repo in `<ws>/<repo>`, sequentially, from its branch in project.toml
/// (SPEC §7.2 step 3). A folder that already exists is never touched. The caller holds the brain lock
/// (and the workspace lock). A local branch that exists is used with `reuse_branch`, else refused with
/// `taken_fix`.
pub fn create(
    app: &App,
    space: &Space,
    p: &Project,
    repos: &[(Name, Start)],
    reuse_branch: bool,
    taken_fix: &str,
) -> Vec<(Name, Result<Made>)> {
    repos
        .iter()
        .map(|(r, start)| {
            let made = create_one(app, space, p, r, start, reuse_branch, taken_fix);
            (r.clone(), made)
        })
        .collect()
}

/// A folder already at `<ws>/<repo>` is never touched, except that a worktree the mirror has registered
/// there gets its setup re-run (`setup`), so `open` repairs a first run that failed half way.
fn create_one(
    app: &App,
    space: &Space,
    p: &Project,
    r: &Name,
    start: &Start,
    reuse_branch: bool,
    taken_fix: &str,
) -> Result<Made> {
    let path = p.ws.join(&**r);
    let mirror = space.mirror(r);
    let exists = path.symlink_metadata().is_ok();
    if exists && !(mirror.exists() && worktree_at(&mirror, &path)?.is_some()) {
        return Ok(Made::Existed);
    }
    if !mirror.exists() {
        bail!(
            "no mirror at {} → projectash sync",
            paths::contract(&mirror)
        );
    }
    let pr_cfg = p
        .cfg
        .repos
        .get(r)
        .ok_or_else(|| anyhow!("{r} is not in {}'s project.toml", p.name))?;
    let b = pr_cfg.branch.as_str();
    let toml = paths::contract(&p.dir.join("project.toml"));
    if b.is_empty() {
        bail!("no branch recorded for {r} in {toml}; set [repos.{r}] branch");
    }
    for (key, v) in [("branch", b), ("base", pr_cfg.base.as_str())] {
        if !plain_ref(&mirror, v)? {
            bail!("invalid {key} '{v}' recorded for {r}; fix [repos.{r}] {key} in {toml}");
        }
    }
    if exists {
        setup(app, space, r, &mirror, &path, b, false)?;
        return Ok(Made::Existed);
    }
    git::run(&mirror, ["worktree", "prune"])?;
    std::fs::create_dir_all(&p.ws).with_context(|| format!("cannot create {}", p.ws.display()))?;
    let path_s = path.as_os_str();
    let add = || -> Result<Made> {
        if git::rev(&mirror, &format!("refs/heads/{b}"))?.is_some() {
            if !reuse_branch {
                return Err(collision(b, &mirror, taken_fix));
            }
            git::run(
                &mirror,
                ["worktree".as_ref(), "add".as_ref(), path_s, b.as_ref()],
            )?;
            return Ok(Made::Reused);
        }
        // Only an ordinary project or a rebuild resumes a same-named origin branch: a fork starts at the
        // commit it captured and a review at the PR head, whatever origin has under that name.
        if matches!(start, Start::Base | Start::Existing) && remote_branch(&mirror, b)? {
            let upstream = format!("refs/remotes/origin/{b}");
            git::run(
                &mirror,
                [
                    "worktree".as_ref(),
                    "add".as_ref(),
                    "--track".as_ref(),
                    "-b".as_ref(),
                    b.as_ref(),
                    path_s,
                    upstream.as_ref(),
                ],
            )?;
            return Ok(Made::Tracking);
        }
        let (from, shown) = match start {
            Start::Base => {
                let o = format!("origin/{}", pr_cfg.base);
                (format!("refs/remotes/{o}"), o)
            }
            Start::At(rev) => (rev.clone(), rev.clone()),
            Start::Pr(n) => {
                // Only when the branch must be made: a rebuild reuses the local branch, offline too.
                app.out.step(&format!("fetching PR #{n} of {r}…"));
                let to = format!("refs/projectash/pr/{n}");
                let spec = format!("+refs/pull/{n}/head:{to}");
                git::run(&mirror, ["fetch", "-q", "origin", spec.as_str()])?;
                (to, format!("pull/{n}"))
            }
            Start::Existing => bail!(
                "missing source for {r}: branch {b} is neither local nor on origin; restore it, or remove {r} from {toml}"
            ),
        };
        git::run(
            &mirror,
            [
                "worktree".as_ref(),
                "add".as_ref(),
                "--no-track".as_ref(),
                "-b".as_ref(),
                b.as_ref(),
                path_s,
                from.as_ref(),
            ],
        )?;
        Ok(Made::New(shown))
    };
    let made = add().map_err(|e| locked_hint(&mirror, &path, e))?;
    setup(
        app,
        space,
        r,
        &mirror,
        &path,
        b,
        matches!(made, Made::New(_)),
    )?;
    Ok(made)
}

/// The steps after checkout, safe to repeat: upstream `origin/<b>` (always for a `fresh` branch, else only
/// where unset), and submodules when some are not initialised yet (a checked-out one is never moved).
fn setup(
    app: &App,
    space: &Space,
    r: &Name,
    mirror: &Path,
    path: &Path,
    b: &str,
    fresh: bool,
) -> Result<()> {
    let merge = format!("refs/heads/{b}");
    for (key, value) in [("remote", "origin"), ("merge", merge.as_str())] {
        let key = format!("branch.{b}.{key}");
        if fresh || !git::ok(mirror, ["config", "--get", key.as_str()])? {
            git::run(mirror, ["config", key.as_str(), value])?;
        }
    }
    let submodules = space.cfg.repos.get(r).is_none_or(|c| c.submodules);
    if submodules && path.join(".gitmodules").is_file() {
        let status = git::run(path, ["submodule", "status", "--recursive"])?;
        if status.lines().any(|l| l.starts_with('-')) {
            app.out.step(&format!("initialising submodules of {r}…"));
            git::run(path, ["submodule", "update", "--init", "--recursive"])?;
        }
    }
    Ok(())
}

/// The mirror's worktree registered at `path` (`git worktree list --porcelain`): `Some(locked)`.
pub(super) fn worktree_at(mirror: &Path, path: &Path) -> Result<Option<bool>> {
    let want = real(path);
    let list = git::run(mirror, ["worktree", "list", "--porcelain", "-z"])?;
    let mut found = None;
    for field in list.split('\0') {
        if let Some(at) = field.strip_prefix("worktree ") {
            if found.is_some() {
                break;
            }
            if real(Path::new(at)) == want {
                found = Some(false);
            }
        } else if found.is_some() && (field == "locked" || field.starts_with("locked ")) {
            found = Some(true);
        }
    }
    Ok(found)
}

/// `dotgit` (a checkout's `.git`) is a `gitdir:` file pointing inside one of `mirrors` (resolved paths):
/// a worktree of that mirror, or a submodule of one. A `.git` folder, a symlink, or a file pointing
/// elsewhere is someone else's repo.
pub(super) fn links_into(dotgit: &Path, mirrors: &[PathBuf]) -> bool {
    if !dotgit
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_file())
    {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(dotgit) else {
        return false;
    };
    let Some(target) = text.lines().next().and_then(|l| l.strip_prefix("gitdir:")) else {
        return false;
    };
    let base = dotgit.parent().unwrap_or(Path::new("/"));
    let Ok(target) = base.join(target.trim()).canonicalize() else {
        return false;
    };
    mirrors.iter().any(|m| target.starts_with(m))
}

/// `p` through symlinks; a missing `p` by its parent.
fn real(p: &Path) -> PathBuf {
    p.canonicalize()
        .unwrap_or_else(|_| match (p.parent(), p.file_name()) {
            (Some(dir), Some(name)) => dir
                .canonicalize()
                .map_or_else(|_| p.to_path_buf(), |d| d.join(name)),
            _ => p.to_path_buf(),
        })
}

/// When a locked registration still claims `path`, keep git's message and add the unlock command. Never
/// unlocked automatically: a lock protects a worktree on a disk that is not mounted right now.
fn locked_hint(mirror: &Path, path: &Path, e: anyhow::Error) -> anyhow::Error {
    match worktree_at(mirror, path) {
        Ok(Some(true)) => anyhow!(
            "{}; if nothing uses it any more: git -C {} worktree unlock {}",
            fatal_line(&e),
            sh_quote(mirror),
            sh_quote(path)
        ),
        _ => e,
    }
}

/// git's `fatal:`/`error:` line if `e` came from git (`worktree add` prints `Preparing worktree` first),
/// else the first line.
fn fatal_line(e: &anyhow::Error) -> String {
    e.chain()
        .find_map(|c| c.downcast_ref::<git::GitError>())
        .and_then(|g| {
            g.stderr
                .lines()
                .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
                .map(str::to_string)
        })
        .unwrap_or_else(|| git::first_line(e))
}

/// `p` in POSIX single quotes, for a command line the user copies.
fn sh_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', r"'\''"))
}

/// Launch `with`, else `agents.open`, on the workspace: quote-aware split, `{path}` replaced or the path
/// appended, run directly and waited for. Without an opener, print the path and how to set one.
pub fn launch(app: &App, inst: &Instance, ws: &Path, with: Option<&str>) -> Result<()> {
    let cmd = with.unwrap_or(inst.cfg.agents.open.as_str());
    if cmd.trim().is_empty() {
        println!("{}", ws.display());
        app.out.next(&format!(
            "set agents.open in {}, or pass --with CMD",
            paths::contract(&inst.root.join("projectash.toml"))
        ));
        return Ok(());
    }
    let argv = cmdline::with_path(cmdline::split(cmd)?, &ws.display().to_string());
    let (prog, args) = argv
        .split_first()
        .ok_or_else(|| anyhow!("empty opener command"))?;
    app.out
        .step(&format!("opening {} with {prog}…", paths::contract(ws)));
    let status = std::process::Command::new(prog)
        .args(args)
        .status()
        .with_context(|| format!("cannot run '{prog}'; fix agents.open or pass --with CMD"))?;
    if !status.success() {
        app.out.warn(&format!("'{cmd}' exited with {status}"));
    }
    app.out.next("projectash status");
    Ok(())
}

// ---- Handlers ----

/// `new [NAME] [REPO…] [--blueprint B] [--deps] [--branch BR] [--base REF] [--open] [--reuse-branch]`.
pub fn new(app: &App, a: &NewArgs) -> Result<()> {
    let inst = app.instance()?;
    let space = app.space()?;
    let bp_name = a
        .blueprint
        .as_deref()
        .unwrap_or(&space.cfg.default_blueprint);
    let bp = blueprint::find(inst, Some(space), bp_name)?;
    if bp.kind != "project" {
        return Err(error::usage(format!(
            "blueprint '{bp_name}' is a {} blueprint; this needs a project blueprint",
            bp.kind
        )));
    }
    let name: Name = match &a.name {
        Some(n) => n.clone(),
        None => app
            .ask
            .text("project name", None, "NAME")?
            .parse()
            .map_err(error::usage)?,
    };
    check_free(space, &name)?;

    let mut repos: Vec<Name> = Vec::new();
    for r in bp.repos()?.into_iter().chain(a.repos.iter().cloned()) {
        if !space.cfg.repos.contains_key(&r) {
            return Err(unknown_repo(space, &r));
        }
        if !repos.contains(&r) {
            repos.push(r);
        }
    }
    if a.repos.is_empty() && app.ask.interactive && (repos.is_empty() || bp.ask_repos()) {
        let rest: Vec<String> = space
            .cfg
            .repos
            .keys()
            .filter(|r| !repos.contains(r))
            .map(|r| r.to_string())
            .collect();
        if !rest.is_empty() {
            for r in app.ask.pick_many("repos", &rest, "REPO…")? {
                repos.push(r.parse().map_err(error::usage)?);
            }
        }
    }
    if repos.is_empty() {
        return Err(error::usage("no repos; pass REPO…"));
    }
    let deps = a.deps || bp.deps();
    let bases = match &a.base {
        Some(b) => select(space, &repos, deps)
            .into_iter()
            .map(|r| (r, b.clone()))
            .collect(),
        None => BTreeMap::new(),
    };
    let spec = NewSpec {
        name,
        repos,
        deps,
        blueprint: bp,
        branch: a.branch.clone(),
        bases,
        starts: BTreeMap::new(),
        forked_from: None,
        extra_vars: Vec::new(),
        reuse_branch: a.reuse_branch,
        via: Via::New,
    };
    let p = spawn(app, inst, space, &spec)?;
    let opener = !inst.cfg.agents.open.trim().is_empty();
    if a.open || (spec.blueprint.open() && app.ask.interactive && opener) {
        return launch(app, inst, &p.ws, None);
    }
    if opener {
        app.out.next(&format!("projectash open {}", p.name));
    } else {
        app.out.next(&format!("cd -- {}", sh_quote(&p.ws)));
    }
    Ok(())
}

/// `open [NAME] [--with CMD]`: rebuild missing worktrees from project.toml, refresh, launch.
pub fn open(app: &App, a: &OpenArgs) -> Result<()> {
    let name = app.project_name(a.name.as_ref())?;
    if &*name == "main" {
        return super::open_overview(app, a.with.as_deref());
    }
    let inst = app.instance()?;
    let space = app.space()?;
    let p = Project::load(space, &name)?;
    let missing: Vec<Name> = p
        .cfg
        .repos
        .keys()
        .filter(|r| p.ws.join(&***r).symlink_metadata().is_err())
        .cloned()
        .collect();
    if !missing.is_empty() {
        fetch_if_stale(app, space, &missing)?;
    }
    let (l, space) = lock_space(inst, space)?;
    let p = Project::load(&space, &name)?;
    let ws_lock = lock::workspace(&space.name, &p.name)?;
    refresh::guard(&p.ws)?;
    let plan: Vec<(Name, Start)> = p
        .cfg
        .repos
        .iter()
        .map(|(r, x)| {
            let start = match (x.pr, x.start) {
                (Some(n), _) => Start::Pr(n),
                (None, Some(RepoStart::Existing)) => Start::Existing,
                (None, None) => Start::Base,
            };
            (r.clone(), start)
        })
        .collect();
    let results = create(app, &space, &p, &plan, true, "");
    refresh(app, inst, &space, &p)?;
    drop(ws_lock);
    drop(l);
    let failed = report(app, &p, &results, false);
    if failed > 0 {
        app.out.next(&format!(
            "fix the errors above, then: projectash open {name}"
        ));
        bail!("{} failed", plural(failed, "repo"));
    }
    let repos: Vec<Name> = p.cfg.repos.keys().cloned().collect();
    hooks::run(app, &space, Event::AfterWorkspace, &p.ws, &p.name, &repos);
    launch(app, inst, &p.ws, a.with.as_deref())
}

/// `add REPO… [--deps] [--reuse-branch]`: grow the current project.
pub fn add(app: &App, a: &AddArgs) -> Result<()> {
    let name = app.project_name(None)?;
    let inst = app.instance()?;
    let space = app.space()?;
    let p = Project::load(space, &name)?;
    for r in &a.repos {
        if !space.cfg.repos.contains_key(r) {
            return Err(unknown_repo(space, r));
        }
    }
    let wanted = select(space, &a.repos, a.deps);
    let mut fresh: Vec<Name> = Vec::new();
    for r in wanted {
        if p.cfg.repos.contains_key(&r) {
            app.out.say(&format!("{r} is already in {name}"));
        } else if !fresh.contains(&r) {
            fresh.push(r);
        }
    }
    if fresh.is_empty() {
        app.out.next("projectash status");
        return Ok(());
    }
    fetch_if_stale(app, space, &fresh)?;

    let (l, space) = lock_space(inst, space)?;
    let space = &space;
    let mut p = Project::load(space, &name)?;
    // The dependency closure as space.toml says now, under the lock.
    for r in &a.repos {
        if !space.cfg.repos.contains_key(r) {
            return Err(unknown_repo(space, r));
        }
    }
    let before = std::mem::take(&mut fresh);
    for r in select(space, &a.repos, a.deps) {
        if !p.cfg.repos.contains_key(&r) && !fresh.contains(&r) {
            fresh.push(r);
        }
    }
    let added: Vec<Name> = fresh
        .iter()
        .filter(|r| !before.contains(r))
        .cloned()
        .collect();
    ensure(app, space, &added);
    let short = if p.cfg.branch.is_empty() {
        p.name.to_string()
    } else {
        p.cfg.branch.clone()
    };
    let branch = full_branch(space, &short, ADD_INVALID_FIX)?;
    let mut rows = Vec::new();
    for r in &fresh {
        let cfg = space
            .cfg
            .repos
            .get(r)
            .ok_or_else(|| unknown_repo(space, r))?;
        check_base(space, r, &cfg.default)?;
        check_collision(space, r, &branch, a.reuse_branch, ADD_TAKEN_FIX)?;
        rows.push((r.clone(), cfg.default.clone()));
    }
    let ws_lock = lock::workspace(&space.name, &p.name)?;
    refresh::guard(&p.ws)?;
    let file = p.dir.join("project.toml");
    config::edit(&file, |doc| {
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
        for (r, base) in &rows {
            let mut t = toml_edit::Table::new();
            t["base"] = toml_edit::value(base.as_str());
            t["branch"] = toml_edit::value(branch.as_str());
            repos.insert(r, toml_edit::Item::Table(t));
        }
        Ok(())
    })?;
    for (r, base) in &rows {
        p.cfg.repos.insert(
            r.clone(),
            ProjectRepo {
                base: base.clone(),
                branch: branch.clone(),
                pr: None,
                start: None,
            },
        );
    }
    let plan: Vec<(Name, Start)> = fresh.iter().map(|r| (r.clone(), Start::Base)).collect();
    let results = create(app, space, &p, &plan, a.reuse_branch, ADD_TAKEN_FIX);
    refresh(app, inst, space, &p)?;
    brain::commit(&l, inst, &format!("add({}): {}", p.name, names(&fresh)))?;
    drop(ws_lock);
    drop(l);

    let failed = report(app, &p, &results, true);
    if failed > 0 {
        app.out.next(&format!(
            "fix the errors above, then: projectash open {name}"
        ));
        bail!("{} failed", plural(failed, "repo"));
    }
    let repos: Vec<Name> = p.cfg.repos.keys().cloned().collect();
    hooks::run(app, space, Event::AfterWorkspace, &p.ws, &p.name, &repos);
    app.out.next("projectash status");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_rows() {
        assert_eq!(
            Made::New("origin/main".into()).describe("fix-x"),
            "new from origin/main"
        );
        assert_eq!(Made::Tracking.describe("fix-x"), "tracking origin/fix-x");
        assert_eq!(Made::Reused.describe("fix-x"), "reused local branch");
        assert_eq!(Made::Existed.describe("fix-x"), "already there");
    }
}
