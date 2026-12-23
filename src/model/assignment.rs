//! Assignments (SPEC §11.4): the optional `## Assignment` section of a project's notes.md, and the
//! overlap check the board runs over every assignment in a space. Pure: text and names in, data out.
//!
//! Advisory only. An assignment records who is meant to do what so a coordinator can spot duplicate
//! work before parallel edits; it reserves nothing and no command refuses because of one.

use std::fmt;

use serde::Serialize;

use crate::config::Name;

/// The heading the section lives under in notes.md.
pub const HEADING: &str = "Assignment";

/// What a project's notes say it is assigned to. The newer host/job/verification fields are optional
/// and omitted from JSON when absent, so older notes keep their exact output.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Assignment {
    pub owner: Option<String>,
    pub paths: Vec<AssignedPath>,
    pub depends_on: Vec<Dependency>,
    pub acceptance: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_verified_revision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<String>,
    /// Lines that couldn't be read, each saying how to fix it. The rest of the section still counts.
    pub problems: Vec<String>,
}

/// A path inside one repo of the space. `path` is `""` for the whole repo.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct AssignedPath {
    pub repo: Name,
    pub path: String,
}

impl fmt::Display for AssignedPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "{}", self.repo)
        } else {
            write!(f, "{}:{}", self.repo, self.path)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dependency {
    pub project: Name,
    pub state: DepState,
}

/// Where a dependency stands: an open project in the space, one closed with `done`, or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DepState {
    Open,
    Done,
    Missing,
}

/// Two projects whose assigned paths in the same repo contain one another.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Overlap {
    pub repo: Name,
    pub a: Claim,
    pub b: Claim,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Claim {
    pub project: Name,
    /// `""` for the whole repo.
    pub path: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Owner,
    Paths,
    Depends,
    Acceptance,
    Host,
    Job,
    Verified,
    Outcome,
    Checks,
    Effort,
    Retry,
}

const FIELD_NAMES: &str = "Owner, Paths, Depends on, Acceptance, Host, Job ID, Last verified revision, Outcome, Checks, Effort or Retry";

fn key_of(raw: &str) -> Option<Key> {
    let k = raw
        .trim()
        .trim_matches(|c| c == '*' || c == '_')
        .trim()
        .to_lowercase()
        .replace('-', " ");
    let k = k.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(match k.as_str() {
        "owner" => Key::Owner,
        "paths" | "path" => Key::Paths,
        "depends on" | "depends" | "dependencies" => Key::Depends,
        "acceptance" => Key::Acceptance,
        "host" | "hostname" | "host name" | "machine" | "runner" => Key::Host,
        "job id" | "job" | "jobid" | "job number" | "task id" | "run id" => Key::Job,
        "last verified revision"
        | "last verified rev"
        | "last verified"
        | "verified revision"
        | "verified rev"
        | "verified"
        | "revision"
        | "rev" => Key::Verified,
        "outcome" | "outcome/checks" | "result" | "status" => Key::Outcome,
        "checks" | "check" | "check result" | "check results" | "verification" => Key::Checks,
        "effort" | "size" | "estimate" | "complexity" | "tier" => Key::Effort,
        "retry" | "retries" | "retry count" | "retries count" | "attempt" | "attempts"
        | "retry info" | "retry information" => Key::Retry,
        _ => return None,
    })
}

