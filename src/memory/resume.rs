//! `projectash resume`: the session brief an agent reads first (SPEC §10.6, M3 §4). Pure: data in, text out.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

use crate::model::{Checks, GitOp, PrState, ProjectSummary, RepoState};
use crate::out::{Out, Sym};
use crate::views::fmt::{age, created_age, local_date};

/// Notes older than this raise a warning.
const NOTES_STALE_DAYS: i64 = 7;

/// Everything `resume` shows; also the `--json` payload under `"resume"`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Resume {
    pub project: ProjectSummary,
    /// The newest lines of the notes' `## Status` section, verbatim (`brief::current`).
    pub status: Vec<String>,
    /// The newest lines of the notes' `## Next steps` section, verbatim.
    pub next_steps: Vec<String>,
    /// Lines of the notes' `## Handoff` section, which `fork` writes; empty for other projects.
    pub handoff: Vec<String>,
    /// Older non-blank lines left out of `status`, `next_steps` or `handoff`, by that field's name;
    /// only sections that were cut appear.
    pub earlier: BTreeMap<String, usize>,
    /// The project's notes.md in the brain, which holds every line.
    pub notes_file: PathBuf,
    /// Commit subjects since the base, per repo (newest first, at most 10).
    pub commits: BTreeMap<String, Vec<String>>,
    /// Inbox lines that came from this project, verbatim.
    pub inbox: Vec<String>,
    pub warnings: Vec<String>,
}

/// Things the agent should act on: behind base, update paused, stale notes, diverged branches.
/// Hints use `→`; `render_resume` swaps it for the ASCII fallback.
pub fn warnings(s: &ProjectSummary, now: DateTime<Utc>) -> Vec<String> {
    let mut w = Vec::new();
    if let Some(r) = &s.update_paused {
        w.push(format!(
            "update paused in {r} → projectash update --continue"
        ));
    }
    for r in s.repos.iter().filter(|r| r.present) {
        if r.behind > 0 && !r.merged {
            w.push(format!(
                "{} is {} behind {} → projectash update",
                r.repo, r.behind, r.base
            ));
        }
        if r.rewritten {
            w.push(format!(
                "{} was rewritten by update → projectash push",
                r.repo
            ));
        } else if r.diverged {
            w.push(format!(
                "{} has diverged from origin/{} → reconcile it, then projectash push",
                r.repo,
                r.branch.as_deref().unwrap_or_default()
            ));
        }
    }
    let last = s
        .notes_updated
        .unwrap_or_else(|| s.created.and_hms_opt(0, 0, 0).map_or(now, |d| d.and_utc()));
    if now - last > Duration::days(NOTES_STALE_DAYS) {
        w.push(format!(
            "notes not updated in {} → projectash note \"…\"",
            age(last, now)
        ));
    }
    w
}

/// One line per repo: `app: branch fix-x, ↑2 ↓0 vs main, clean, PR #12 draft ✓`.
pub fn repo_bullet(r: &RepoState, o: &Out) -> String {
    if !r.present {
        return format!("{}: missing", r.repo);
    }
    let mut parts = vec![match &r.branch {
        Some(b) => format!("branch {b}"),
        None => format!("detached at {}", r.tip),
    }];
    parts.push(format!(
        "{}{} {}{} vs {}",
        o.sym(Sym::Ahead),
        r.ahead,
        o.sym(Sym::Behind),
        r.behind,
        r.base
    ));
    parts.push(match r.dirty {
        0 => "clean".into(),
        n => format!("{n} dirty"),
    });
    if let Some(op) = r.op {
        parts.push(format!("{} in progress", op_name(op)));
    }
    if r.rewritten {
        parts.push("rewritten by update".into());
    } else if r.diverged {
        parts.push("diverged".into());
    }
    if r.merged {
        parts.push("merged".into());
    }
    if let Some(pr) = &r.pr {
        let mut s = format!("PR #{} {}", pr.number, pr_state(pr.state));
        if let Some(c) = checks(pr.checks, o) {
            s.push(' ');
            s.push_str(c);
        }
        parts.push(s);
    }
    format!("{}: {}", r.repo, parts.join(", "))
}

