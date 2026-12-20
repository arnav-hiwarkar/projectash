//! `done [NAME] [--force]` (SPEC §7.6): finish a project. Fetch, refuse (exit 3) when any repo holds work
//! that exists nowhere else (`model::is_safe_to_remove`), then remove the worktrees and the workspace
//! folder and move the brain folder to `projects/_archive/<date>-<name>/`. Commits are archived first
//! (`model::preserve`); a local branch is deleted only when it is in `origin/<base>`. A git repo anywhere
//! in the workspace that isn't one of the project's worktrees (or their submodules) stops done, even with
//! `--force`: it isn't projectash's to delete. Locks: brain, then workspace; released around the
//! before_done hook, then taken again and everything checked again.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{Local, NaiveDate};

use super::Project;
use super::spawn::links_into;
use crate::cli::DoneArgs;
use crate::config::Name;
use crate::hooks::{self, Event};
use crate::locate::{App, Space};
use crate::lock;
use crate::model::{self, Cleanup, ProjectSummary};
use crate::{brain, error, git, paths};

pub fn done(app: &App, a: &DoneArgs) -> Result<()> {
    let name = app.project_name(a.name.as_ref())?;
    let inst = app.instance()?;
    let l = lock::brain(&inst.root)?;
    let space = inst.space(&app.space()?.name)?;
    let p = Project::load(&space, &name)?;
    let ws_lock = lock::workspace(&space.name, &p.name)?;

    refuse_foreign(&space, &p, "")?;
    fetch(app, &space, &p, a.force)?;
    let summary = model::project(app, &space, &p, true)?;
    let problems: Vec<(String, String)> = summary
        .repos
        .iter()
        .filter_map(|s| {
            model::is_safe_to_remove(s, Cleanup::Done)
                .err()
                .map(|why| (s, why))
        })
        .flat_map(|(s, why)| why.into_iter().map(|w| (s.repo.to_string(), w)))
        .collect();
    if !problems.is_empty() {
        let list = problem_lines(&problems);
        if !a.force {
            return Err(error::safety(format!(
                "{name} is not safe to remove:\n{list}\n→ push them, or projectash done {name} --force"
            )));
        }
        eprintln!("--force: removing {name} although:\n{list}");
        if app.ask.interactive
            && !app
                .ask
                .confirm("remove it anyway?", Some(false), "--force")?
        {
            return Err(error::safety(format!("kept {name}; nothing was removed")));
        }
    }

    // The hook runs with no lock held, so a hook that calls projectash doesn't wait on this process.
    // Then take the locks again and make sure nothing the check judged has moved.
    drop(ws_lock);
    drop(l);
    let repos: Vec<Name> = p.cfg.repos.keys().cloned().collect();
    hooks::run(app, &space, Event::BeforeDone, &p.ws, &p.name, &repos);
    let l = lock::brain(&inst.root)?;
    let p = Project::load(&space, &name)?;
    let _ws_lock = lock::workspace(&space.name, &p.name)?;
    refuse_foreign(&space, &p, " (added during before_done)")?;
    unchanged(&p, &summary)?;

    remove_worktrees(&space, &p, &summary)?;
    if p.ws.symlink_metadata().is_ok() {
        std::fs::remove_dir_all(&p.ws)
            .with_context(|| format!("cannot remove {}", paths::contract(&p.ws)))?;
    }

    let today = Local::now().date_naive();
    let archive = free_dir(&space.dir.join("projects/_archive"), today, &name);
    if let Some(parent) = archive.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", paths::contract(parent)))?;
    }
    std::fs::rename(&p.dir, &archive).with_context(|| {
        format!(
            "cannot move {} to {}",
            paths::contract(&p.dir),
            paths::contract(&archive)
        )
    })?;
    let notes = archive.join("notes.md");
    let mut text = match std::fs::read_to_string(&notes) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => format!("# {name}\n"),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", notes.display())),
    };
    text.push_str(&closed_section(&text, today, &summary));
    brain::write(&l, &notes, &text)?;
    brain::commit(&l, inst, &format!("done({name}): archived"))?;
    drop(_ws_lock);
    drop(l);

    app.out
        .say(&format!("archived {name} → {}", paths::contract(&archive)));
    if summary.inbox > 0 {
        let entries = match summary.inbox {
            1 => "1 entry".to_string(),
            n => format!("{n} entries"),
        };
        app.out.say(&format!("inbox: {entries} from {name}"));
        app.out.next("projectash triage");
    } else {
        app.out.next("projectash ls");
    }
    Ok(())
}

