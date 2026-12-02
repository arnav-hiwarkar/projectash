//! Removal safety (SPEC §7.6): the checks `done`, `drop` and `gc --apply` share, and the steps that
//! make a removal lose no commit even when forced. Per repo, in this order:
//!
//! 1. gather (`model::project` / `model::repo_state`), then `is_safe_to_remove(&state, by)`;
//! 2. run hooks, then `recheck(&state)` (nothing moved since step 1);
//! 3. `preserve(mirror, project, repo, &state.path)` (HEAD and orphaned reflog tips → archive refs);
//! 4. `git worktree remove`;
//! 5. after a fetch, `delete_merged_branch(...)`: the only way a local branch is deleted.
//!
//! `merged` never authorizes deleting anything here; ancestry of `origin/<base>` does.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result, bail};

use super::{GitOp, RepoState, git_dir_of, op_in};
use crate::config::Name;
use crate::{error, git};

/// The command asking. The review-project exception (SPEC §7.6) is for `done` only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cleanup {
    Done,
    Drop,
}

/// Whether removing this worktree loses nothing that can't be recovered: it is clean (strictly: see
/// [`scan`]), no git operation is in progress, nothing is hidden from status, and every commit on
/// HEAD is on origin, or the branch is merged (§7.7), or (`done` on a review project) HEAD is in the
/// project's own PR ref. `Err` lists the reasons. A missing worktree is safe: there is nothing in it.
/// Commits are never lost either way: `preserve` keeps them before any removal.
pub fn is_safe_to_remove(s: &RepoState, by: Cleanup) -> Result<(), Vec<String>> {
    let mut why = Vec::new();
    if s.dirty > 0 {
        why.push(format!("{} dirty files", s.dirty));
    }
    if let Some(op) = s.op {
        why.push(format!("{} in progress", op.name()));
    }
    why.extend(s.blockers.iter().cloned());
    let reviewed = by == Cleanup::Done && s.in_review_ref;
    if s.local_only > 0 && !s.merged && !reviewed {
        why.push(format!("{} commits exist only here", s.local_only));
    }
    if why.is_empty() { Ok(()) } else { Err(why) }
}

/// What a removal could lose in one worktree, read with explicit flags so no git config hides it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Scan {
    /// Empty when HEAD is unborn.
    pub tip: String,
    /// `None` = detached.
    pub branch: Option<String>,
    pub dirty: u32,
    pub op: Option<GitOp>,
    pub blockers: Vec<String>,
}

/// Read HEAD, `git status --porcelain=v1 -z --untracked-files=all --ignore-submodules=none`, the
/// index flags (`git ls-files -v`: lowercase = assume-unchanged, `S`/`s` = skip-worktree), the
/// in-progress operation, and every initialized submodule, recursively.
pub(super) fn scan(path: &Path, git_dir: &Path) -> Result<Scan> {
    let (tip, branch) = head(path)?;
    let t = tree(path)?;
    let mut blockers = flagged(None, &t);
    for sub in &t.gitlinks {
        submodule(path, sub, &mut blockers);
    }
    Ok(Scan {
        tip,
        branch,
        dirty: t.dirty,
        op: op_in(git_dir),
        blockers,
    })
}

/// HEAD's commit (empty when unborn) and its branch (`None` when detached). One spawn, two on an
/// unborn HEAD.
fn head(path: &Path) -> Result<(String, Option<String>)> {
    let branch = |full: &str| full.strip_prefix("refs/heads/").map(str::to_string);
    let out = git::raw(path, ["rev-parse", "HEAD", "--symbolic-full-name", "HEAD"])?;
    if out.status.success() {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut lines = text.lines();
        let tip = lines.next().unwrap_or_default().to_string();
        return Ok((tip, lines.next().and_then(branch)));
    }
    let sym = git::raw(path, ["symbolic-ref", "-q", "HEAD"])?;
    let full = String::from_utf8_lossy(&sym.stdout);
    Ok((String::new(), branch(full.trim())))
}

/// One checkout's index and work tree.
struct Tree {
    dirty: u32,
    assume_unchanged: u32,
    skip_worktree: u32,
    /// Submodule paths (mode 160000), relative to the checkout.
    gitlinks: Vec<String>,
}

