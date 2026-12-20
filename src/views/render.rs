//! Pure renderers for `status` and `ls` plus their `→ next` rules (SPEC §11.2–11.3, M2b.md §2–3).
//! They take gathered model data and return lines; callers print them and then `Out::next`.

use chrono::{DateTime, Utc};

use crate::model::{Checks, GitOp, Overview, PrState, ProjectSummary, RepoState};
use crate::out::{Out, Sym, Tone, table};
use crate::views::fmt::{age, created_age, local_date};

fn op_name(op: GitOp) -> &'static str {
    match op {
        GitOp::Rebase => "rebase",
        GitOp::Merge => "merge",
        GitOp::CherryPick => "cherry-pick",
    }
}

/// Lines for `status`: header, blank, repo table, then the inbox/issues footer when there is one.
pub fn render_status(s: &ProjectSummary, now: DateTime<Utc>, o: &Out) -> Vec<String> {
    let dot = format!(" {} ", o.sym(Sym::Dot));
    let mut head = vec![
        s.name.to_string(),
        s.space.to_string(),
        s.blueprint.clone(),
        created_age(s.created, local_date(now)),
    ];
    if let Some(n) = s.notes_updated {
        head.push(o.paint(Tone::Dim, &format!("notes updated {} ago", age(n, now))));
    }
    let mut lines = vec![head.join(&dot), String::new()];

    let one_base = s
        .repos
        .first()
        .filter(|f| s.repos.iter().all(|r| r.base == f.base))
        .map(|f| f.base.clone());
    let behind_head = format!(
        "{}{}",
        o.sym(Sym::Behind),
        one_base.as_deref().unwrap_or("base")
    );
    let mut rows = vec![vec![
        "repo".to_string(),
        "branch".into(),
        o.sym(Sym::Ahead).into(),
        behind_head,
        "local".into(),
        "PR".into(),
    ]];
    for r in &s.repos {
        let behind = if one_base.is_some() {
            r.behind.to_string()
        } else {
            format!("{} {}", r.behind, r.base)
        };
        let mut row = vec![
            r.repo.to_string(),
            r.branch.clone().unwrap_or_else(|| "(detached)".into()),
            ahead_cell(r, o),
            if r.behind > 0 {
                o.paint(Tone::Warn, &behind)
            } else {
                behind
            },
            local_cell(r, o),
        ];
        row.extend(pr_cells(r, o));
        rows.push(row);
    }
    lines.extend(table(&rows).into_iter().map(|l| format!(" {l}")));

    let mut foot = Vec::new();
    if s.inbox > 0 {
        foot.push(format!("inbox: {} from this project", s.inbox));
    }
    if !s.issues.is_empty() {
        foot.push(format!("issues: {}", s.issues.join(", ")));
    }
    if !foot.is_empty() {
        lines.push(String::new());
        lines.push(format!(" {}", foot.join(&dot)));
    }
    lines
}

/// `3`, or `3 ⇅` when the branch and its remote branch have both moved (needs reconciling).
fn ahead_cell(r: &RepoState, o: &Out) -> String {
    if r.diverged {
        o.paint(Tone::Warn, &format!("{} {}", r.ahead, o.sym(Sym::Diverged)))
    } else {
        r.ahead.to_string()
    }
}

fn local_cell(r: &RepoState, o: &Out) -> String {
    if !r.present {
        o.paint(Tone::Bad, "missing")
    } else if let Some(op) = r.op {
        o.paint(Tone::Bad, &format!("{} in progress", op_name(op)))
    } else if r.dirty > 0 {
        o.paint(Tone::Warn, &format!("{} {}", o.sym(Sym::Dirty), r.dirty))
    } else {
        "clean".into()
    }
}