/// `git fetch origin --prune` in each of the project's mirrors (no TTL: the safety check needs fresh
/// refs). A failed fetch stops `done` unless `--force`, since stale refs can make work look pushed.
fn fetch(app: &App, space: &Space, p: &Project, force: bool) -> Result<()> {
    let mirrors: Vec<(Name, PathBuf)> = p
        .cfg
        .repos
        .keys()
        .map(|r| (r.clone(), space.mirror(r)))
        .filter(|(_, m)| m.exists())
        .collect();
    if mirrors.is_empty() {
        return Ok(());
    }
    app.out.step("fetching…");
    for ((r, _), res) in mirrors
        .iter()
        .zip(git::par_map(&mirrors, |(_, m)| git::fetch(m)))
    {
        if let Err(e) = res {
            let msg = format!("cannot fetch {r}: {}", git::first_line(&e));
            if !force {
                bail!(
                    "{msg}; done needs fresh refs to know what is pushed. Check the network, or: projectash done {} --force",
                    p.name
                );
            }
            app.out.warn(&msg);
        }
    }
    Ok(())
}

/// After the before_done hook, with the locks taken again: refuse (exit 3) if the project's repos differ
/// from what the safety check saw, or any repo moved (`model::recheck`). Nothing is removed until every
/// repo passes.
fn unchanged(p: &Project, summary: &ProjectSummary) -> Result<()> {
    let now: BTreeSet<&Name> = p.cfg.repos.keys().collect();
    let then: BTreeSet<&Name> = summary.repos.iter().map(|s| &s.repo).collect();
    if now != then {
        return Err(error::safety(format!(
            "{}'s repos changed during before_done; nothing was removed → run projectash done {} again",
            p.name, p.name
        )));
    }
    for s in &summary.repos {
        model::recheck(s)?;
    }
    Ok(())
}

/// Refuse (exit 3, `when` added to the message) while `foreign_repos` finds anything: not even `--force`
/// deletes a repo projectash doesn't own.
fn refuse_foreign(space: &Space, p: &Project, when: &str) -> Result<()> {
    let mirrors: Vec<PathBuf> = p
        .cfg
        .repos
        .keys()
        .filter_map(|r| space.mirror(r).canonicalize().ok())
        .collect();
    let found = foreign_repos(&p.ws, &mirrors)?;
    if found.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = found
        .iter()
        .map(|f| format!("  {}", paths::contract(f)))
        .collect();
    Err(error::safety(format!(
        "{} holds git repos that projectash doesn't own{when}; nothing was removed:\n{}\n→ move them out, then projectash done {}",
        paths::contract(&p.ws),
        list.join("\n"),
        p.name
    )))
}