/// Reads the body of `## Assignment` (`None` when the section is absent or says nothing).
/// `is_repo` says whether a name is a repo of the space; `dep_state` where a named project stands.
pub fn parse(
    body: Option<&str>,
    is_repo: impl Fn(&str) -> bool,
    dep_state: impl Fn(&Name) -> DepState,
) -> Option<Assignment> {
    let body = body?;
    let mut a = Assignment::default();
    let mut current: Option<Key> = None;
    for (line, md) in crate::md::scan(body) {
        let t = line.trim();
        if !md || t.is_empty() || t.starts_with("<!--") {
            continue;
        }
        let indented = line.starts_with([' ', '\t']);
        let (bullet, text) = match t.strip_prefix(['-', '*', '+']) {
            Some(rest) if rest.starts_with(' ') => (true, rest.trim()),
            _ => (false, t),
        };
        if indented
            && bullet
            && let Some(k) = current
        {
            add(&mut a, k, text, &is_repo, &dep_state);
            continue;
        }
        let Some((k, v)) = text.split_once(':') else {
            a.problems.push(format!(
                "\"{t}\" isn't a field: write - Owner:, - Paths:, - Depends on:, - Acceptance:, - Host:, - Job ID:, - Last verified revision:, - Outcome:, - Checks:, - Effort: or - Retry:"
            ));
            current = None;
            continue;
        };
        match key_of(k) {
            Some(k) => {
                current = Some(k);
                add(&mut a, k, v.trim(), &is_repo, &dep_state);
            }
            None => {
                a.problems
                    .push(format!("unknown field \"{}\": use {FIELD_NAMES}", k.trim()));
                current = None;
            }
        }
    }
    let empty = a.owner.is_none()
        && a.paths.is_empty()
        && a.depends_on.is_empty()
        && a.acceptance.is_empty()
        && a.host.is_none()
        && a.job_id.is_none()
        && a.last_verified_revision.is_none()
        && a.outcome.is_none()
        && a.checks.is_empty()
        && a.effort.is_none()
        && a.retry.is_none()
        && a.problems.is_empty();
    (!empty).then_some(a)
}

fn add(
    a: &mut Assignment,
    k: Key,
    value: &str,
    is_repo: &impl Fn(&str) -> bool,
    dep_state: &impl Fn(&Name) -> DepState,
) {
    let value = unquote(value);
    if value.is_empty() {
        return;
    }
    let items = || {
        value
            .split(',')
            .map(unquote)
            .filter(|s| !s.is_empty() && !is_none(s))
    };
    match k {
        Key::Owner => set_once(&mut a.owner, "owner", value, &mut a.problems),
        Key::Host => set_once(&mut a.host, "host", value, &mut a.problems),
        Key::Job => set_once(&mut a.job_id, "job ID", value, &mut a.problems),
        Key::Verified => set_once(
            &mut a.last_verified_revision,
            "last verified revision",
            value,
            &mut a.problems,
        ),
        Key::Outcome => set_once(&mut a.outcome, "outcome", value, &mut a.problems),
        Key::Effort => set_once(&mut a.effort, "effort", value, &mut a.problems),
        Key::Retry => set_once(&mut a.retry, "retry", value, &mut a.problems),
        Key::Acceptance => a.acceptance.push(value.to_string()),
        Key::Checks => a.checks.push(value.to_string()),
        Key::Depends => {
            for item in items() {
                match item.parse::<Name>() {
                    Ok(project) if !a.depends_on.iter().any(|d| d.project == project) => {
                        let state = dep_state(&project);
                        a.depends_on.push(Dependency { project, state });
                    }
                    Ok(_) => {}
                    Err(_) => a.problems.push(format!(
                        "dependency \"{item}\" isn't a project name: name one project per item"
                    )),
                }
            }
        }
        Key::Paths => {
            for item in items() {
                match path_of(item, is_repo) {
                    Ok(p) if !a.paths.contains(&p) => a.paths.push(p),
                    Ok(_) => {}
                    Err(e) => a.problems.push(e),
                }
            }
        }
    }
}

fn set_once(slot: &mut Option<String>, field: &str, value: &str, problems: &mut Vec<String>) {
    match slot {
        None => *slot = Some(value.to_string()),
        Some(old) if old == value => {}
        Some(old) => problems.push(format!(
            "{field} given twice: keeping \"{old}\", drop \"{value}\""
        )),
    }
}

