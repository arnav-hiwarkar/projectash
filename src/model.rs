//! Plain data the views, `--json` and the TUI all render (architecture.md "model.rs").
//! Types first; gather fns follow the markers below.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::config::{self, InstanceConfig, Name};
use crate::locate::{App, Instance, Space};
use crate::workspace::Project;
use crate::{brain, gh, git};

pub mod assignment;
mod safety;
pub use assignment::{Assignment, Claim, DepState, Overlap};
pub use safety::{Cleanup, delete_merged_branch, is_safe_to_remove, preserve, recheck};

/// A git operation left in progress in a worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitOp {
    Rebase,
    Merge,
    CherryPick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

/// The rolled-up CI status of a PR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Checks {
    Passing,
    Failing,
    Pending,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pr {
    pub number: u64,
    pub url: String,
    pub state: PrState,
    pub checks: Checks,
    pub head_oid: String,
}

/// One repo's worktree inside a project workspace.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RepoState {
    pub repo: Name,
    pub path: PathBuf,
    pub present: bool,
    /// `None` = detached HEAD.
    pub branch: Option<String>,
    pub tip: String,
    pub base: String,
    pub ahead: u32,
    pub behind: u32,
    /// `None` = detached, or no `origin/<branch>` for the branch checked out.
    pub unpushed: Option<u32>,
    /// Commits on HEAD not on any origin ref.
    pub local_only: u32,
    /// Review projects only: HEAD is contained in this project's own `refs/projectash/pr/<n>`.
    pub in_review_ref: bool,
    /// Changed, staged and untracked files (submodules included), whatever the user's git config hides.
    pub dirty: u32,
    /// Work a removal would lose that `dirty` misses: index entries marked assume-unchanged or
    /// skip-worktree, and initialized submodules that are dirty or hold commits not on their remote.
    pub blockers: Vec<String>,
    pub diverged: bool,
    /// Diverged because `update` rewrote it, with the lease push needs recorded (SPEC §7.5): push, don't reconcile.
    pub rewritten: bool,
    /// Display and UX only (SPEC §7.7): never authorizes deleting a ref.
    pub merged: bool,
    pub op: Option<GitOp>,
    pub pr: Option<Pr>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectSummary {
    pub space: Name,
    pub name: Name,
    pub blueprint: String,
    pub created: NaiveDate,
    pub touched: DateTime<Utc>,
    pub notes_updated: Option<DateTime<Utc>>,
    pub repos: Vec<RepoState>,
    pub issues: Vec<String>,
    pub inbox: u32,
    pub update_paused: Option<Name>,
    pub stale: bool,
    pub merged: bool,
    /// notes.md `## Assignment` (SPEC §11.4), `None` without one. Advisory: nothing enforces it.
    pub assignment: Option<Assignment>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpaceSummary {
    pub name: Name,
    pub root: PathBuf,
    pub synced: Option<DateTime<Utc>>,
    pub repos: u32,
    pub projects: Vec<ProjectSummary>,
    /// Open projects whose assigned paths in the same repo contain one another.
    pub overlaps: Vec<Overlap>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BrainHealth {
    pub root: PathBuf,
    pub inbox: u32,
    pub inbox_oldest: Option<NaiveDate>,
    pub import_batches: u32,
    pub over_budget: Vec<PathBuf>,
    pub unpushed: u32,
}

/// `status`/`resume` inside `work/main` (SPEC §7.3): the overview's repos and how far each is behind.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Overview {
    pub space: Name,
    pub path: PathBuf,
    pub repos: Vec<OverviewRepo>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OverviewRepo {
    pub repo: Name,
    /// The default branch it sits on, detached at `origin/<base>`.
    pub base: String,
    pub present: bool,
    /// Commits on `origin/<base>` that HEAD doesn't have: `projectash main` moves it.
    pub behind: u32,
    pub dirty: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    pub instance: Name,
    pub spaces: Vec<SpaceSummary>,
    pub brain: BrainHealth,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    #[test]
    fn model_json_shape() {
        let t = DateTime::parse_from_rfc3339("2026-03-01T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let s = ProjectSummary {
            space: n("artcraft"),
            name: n("fix-login"),
            blueprint: "fix".into(),
            created: NaiveDate::from_ymd_opt(2026, 2, 27).unwrap(),
            touched: t,
            notes_updated: None,
            repos: vec![RepoState {
                repo: n("web"),
                path: PathBuf::from("/code/work/fix-login/web"),
                present: true,
                branch: Some("ash/fix-login".into()),
                tip: "abc1234".into(),
                base: "main".into(),
                ahead: 2,
                behind: 0,
                unpushed: None,
                local_only: 2,
                in_review_ref: false,
                dirty: 1,
                blockers: Vec::new(),
                diverged: false,
                rewritten: false,
                merged: false,
                op: Some(GitOp::CherryPick),
                pr: Some(Pr {
                    number: 7,
                    url: "https://github.com/o/web/pull/7".into(),
                    state: PrState::Draft,
                    checks: Checks::Pending,
                    head_oid: "abc1234".into(),
                }),
            }],
            issues: vec!["ENG-1".into()],
            inbox: 0,
            update_paused: Some(n("web")),
            stale: false,
            merged: false,
            assignment: None,
        };
        insta::assert_snapshot!(serde_json::to_string_pretty(&s).unwrap());
    }

    #[test]
    fn pr_round_trip() {
        let pr = Pr {
            number: 42,
            url: "https://github.com/o/r/pull/42".into(),
            state: PrState::Merged,
            checks: Checks::None,
            head_oid: "deadbeef".into(),
        };
        let json = serde_json::to_string(&pr).unwrap();
        assert!(json.contains(r#""state":"merged""#), "{json}");
        assert!(json.contains(r#""checks":"none""#), "{json}");
        let back: Pr = serde_json::from_str(&json).unwrap();
        assert_eq!(back, pr);
    }
}

// --- gather

impl GitOp {
    /// `rebase`, `merge`, `cherry-pick`: the word in `<op> in progress`.
    pub fn name(self) -> &'static str {
        match self {
            GitOp::Rebase => "rebase",
            GitOp::Merge => "merge",
            GitOp::CherryPick => "cherry-pick",
        }
    }
}

/// SPEC §7.7, display and UX only (the status badge, whether `done` needs --force): it never
/// authorizes deleting a ref. Merged when the tip reached its base through a merge (`merged_in`), or
/// gh's PR for this exact head branch and base is merged with its head commit at the local tip
/// (commits added after the merge make it unmerged).
pub fn merged_rule(pr: Option<&Pr>, tip: &str, merged_in: bool) -> bool {
    merged_in
        || pr.is_some_and(|p| p.state == PrState::Merged && !tip.is_empty() && p.head_oid == tip)
}

/// The project's branch in `repo`: project.toml's per-repo branch, else its top-level branch, else
/// the project name.
pub fn branch_of(p: &Project, repo: &Name) -> String {
    p.cfg
        .repos
        .get(repo)
        .map(|r| r.branch.as_str())
        .filter(|b| !b.is_empty())
        .or_else(|| Some(p.cfg.branch.as_str()).filter(|b| !b.is_empty()))
        .map_or_else(|| p.name.to_string(), str::to_string)
}

fn base_of(space: &Space, p: &Project, repo: &Name) -> String {
    p.cfg
        .repos
        .get(repo)
        .map(|r| r.base.clone())
        .filter(|b| !b.is_empty())
        .or_else(|| space.cfg.repos.get(repo).map(|r| r.default.clone()))
        .unwrap_or_else(|| "main".into())
}

/// One repo's live state, run in its worktree. A missing worktree folder gives `present = false`
/// and zeros. `pr` is what the caller looked up (gh or the cache); `merged` is decided here.
pub fn repo_state(space: &Space, p: &Project, repo: &Name, pr: Option<Pr>) -> Result<RepoState> {
    gather_repo(space, p, repo, pr).map(|(s, _)| s)
}

/// A repo's state and when its HEAD last moved.
type Gathered = (RepoState, Option<DateTime<Utc>>);

fn gather_repo(space: &Space, p: &Project, repo: &Name, pr: Option<Pr>) -> Result<Gathered> {
    let path = p.ws.join(&**repo);
    let base = base_of(space, p, repo);
    let mut s = RepoState {
        repo: repo.clone(),
        path: path.clone(),
        present: false,
        branch: Some(branch_of(p, repo)),
        tip: String::new(),
        base: base.clone(),
        ahead: 0,
        behind: 0,
        unpushed: None,
        local_only: 0,
        in_review_ref: false,
        dirty: 0,
        blockers: Vec::new(),
        diverged: false,
        rewritten: false,
        merged: false,
        op: None,
        pr,
    };
    let Some(git_dir) = git_dir_of(&path)? else {
        return Ok((s, None));
    };
    s.present = true;
    let scan = safety::scan(&path, &git_dir)?;
    (s.tip, s.branch, s.dirty, s.op, s.blockers) =
        (scan.tip, scan.branch, scan.dirty, scan.op, scan.blockers);
    if s.tip.is_empty() {
        return Ok((s, None));
    }

    let base_ref = format!("refs/remotes/origin/{base}");
    let (behind, ahead) = left_right(&path, &base_ref)?.with_context(|| {
        format!(
            "origin/{base} is missing in {}; fix the base in {} → projectash sync",
            space.mirror(repo).display(),
            p.dir.join("project.toml").display()
        )
    })?;
    (s.behind, s.ahead) = (behind, ahead);
    let local = git::run(
        &path,
        ["rev-list", "--count", "HEAD", "--not", "--remotes=origin"],
    )?;
    s.local_only = local
        .parse()
        .with_context(|| format!("git rev-list --count printed '{local}'"))?;
    // SPEC §7.6: only a review project's own PR ref, never another project's (or a stale) one.
    if let Some(n) = p.cfg.repos.get(repo).and_then(|r| r.pr) {
        let pr_ref = format!("refs/projectash/pr/{n}");
        s.in_review_ref = git::ok(&path, ["merge-base", "--is-ancestor", "HEAD", &pr_ref])?;
    }
    // Against the branch actually checked out; a detached HEAD has no remote branch.
    if let Some(b) = &s.branch
        && let Some((theirs, ours)) = left_right(&path, &format!("refs/remotes/origin/{b}"))?
    {
        s.unpushed = Some(ours);
        s.diverged = theirs > 0 && ours > 0;
        s.rewritten = s.diverged
            && crate::multi::usable_lease(&path, &space.mirror(repo), b, &s.tip)?.is_some();
    }
    // Spawn only when it can change the answer: a tip with commits ahead isn't in its base.
    let merged_in = ahead == 0 && !on_first_parent_line(&path, &s.tip, &base_ref)?;
    s.merged = merged_rule(s.pr.as_ref(), &s.tip, merged_in);
    Ok((s, last_activity(&path, &git_dir)?))
}

/// When the worktree's HEAD last moved (commit, checkout, rebase): the mtime of its HEAD reflog,
/// which mirrors keep (`core.logAllRefUpdates`). Without one, HEAD's commit time. One spawn fewer
/// per repo matters for `ls` over many projects.
fn last_activity(path: &Path, git_dir: &Path) -> Result<Option<DateTime<Utc>>> {
    if let Some(t) = mtime(&git_dir.join("logs/HEAD")) {
        return Ok(Some(t));
    }
    let ct = git::run(path, ["log", "-1", "--format=%ct", "HEAD"])?;
    Ok(ct
        .trim()
        .parse()
        .ok()
        .and_then(|t| DateTime::from_timestamp(t, 0)))
}

/// The worktree's git dir, `None` when the folder is missing. A folder that exists but isn't a git
/// checkout is an error: never let git walk up into whatever repo contains it.
fn git_dir_of(path: &Path) -> Result<Option<PathBuf>> {
    if !path.is_dir() {
        return Ok(None);
    }
    let dot = path.join(".git");
    if dot.is_dir() {
        return Ok(Some(dot));
    }
    let text = std::fs::read_to_string(&dot).with_context(|| {
        format!(
            "{} is not a git worktree; move it aside, then: projectash open",
            path.display()
        )
    })?;
    let dir = text
        .trim()
        .strip_prefix("gitdir:")
        .map(|d| path.join(d.trim()))
        .with_context(|| {
            format!(
                "{} has no gitdir line; run git worktree repair",
                dot.display()
            )
        })?;
    Ok(Some(dir))
}

fn op_in(git_dir: &Path) -> Option<GitOp> {
    if git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists() {
        Some(GitOp::Rebase)
    } else if git_dir.join("MERGE_HEAD").exists() {
        Some(GitOp::Merge)
    } else if git_dir.join("CHERRY_PICK_HEAD").exists() {
        Some(GitOp::CherryPick)
    } else {
        None
    }
}

/// `(left, right)` of `git rev-list --left-right --count <rf>...HEAD`; `None` when git refuses the
/// range (`rf` doesn't exist). One spawn: these run for every repo of every project in `ls`.
fn left_right(dir: &Path, rf: &str) -> Result<Option<(u32, u32)>> {
    let range = format!("{rf}...HEAD");
    let out = git::raw(dir, ["rev-list", "--left-right", "--count", range.as_str()])?;
    if !out.status.success() {
        return Ok(None);
    }
    let out = String::from_utf8_lossy(&out.stdout);
    let mut it = out.split_whitespace().map(str::parse::<u32>);
    match (it.next(), it.next()) {
        (Some(Ok(l)), Some(Ok(r))) => Ok(Some((l, r))),
        _ => bail!("git rev-list --left-right --count {range} printed '{out}'"),
    }
}

/// Whether `tip` (an ancestor of `base_ref`) lies on `base_ref`'s first-parent line: the branch
/// never had commits of its own beyond base (fresh, or fast-forwarded into it), so it shows "no
/// changes" rather than merged. A tip merged with a merge commit sits off that line. One spawn:
/// walk the line down to the first commit `tip` reaches; that commit is `tip`'s child on the line,
/// or the line passed `tip` by.
fn on_first_parent_line(dir: &Path, tip: &str, base_ref: &str) -> Result<bool> {
    let not_tip = format!("^{tip}");
    let out = git::run(
        dir,
        [
            "rev-list",
            "--first-parent",
            "--parents",
            base_ref,
            not_tip.as_str(),
        ],
    )?;
    Ok(match out.lines().last() {
        None => true,
        Some(l) => l.split(' ').nth(1) == Some(tip),
    })
}

/// The brain a space belongs to (`<brain>/spaces/<s>`), so gathering never needs `app.loc()`.
fn brain_of(space: &Space) -> Result<Instance> {
    let root = space
        .dir
        .parent()
        .and_then(Path::parent)
        .with_context(|| format!("{} is not inside a brain", space.dir.display()))?
        .to_path_buf();
    let cfg: InstanceConfig = config::read(&root.join("projectash.toml"))?;
    Ok(Instance {
        name: cfg.name.clone(),
        root,
        cfg,
    })
}

fn mtime(path: &Path) -> Option<DateTime<Utc>> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .map(DateTime::<Utc>::from)
}

/// The paused repo named in `<ws>/.projectash/update.toml` (`current`), if the file exists.
fn update_paused(p: &Project) -> Option<Name> {
    let text = std::fs::read_to_string(p.ws.join(".projectash/update.toml")).ok()?;
    let named = toml::from_str::<toml::Table>(&text).ok().and_then(|t| {
        ["current", "repo"]
            .iter()
            .find_map(|k| t.get(*k)?.as_str()?.parse::<Name>().ok())
    });
    // The file alone means paused; name the first repo when it doesn't say which.
    named.or_else(|| p.cfg.repos.keys().next().cloned())
}

/// One project's summary. `net`: ask gh for each repo's PR (in parallel) and refresh the cache;
/// otherwise use the cached PRs and never touch the network.
/// The overview workspace of `space`, read from `work/main` (missing repos are `present = false`).
pub fn overview(space: &Space) -> Result<Overview> {
    let path = space.workspace(&crate::workspace::main_name()?);
    let repos = space
        .cfg
        .repos
        .iter()
        .map(|(r, cfg)| {
            let dir = path.join(&**r);
            let mut o = OverviewRepo {
                repo: r.clone(),
                base: cfg.default.clone(),
                present: dir.is_dir(),
                behind: 0,
                dirty: 0,
            };
            if o.present {
                o.behind = git::count(&dir, &format!("HEAD..refs/remotes/origin/{}", cfg.default))
                    .with_context(|| format!("cannot read work/main/{r}"))?;
                let st = git::run(&dir, ["status", "--porcelain"])?;
                o.dirty = count(st.lines().count());
            }
            Ok(o)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Overview {
        space: space.name.clone(),
        path,
        repos,
    })
}

pub fn project(app: &App, space: &Space, p: &Project, net: bool) -> Result<ProjectSummary> {
    gather(app, space, std::slice::from_ref(p), net)?
        .pop()
        .context("gathering returned nothing; this is a bug")?
}

/// Every project in the space, sorted by name. A project that can't be read is skipped with a warning.
pub fn projects(app: &App, space: &Space, net: bool) -> Result<Vec<ProjectSummary>> {
    let mut ps = Vec::new();
    for name in space.projects()? {
        match Project::load(space, &name) {
            Ok(p) => ps.push(p),
            Err(e) => app.out.warn(&format!("skipping project {name}: {e:#}")),
        }
    }
    let mut out = Vec::new();
    for (p, r) in ps.iter().zip(gather(app, space, &ps, net)?) {
        match r {
            Ok(s) => out.push(s),
            Err(e) => app.out.warn(&format!("skipping project {}: {e:#}", p.name)),
        }
    }
    Ok(out)
}

/// Gather every repo of every project on one pool of at most 8 threads.
fn gather(
    app: &App,
    space: &Space,
    ps: &[Project],
    net: bool,
) -> Result<Vec<Result<ProjectSummary>>> {
    let brain = brain_of(space)?;
    let inbox = brain::inbox(&brain).unwrap_or_else(|e| {
        app.out.warn(&format!("{e:#}"));
        Vec::new()
    });
    let cache = gh::load_cache();
    let net = net && gh::available();
    // Only repos on github.com have PRs to ask gh about; the rest show none.
    let jobs: Vec<(usize, &Project, &Name, Option<gh::GhRepo>)> = ps
        .iter()
        .enumerate()
        .flat_map(|(i, p)| {
            p.cfg.repos.keys().map(move |r| {
                let gh_repo = space
                    .cfg
                    .repos
                    .get(r)
                    .and_then(|c| gh::GhRepo::github(&c.url));
                (i, p, r, gh_repo)
            })
        })
        .collect();
    if net && jobs.iter().any(|j| j.3.is_some()) {
        app.out.step("checking PRs with gh…");
    }
    let out = &app.out;
    let results = git::par_map(&jobs, |(_, p, r, gh_repo)| {
        let b = branch_of(p, r);
        let base = base_of(space, p, r);
        let key = gh::cache_key(&space.mirror(r), &b, &base);
        let mut fresh = None;
        let pr = match gh_repo {
            None => None,
            Some(_) if !net => cache.get(&key).cloned(),
            Some(gh_repo) => {
                let dir = p.ws.join(&***r);
                let dir = if dir.is_dir() { dir } else { space.mirror(r) };
                match gh::lookup_pr(&dir, gh_repo, &b, &base) {
                    Ok(pr) => {
                        fresh = Some((key, pr.clone()));
                        pr
                    }
                    Err(e) => {
                        gh::warn_once(out, &e);
                        cache.get(&key).cloned()
                    }
                }
            }
        };
        let state = gather_repo(space, p, r, pr)
            .with_context(|| format!("cannot read {} in project {}", r, p.name));
        (state, fresh)
    });

    let mut fresh = Vec::new();
    let mut per: Vec<Vec<Result<Gathered>>> = ps.iter().map(|_| Vec::new()).collect();
    for ((i, _, _, _), (state, f)) in jobs.iter().zip(results) {
        fresh.extend(f);
        per[*i].push(state);
    }
    if let Err(e) = gh::store(&fresh) {
        app.out.warn(&format!("{e:#}"));
    }

    let now = Utc::now();
    let stale_after = chrono::Duration::days(i64::from(brain.cfg.views.stale_days));
    Ok(ps
        .iter()
        .zip(per)
        .map(|(p, states)| {
            let states = states.into_iter().collect::<Result<Vec<_>>>()?;
            let notes = mtime(&p.dir.join("notes.md"));
            let newest = states.iter().filter_map(|(_, t)| *t).max();
            // No notes and no repo activity: when project.toml was written, not midnight of `created`.
            let touched = notes
                .into_iter()
                .chain(newest)
                .max()
                .or_else(|| mtime(&p.dir.join("project.toml")))
                .unwrap_or(now);
            let repos: Vec<RepoState> = states.into_iter().map(|(s, _)| s).collect();
            let merged = !repos.is_empty() && repos.iter().all(|r| r.merged);
            Ok(ProjectSummary {
                space: space.name.clone(),
                name: p.name.clone(),
                blueprint: p.cfg.blueprint.clone(),
                created: p.cfg.created,
                touched,
                notes_updated: notes,
                repos,
                issues: p.cfg.issues.clone(),
                inbox: inbox
                    .iter()
                    .filter(|e| e.from.as_ref() == Some(&p.name))
                    .count() as u32,
                update_paused: update_paused(p),
                stale: now - touched >= stale_after,
                merged,
                assignment: assignment_of(space, p),
            })
        })
        .collect())
}

#[cfg(test)]
mod gather_tests {
    use super::*;

    fn pr(state: PrState, head: &str) -> Pr {
        Pr {
            number: 1,
            url: "u".into(),
            state,
            checks: Checks::None,
            head_oid: head.into(),
        }
    }

    #[test]
    fn merged_rule_table() {
        let merged_at_tip = pr(PrState::Merged, "tip");
        let merged_older = pr(PrState::Merged, "old");
        let open_at_tip = pr(PrState::Open, "tip");
        // (pr, tip, merged_in) → merged
        let cases = [
            // gh: PR merged at the local tip (squash and rebase merges land here).
            (Some(&merged_at_tip), "tip", false, true),
            // gh: merged at an older tip; commits added since → not merged.
            (Some(&merged_older), "tip", false, false),
            // an open PR is no evidence.
            (Some(&open_at_tip), "tip", false, false),
            // an empty tip never matches an empty head.
            (Some(&pr(PrState::Merged, "")), "", false, false),
            // merged into base with a merge commit.
            (None, "tip", true, true),
            // nothing: a fresh branch, or work that isn't in base.
            (None, "tip", false, false),
        ];
        for (i, (pr, tip, merged_in, want)) in cases.into_iter().enumerate() {
            assert_eq!(merged_rule(pr, tip, merged_in), want, "case {i}");
        }
    }
}

// --- board

/// A board over `spaces` of `inst` (SPEC §11.4): per space its newest fetch, repo count and projects
/// (cached PRs, no network), then the brain's health. Takes explicit targets, never the cwd (the TUI
/// calls it too).
pub fn board(app: &App, inst: &Instance, spaces: &[Space]) -> Result<Board> {
    let mut out = Vec::new();
    for space in spaces {
        let mut synced = None;
        for r in space.cfg.repos.keys() {
            synced = synced.max(crate::sync::last_fetch(&space.mirror(r))?);
        }
        out.push(SpaceSummary {
            name: space.name.clone(),
            root: space.root.clone(),
            synced,
            repos: count(space.cfg.repos.len()),
            projects: projects(app, space, false)?,
            overlaps: Vec::new(),
        });
        if let Some(s) = out.last_mut() {
            s.overlaps = space_overlaps(&s.projects);
        }
    }
    Ok(Board {
        instance: inst.name.clone(),
        spaces: out,
        brain: brain_health(inst)?,
    })
}

/// Overlaps between the space's open projects; a merged project's work is finished.
fn space_overlaps(ps: &[ProjectSummary]) -> Vec<Overlap> {
    assignment::overlaps(
        ps.iter()
            .filter(|p| !p.merged)
            .filter_map(|p| p.assignment.as_ref().map(|a| (&p.name, a))),
    )
}

/// The project's `## Assignment`. An unreadable notes.md is a problem on the assignment, not an error.
fn assignment_of(space: &Space, p: &Project) -> Option<Assignment> {
    let doc = match std::fs::read_to_string(p.dir.join("notes.md")) {
        Ok(doc) => doc,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            return Some(Assignment {
                problems: vec![format!(
                    "cannot read notes.md ({e}): fix or rewrite the file"
                )],
                ..Assignment::default()
            });
        }
    };
    let body = crate::md::section_body(&doc, assignment::HEADING);
    assignment::parse(
        body.as_deref(),
        |r| space.cfg.repos.keys().any(|k| &**k == r),
        |d| dep_state(space, d),
    )
}

/// Open when the space has the project; done when `_archive/<date>-<name>` holds it.
fn dep_state(space: &Space, name: &Name) -> DepState {
    if space.project_dir(name).join("project.toml").is_file() {
        return DepState::Open;
    }
    let archived = std::fs::read_dir(space.dir.join("projects/_archive"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| archived_name(&e.file_name().to_string_lossy()) == Some(&**name));
    if archived {
        DepState::Done
    } else {
        DepState::Missing
    }
}

/// `2026-12-02-blur-edge` → `blur-edge`.
fn archived_name(dir: &str) -> Option<&str> {
    let (date, name) = (dir.get(..10)?, dir.get(11..)?);
    (NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok() && dir.as_bytes().get(10) == Some(&b'-'))
        .then_some(name)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn brain_health(inst: &Instance) -> Result<BrainHealth> {
    let inbox = brain::inbox(inst)?;
    Ok(BrainHealth {
        root: inst.root.clone(),
        inbox: count(inbox.len()),
        inbox_oldest: inbox.iter().map(|e| e.date).min(),
        import_batches: count(crate::memory::imported_dirs(&inst.root)?.len()),
        over_budget: brain::over_budget(inst)?
            .into_iter()
            .map(|(p, _, _)| p)
            .collect(),
        unpushed: brain_unpushed(&inst.root)?,
    })
}

/// Brain commits `save` hasn't pushed: those not on `origin/<branch>`, or every commit when the brain has an
/// origin it was never pushed to. 0 without an origin, on a detached HEAD, or outside a git repo.
pub fn brain_unpushed(root: &Path) -> Result<u32> {
    let out = git::raw(root, ["branch", "--show-current"])?;
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || branch.is_empty() {
        return Ok(0);
    }
    if !git::run(root, ["remote"])?.lines().any(|r| r == "origin") {
        return Ok(0);
    }
    let theirs = format!("refs/remotes/origin/{branch}");
    if git::rev(root, &theirs)?.is_some() {
        git::count(root, &format!("{theirs}..HEAD"))
    } else if git::rev(root, "HEAD")?.is_some() {
        git::count(root, "HEAD")
    } else {
        Ok(0)
    }
}
