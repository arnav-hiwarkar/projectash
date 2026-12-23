//! Pure renderer and next-command rule for `projectash board` (SPEC §11.4).

use chrono::{DateTime, Utc};

use crate::model::{
    Assignment, Board, BrainHealth, DepState, Overlap, PrState, ProjectSummary, SpaceSummary,
};
use crate::out::{self, Out, Sym, Tone};
use crate::paths;
use crate::views::fmt::age;

const NAME_MAX: usize = 22;

/// One board: a line per space, an indented row per project (aligned across the board), then the brain line.
pub fn render_board(b: &Board, now: DateTime<Utc>, o: &Out) -> Vec<String> {
    let space_rows: Vec<Vec<String>> = b.spaces.iter().map(|s| space_row(s, now)).collect();
    let space_lines = out::table(&space_rows);

    let project_rows: Vec<Vec<String>> = b
        .spaces
        .iter()
        .flat_map(|s| s.projects.iter().map(|p| project_row(p, now, o)))
        .collect();
    let mut project_lines = out::table(&project_rows).into_iter();

    let mut lines = Vec::new();
    for (s, line) in b.spaces.iter().zip(space_lines) {
        lines.push(line);
        for p in &s.projects {
            if let Some(l) = project_lines.next() {
                lines.push(format!("  {l}"));
            }
            if let Some(a) = &p.assignment {
                lines.extend(
                    assignment_lines(a)
                        .into_iter()
                        .map(|(tone, l)| format!("      {}", o.paint(tone, &l))),
                );
            }
        }
        lines.extend(
            s.overlaps
                .iter()
                .map(|x| format!("  {}", o.paint(Tone::Warn, &overlap_line(x)))),
        );
    }
    if !lines.is_empty() {
        lines.push(String::new());
    }
    lines.push(brain_line(&b.brain, now, o));
    lines
}

/// `board --all`: one block per instance, headed by its name, blank line between blocks.
pub fn render_boards(bs: &[Board], now: DateTime<Utc>, o: &Out) -> Vec<String> {
    let mut lines = Vec::new();
    for (i, b) in bs.iter().enumerate() {
        if i > 0 {
            lines.push(String::new());
        }
        lines.push(b.instance.to_string());
        lines.extend(
            render_board(b, now, o)
                .into_iter()
                .map(|l| if l.is_empty() { l } else { format!("  {l}") }),
        );
    }
    lines
}

/// The `→` command for a board, in priority order (M6.md §2). Project commands name their space with
/// `-s`; with `many_instances` (`board --all` showing more than one) every command also names `-i`.
pub fn next_for_board(b: &Board, many_instances: bool) -> String {
    let inst = if many_instances {
        format!(" -i {}", b.instance)
    } else {
        String::new()
    };
    let h = &b.brain;
    if h.inbox > 0 || h.import_batches > 0 || !h.over_budget.is_empty() {
        return format!("projectash triage{inst}");
    }
    let projects = || {
        b.spaces
            .iter()
            .flat_map(|s| s.projects.iter().map(move |p| (s, p)))
    };
    if let Some((s, p)) = projects().find(|(_, p)| p.merged) {
        return format!("projectash done {} -s {}{inst}", p.name, s.name);
    }
    if h.unpushed > 0 {
        return format!("projectash save{inst}");
    }
    match projects().max_by_key(|(_, p)| p.touched) {
        Some((s, p)) => format!("projectash open {} -s {}{inst}", p.name, s.name),
        None => "projectash new NAME REPO".into(),
    }
}