fn unquote(s: &str) -> &str {
    s.trim().trim_matches('`').trim()
}

fn is_none(s: &str) -> bool {
    matches!(s.to_lowercase().as_str(), "none" | "-" | "—" | "n/a")
}

/// `repo:dir/file` or a bare `repo` (the whole repo). The path is normalised: no leading `./` or `/`,
/// no trailing `/`, and a glob component stands for its parent folder (`src/**/*.rs` → `src`).
fn path_of(item: &str, is_repo: &impl Fn(&str) -> bool) -> Result<AssignedPath, String> {
    let (repo, path) = match item.split_once(':') {
        Some((r, p)) => (r.trim(), p.trim()),
        None if is_repo(item) => (item, ""),
        None => {
            return Err(format!(
                "path \"{item}\" names no repo: write repo:path, or the repo alone for all of it"
            ));
        }
    };
    if !is_repo(repo) {
        return Err(format!(
            "path \"{item}\": \"{repo}\" isn't a repo of this space (projectash repo ls lists them)"
        ));
    }
    let repo: Name = repo.parse().map_err(|e| format!("path \"{item}\": {e}"))?;
    let mut parts = Vec::new();
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => return Err(format!("path \"{item}\" leaves the repo: drop the \"..\"")),
            c if c.contains(['*', '?', '[']) => break,
            c => parts.push(c),
        }
    }
    Ok(AssignedPath {
        repo,
        path: parts.join("/"),
    })
}