fn tree(dir: &Path) -> Result<Tree> {
    let st = git::run(
        dir,
        [
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    let mut dirty = 0;
    let mut entries = st.split('\0');
    while let Some(e) = entries.next() {
        let b = e.as_bytes();
        if b.len() < 4 {
            continue;
        }
        dirty += 1;
        // A rename or copy is followed by its source path.
        if matches!(b[0], b'R' | b'C') || matches!(b[1], b'R' | b'C') {
            entries.next();
        }
    }
    let ls = git::run(dir, ["ls-files", "-v", "-s", "-z"])?;
    let mut t = Tree {
        dirty,
        assume_unchanged: 0,
        skip_worktree: 0,
        gitlinks: Vec::new(),
    };
    let mut seen = BTreeSet::new();
    for e in ls.split('\0') {
        // `<tag> <mode> <oid> <stage>\t<path>`
        let Some((meta, path)) = e.split_once('\t') else {
            continue;
        };
        if !seen.insert(path) {
            continue;
        }
        let mut f = meta.split(' ');
        let tag = f.next().and_then(|t| t.chars().next()).unwrap_or('H');
        if tag.is_ascii_lowercase() {
            t.assume_unchanged += 1;
        }
        if tag.eq_ignore_ascii_case(&'s') {
            t.skip_worktree += 1;
        }
        if f.next() == Some("160000") {
            t.gitlinks.push(path.to_string());
        }
    }
    Ok(t)
}

/// Reasons for index entries git status can't see into, prefixed with `label: ` when given.
fn flagged(label: Option<&str>, t: &Tree) -> Vec<String> {
    let pre = label.map(|l| format!("{l}: ")).unwrap_or_default();
    let mut why = Vec::new();
    if t.assume_unchanged > 0 {
        why.push(format!(
            "{pre}{} files marked assume-unchanged",
            t.assume_unchanged
        ));
    }
    if t.skip_worktree > 0 {
        why.push(format!(
            "{pre}{} files marked skip-worktree",
            t.skip_worktree
        ));
    }
    why
}

/// An initialized submodule at `root/rel` (and its own, recursively): dirty files, hidden index
/// entries, an operation in progress, or commits on HEAD or a local branch that no remote-tracking
/// ref has. Its git dir lives inside the worktree's, so removing the worktree deletes them. A
/// submodule that can't be read counts as a reason too.
fn submodule(root: &Path, rel: &str, why: &mut Vec<String>) {
    let dir = root.join(rel);
    if dir.join(".git").symlink_metadata().is_err() {
        return; // not initialized: nothing of its own to lose
    }
    let label = format!("submodule {rel}");
    if let Err(e) = submodule_checks(root, rel, &dir, &label, why) {
        why.push(format!(
            "{label}: cannot check it ({})",
            git::first_line(&e)
        ));
    }
}

fn submodule_checks(
    root: &Path,
    rel: &str,
    dir: &Path,
    label: &str,
    why: &mut Vec<String>,
) -> Result<()> {
    let t = tree(dir)?;
    if t.dirty > 0 {
        why.push(format!("{label}: {} dirty files", t.dirty));
    }
    why.extend(flagged(Some(label), &t));
    if let Some(op) = git_dir_of(dir)?.and_then(|d| op_in(&d)) {
        why.push(format!("{label}: {} in progress", op.name()));
    }
    let n = git::run(
        dir,
        [
            "rev-list",
            "--count",
            "HEAD",
            "--branches",
            "--not",
            "--remotes",
        ],
    )?;
    let n: u32 = n
        .parse()
        .with_context(|| format!("git rev-list --count printed '{n}'"))?;
    if n > 0 {
        why.push(format!("{label}: {n} commits not on its remote"));
    }
    for nested in &t.gitlinks {
        submodule(root, &format!("{rel}/{nested}"), why);
    }
    Ok(())
}

/// Re-read tip, branch, dirty files, hidden entries and the in-progress operation right before the
/// removal (after hooks), and refuse (exit 3) if anything differs from the snapshot `s` the safety
/// check judged. A commit made mid-scan, a new dirty file, or a checkout all count.
pub fn recheck(s: &RepoState) -> Result<()> {
    let now = match git_dir_of(&s.path)? {
        Some(gd) => Some(scan(&s.path, &gd)?),
        None => None,
    };
    let mut changed = Vec::new();
    match (now, s.present) {
        (None, false) => {}
        (None, true) => changed.push("its worktree is gone".to_string()),
        (Some(_), false) => changed.push("a worktree appeared".to_string()),
        (Some(n), true) => {
            if n.tip != s.tip {
                changed.push(format!("HEAD moved {} → {}", short(&s.tip), short(&n.tip)));
            }
            if n.branch != s.branch {
                let b = |b: &Option<String>| b.clone().unwrap_or_else(|| "(detached)".into());
                changed.push(format!("branch {} → {}", b(&s.branch), b(&n.branch)));
            }
            if n.dirty != s.dirty {
                changed.push(format!("dirty files {} → {}", s.dirty, n.dirty));
            }
            if n.op != s.op {
                let o = |o: Option<GitOp>| o.map_or("none", GitOp::name);
                changed.push(format!("operation in progress {} → {}", o(s.op), o(n.op)));
            }
            if n.blockers != s.blockers {
                changed.push(format!("now: {}", n.blockers.join("; ")));
            }
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    Err(error::safety(format!(
        "{} changed since the safety check ({}); it was not removed → check it, then run the command again",
        s.repo,
        changed.join(", ")
    )))
}

fn short(oid: &str) -> &str {
    if oid.is_empty() {
        "(none)"
    } else {
        &oid[..oid.len().min(7)]
    }
}

/// Before removing the worktree at `path`, keep every commit only it can reach: its HEAD, and the
/// tips of what its HEAD reflog and per-worktree refs (`refs/worktree/`, `refs/bisect/`,
/// `refs/rewritten/`) hold that no ref in `mirror` reaches. Each is recorded as
/// `refs/projectash/archive/<project>/<repo>/<n>` (created with `update-ref <ref> <oid> ""`, so an
/// existing ref is never overwritten; an archive ref already at that commit is reused). Returns the
/// ref holding HEAD; `None` when the worktree is missing or HEAD is unborn. Idempotent.
pub fn preserve(mirror: &Path, project: &Name, repo: &Name, path: &Path) -> Result<Option<String>> {
    if git_dir_of(path)?.is_none() {
        return Ok(None);
    }
    let head = git::rev(path, "HEAD")?;
    let mut found = reflog(path, "HEAD")?;
    let refs = git::run(
        path,
        [
            "for-each-ref",
            "--format=%(objecttype) %(objectname)",
            "refs/worktree/",
            "refs/bisect/",
            "refs/rewritten/",
        ],
    )?;
    found.extend(
        refs.lines()
            .filter_map(|l| l.strip_prefix("commit "))
            .map(str::to_string),
    );
    let kept = match head {
        Some(oid) => Some(archive(mirror, project, repo, &oid)?),
        None => None,
    };
    for tip in unreachable_tips(mirror, &found, None)? {
        archive(mirror, project, repo, &tip)?;
    }
    Ok(kept)
}

/// Delete local `branch` from `mirror` only when its tip is an ancestor of
/// `refs/remotes/origin/<base>` (fetch first: done does). Ancestry only: never cherry, patch or PR
/// evidence. A branch checked out in any worktree is kept. Commits only its reflog reaches are
/// archived first (as in [`preserve`]), and the delete is `update-ref -d <ref> <tip>`, so a branch
/// that moved after the check is kept. `Ok(true)` when deleted, `Ok(false)` when kept.
pub fn delete_merged_branch(
    mirror: &Path,
    project: &Name,
    repo: &Name,
    branch: &str,
    base: &str,
) -> Result<bool> {
    let rf = format!("refs/heads/{branch}");
    let Some(tip) = git::rev(mirror, &rf)? else {
        return Ok(false);
    };
    let base_ref = format!("refs/remotes/origin/{base}");
    if git::rev(mirror, &base_ref)?.is_none() {
        return Ok(false);
    }
    let anc = git::raw(mirror, ["merge-base", "--is-ancestor", &tip, &base_ref])?;
    match anc.status.code() {
        Some(0) => {}
        Some(1) => return Ok(false),
        _ => bail!(
            "git merge-base --is-ancestor {tip} {base_ref} failed in {}: {}",
            mirror.display(),
            String::from_utf8_lossy(&anc.stderr).trim()
        ),
    }
    let worktrees = git::run(mirror, ["worktree", "list", "--porcelain", "-z"])?;
    let checked_out = format!("branch {rf}");
    if worktrees.split('\0').any(|l| l == checked_out) {
        return Ok(false);
    }
    for t in unreachable_tips(mirror, &reflog(mirror, &rf)?, Some(&rf))? {
        archive(mirror, project, repo, &t)?;
    }
    let msg = format!("projectash: {branch} is in origin/{base}");
    git::run(mirror, ["update-ref", "-m", &msg, "-d", &rf, &tip])?;
    // Its upstream settings go with it, as `git branch -d` would; leftover keys are harmless.
    git::ok(
        mirror,
        ["config", "--remove-section", &format!("branch.{branch}")],
    )?;
    Ok(true)
}

/// Every commit `rf`'s reflog recorded, newest first; empty when it has none.
fn reflog(dir: &Path, rf: &str) -> Result<Vec<String>> {
    let out = git::run(dir, ["log", "-g", "--format=%H", rf, "--"])?;
    Ok(out.lines().map(str::to_string).collect())
}

/// The fewest of `commits` that cover every one of them no ref in `mirror` reaches (`except` one
/// ref about to be deleted). Two spawns: `rev-list <commits> --not --glob=refs/*`, then
/// `merge-base --independent` over the commits it lists.
fn unreachable_tips(
    mirror: &Path,
    commits: &[String],
    except: Option<&str>,
) -> Result<Vec<String>> {
    let set: BTreeSet<&str> = commits
        .iter()
        .map(String::as_str)
        .filter(|c| !c.is_empty())
        .collect();
    if set.is_empty() {
        return Ok(Vec::new());
    }
    let mut args: Vec<String> = vec!["rev-list".into()];
    args.extend(set.iter().map(|c| c.to_string()));
    args.push("--not".into());
    if let Some(x) = except {
        args.push(format!("--exclude={x}"));
    }
    args.push("--glob=refs/*".into());
    let out = git::run(mirror, &args)?;
    let lost: BTreeSet<&str> = out.lines().collect();
    let tips: Vec<&str> = set.into_iter().filter(|c| lost.contains(c)).collect();
    if tips.len() <= 1 {
        return Ok(tips.into_iter().map(str::to_string).collect());
    }
    let mut args = vec!["merge-base", "--independent"];
    args.extend(tips);
    Ok(git::run(mirror, args)?
        .lines()
        .map(str::to_string)
        .collect())
}

/// Record `oid` as the next `refs/projectash/archive/<project>/<repo>/<n>`, or return the archive ref
/// already there. `update-ref` with an empty old value refuses to overwrite, so a concurrent writer
/// that took `<n>` first makes this try `<n+1>`.
fn archive(mirror: &Path, project: &Name, repo: &Name, oid: &str) -> Result<String> {
    let prefix = format!("refs/projectash/archive/{project}/{repo}/");
    for _ in 0..8 {
        let list = git::run(
            mirror,
            [
                "for-each-ref",
                "--format=%(objectname) %(refname)",
                prefix.as_str(),
            ],
        )?;
        let mut next = 1u64;
        for l in list.lines() {
            let Some((o, r)) = l.split_once(' ') else {
                continue;
            };
            if o == oid {
                return Ok(r.to_string());
            }
            if let Some(n) = r.strip_prefix(&prefix).and_then(|n| n.parse::<u64>().ok()) {
                next = next.max(n + 1);
            }
        }
        let name = format!("{prefix}{next}");
        let msg = "projectash: kept before removing the worktree";
        let out = git::raw(mirror, ["update-ref", "-m", msg, &name, oid, ""])?;
        if out.status.success() {
            return Ok(name);
        }
        if git::rev(mirror, &name)?.is_none() {
            bail!(
                "cannot record {oid} as {name} in {}: {}; nothing was removed",
                mirror.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
    }
    bail!(
        "cannot find a free {prefix}<n> in {} (too many concurrent writers); nothing was removed, run the command again",
        mirror.display()
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn g(dir: &Path, args: &[&str]) -> String {
        git::run(dir, args).unwrap()
    }

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    /// A remote with one commit on main, its mirror, and a worktree `ws/app` on new branch `fix-x`.
    struct Fx {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        mirror: PathBuf,
        wt: PathBuf,
    }

    fn fixture() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let seed = root.join("seed");
        std::fs::create_dir_all(&seed).unwrap();
        g(&seed, &["init", "-q", "-b", "main"]);
        commit(&seed, "README.md", "hi\n");
        let remote = root.join("remote.git");
        g(
            &root,
            &["clone", "-q", "--bare", "seed", remote.to_str().unwrap()],
        );
        let mirror = root.join("mirror.git");
        git::clone_mirror(remote.to_str().unwrap(), &mirror, false, None).unwrap();
        let wt = root.join("ws/app");
        g(
            &mirror,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "fix-x",
                wt.to_str().unwrap(),
                "origin/main",
            ],
        );
        Fx {
            _tmp: tmp,
            root,
            mirror,
            wt,
        }
    }

    fn commit(dir: &Path, file: &str, text: &str) -> String {
        std::fs::write(dir.join(file), text).unwrap();
        g(dir, &["add", "-A"]);
        g(dir, &["commit", "-q", "-m", file]);
        g(dir, &["rev-parse", "HEAD"])
    }

    fn snapshot(path: &Path) -> RepoState {
        let gd = git_dir_of(path).unwrap().unwrap();
        let sc = scan(path, &gd).unwrap();
        RepoState {
            repo: n("app"),
            path: path.to_path_buf(),
            present: true,
            branch: sc.branch,
            tip: sc.tip,
            base: "main".into(),
            ahead: 0,
            behind: 0,
            unpushed: None,
            local_only: 0,
            in_review_ref: false,
            dirty: sc.dirty,
            blockers: sc.blockers,
            diverged: false,
            rewritten: false,
            merged: false,
            op: sc.op,
            pr: None,
        }
    }

    /// Archive refs in `mirror` that contain `oid`.
    fn kept_by(mirror: &Path, oid: &str) -> Vec<String> {
        g(
            mirror,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "--contains",
                oid,
                "refs/projectash/archive/",
            ],
        )
        .lines()
        .map(str::to_string)
        .collect()
    }

    fn state() -> RepoState {
        RepoState {
            repo: n("app"),
            path: PathBuf::from("/code/work/fix-x/app"),
            present: true,
            branch: Some("fix-x".into()),
            tip: "abc".into(),
            base: "main".into(),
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
            pr: None,
        }
    }

    #[test]
    fn is_safe_to_remove_table() {
        let done = |s: &RepoState| is_safe_to_remove(s, Cleanup::Done);
        assert_eq!(done(&state()), Ok(()));
        let dirty = RepoState {
            dirty: 2,
            ..state()
        };
        assert_eq!(done(&dirty), Err(vec!["2 dirty files".to_string()]));
        let op = RepoState {
            op: Some(GitOp::CherryPick),
            ..state()
        };
        assert_eq!(done(&op), Err(vec!["cherry-pick in progress".to_string()]));
        let local = RepoState {
            ahead: 1,
            local_only: 1,
            ..state()
        };
        assert_eq!(
            done(&local),
            Err(vec!["1 commits exist only here".to_string()])
        );
        // Merged (UX) lets done go without --force; preserve still keeps the commits.
        let merged = RepoState {
            merged: true,
            ..local.clone()
        };
        assert_eq!(done(&merged), Ok(()));
        // Blockers and dirt are never overridden; every reason is listed.
        let all = RepoState {
            dirty: 1,
            op: Some(GitOp::Rebase),
            local_only: 4,
            merged: true,
            blockers: vec!["submodule lib: 2 commits not on its remote".into()],
            ..state()
        };
        assert_eq!(
            done(&all),
            Err(vec![
                "1 dirty files".to_string(),
                "rebase in progress".to_string(),
                "submodule lib: 2 commits not on its remote".to_string(),
            ])
        );
        // The review exception: done only.
        let review = RepoState {
            in_review_ref: true,
            ..local.clone()
        };
        assert_eq!(done(&review), Ok(()));
        assert_eq!(
            is_safe_to_remove(&review, Cleanup::Drop),
            Err(vec!["1 commits exist only here".to_string()])
        );
        // A missing worktree has nothing to lose.
        let missing = RepoState {
            present: false,
            tip: String::new(),
            ..state()
        };
        assert_eq!(done(&missing), Ok(()));
    }

    /// Finding: work reachable only from a detached HEAD or the HEAD reflog (a reset, a checkout
    /// away from detached commits) died with the worktree.
    #[test]
    fn preserve_keeps_head_and_orphaned_reflog_tips() {
        let fx = fixture();
        let wt = &fx.wt;
        let on_branch = commit(wt, "a.txt", "1");
        g(wt, &["checkout", "-q", "--detach"]);
        let detached = commit(wt, "b.txt", "2");
        g(wt, &["checkout", "-q", "fix-x"]);
        g(wt, &["reset", "-q", "--hard", "origin/main"]);
        let head = g(wt, &["rev-parse", "HEAD"]);

        let kept = preserve(&fx.mirror, &n("fix-x"), &n("app"), wt)
            .unwrap()
            .unwrap();
        assert_eq!(kept, "refs/projectash/archive/fix-x/app/1");
        assert_eq!(g(&fx.mirror, &["rev-parse", &kept]), head);
        g(
            &fx.mirror,
            &["worktree", "remove", "--force", wt.to_str().unwrap()],
        );
        g(&fx.mirror, &["branch", "-D", "fix-x"]);
        for c in [&on_branch, &detached] {
            assert!(!kept_by(&fx.mirror, c).is_empty(), "{c} was lost");
        }
        // Idempotent: a second run adds nothing (the worktree is gone: nothing to do).
        let before = g(&fx.mirror, &["for-each-ref", "refs/projectash/archive/"]);
        assert_eq!(
            preserve(&fx.mirror, &n("fix-x"), &n("app"), wt).unwrap(),
            None
        );
        assert_eq!(
            g(&fx.mirror, &["for-each-ref", "refs/projectash/archive/"]),
            before
        );
    }

    #[test]
    fn preserve_twice_reuses_the_archive_ref() {
        let fx = fixture();
        commit(&fx.wt, "a.txt", "1");
        let first = preserve(&fx.mirror, &n("p"), &n("app"), &fx.wt).unwrap();
        let second = preserve(&fx.mirror, &n("p"), &n("app"), &fx.wt).unwrap();
        assert_eq!(first, second);
        let all = g(&fx.mirror, &["for-each-ref", "refs/projectash/archive/"]);
        assert_eq!(all.lines().count(), 1, "{all}");
    }

    /// Finding: a commit (or a new file) made between the safety check and the removal was lost.
    #[test]
    fn recheck_catches_changes_after_the_check() {
        let fx = fixture();
        let s = snapshot(&fx.wt);
        recheck(&s).unwrap();
        commit(&fx.wt, "late.txt", "x");
        let e = format!("{:#}", recheck(&s).unwrap_err());
        assert!(e.contains("app changed since the safety check"), "{e}");
        assert!(e.contains("HEAD moved"), "{e}");

        let s = snapshot(&fx.wt);
        std::fs::write(fx.wt.join("new.txt"), "n").unwrap();
        let e = format!("{:#}", recheck(&s).unwrap_err());
        assert!(e.contains("dirty files 0 → 1"), "{e}");

        let s = snapshot(&fx.wt);
        g(&fx.wt, &["checkout", "-q", "--detach"]);
        let e = format!("{:#}", recheck(&s).unwrap_err());
        assert!(e.contains("branch fix-x → (detached)"), "{e}");
    }

    #[test]
    fn delete_merged_branch_only_by_ancestry() {
        let fx = fixture();
        let tip = commit(&fx.wt, "a.txt", "1");
        let (p, r) = (n("fix-x"), n("app"));
        // Checked out: kept.
        assert!(!delete_merged_branch(&fx.mirror, &p, &r, "fix-x", "main").unwrap());
        g(
            &fx.mirror,
            &["worktree", "remove", "--force", fx.wt.to_str().unwrap()],
        );
        // Not in origin/main: kept.
        assert!(!delete_merged_branch(&fx.mirror, &p, &r, "fix-x", "main").unwrap());
        assert_eq!(
            git::rev(&fx.mirror, "refs/heads/fix-x").unwrap().as_deref(),
            Some(tip.as_str())
        );
        // Missing branch or base: kept, no error.
        assert!(!delete_merged_branch(&fx.mirror, &p, &r, "nope", "main").unwrap());
        assert!(!delete_merged_branch(&fx.mirror, &p, &r, "fix-x", "nope").unwrap());
        // Merged into the remote's main (any way that makes it an ancestor), then fetched: deleted.
        let remote = fx.root.join("remote.git");
        g(&fx.mirror, &["push", "-q", "origin", "fix-x:main"]);
        git::fetch(&fx.mirror).unwrap();
        assert!(remote.is_dir());
        assert!(delete_merged_branch(&fx.mirror, &p, &r, "fix-x", "main").unwrap());
        assert_eq!(git::rev(&fx.mirror, "refs/heads/fix-x").unwrap(), None);
    }

    /// Finding: a reset away on the branch left commits only in its reflog; deleting the branch
    /// deleted the reflog.
    #[test]
    fn delete_merged_branch_archives_its_reflog_first() {
        let fx = fixture();
        let lost = commit(&fx.wt, "a.txt", "1");
        g(&fx.wt, &["reset", "-q", "--hard", "origin/main"]);
        g(
            &fx.mirror,
            &["worktree", "remove", "--force", fx.wt.to_str().unwrap()],
        );
        assert!(delete_merged_branch(&fx.mirror, &n("fix-x"), &n("app"), "fix-x", "main").unwrap());
        assert!(!kept_by(&fx.mirror, &lost).is_empty(), "{lost} was lost");
    }
}