/// Every git repo or worktree anywhere under `ws` (the folder itself included) whose `.git` isn't a
/// link into one of `mirrors` (resolved paths): deleting the folder would take it. Walks the whole tree
/// (big folders such as `target/` too, since one may hold a clone) without following symlinks, and
/// doesn't descend into a `.git` or into a repo it reports. A missing `ws` has none.
fn foreign_repos(ws: &Path, mirrors: &[PathBuf]) -> Result<Vec<PathBuf>> {
    if !ws.symlink_metadata().is_ok_and(|m| m.file_type().is_dir()) {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    let mut stack = vec![ws.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let dotgit = dir.join(".git");
        if dotgit.symlink_metadata().is_ok() && !links_into(&dotgit, mirrors) {
            found.push(dir);
            continue;
        }
        let rd =
            std::fs::read_dir(&dir).with_context(|| format!("cannot list {}", dir.display()))?;
        for e in rd {
            let e = e.with_context(|| format!("cannot list {}", dir.display()))?;
            let is_dir = e
                .file_type()
                .with_context(|| format!("cannot stat {}", e.path().display()))?
                .is_dir();
            if is_dir && e.file_name() != ".git" {
                stack.push(e.path());
            }
        }
    }
    found.sort();
    Ok(found)
}

/// For each repo: keep its HEAD and orphaned reflog tips under archive refs (`model::preserve`), remove
/// the worktree (`--force`: the safety check already ran, and it also clears untracked build output
/// and submodules), then delete the project branch only when its tip is in the freshly fetched
/// `origin/<base>` (`model::delete_merged_branch`). Every repo is tried; any failure stops before the
/// folder and notes are touched.
fn remove_worktrees(space: &Space, p: &Project, summary: &ProjectSummary) -> Result<()> {
    let mut failed = Vec::new();
    for s in &summary.repos {
        let mirror = space.mirror(&s.repo);
        let res = (|| -> Result<()> {
            if s.present {
                model::preserve(&mirror, &p.name, &s.repo, &s.path)?;
                git::run(
                    &mirror,
                    [
                        "worktree".as_ref(),
                        "remove".as_ref(),
                        "--force".as_ref(),
                        s.path.as_os_str(),
                    ],
                )?;
            }
            if !mirror.exists() {
                return Ok(());
            }
            git::run(&mirror, ["worktree", "prune"])?;
            let b = model::branch_of(p, &s.repo);
            if s.branch.as_deref() == Some(b.as_str()) {
                model::delete_merged_branch(&mirror, &p.name, &s.repo, &b, &s.base)?;
            }
            Ok(())
        })();
        if let Err(e) = res {
            failed.push(format!("{}: {}", s.repo, git::first_line(&e)));
        }
    }
    if !failed.is_empty() {
        bail!(
            "could not remove every worktree:\n  {}\nfix that, then: projectash done {}",
            failed.join("\n  "),
            p.name
        );
    }
    Ok(())
}

/// `  repo: reason` per line.
fn problem_lines(problems: &[(String, String)]) -> String {
    problems
        .iter()
        .map(|(r, why)| format!("  {r}: {why}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `<archive>/<YYYY-MM-DD>-<name>`, with `-2`, `-3`… when a project of that name was already closed today.
fn free_dir(archive: &Path, date: NaiveDate, name: &Name) -> PathBuf {
    let base = format!("{}-{name}", date.format("%Y-%m-%d"));
    let mut dir = archive.join(&base);
    let mut n = 2;
    while dir.symlink_metadata().is_ok() {
        dir = archive.join(format!("{base}-{n}"));
        n += 1;
    }
    dir
}

/// The text appended to notes.md: `## Closed` and `- <date>: merged|not merged|no changes; PRs #1, #2`.
fn closed_section(notes: &str, date: NaiveDate, s: &ProjectSummary) -> String {
    let mut prs: Vec<u64> = s
        .repos
        .iter()
        .filter_map(|r| r.pr.as_ref())
        .map(|p| p.number)
        .collect();
    prs.sort_unstable();
    prs.dedup();
    let prs = if prs.is_empty() {
        "no PRs".to_string()
    } else {
        let list: Vec<String> = prs.iter().map(|n| format!("#{n}")).collect();
        format!("PRs {}", list.join(", "))
    };
    // As status says it (§7.7): no commits beyond base is "no changes", not merged.
    let merged = if s.merged {
        "merged"
    } else if s.repos.iter().all(|r| r.ahead == 0) {
        "no changes"
    } else {
        "not merged"
    };
    let gap = if notes.is_empty() || notes.ends_with("\n\n") {
        ""
    } else if notes.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!(
        "{gap}## Closed\n- {}: {merged}; {prs}\n",
        date.format("%Y-%m-%d")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Checks, Pr, PrState, RepoState};
    use chrono::Utc;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn repo(name: &str, pr: Option<u64>) -> RepoState {
        RepoState {
            repo: n(name),
            path: PathBuf::from("/w").join(name),
            present: true,
            branch: Some("fix-x".into()),
            tip: "abc".into(),
            base: "main".into(),
            ahead: 0,
            behind: 0,
            unpushed: None,
            local_only: 0,
            dirty: 0,
            in_review_ref: false,
            blockers: Vec::new(),
            diverged: false,
            rewritten: false,
            merged: true,
            op: None,
            pr: pr.map(|number| Pr {
                number,
                url: String::new(),
                state: PrState::Merged,
                checks: Checks::None,
                head_oid: "abc".into(),
            }),
        }
    }

    fn summary(repos: Vec<RepoState>, merged: bool) -> ProjectSummary {
        ProjectSummary {
            space: n("demo"),
            name: n("fix-x"),
            blueprint: "fix".into(),
            created: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
            touched: Utc::now(),
            notes_updated: None,
            repos,
            issues: Vec::new(),
            inbox: 0,
            update_paused: None,
            stale: false,
            merged,
            assignment: None,
        }
    }

    #[test]
    fn closed_section_lists_prs_and_state() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let s = summary(
            vec![repo("b", Some(7)), repo("a", Some(3)), repo("c", Some(7))],
            true,
        );
        assert_eq!(
            closed_section("# fix-x\n", d, &s),
            "\n## Closed\n- 2026-12-02: merged; PRs #3, #7\n"
        );
        let mut ahead = repo("a", None);
        ahead.ahead = 1;
        let s = summary(vec![ahead, repo("b", None)], false);
        assert_eq!(
            closed_section("# fix-x", d, &s),
            "\n\n## Closed\n- 2026-12-02: not merged; no PRs\n"
        );
        assert_eq!(
            closed_section("x\n\n", d, &s),
            "## Closed\n- 2026-12-02: not merged; no PRs\n"
        );
        let s = summary(vec![repo("a", None)], false);
        assert_eq!(
            closed_section("x\n\n", d, &s),
            "## Closed\n- 2026-12-02: no changes; no PRs\n"
        );
    }

    #[test]
    fn free_dir_skips_taken_names() {
        let tmp = tempfile::tempdir().unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let first = free_dir(tmp.path(), d, &n("fix-x"));
        assert_eq!(first, tmp.path().join("2026-12-02-fix-x"));
        std::fs::create_dir(&first).unwrap();
        assert_eq!(
            free_dir(tmp.path(), d, &n("fix-x")),
            tmp.path().join("2026-12-02-fix-x-2")
        );
    }

    #[test]
    fn problem_lines_one_per_reason() {
        let p = vec![
            ("app".to_string(), "2 dirty files".to_string()),
            ("app".to_string(), "rebase in progress".to_string()),
            ("lib".to_string(), "1 commits exist only here".to_string()),
        ];
        assert_eq!(
            problem_lines(&p),
            "  app: 2 dirty files\n  app: rebase in progress\n  lib: 1 commits exist only here"
        );
    }
}