/// The markdown brief. Empty sections are left out; the last line is `→ <next>`.
pub fn render_resume(r: &Resume, now: DateTime<Utc>, next: &str, o: &Out) -> String {
    let p = &r.project;
    let dot = o.sym(Sym::Dot);
    let notes = match p.notes_updated {
        Some(t) => format!("notes updated {} ago", age(t, now)),
        None => "no notes yet".into(),
    };
    let mut out = format!(
        "# {} {dot} {}\n\n{} {dot} {} {dot} {notes}\n",
        p.name,
        p.space,
        p.blueprint,
        created_age(p.created, local_date(now))
    );

    let mut section = |title: &str, body: Vec<String>| {
        if !body.is_empty() {
            out.push_str(&format!("\n## {title}\n\n{}\n", body.join("\n")));
        }
    };
    let notes_file = crate::paths::contract(&r.notes_file);
    let notes = |key: &str, lines: &[String]| -> Vec<String> {
        let mut body = Vec::new();
        if let Some(n) = r.earlier.get(key).filter(|n| **n > 0) {
            let s = if *n == 1 { "" } else { "s" };
            body.push(format!("({n} earlier line{s} in {notes_file})"));
        }
        body.extend(lines.iter().cloned());
        body
    };
    section("Status", notes("status", &r.status));
    section("Next steps", notes("next_steps", &r.next_steps));
    section("Handoff", notes("handoff", &r.handoff));
    section(
        "Repos",
        p.repos
            .iter()
            .map(|x| format!("- {}", repo_bullet(x, o)))
            .collect(),
    );
    let mut commits = Vec::new();
    for (repo, subjects) in r.commits.iter().filter(|(_, c)| !c.is_empty()) {
        if !commits.is_empty() {
            commits.push(String::new());
        }
        commits.push(format!("### {repo}\n"));
        commits.extend(subjects.iter().map(|s| format!("- {s}")));
    }
    section("Commits", commits);
    let mut prs: Vec<String> = p
        .repos
        .iter()
        .filter_map(|x| {
            let pr = x.pr.as_ref()?;
            let c = match pr.checks {
                Checks::None => String::new(),
                c => format!(", checks {}", checks_word(c)),
            };
            Some(format!(
                "- {}: PR #{} {}{c} {} {}",
                x.repo,
                pr.number,
                pr_state(pr.state),
                dot,
                pr.url
            ))
        })
        .collect();
    prs.extend(p.issues.iter().map(|i| format!("- issue {i}")));
    section("PRs and issues", prs);
    section("Inbox from this project", r.inbox.clone());
    let next_sym = o.sym(Sym::Next);
    section(
        "Warnings",
        r.warnings
            .iter()
            .map(|w| format!("- {}", w.replace('→', next_sym)))
            .collect(),
    );
    out.push_str(&format!("\n{next_sym} {next}\n"));
    out
}

fn op_name(op: GitOp) -> &'static str {
    match op {
        GitOp::Rebase => "rebase",
        GitOp::Merge => "merge",
        GitOp::CherryPick => "cherry-pick",
    }
}

fn pr_state(s: PrState) -> &'static str {
    match s {
        PrState::Open => "open",
        PrState::Draft => "draft",
        PrState::Merged => "merged",
        PrState::Closed => "closed",
    }
}

fn checks(c: Checks, o: &Out) -> Option<&'static str> {
    match c {
        Checks::Passing => Some(o.sym(Sym::Ok)),
        Checks::Failing => Some(o.sym(Sym::Fail)),
        Checks::Pending => Some("pending"),
        Checks::None => None,
    }
}

