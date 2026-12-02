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
    /// `None` = no `origin/<branch>`.
    pub unpushed: Option<u32>,
    /// Commits on HEAD not on any origin ref or `refs/projectash/pr/*`.
    pub local_only: u32,
    pub dirty: u32,
    pub diverged: bool,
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
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpaceSummary {
    pub name: Name,
    pub root: PathBuf,
    pub synced: Option<DateTime<Utc>>,
    pub repos: u32,
    pub projects: Vec<ProjectSummary>,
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
                dirty: 1,
                diverged: false,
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

// --- gather (packet: state)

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

/// The branch has work of its own: commits ahead of its base, or a reflog showing it moved after it
/// was created (one entry = just created). A fresh branch has no work, so it never counts as merged.
pub fn has_work(ahead: u32, reflog_entries: u32) -> bool {
    ahead > 0 || reflog_entries > 1
}

/// SPEC §7.7. gh's merged PR is evidence only when its head commit is the local tip (commits added
/// after the merge make it unmerged). Otherwise the branch must have work and be contained in its
/// base (`ahead == 0`: merge or fast-forward) or have every commit there as a patch (`cherry_clean`:
/// rebase merge). Squash merges are caught by the PR alone.
pub fn merged_rule(
    pr: Option<&Pr>,
    tip: &str,
    has_work: bool,
    ahead: u32,
    cherry_clean: bool,
) -> bool {
    let by_pr =
        pr.is_some_and(|p| p.state == PrState::Merged && !tip.is_empty() && p.head_oid == tip);
    by_pr || (has_work && (ahead == 0 || cherry_clean))
}

/// The one rule done, drop and gc share (SPEC §7.6): the worktree is clean, no git operation is in
/// progress, and the branch is merged or every commit on it already exists on origin (or a review
/// ref). `Err` lists the reasons. A missing worktree is safe: there is nothing in it, and its branch
/// is kept unless merged.
pub fn is_safe_to_remove(s: &RepoState) -> Result<(), Vec<String>> {
    let mut why = Vec::new();
    if s.dirty > 0 {
        why.push(format!("{} dirty files", s.dirty));
    }
    if let Some(op) = s.op {
        why.push(format!("{} in progress", op.name()));
    }
    if !s.merged && s.local_only > 0 {
        why.push(format!("{} commits exist only here", s.local_only));
    }
    if why.is_empty() { Ok(()) } else { Err(why) }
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
    let b = branch_of(p, repo);
    let base = base_of(space, p, repo);
    let mut s = RepoState {
        repo: repo.clone(),
        path: path.clone(),
        present: false,
        branch: Some(b.clone()),
        tip: String::new(),
        base: base.clone(),
        ahead: 0,
        behind: 0,
        unpushed: None,
        local_only: 0,
        dirty: 0,
        diverged: false,
        merged: false,
        op: None,
        pr,
    };
    let Some(git_dir) = git_dir_of(&path)? else {
        return Ok((s, None));
    };
    s.present = true;

    let st = git::run(
        &path,
        ["status", "--porcelain=v2", "--branch", "--no-ahead-behind"],
    )?;
    for line in st.lines() {
        if let Some(oid) = line.strip_prefix("# branch.oid ") {
            s.tip = if oid == "(initial)" { "" } else { oid }.to_string();
        } else if let Some(head) = line.strip_prefix("# branch.head ") {
            s.branch = (head != "(detached)").then(|| head.to_string());
        } else if !line.starts_with('#') && !line.is_empty() {
            s.dirty += 1;
        }
    }
    s.op = op_in(&git_dir);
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
        [
            "rev-list",
            "--count",
            "HEAD",
            "--not",
            "--remotes=origin",
            "--glob=refs/projectash/pr/*",
        ],
    )?;
    s.local_only = local
        .parse()
        .with_context(|| format!("git rev-list --count printed '{local}'"))?;
    if let Some((theirs, ours)) = left_right(&path, &format!("refs/remotes/origin/{b}"))? {
        s.unpushed = Some(ours);
        s.diverged = theirs > 0 && ours > 0;
    }

    s.merged = merged_rule(s.pr.as_ref(), &s.tip, false, 0, false) || {
        // Only spawn what can change the answer: the reflog matters only when nothing is ahead, and
        // `git cherry` only when the base moved since the branch forked (else no patch can be in it).
        let reflog = if ahead == 0 {
            reflog_entries(&path, &b)?
        } else {
            0
        };
        let cherry_clean = ahead > 0 && behind > 0 && cherry_clean(&path, &base_ref)?;
        merged_rule(None, &s.tip, has_work(ahead, reflog), ahead, cherry_clean)
    };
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

fn reflog_entries(dir: &Path, branch: &str) -> Result<u32> {
    let rf = format!("refs/heads/{branch}");
    let out = git::raw(dir, ["log", "-g", "--format=%h", rf.as_str(), "--"])?;
    if !out.status.success() {
        return Ok(0);
    }
    Ok(out.stdout.iter().filter(|c| **c == b'\n').count() as u32)
}

/// `git cherry <base> HEAD` lists no `+` line: every commit on the branch has an equivalent patch in base.
fn cherry_clean(dir: &Path, base_ref: &str) -> Result<bool> {
    let out = git::run(dir, ["cherry", base_ref, "HEAD"])?;
    Ok(!out.lines().any(|l| l.starts_with('+')))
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
    let jobs: Vec<(usize, &Project, &Name)> = ps
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.cfg.repos.keys().map(move |r| (i, p, r)))
        .collect();
    if net && !jobs.is_empty() {
        app.out.step("checking PRs with gh…");
    }
    let results = git::par_map(&jobs, |(_, p, r)| {
        let b = branch_of(p, r);
        let key = gh::cache_key(&space.mirror(r), &b);
        let mut fresh = None;
        let pr = if net {
            let dir = p.ws.join(&***r);
            let dir = if dir.is_dir() { dir } else { space.mirror(r) };
            match gh::lookup_pr(&dir, &b) {
                Ok(pr) => {
                    fresh = Some((key, pr.clone()));
                    pr
                }
                Err(e) => {
                    gh::warn_once(&e);
                    cache.get(&key).cloned()
                }
            }
        } else {
            cache.get(&key).cloned()
        };
        let state = gather_repo(space, p, r, pr)
            .with_context(|| format!("cannot read {} in project {}", r, p.name));
        (state, fresh)
    });

    let mut fresh = Vec::new();
    let mut per: Vec<Vec<Result<Gathered>>> = ps.iter().map(|_| Vec::new()).collect();
    for ((i, _, _), (state, f)) in jobs.iter().zip(results) {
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
            let created = p.cfg.created.and_hms_opt(0, 0, 0).map(|d| d.and_utc());
            let touched = notes
                .into_iter()
                .chain(newest)
                .max()
                .or(created)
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
        // (pr, tip, has_work, ahead, cherry_clean) → merged
        let cases = [
            // gh: PR merged at the local tip (squash merges land here).
            (Some(&merged_at_tip), "tip", false, 3, false, true),
            // gh: merged at an older tip; commits added since → not merged.
            (Some(&merged_older), "tip", true, 3, false, false),
            // an open PR is no evidence.
            (Some(&open_at_tip), "tip", true, 3, false, false),
            // an empty tip never matches an empty head.
            (Some(&pr(PrState::Merged, "")), "", false, 0, false, false),
            // ancestor of base: merge or fast-forward.
            (None, "tip", true, 0, false, true),
            // rebase merge: every patch is in base.
            (None, "tip", true, 2, true, true),
            // work that isn't in base.
            (None, "tip", true, 2, false, false),
            // fresh branch: nothing ahead, never moved.
            (None, "tip", false, 0, false, false),
            (None, "tip", false, 0, true, false),
        ];
        for (i, (pr, tip, work, ahead, cherry, want)) in cases.into_iter().enumerate() {
            assert_eq!(merged_rule(pr, tip, work, ahead, cherry), want, "case {i}");
        }
    }

    #[test]
    fn has_work_cases() {
        assert!(!has_work(0, 0));
        assert!(!has_work(0, 1));
        assert!(has_work(0, 2));
        assert!(has_work(1, 0));
        assert!(has_work(3, 1));
    }

    fn state() -> RepoState {
        RepoState {
            repo: "app".parse().unwrap(),
            path: PathBuf::from("/code/work/fix-x/app"),
            present: true,
            branch: Some("fix-x".into()),
            tip: "abc".into(),
            base: "main".into(),
            ahead: 0,
            behind: 0,
            unpushed: None,
            local_only: 0,
            dirty: 0,
            diverged: false,
            merged: false,
            op: None,
            pr: None,
        }
    }

    #[test]
    fn is_safe_to_remove_table() {
        assert_eq!(is_safe_to_remove(&state()), Ok(()));
        let dirty = RepoState {
            dirty: 2,
            ..state()
        };
        assert_eq!(
            is_safe_to_remove(&dirty),
            Err(vec!["2 dirty files".to_string()])
        );
        let op = RepoState {
            op: Some(GitOp::CherryPick),
            ..state()
        };
        assert_eq!(
            is_safe_to_remove(&op),
            Err(vec!["cherry-pick in progress".to_string()])
        );
        let local = RepoState {
            ahead: 1,
            local_only: 1,
            ..state()
        };
        assert_eq!(
            is_safe_to_remove(&local),
            Err(vec!["1 commits exist only here".to_string()])
        );
        // Merged overrides local_only (a rebase or squash merge leaves the local commits unique).
        let merged = RepoState {
            merged: true,
            ..local.clone()
        };
        assert_eq!(is_safe_to_remove(&merged), Ok(()));
        // Merged never overrides dirt or an op in progress; every reason is listed.
        let all = RepoState {
            dirty: 1,
            op: Some(GitOp::Rebase),
            local_only: 4,
            ..state()
        };
        assert_eq!(
            is_safe_to_remove(&all),
            Err(vec![
                "1 dirty files".to_string(),
                "rebase in progress".to_string(),
                "4 commits exist only here".to_string(),
            ])
        );
        let merged_dirty = RepoState {
            merged: true,
            dirty: 1,
            ..state()
        };
        assert!(is_safe_to_remove(&merged_dirty).is_err());
        // A missing worktree has nothing to lose.
        let missing = RepoState {
            present: false,
            tip: String::new(),
            ..state()
        };
        assert_eq!(is_safe_to_remove(&missing), Ok(()));
    }
}

// --- M6: Board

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
        });
    }
    Ok(Board {
        instance: inst.name.clone(),
        spaces: out,
        brain: brain_health(inst)?,
    })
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

/// Brain commits not on its upstream; 0 without one (never pushed, or not a git repo).
pub fn brain_unpushed(root: &Path) -> Result<u32> {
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
    if upstream {
        git::count(root, "@{u}..HEAD")
    } else {
        Ok(0)
    }
}