/// A project's assignment under its board row: owner, paths and dependencies; acceptance; optional
/// host/job/verification/effort metadata and checks; then one line per problem in its notes. Shared
/// with the TUI's detail pane. Older notes without the optional fields render exactly as before.
pub fn assignment_lines(a: &Assignment) -> Vec<(Tone, String)> {
    let mut out = Vec::new();
    let mut head = Vec::new();
    if let Some(o) = &a.owner {
        head.push(format!("owner {o}"));
    }
    if !a.paths.is_empty() {
        let paths: Vec<String> = a.paths.iter().map(ToString::to_string).collect();
        head.push(paths.join(", "));
    }
    if !a.depends_on.is_empty() {
        let deps: Vec<String> = a
            .depends_on
            .iter()
            .map(|d| match d.state {
                DepState::Open => d.project.to_string(),
                DepState::Done => format!("{} (done)", d.project),
                DepState::Missing => format!("{} (missing)", d.project),
            })
            .collect();
        head.push(format!("after {}", deps.join(", ")));
    }
    if !head.is_empty() {
        let missing = a.depends_on.iter().any(|d| d.state == DepState::Missing);
        let tone = if missing { Tone::Warn } else { Tone::Dim };
        out.push((tone, head.join(" · ")));
    }
    if !a.acceptance.is_empty() {
        out.push((Tone::Dim, format!("accept: {}", a.acceptance.join("; "))));
    }
    let mut meta = Vec::new();
    if let Some(host) = &a.host {
        meta.push(format!("host {host}"));
    }
    if let Some(job) = &a.job_id {
        meta.push(format!("job {job}"));
    }
    if let Some(rev) = &a.last_verified_revision {
        meta.push(format!("verified {rev}"));
    }
    if let Some(outcome) = &a.outcome {
        meta.push(format!("outcome {outcome}"));
    }
    if let Some(effort) = &a.effort {
        meta.push(format!("effort {effort}"));
    }
    if let Some(retry) = &a.retry {
        meta.push(format!("retry {retry}"));
    }
    if !meta.is_empty() {
        out.push((Tone::Dim, meta.join(" · ")));
    }
    if !a.checks.is_empty() {
        out.push((Tone::Dim, format!("checks: {}", a.checks.join("; "))));
    }
    out.extend(
        a.problems
            .iter()
            .map(|p| (Tone::Warn, format!("notes.md ## Assignment: {p}"))),
    );
    out
}

/// `overlap in effectcraft: a (src/encode) and b (src/encode/vt.rs)`; the whole repo is `(all)`.
pub fn overlap_line(x: &Overlap) -> String {
    let side = |c: &crate::model::Claim| {
        let path = if c.path.is_empty() { "all" } else { &c.path };
        format!("{} ({path})", c.project)
    };
    format!("overlap in {}: {} and {}", x.repo, side(&x.a), side(&x.b))
}

fn space_row(s: &SpaceSummary, now: DateTime<Utc>) -> Vec<String> {
    let synced = match s.synced {
        Some(t) => format!("synced {} ago", age(t, now)),
        None => "never synced".into(),
    };
    vec![
        s.name.to_string(),
        paths::contract(&s.root),
        synced,
        plural(s.repos, "repo", "repos"),
    ]
}

fn project_row(p: &ProjectSummary, now: DateTime<Utc>, o: &Out) -> Vec<String> {
    let (state, pr, tail) = if p.merged {
        let s = format!("{} merged", o.sym(Sym::Ok));
        let tail = format!("{} done", o.sym(Sym::Next));
        (
            o.paint(Tone::Ok, &s),
            String::new(),
            o.paint(Tone::Dim, &tail),
        )
    } else if p.stale {
        (o.paint(Tone::Dim, "stale"), String::new(), String::new())
    } else {
        (work_state(p, o), pr_summary(p, o), String::new())
    };
    vec![
        truncate(&p.name, o),
        p.blueprint.clone(),
        state,
        pr,
        age(p.touched, now),
        tail,
    ]
}

/// `↑8  ● 1`, `↑2  clean`, or `clean`.
fn work_state(p: &ProjectSummary, o: &Out) -> String {
    let ahead: u32 = p.repos.iter().map(|r| r.ahead).sum();
    let dirty: u32 = p.repos.iter().map(|r| r.dirty).sum();
    let mut parts = Vec::new();
    if ahead > 0 {
        parts.push(format!("{}{ahead}", o.sym(Sym::Ahead)));
    }
    if dirty > 0 {
        parts.push(o.paint(Tone::Warn, &format!("{} {dirty}", o.sym(Sym::Dirty))));
    } else {
        parts.push("clean".into());
    }
    parts.join("  ")
}