fn checks_word(c: Checks) -> &'static str {
    match c {
        Checks::Passing => "passing",
        Checks::Failing => "failing",
        Checks::Pending => "pending",
        Checks::None => "none",
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chrono::NaiveDate;

    use super::*;
    use crate::config::Name;
    use crate::model::Pr;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-03-10T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn repo(name: &str) -> RepoState {
        RepoState {
            repo: n(name),
            path: PathBuf::from(format!("/code/work/fix-login/{name}")),
            present: true,
            branch: Some("ash/fix-login".into()),
            tip: "abc1234".into(),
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

    fn pr(number: u64, state: PrState, checks: Checks) -> Option<Pr> {
        Some(Pr {
            number,
            url: format!("https://github.com/o/web/pull/{number}"),
            state,
            checks,
            head_oid: "abc1234".into(),
        })
    }

    fn summary(repos: Vec<RepoState>) -> ProjectSummary {
        ProjectSummary {
            space: n("artcraft"),
            name: n("fix-login"),
            blueprint: "fix".into(),
            created: NaiveDate::from_ymd_opt(2026, 3, 7).unwrap(),
            touched: now(),
            notes_updated: Some(now() - Duration::hours(3)),
            repos,
            issues: vec![],
            inbox: 0,
            update_paused: None,
            stale: false,
            merged: false,
            assignment: None,
        }
    }

    fn empty(project: ProjectSummary) -> Resume {
        Resume {
            project,
            status: vec![],
            next_steps: vec![],
            handoff: vec![],
            earlier: BTreeMap::new(),
            notes_file: PathBuf::from("/brain/spaces/artcraft/projects/fix-login/notes.md"),
            commits: BTreeMap::new(),
            inbox: vec![],
            warnings: vec![],
        }
    }

    fn full() -> Resume {
        let mut web = repo("web");
        web.ahead = 2;
        web.dirty = 1;
        web.pr = pr(12, PrState::Draft, Checks::Passing);
        let mut api = repo("api");
        api.behind = 3;
        api.op = Some(GitOp::Rebase);
        api.diverged = true;
        api.pr = pr(13, PrState::Open, Checks::Failing);
        let mut docs = repo("docs");
        docs.present = false;
        let mut s = summary(vec![web, api, docs]);
        s.issues = vec!["storytold/effectcraft#301".into()];
        s.update_paused = Some(n("api"));
        let warnings = warnings(&s, now());
        Resume {
            project: s,
            status: vec!["- [2026-03-09] login form posts twice; fix in web".into()],
            next_steps: vec![
                "- [2026-03-09] add a regression test".into(),
                "- [2026-03-10] open PR for api".into(),
            ],
            handoff: vec![],
            earlier: BTreeMap::new(),
            notes_file: PathBuf::from("/brain/spaces/artcraft/projects/fix-login/notes.md"),
            commits: BTreeMap::from([
                ("api".into(), vec!["wip: rebase onto main".into()]),
                ("docs".into(), vec![]),
                (
                    "web".into(),
                    vec!["fix: debounce submit".into(), "test: submit once".into()],
                ),
            ]),
            inbox: vec!["- [2026-03-09] (fix-login) forms must debounce submit".into()],
            warnings,
        }
    }

    #[test]
    fn resume_full_snapshot() {
        let r = full();
        insta::assert_snapshot!(render_resume(
            &r,
            now(),
            "projectash update --continue",
            &Out::default()
        ));
        let ascii = Out {
            ascii: true,
            ..Out::default()
        };
        let a = render_resume(&r, now(), "projectash status", &ascii);
        assert!(a.is_ascii(), "{a}");
        assert!(a.ends_with("-> projectash status\n"), "{a}");
    }

    #[test]
    fn resume_minimal_omits_sections() {
        let r = empty(summary(vec![]));
        let s = render_resume(&r, now(), "projectash add web", &Out::default());
        assert_eq!(
            s,
            "# fix-login · artcraft\n\nfix · created 3d ago · notes updated 3h ago\n\n→ projectash add web\n"
        );
        let mut p = summary(vec![]);
        p.notes_updated = None;
        let s = render_resume(&empty(p), now(), "x", &Out::default());
        assert!(s.contains("· no notes yet\n"), "{s}");
    }

    #[test]
    fn resume_points_at_notes_for_cut_sections() {
        let mut r = empty(summary(vec![]));
        r.status = vec!["- newest".into()];
        r.handoff = vec!["fix-x's present state when forked".into()];
        r.earlier = BTreeMap::from([("status".into(), 41), ("handoff".into(), 1)]);
        let s = render_resume(&r, now(), "projectash status", &Out::default());
        assert!(
            s.contains("## Status\n\n(41 earlier lines in /brain/spaces/artcraft/projects/fix-login/notes.md)\n- newest\n"),
            "{s}"
        );
        assert!(
            s.contains("## Handoff\n\n(1 earlier line in /brain/spaces/artcraft/projects/fix-login/notes.md)\nfix-x's"),
            "{s}"
        );
        assert!(!s.contains("## Next steps"), "{s}");
    }

    #[test]
    fn warnings_cases() {
        assert!(warnings(&summary(vec![repo("web")]), now()).is_empty());

        let mut behind = repo("app");
        behind.behind = 3;
        let mut diverged = repo("api");
        diverged.diverged = true;
        let mut rewritten = repo("lib");
        rewritten.diverged = true;
        rewritten.rewritten = true;
        let mut merged_behind = repo("old");
        merged_behind.behind = 5;
        merged_behind.merged = true;
        let mut missing = repo("gone");
        missing.present = false;
        missing.behind = 9;
        let mut s = summary(vec![behind, diverged, rewritten, merged_behind, missing]);
        s.update_paused = Some(n("app"));
        s.notes_updated = Some(now() - Duration::days(9));
        assert_eq!(
            warnings(&s, now()),
            vec![
                "update paused in app → projectash update --continue",
                "app is 3 behind main → projectash update",
                "api has diverged from origin/ash/fix-login → reconcile it, then projectash push",
                "lib was rewritten by update → projectash push",
                "notes not updated in 9d → projectash note \"…\"",
            ]
        );

        // No notes: age counts from creation.
        let mut s = summary(vec![]);
        s.notes_updated = None;
        assert!(warnings(&s, now()).is_empty());
        s.created = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        assert_eq!(
            warnings(&s, now()),
            vec!["notes not updated in 9d → projectash note \"…\""]
        );
    }

    #[test]
    fn repo_bullet_cases() {
        let o = Out::default();
        let mut r = repo("app");
        r.branch = Some("fix-x".into());
        r.ahead = 2;
        r.pr = pr(12, PrState::Draft, Checks::Passing);
        assert_eq!(
            repo_bullet(&r, &o),
            "app: branch fix-x, ↑2 ↓0 vs main, clean, PR #12 draft ✓"
        );

        let mut r = repo("app");
        r.branch = None;
        r.behind = 4;
        r.dirty = 3;
        r.op = Some(GitOp::CherryPick);
        r.diverged = true;
        r.merged = true;
        r.pr = pr(7, PrState::Merged, Checks::None);
        assert_eq!(
            repo_bullet(&r, &o),
            "app: detached at abc1234, ↑0 ↓4 vs main, 3 dirty, cherry-pick in progress, diverged, merged, PR #7 merged"
        );

        let mut r = repo("app");
        r.pr = pr(9, PrState::Open, Checks::Failing);
        let ascii = Out {
            ascii: true,
            ..Out::default()
        };
        assert_eq!(
            repo_bullet(&r, &ascii),
            "app: branch ash/fix-login, +0 -0 vs main, clean, PR #9 open x"
        );
        r.pr = pr(9, PrState::Open, Checks::Pending);
        assert!(repo_bullet(&r, &o).ends_with("PR #9 open pending"));

        let mut r = repo("app");
        r.present = false;
        assert_eq!(repo_bullet(&r, &o), "app: missing");
    }

    #[test]
    fn resume_json_shape() {
        insta::assert_snapshot!(serde_json::to_string_pretty(&full()).unwrap());
    }
}