/// `#88`, `open`, `✓ checks` as three cells so they align across rows; `—` alone when there is no PR.
fn pr_cells(r: &RepoState, o: &Out) -> Vec<String> {
    let Some(pr) = &r.pr else {
        return vec![o.paint(Tone::Dim, o.sym(Sym::Dash))];
    };
    let state = match pr.state {
        PrState::Open => "open".to_string(),
        PrState::Draft => "draft".into(),
        PrState::Merged => o.paint(Tone::Ok, "merged"),
        PrState::Closed => o.paint(Tone::Dim, "closed"),
    };
    let mut cells = vec![format!("#{}", pr.number), state];
    match pr.checks {
        Checks::Passing => cells.push(o.paint(Tone::Ok, &format!("{} checks", o.sym(Sym::Ok)))),
        Checks::Failing => cells.push(o.paint(Tone::Bad, &format!("{} checks", o.sym(Sym::Fail)))),
        Checks::Pending => {
            let dots = if o.ascii { "..." } else { "…" };
            cells.push(o.paint(Tone::Warn, &format!("{dots} checks")))
        }
        Checks::None => {}
    }
    cells
}

/// The one next command for `status` (M2b.md §2), without the `→`.
pub fn next_for(s: &ProjectSummary) -> String {
    let p = &s.name;
    if s.update_paused.is_some() {
        return "projectash update --continue".into();
    }
    if s.repos.iter().any(|r| !r.present) {
        return format!("projectash open {p}");
    }
    if let Some((r, op)) = s.repos.iter().find_map(|r| r.op.map(|op| (r, op))) {
        return format!(
            "finish the {} in {}, then: projectash status",
            op_name(op),
            r.repo
        );
    }
    if s.merged {
        return format!("projectash done {p}");
    }
    if let Some(r) = s.repos.iter().find(|r| r.behind > 0) {
        return format!(
            "{} is {} behind {}: projectash update",
            r.repo, r.behind, r.base
        );
    }
    // update rewrote it and recorded the lease: push force-pushes it with that lease.
    if let Some(r) = s.repos.iter().find(|r| r.rewritten) {
        return format!("{} was rewritten by update: projectash push", r.repo);
    }
    // A diverged or detached repo needs a person first: a plain push would refuse or push nothing.
    if let Some(r) = s.repos.iter().find(|r| r.diverged) {
        return format!(
            "{} has diverged from origin/{}: reconcile it, then projectash push",
            r.repo,
            r.branch.as_deref().unwrap_or_default()
        );
    }
    let on_branch = |r: &&RepoState| r.present && r.branch.is_some();
    if let Some(r) = s
        .repos
        .iter()
        .find(|r| r.present && r.branch.is_none() && r.local_only > 0)
    {
        return format!(
            "{} has commits on a detached HEAD: switch it to a branch, then projectash status",
            r.repo
        );
    }
    if s.repos
        .iter()
        .filter(on_branch)
        .any(|r| r.unpushed.map_or(r.ahead > 0, |n| n > 0))
    {
        return "projectash push".into();
    }
    if s.repos
        .iter()
        .filter(on_branch)
        .any(|r| r.ahead > 0 && r.pr.is_none())
    {
        return "projectash pr".into();
    }
    "projectash resume".into()
}

/// Lines for `status`/`resume` inside `work/main`: it is the read-only overview, not a project.
pub fn render_overview(ov: &Overview, o: &Out) -> Vec<String> {
    let dot = format!(" {} ", o.sym(Sym::Dot));
    let mut lines = vec![
        ["main", &*ov.space, "overview (read-only, not a project)"].join(&dot),
        String::new(),
    ];
    let mut rows = vec![vec![
        "repo".to_string(),
        "at".into(),
        o.sym(Sym::Behind).into(),
        "local".into(),
    ]];
    for r in &ov.repos {
        let local = if !r.present {
            o.paint(Tone::Bad, "missing")
        } else if r.dirty > 0 {
            o.paint(Tone::Warn, &format!("{} {}", o.sym(Sym::Dirty), r.dirty))
        } else {
            "clean".into()
        };
        let behind = r.behind.to_string();
        rows.push(vec![
            r.repo.to_string(),
            format!("origin/{}", r.base),
            if r.behind > 0 {
                o.paint(Tone::Warn, &behind)
            } else {
                behind
            },
            local,
        ]);
    }
    lines.extend(table(&rows).into_iter().map(|l| format!(" {l}")));
    lines
}