/// `PR 1 open · 1 draft`, or empty when no repo has an open or draft PR.
fn pr_summary(p: &ProjectSummary, o: &Out) -> String {
    let count = |st: PrState| {
        p.repos
            .iter()
            .filter(|r| r.pr.as_ref().is_some_and(|pr| pr.state == st))
            .count()
    };
    let parts: Vec<String> = [
        (count(PrState::Open), "open"),
        (count(PrState::Draft), "draft"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, w)| format!("{n} {w}"))
    .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("PR {}", parts.join(&format!(" {} ", o.sym(Sym::Dot))))
    }
}

fn brain_line(h: &BrainHealth, now: DateTime<Utc>, o: &Out) -> String {
    let mut parts = Vec::new();
    if h.inbox > 0 {
        let mut s = format!("inbox {}", h.inbox);
        if let Some(d) = h.inbox_oldest {
            let days = (now.date_naive() - d).num_days().max(0);
            s.push_str(&format!(" (oldest {days}d)"));
        }
        parts.push(s);
    }
    if h.import_batches > 0 {
        parts.push(plural(h.import_batches, "import batch", "import batches"));
    }
    if !h.over_budget.is_empty() {
        let n = u32::try_from(h.over_budget.len()).unwrap_or(u32::MAX);
        parts.push(format!("{} over budget", plural(n, "file", "files")));
    }
    if h.unpushed > 0 {
        parts.push(format!(
            "{} unpushed",
            plural(h.unpushed, "commit", "commits")
        ));
    }
    let body = if parts.is_empty() {
        o.paint(Tone::Ok, "ok")
    } else {
        o.paint(Tone::Warn, &parts.join(&format!(" {} ", o.sym(Sym::Dot))))
    };
    format!("brain {}: {body}", paths::contract(&h.root))
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Names over 22 chars become their first 21 chars plus `…` (`~` with ASCII output).
fn truncate(name: &str, o: &Out) -> String {
    if name.chars().count() <= NAME_MAX {
        return name.to_string();
    }
    let head: String = name.chars().take(NAME_MAX - 1).collect();
    format!("{head}{}", if o.ascii { "~" } else { "…" })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chrono::{Duration, NaiveDate};

    use super::*;
    use crate::config::Name;
    use crate::model::assignment::{AssignedPath, Dependency};
    use crate::model::{Checks, Claim, Pr, RepoState};

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-03-10T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn repo(ahead: u32, dirty: u32, pr: Option<PrState>) -> RepoState {
        RepoState {
            repo: n("web"),
            path: PathBuf::from("/srv/work/x/web"),
            present: true,
            branch: Some("ash/x".into()),
            tip: "abc1234".into(),
            base: "main".into(),
            ahead,
            behind: 0,
            unpushed: None,
            local_only: 0,
            in_review_ref: false,
            dirty,
            blockers: Vec::new(),
            diverged: false,
            rewritten: false,
            merged: false,
            op: None,
            pr: pr.map(|state| Pr {
                number: 1,
                url: "https://github.com/o/web/pull/1".into(),
                state,
                checks: Checks::None,
                head_oid: "abc1234".into(),
            }),
        }
    }

    fn project(
        space: &str,
        name: &str,
        bp: &str,
        days: i64,
        repos: Vec<RepoState>,
    ) -> ProjectSummary {
        ProjectSummary {
            space: n(space),
            name: n(name),
            blueprint: bp.into(),
            created: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            touched: now() - Duration::days(days),
            notes_updated: None,
            repos,
            issues: vec![],
            inbox: 0,
            update_paused: None,
            stale: false,
            merged: false,
            assignment: None,
        }
    }

    fn healthy() -> BrainHealth {
        BrainHealth {
            root: PathBuf::from("/srv/projectash"),
            inbox: 0,
            inbox_oldest: None,
            import_batches: 0,
            over_budget: vec![],
            unpushed: 0,
        }
    }

    fn sample() -> Board {
        let mut merged = project(
            "artcraft",
            "blur-edge",
            "fix",
            2,
            vec![repo(1, 0, Some(PrState::Merged))],
        );
        merged.merged = true;
        let mut stale = project(
            "artcraft",
            "review-effectcraft-412",
            "review",
            21,
            vec![repo(0, 0, None)],
        );
        stale.stale = true;
        stale.assignment = Some(Assignment {
            owner: Some("reviewer".into()),
            paths: vec![AssignedPath {
                repo: n("effectcraft"),
                path: String::new(),
            }],
            ..Assignment::default()
        });
        let mut hw = project(
            "artcraft",
            "hardware-encoding",
            "feature",
            1,
            vec![
                repo(3, 0, Some(PrState::Open)),
                repo(5, 1, Some(PrState::Draft)),
            ],
        );
        hw.assignment = Some(Assignment {
            owner: Some("ash".into()),
            paths: vec![
                AssignedPath {
                    repo: n("effectcraft"),
                    path: "src/encode".into(),
                },
                AssignedPath {
                    repo: n("craft-libs"),
                    path: "kernels".into(),
                },
            ],
            depends_on: vec![
                Dependency {
                    project: n("blur-edge"),
                    state: DepState::Open,
                },
                Dependency {
                    project: n("old-work"),
                    state: DepState::Done,
                },
            ],
            acceptance: vec!["cargo test -p effectcraft".into(), "VT smoke test".into()],
            problems: vec![
                "unknown field \"Reviewer\": use Owner, Paths, Depends on, Acceptance, Host, Job ID, Last verified revision, Outcome, Checks, Effort or Retry".into(),
            ],
            ..Assignment::default()
        });
        Board {
            instance: n("main"),
            spaces: vec![
                SpaceSummary {
                    name: n("artcraft"),
                    root: PathBuf::from("/srv/Projects/artCraft"),
                    synced: Some(now() - Duration::minutes(12)),
                    repos: 8,
                    projects: vec![hw, merged, stale],
                    overlaps: vec![Overlap {
                        repo: n("effectcraft"),
                        a: Claim {
                            project: n("hardware-encoding"),
                            path: "src/encode".into(),
                        },
                        b: Claim {
                            project: n("review-effectcraft-412"),
                            path: String::new(),
                        },
                    }],
                },
                SpaceSummary {
                    name: n("personal"),
                    root: PathBuf::from("/srv/Projects/personal"),
                    synced: Some(now() - Duration::hours(3)),
                    repos: 2,
                    projects: vec![project(
                        "personal",
                        "site-redesign",
                        "feature",
                        4,
                        vec![repo(2, 0, None)],
                    )],
                    overlaps: vec![],
                },
            ],
            brain: BrainHealth {
                inbox: 7,
                inbox_oldest: NaiveDate::from_ymd_opt(2026, 3, 1),
                import_batches: 1,
                over_budget: vec![PathBuf::from("a.md"), PathBuf::from("b.md")],
                unpushed: 3,
                ..healthy()
            },
        }
    }

    #[test]
    fn board_snapshot() {
        insta::assert_snapshot!(render_board(&sample(), now(), &Out::default()).join("\n"));
    }

    #[test]
    fn assignment_metadata_lines() {
        let a = Assignment {
            owner: Some("ash".into()),
            host: Some("workstation-a".into()),
            job_id: Some("job-42".into()),
            last_verified_revision: Some("abc1234".into()),
            outcome: Some("passed".into()),
            checks: vec!["cargo test -p effectcraft".into(), "clippy clean".into()],
            effort: Some("medium".into()),
            retry: Some("1".into()),
            ..Assignment::default()
        };
        assert_eq!(
            assignment_lines(&a),
            vec![
                (Tone::Dim, "owner ash".into()),
                (
                    Tone::Dim,
                    "host workstation-a · job job-42 · verified abc1234 · outcome passed · effort medium · retry 1".into()
                ),
                (
                    Tone::Dim,
                    "checks: cargo test -p effectcraft; clippy clean".into()
                ),
            ]
        );
    }

    #[test]
    fn assignment_without_new_fields_is_unchanged() {
        let a = Assignment {
            owner: Some("ash".into()),
            paths: vec![AssignedPath {
                repo: n("effectcraft"),
                path: "src/encode".into(),
            }],
            depends_on: vec![Dependency {
                project: n("blur-edge"),
                state: DepState::Open,
            }],
            acceptance: vec!["tests pass".into()],
            ..Assignment::default()
        };
        assert_eq!(
            assignment_lines(&a),
            vec![
                (
                    Tone::Dim,
                    "owner ash · effectcraft:src/encode · after blur-edge".into()
                ),
                (Tone::Dim, "accept: tests pass".into()),
            ]
        );
    }

    #[test]
    fn board_never_synced() {
        let mut b = sample();
        b.spaces[1].synced = None;
        let lines = render_board(&b, now(), &Out::default());
        let personal = lines.iter().find(|l| l.starts_with("personal")).unwrap();
        assert!(personal.contains("never synced"), "{personal}");
        assert!(!personal.contains("ago"), "{personal}");
    }

    type Case = (fn(&mut BrainHealth), &'static str);

    #[test]
    fn brain_line_parts() {
        let o = Out::default();
        let cases: [Case; 5] = [
            (|_| {}, "ok"),
            (
                |h| {
                    h.inbox = 7;
                    h.inbox_oldest = NaiveDate::from_ymd_opt(2026, 3, 1);
                },
                "inbox 7 (oldest 9d)",
            ),
            (|h| h.import_batches = 1, "1 import batch"),
            (
                |h| h.over_budget = vec![PathBuf::from("a"), PathBuf::from("b")],
                "2 files over budget",
            ),
            (|h| h.unpushed = 1, "1 commit unpushed"),
        ];
        for (set, want) in cases {
            let mut h = healthy();
            set(&mut h);
            assert_eq!(
                brain_line(&h, now(), &o),
                format!("brain /srv/projectash: {want}")
            );
        }
    }

    #[test]
    fn long_name_truncated() {
        let o = Out::default();
        assert_eq!(
            truncate("review-effectcraft-412", &o),
            "review-effectcraft-412"
        );
        assert_eq!(
            truncate("review-effectcraft-4123", &o),
            "review-effectcraft-41…"
        );
        let ascii = Out {
            ascii: true,
            ..Out::default()
        };
        assert_eq!(
            truncate("review-effectcraft-4123", &ascii),
            "review-effectcraft-41~"
        );
    }

    #[test]
    fn boards_all_headers() {
        let a = sample();
        let mut b = sample();
        b.instance = n("work");
        b.spaces.clear();
        b.brain = healthy();
        let lines = render_boards(&[a, b], now(), &Out::default());
        assert_eq!(lines[0], "main");
        let work = lines.iter().position(|l| l == "work").unwrap();
        assert_eq!(lines[work - 1], "");
        assert_eq!(lines[work + 1], "  brain /srv/projectash: ok");
        assert_eq!(lines.len(), work + 2);
    }

    #[test]
    fn next_for_board_priority_table() {
        let full = sample();
        assert_eq!(next_for_board(&full, false), "projectash triage");
        assert_eq!(next_for_board(&full, true), "projectash triage -i main");

        let mut b = full.clone();
        b.brain.inbox = 0;
        assert_eq!(
            next_for_board(&b, false),
            "projectash triage",
            "imports and budget still count"
        );
        b.brain.import_batches = 0;
        assert_eq!(
            next_for_board(&b, false),
            "projectash triage",
            "over budget still counts"
        );
        b.brain.over_budget.clear();
        assert_eq!(
            next_for_board(&b, false),
            "projectash done blur-edge -s artcraft"
        );
        assert_eq!(
            next_for_board(&b, true),
            "projectash done blur-edge -s artcraft -i main"
        );

        b.spaces[0].projects.retain(|p| !p.merged);
        assert_eq!(next_for_board(&b, false), "projectash save");
        assert_eq!(next_for_board(&b, true), "projectash save -i main");

        b.brain.unpushed = 0;
        assert_eq!(
            next_for_board(&b, false),
            "projectash open hardware-encoding -s artcraft"
        );
        b.spaces[1].projects[0].touched = now();
        assert_eq!(
            next_for_board(&b, true),
            "projectash open site-redesign -s personal -i main"
        );

        for s in &mut b.spaces {
            s.projects.clear();
        }
        assert_eq!(next_for_board(&b, false), "projectash new NAME REPO");
    }
}