/// Whether one path contains the other, by whole components (`src/enc` and `src/encode` don't).
fn contains(a: &str, b: &str) -> bool {
    let under = |long: &str, short: &str| {
        short.is_empty()
            || long == short
            || long
                .strip_prefix(short)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    under(a, b) || under(b, a)
}

/// Every pair of distinct projects whose paths in the same repo contain one another, sorted. Repos are
/// compared by name, so pass the claims of one space at a time.
pub fn overlaps<'a>(claims: impl IntoIterator<Item = (&'a Name, &'a Assignment)>) -> Vec<Overlap> {
    let claims: Vec<(&Name, &Assignment)> = claims.into_iter().collect();
    let mut out = Vec::new();
    for (i, (pa, aa)) in claims.iter().enumerate() {
        for (pb, ab) in &claims[i + 1..] {
            if pa == pb {
                continue;
            }
            for x in &aa.paths {
                for y in ab.paths.iter().filter(|y| y.repo == x.repo) {
                    if !contains(&x.path, &y.path) {
                        continue;
                    }
                    let (a, b) = order(
                        Claim {
                            project: (*pa).clone(),
                            path: x.path.clone(),
                        },
                        Claim {
                            project: (*pb).clone(),
                            path: y.path.clone(),
                        },
                    );
                    out.push(Overlap {
                        repo: x.repo.clone(),
                        a,
                        b,
                    });
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn order(x: Claim, y: Claim) -> (Claim, Claim) {
    if x <= y { (x, y) } else { (y, x) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn repos(s: &str) -> bool {
        matches!(s, "effectcraft" | "craft-libs" | "web")
    }

    fn deps(p: &Name) -> DepState {
        match &**p {
            "blur-edge" => DepState::Open,
            "old-work" => DepState::Done,
            _ => DepState::Missing,
        }
    }

    fn read(body: &str) -> Option<Assignment> {
        parse(Some(body), repos, deps)
    }

    fn path(repo: &str, p: &str) -> AssignedPath {
        AssignedPath {
            repo: n(repo),
            path: p.into(),
        }
    }

    #[test]
    fn absent_or_empty_section_is_none() {
        assert_eq!(parse(None, repos, deps), None);
        assert_eq!(read(""), None);
        assert_eq!(
            read("\n<!-- owner, paths, depends on, acceptance -->\n"),
            None
        );
    }

    #[test]
    fn reads_every_field() {
        let a = read(
            "- Owner: ash (agent 2)\n\
             - Paths: effectcraft:src/encode/, `craft-libs:./kernels//blur.rs`, web\n\
             - Depends on: blur-edge, old-work, gone\n\
             - Acceptance: cargo test -p effectcraft, all green\n\
             - Acceptance:\n  - VT smoke test passes\n  * docs updated\n",
        )
        .unwrap();
        assert_eq!(a.owner.as_deref(), Some("ash (agent 2)"));
        assert_eq!(
            a.paths,
            vec![
                path("effectcraft", "src/encode"),
                path("craft-libs", "kernels/blur.rs"),
                path("web", ""),
            ]
        );
        let states: Vec<(String, DepState)> = a
            .depends_on
            .iter()
            .map(|d| (d.project.to_string(), d.state))
            .collect();
        assert_eq!(
            states,
            vec![
                ("blur-edge".into(), DepState::Open),
                ("old-work".into(), DepState::Done),
                ("gone".into(), DepState::Missing),
            ]
        );
        assert_eq!(
            a.acceptance,
            vec![
                "cargo test -p effectcraft, all green",
                "VT smoke test passes",
                "docs updated"
            ]
        );
        assert!(a.problems.is_empty(), "{:?}", a.problems);
    }

    #[test]
    fn reads_host_job_verification_and_optional_metadata() {
        let a = read(
            "- Host: workstation-a\n\
             - Job ID: job-42\n\
             - Last verified revision: abc1234\n\
             - Outcome: passed\n\
             - Checks:\n  - cargo test -p effectcraft\n  - clippy clean\n\
             - Effort: medium\n\
             - Retry: 1 after a test timeout\n",
        )
        .unwrap();
        assert_eq!(a.host.as_deref(), Some("workstation-a"));
        assert_eq!(a.job_id.as_deref(), Some("job-42"));
        assert_eq!(a.last_verified_revision.as_deref(), Some("abc1234"));
        assert_eq!(a.outcome.as_deref(), Some("passed"));
        assert_eq!(a.checks, vec!["cargo test -p effectcraft", "clippy clean"]);
        assert_eq!(a.effort.as_deref(), Some("medium"));
        assert_eq!(a.retry.as_deref(), Some("1 after a test timeout"));
        assert!(a.problems.is_empty(), "{:?}", a.problems);
    }

    #[test]
    fn newer_field_aliases_and_duplicates() {
        let a = read(
            "- **Host**: runner-2\n\
             - job: 7\n\
             - verified: deadbee\n\
             - result: failed\n\
             - check: unit tests pass\n\
             - Retries: 2\n\
             - Host: runner-3\n",
        )
        .unwrap();
        assert_eq!(a.host.as_deref(), Some("runner-2"));
        assert_eq!(a.job_id.as_deref(), Some("7"));
        assert_eq!(a.last_verified_revision.as_deref(), Some("deadbee"));
        assert_eq!(a.outcome.as_deref(), Some("failed"));
        assert_eq!(a.checks, vec!["unit tests pass"]);
        assert_eq!(a.retry.as_deref(), Some("2"));
        assert_eq!(
            a.problems,
            vec!["host given twice: keeping \"runner-2\", drop \"runner-3\""]
        );

        let only_new = read("- Outcome: blocked\n").unwrap();
        assert_eq!(only_new.outcome.as_deref(), Some("blocked"));
    }

    #[test]
    fn continuation_bullets_split_lists() {
        let a = read(
            "**Paths**:\n  - effectcraft:src/a, effectcraft:src/b\n  - effectcraft:src/a\nOwner: lead\n",
        )
        .unwrap();
        assert_eq!(
            a.paths,
            vec![path("effectcraft", "src/a"), path("effectcraft", "src/b")]
        );
        assert_eq!(a.owner.as_deref(), Some("lead"));
    }

    #[test]
    fn globs_stand_for_their_folder() {
        let a = read("- Paths: effectcraft:src/**/*.rs, web:*.md").unwrap();
        assert_eq!(a.paths, vec![path("effectcraft", "src"), path("web", "")]);
    }

    #[test]
    fn malformed_lines_are_problems_and_the_rest_still_counts() {
        let a = read(
            "- Owner: ash\n\
             - Owner: someone else\n\
             - Paths: src/encode, nope:src, effectcraft:../x, effectcraft:src\n\
             - Depends on: Not A Name, none\n\
             - Reviewer: bob\n\
             just prose\n\
             ```\n- Paths: web:ignored-in-fence\n```\n",
        )
        .unwrap();
        assert_eq!(a.owner.as_deref(), Some("ash"));
        assert_eq!(a.paths, vec![path("effectcraft", "src")]);
        assert!(a.depends_on.is_empty());
        let p = a.problems.join("\n");
        for want in [
            "owner given twice",
            "\"src/encode\" names no repo",
            "\"nope\" isn't a repo of this space",
            "leaves the repo",
            "\"Not A Name\" isn't a project name",
            "unknown field \"Reviewer\"",
            "\"just prose\" isn't a field",
        ] {
            assert!(p.contains(want), "missing {want:?} in\n{p}");
        }
        assert_eq!(a.problems.len(), 7, "{p}");
    }

    #[test]
    fn only_problems_still_shows() {
        let a = read("- Paths: src").unwrap();
        assert!(a.paths.is_empty());
        assert_eq!(a.problems.len(), 1);
    }

    #[test]
    fn contains_is_by_whole_component() {
        let cases = [
            ("src/encode", "src/encode/vt.rs", true),
            ("src/encode/vt.rs", "src/encode", true),
            ("src/encode", "src/encode", true),
            ("", "anything/at/all", true),
            ("src/enc", "src/encode", false),
            ("src/a", "src/b", false),
            ("docs", "src/docs", false),
        ];
        for (a, b, want) in cases {
            assert_eq!(contains(a, b), want, "{a} vs {b}");
        }
    }

    fn assigned(paths: &[(&str, &str)]) -> Assignment {
        Assignment {
            paths: paths.iter().map(|(r, p)| path(r, p)).collect(),
            ..Assignment::default()
        }
    }

    #[test]
    fn overlaps_nested_paths_and_whole_repos_only_within_a_repo() {
        let (a, b, c, d) = (n("a"), n("b"), n("c"), n("d"));
        let aa = assigned(&[("effectcraft", "src/encode"), ("web", "docs")]);
        // nested under a's effectcraft path; same folder name in another repo.
        let ab = assigned(&[("effectcraft", "src/encode/vt.rs"), ("craft-libs", "docs")]);
        // whole repo web contains a's web:docs.
        let ac = assigned(&[("web", "")]);
        // sibling prefix, never an overlap.
        let ad = assigned(&[("effectcraft", "src/enc")]);
        let o = overlaps([(&a, &aa), (&b, &ab), (&c, &ac), (&d, &ad)]);
        let got: Vec<String> = o
            .iter()
            .map(|o| {
                format!(
                    "{} {}:{} {}:{}",
                    o.repo, o.a.project, o.a.path, o.b.project, o.b.path
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                "effectcraft a:src/encode b:src/encode/vt.rs",
                "web a:docs c:",
            ]
        );
    }

    #[test]
    fn overlaps_are_ordered_and_deduplicated() {
        let (a, b) = (n("a"), n("b"));
        let x = assigned(&[("web", "src")]);
        let y = assigned(&[("web", "src/x"), ("web", "src/x")]);
        let o1 = overlaps([(&b, &y), (&a, &x)]);
        assert_eq!(o1.len(), 1);
        assert_eq!(o1[0].a.project, a);
        assert_eq!(
            overlaps([(&a, &x), (&a, &x)]),
            vec![],
            "a project never overlaps itself"
        );
    }
}