/// The overview's next command: refresh it when a repo is behind or missing, else the space's board.
pub fn next_for_overview(ov: &Overview) -> String {
    if ov.repos.iter().any(|r| r.behind > 0 || !r.present) {
        "projectash main".into()
    } else {
        "projectash board".into()
    }
}

/// `resume`'s next command: `status`'s, except that it never points back at `resume`; with nothing
/// pending it is `projectash status`.
pub fn next_for_resume(s: &ProjectSummary) -> String {
    match next_for(s) {
        n if n == "projectash resume" => "projectash status".into(),
        n => n,
    }
}

/// Lines for `ls`: a header and one row per project, in the order given. Empty when there are none.
pub fn render_ls(ps: &[ProjectSummary], now: DateTime<Utc>, o: &Out) -> Vec<String> {
    if ps.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![vec![
        "project".to_string(),
        "blueprint".into(),
        "repos".into(),
        o.sym(Sym::Ahead).into(),
        "local".into(),
        "PRs".into(),
        "touched".into(),
    ]];
    for p in ps {
        let ahead: u32 = p.repos.iter().map(|r| r.ahead).sum();
        let dirty: u32 = p.repos.iter().map(|r| r.dirty).sum();
        let local = if dirty > 0 {
            o.paint(Tone::Warn, &format!("{} {dirty}", o.sym(Sym::Dirty)))
        } else {
            "clean".into()
        };
        let trail = if p.merged {
            o.paint(Tone::Ok, &format!("{} done", o.sym(Sym::Next)))
        } else if p.stale {
            o.paint(Tone::Dim, "stale")
        } else {
            String::new()
        };
        rows.push(vec![
            p.name.to_string(),
            p.blueprint.clone(),
            p.repos.len().to_string(),
            ahead.to_string(),
            local,
            prs_cell(p, o),
            age(p.touched, now),
            trail,
        ]);
    }
    table(&rows).into_iter().map(|l| format!(" {l}")).collect()
}

/// `1 open 1 dr`, `✓ merged`, `no changes` (no PR and no commits beyond base: SPEC §7.7 never calls
/// that merged), or `—`.
fn prs_cell(p: &ProjectSummary, o: &Out) -> String {
    if p.merged {
        return o.paint(Tone::Ok, &format!("{} merged", o.sym(Sym::Ok)));
    }
    let nothing = |r: &RepoState| r.pr.is_none() && r.ahead == 0 && !r.tip.is_empty();
    if !p.repos.is_empty() && p.repos.iter().filter(|r| r.present).all(nothing) {
        return o.paint(Tone::Dim, "no changes");
    }
    let count = |st: PrState| {
        p.repos
            .iter()
            .filter(|r| r.pr.as_ref().is_some_and(|pr| pr.state == st))
            .count()
    };
    let parts: Vec<String> = [
        (count(PrState::Open), "open"),
        (count(PrState::Draft), "dr"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, w)| format!("{n} {w}"))
    .collect();
    if parts.is_empty() {
        o.paint(Tone::Dim, o.sym(Sym::Dash))
    } else {
        parts.join(" ")
    }
}

/// The one next command for `ls` (M2b.md §3), without the `→`.
pub fn next_for_ls(ps: &[ProjectSummary]) -> String {
    if let Some(p) = ps.iter().find(|p| p.merged) {
        return format!("projectash done {}", p.name);
    }
    match ps.iter().max_by_key(|p| p.touched) {
        Some(p) => format!("projectash open {}", p.name),
        None => "projectash new NAME REPO".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chrono::{Duration, NaiveDate};

    use super::*;
    use crate::config::Name;
    use crate::model::Pr;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-03-07T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn repo(name: &str) -> RepoState {
        RepoState {
            repo: n(name),
            path: PathBuf::from(format!("/code/work/fix-x/{name}")),
            present: true,
            branch: Some("ash/fix-x".into()),
            tip: "abc1234".into(),
            base: "main".into(),
            ahead: 0,
            behind: 0,
            unpushed: Some(0),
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
            url: format!("https://github.com/o/r/pull/{number}"),
            state,
            checks,
            head_oid: "abc1234".into(),
        })
    }

    fn project(name: &str, repos: Vec<RepoState>) -> ProjectSummary {
        ProjectSummary {
            space: n("demo"),
            name: n(name),
            blueprint: "fix".into(),
            created: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
            touched: now() - Duration::hours(3),
            notes_updated: Some(now() - Duration::days(1)),
            repos,
            issues: vec![],
            inbox: 0,
            update_paused: None,
            stale: false,
            merged: false,
            assignment: None,
        }
    }

    fn text(lines: Vec<String>) -> String {
        lines.join("\n")
    }

    #[test]
    fn status_clean_snapshot() {
        let s = project("fix-x", vec![repo("web"), repo("api")]);
        insta::assert_snapshot!(text(render_status(&s, now(), &Out::default())));
    }

    #[test]
    fn status_ahead_behind_dirty_snapshot() {
        let mut a = repo("craft-libs");
        a.ahead = 3;
        a.pr = pr(88, PrState::Open, Checks::Passing);
        let mut b = repo("effectcraft");
        b.ahead = 5;
        b.behind = 12;
        b.dirty = 2;
        b.pr = pr(412, PrState::Draft, Checks::Failing);
        let mut c = repo("filmcraft");
        c.behind = 4;
        let mut s = project("fix-x", vec![a, b, c]);
        s.inbox = 2;
        s.issues = vec!["storytold/effectcraft#301 open".into(), "ENG-7".into()];
        insta::assert_snapshot!(text(render_status(&s, now(), &Out::default())));
    }

    #[test]
    fn status_mixed_bases() {
        let mut b = repo("api");
        b.base = "develop".into();
        b.behind = 2;
        let s = project("fix-x", vec![repo("web"), b]);
        let out = render_status(&s, now(), &Out::default());
        assert!(out[2].contains("↓base"), "{}", out[2]);
        assert!(out[3].contains("0 main"), "{}", out[3]);
        assert!(out[4].contains("2 develop"), "{}", out[4]);
    }

    #[test]
    fn status_missing_and_rebase() {
        let mut a = repo("web");
        a.present = false;
        let mut b = repo("api");
        b.op = Some(GitOp::Rebase);
        b.dirty = 3;
        let mut c = repo("lib");
        c.op = Some(GitOp::CherryPick);
        c.branch = None;
        let s = project("fix-x", vec![a, b, c]);
        insta::assert_snapshot!(text(render_status(&s, now(), &Out::default())));
    }

    #[test]
    fn status_pr_cells() {
        let o = Out::default();
        let cell = |p| {
            let mut r = repo("web");
            r.pr = p;
            pr_cells(&r, &o).join("  ")
        };
        assert_eq!(
            cell(pr(88, PrState::Open, Checks::Passing)),
            "#88  open  ✓ checks"
        );
        assert_eq!(
            cell(pr(9, PrState::Draft, Checks::Pending)),
            "#9  draft  … checks"
        );
        assert_eq!(
            cell(pr(7, PrState::Open, Checks::Failing)),
            "#7  open  ✗ checks"
        );
        assert_eq!(cell(pr(5, PrState::Merged, Checks::None)), "#5  merged");
        assert_eq!(cell(None), "—");
    }

    #[test]
    fn status_shows_diverged() {
        let mut a = repo("web");
        a.ahead = 2;
        a.unpushed = Some(1);
        a.diverged = true;
        let s = project("fix-x", vec![a]);
        let out = render_status(&s, now(), &Out::default());
        assert!(out[3].contains(" 2 ⇅ "), "{}", out[3]);
        let ascii = Out {
            ascii: true,
            ..Default::default()
        };
        let out = render_status(&s, now(), &ascii);
        assert!(out[3].contains(" 2 ! "), "{}", out[3]);
    }

    #[test]
    fn status_ascii_snapshot() {
        let mut a = repo("web");
        a.ahead = 1;
        a.dirty = 1;
        a.pr = pr(3, PrState::Open, Checks::Passing);
        let mut s = project("fix-x", vec![a, repo("api")]);
        s.inbox = 1;
        let o = Out {
            ascii: true,
            ..Default::default()
        };
        insta::assert_snapshot!(text(render_status(&s, now(), &o)));
    }

    #[test]
    fn next_for_priority_table() {
        // Each case satisfies its own rule and every rule below it, so order is what is tested.
        let mut s = project("fix-x", vec![repo("web"), repo("api")]);
        s.repos[1].ahead = 2;
        s.repos[1].unpushed = None;
        s.repos[0].ahead = 1;
        assert_eq!(next_for(&s), "projectash push");
        s.repos[1].behind = 4;
        assert_eq!(next_for(&s), "api is 4 behind main: projectash update");
        s.merged = true;
        assert_eq!(next_for(&s), "projectash done fix-x");
        s.repos[0].op = Some(GitOp::Merge);
        assert_eq!(
            next_for(&s),
            "finish the merge in web, then: projectash status"
        );
        s.repos[1].present = false;
        assert_eq!(next_for(&s), "projectash open fix-x");
        s.update_paused = Some(n("web"));
        assert_eq!(next_for(&s), "projectash update --continue");

        let mut s = project("fix-x", vec![repo("web")]);
        assert_eq!(next_for(&s), "projectash resume");
        s.repos[0].ahead = 2;
        assert_eq!(next_for(&s), "projectash pr");
        s.repos[0].pr = pr(1, PrState::Draft, Checks::None);
        assert_eq!(next_for(&s), "projectash resume");
        s.repos[0].unpushed = Some(1);
        assert_eq!(next_for(&s), "projectash push");

        // Never a plain push for a diverged or detached repo.
        s.repos[0].diverged = true;
        assert_eq!(
            next_for(&s),
            "web has diverged from origin/ash/fix-x: reconcile it, then projectash push"
        );
        // Unless update rewrote it and recorded the lease push uses.
        s.repos[0].rewritten = true;
        assert_eq!(next_for(&s), "web was rewritten by update: projectash push");
        let mut s = project("fix-x", vec![repo("web")]);
        s.repos[0].branch = None;
        s.repos[0].ahead = 1;
        s.repos[0].local_only = 1;
        assert_eq!(
            next_for(&s),
            "web has commits on a detached HEAD: switch it to a branch, then projectash status"
        );
        s.repos[0].local_only = 0;
        assert_eq!(next_for(&s), "projectash resume");
        // resume never points at itself.
        assert_eq!(next_for_resume(&s), "projectash status");
        s.repos[0].local_only = 1;
        assert_eq!(
            next_for_resume(&s),
            "web has commits on a detached HEAD: switch it to a branch, then projectash status"
        );
    }

    #[test]
    fn ls_snapshot() {
        let mut a = repo("craft-libs");
        a.ahead = 3;
        a.pr = pr(88, PrState::Open, Checks::Passing);
        let mut b = repo("effectcraft");
        b.ahead = 5;
        b.dirty = 1;
        b.pr = pr(412, PrState::Draft, Checks::Failing);
        let mut hw = project("hardware-encoding", vec![a, b, repo("filmcraft")]);
        hw.blueprint = "feature".into();
        hw.touched = now() - Duration::days(1);

        let mut c = repo("web");
        c.ahead = 1;
        c.pr = pr(9, PrState::Merged, Checks::Passing);
        let mut blur = project("blur-edge", vec![c]);
        blur.merged = true;
        blur.touched = now() - Duration::days(2);

        let mut rev = project("review-effectcraft-412", vec![repo("effectcraft")]);
        rev.blueprint = "review".into();
        rev.stale = true;
        rev.touched = now() - Duration::days(21);

        let ps = [hw, blur, rev];
        insta::assert_snapshot!(text(render_ls(&ps, now(), &Out::default())));
        assert!(render_ls(&[], now(), &Out::default()).is_empty());
    }

    #[test]
    fn next_for_ls_cases() {
        assert_eq!(next_for_ls(&[]), "projectash new NAME REPO");
        let mut old = project("old", vec![]);
        old.touched = now() - Duration::days(5);
        let fresh = project("fresh", vec![]);
        assert_eq!(
            next_for_ls(&[old.clone(), fresh.clone()]),
            "projectash open fresh"
        );
        let mut m = project("shipped", vec![]);
        m.merged = true;
        m.touched = now() - Duration::days(9);
        assert_eq!(next_for_ls(&[old, m, fresh]), "projectash done shipped");
    }
}
