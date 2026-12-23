//! Recall matcher and ranking (SPEC §10.5). Pure: takes brain files already read and labelled.

use std::collections::HashSet;

use chrono::NaiveDate;
use serde::Serialize;

use crate::brain::Topic;
use crate::brain::topic::Reach;
use crate::cli::Scope;
use crate::md;
use crate::out;

/// One brain file to search, with its layer label.
#[derive(Debug, Clone)]
pub struct Source {
    /// `project`, `repo:<r>`, `space:<s>`, `global`, `project:<other>` or `archive`.
    pub label: String,
    /// Path relative to the brain.
    pub path: String,
    pub text: String,
    /// Workflow SKILL.md: match the folder name and description on the description line, and there are no section hits.
    pub description_only: bool,
    /// A `knowledge/*.md` topic of a layer: its body is searched like any file, and its front
    /// matter makes it a topic that words or a target path can match.
    pub knowledge: bool,
}

/// A file or folder about to change, resolved inside the workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub repo: String,
    /// Repo-relative segments; empty for the repo itself.
    pub rel: Vec<String>,
    /// `repo/rel` as shown in reasons.
    pub shown: String,
}

/// A knowledge topic that matched, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TopicHit {
    pub layer: String,
    /// Relative to the brain.
    pub path: String,
    pub title: String,
    pub description: String,
    pub covers: Vec<String>,
    pub why: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub layer: String,
    pub path: String,
    /// 1-based.
    pub line: usize,
    pub text: String,
}

/// Most specific layer first: project, repo, space, global, other projects, archive.
pub fn rank(label: &str) -> u8 {
    match label {
        "project" => 0,
        "global" => 3,
        "archive" => 5,
        l if l.starts_with("repo:") => 1,
        l if l.starts_with("space:") => 2,
        l if l.starts_with("project:") => 4,
        _ => u8::MAX,
    }
}

fn in_scope(label: &str, scope: &Scope) -> bool {
    match scope {
        Scope::Project => label == "project",
        Scope::Space => label.starts_with("space:"),
        Scope::Global => label == "global",
        Scope::Repo(r) => label.strip_prefix("repo:") == Some(&**r),
    }
}

/// A markdown heading of any level, outside a code fence.
fn is_heading(line: &str) -> bool {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&hashes)
        && line[hashes..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
}

fn has_all(haystack: &str, words: &[String]) -> bool {
    words.iter().all(|w| haystack.contains(w.as_str()))
}

fn cut(line: &str) -> String {
    let t = line.trim();
    if t.chars().count() <= 100 {
        return t.to_string();
    }
    let mut s: String = t.chars().take(99).collect();
    s.push('…');
    s
}

/// 0-based indexes of the lines that hit in one file: line hits, then section heading hits.
fn hit_lines(src: &Source, words: &[String]) -> Vec<usize> {
    let lower: Vec<String> = src.text.lines().map(str::to_lowercase).collect();
    let mut hits: Vec<usize> = (0..lower.len())
        .filter(|&i| has_all(&lower[i], words))
        .collect();
    // Sections: a heading up to the next heading of any level. Fenced lines never start one.
    let starts: Vec<usize> = md::scan(&src.text)
        .into_iter()
        .enumerate()
        .filter(|(_, (l, markdown))| *markdown && is_heading(l))
        .map(|(i, _)| i)
        .collect();
    for (k, &start) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(lower.len());
        if has_all(&lower[start..end].join("\n"), words) {
            hits.push(start);
        }
    }
    hits
}

/// Index only workflow metadata. Never quote body text, even without frontmatter.
fn workflow_hit(src: &Source, words: &[String]) -> Option<Hit> {
    let (name, description) = md::frontmatter_lines(&src.text);
    let folder = src.path.rsplit('/').nth(1).unwrap_or_default();
    let (name_line, name) = name.filter(|(_, v)| !v.is_empty()).unwrap_or((0, folder));
    let matches = format!("{name} {}", description.map_or("", |(_, v)| v));
    if !has_all(&matches.to_lowercase(), words) {
        return None;
    }
    let (line, text) = match description {
        Some((i, value)) if !value.is_empty() => (i, format!("description: {value}")),
        _ => (name_line, format!("name: {name}")),
    };
    Some(Hit {
        layer: src.label.clone(),
        path: src.path.clone(),
        line: line + 1,
        text: cut(&text),
    })
}

fn lower_words(query: &[String]) -> Vec<String> {
    query
        .iter()
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Knowledge topics whose title or description holds every query word, or whose `paths:` reach a
/// target, most specific layer first, at most `n`. Only topics of the workspace's own layers can
/// match a target: global, `space` (the located space), its repos and the located project.
pub fn topics(
    sources: &[Source],
    query: &[String],
    targets: &[Target],
    space: Option<&str>,
    scope: Option<&Scope>,
    n: usize,
) -> Vec<TopicHit> {
    let words = lower_words(query);
    let mut out = Vec::new();
    for src in sources
        .iter()
        .filter(|s| s.knowledge && scope.is_none_or(|sc| in_scope(&s.label, sc)))
    {
        let repo = src.label.strip_prefix("repo:");
        let t = Topic::parse(src.path.clone().into(), &src.text, repo);
        let mut why = Vec::new();
        if t.matches_words(&words) {
            why.push("words in title or description".to_string());
        }
        let own = src.label == "global"
            || ((src.label == "project" || src.label.starts_with("space:") || repo.is_some())
                && space.is_some_and(|s| src.path.starts_with(&format!("spaces/{s}/"))));
        for target in targets.iter().filter(|_| own) {
            for (c, how) in t.reach(&target.repo, &target.rel) {
                why.push(match how {
                    Reach::Covers => format!("{} covers {}", c.text, target.shown),
                    Reach::Inside => format!("{} is inside {}", c.text, target.shown),
                });
            }
        }
        if !why.is_empty() {
            out.push(TopicHit {
                layer: src.label.clone(),
                path: src.path.clone(),
                covers: t.covers.iter().map(|c| c.text.clone()).collect(),
                title: t.title,
                description: t.description,
                why,
            });
        }
    }
    out.sort_by(|a, b| (rank(&a.layer), &a.path).cmp(&(rank(&b.layer), &b.path)));
    out.truncate(n);
    out
}

/// `layer  path  title: description  (why; why)`, aligned.
pub fn render_topics(topics: &[TopicHit]) -> Vec<String> {
    let rows: Vec<Vec<String>> = topics
        .iter()
        .map(|t| {
            let about = if t.description.is_empty() {
                t.title.clone()
            } else {
                cut(&format!("{}: {}", t.title, t.description))
            };
            vec![
                t.layer.clone(),
                t.path.clone(),
                about,
                format!("({})", t.why.join("; ")),
            ]
        })
        .collect();
    out::table(&rows)
}

/// Lines (or section headings) holding every query word, most specific layer first, at most `n`.
pub fn search(sources: &[Source], query: &[String], scope: Option<&Scope>, n: usize) -> Vec<Hit> {
    let words = lower_words(query);
    if words.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut hits = Vec::new();
    for src in sources
        .iter()
        .filter(|s| scope.is_none_or(|sc| in_scope(&s.label, sc)))
    {
        if src.description_only {
            if let Some(hit) = workflow_hit(src, &words)
                && seen.insert((src.path.clone(), hit.line))
            {
                hits.push(hit);
            }
            continue;
        }
        let lines: Vec<&str> = src.text.lines().collect();
        for i in hit_lines(src, &words) {
            if seen.insert((src.path.clone(), i + 1)) {
                hits.push(Hit {
                    layer: src.label.clone(),
                    path: src.path.clone(),
                    line: i + 1,
                    text: cut(lines[i]),
                });
            }
        }
    }
    hits.sort_by(|a, b| (rank(&a.layer), &a.path, a.line).cmp(&(rank(&b.layer), &b.path, b.line)));
    hits.truncate(n);
    hits
}

/// `layer  path:line  text`, aligned.
pub fn render_hits(hits: &[Hit]) -> Vec<String> {
    let rows: Vec<Vec<String>> = hits
        .iter()
        .map(|h| {
            vec![
                h.layer.clone(),
                format!("{}:{}", h.path, h.line),
                h.text.clone(),
            ]
        })
        .collect();
    out::table(&rows)
}

/// One unreviewed `inbox.md` candidate matched by `recall --pending` (SPEC §10.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PendingHit {
    /// Always true: inbox candidates are untrusted until triage.
    pub unreviewed: bool,
    /// Relative to the brain (`inbox.md`).
    pub path: String,
    /// 1-based line in `inbox.md`.
    pub line: usize,
    /// Entry date (`YYYY-MM-DD`).
    pub date: String,
    /// Target layer from `to=`.
    pub target: String,
    /// Source project from `from=`, `null` when absent.
    pub from: Option<String>,
    pub text: String,
}

const SEP: &str = " · ";

/// Parse one inbox entry, keeping its fields; anything else is `None`. Mirrors `brain::inbox`.
fn pending_line(line: &str) -> Option<(NaiveDate, String, Option<String>, String)> {
    let rest = line.strip_prefix("- [")?;
    let (date, rest) = rest.split_once("] to=")?;
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let (head, text) = rest.split_once(SEP)?;
    let (to, from) = match head.split_once(" from=") {
        Some((to, from)) => {
            let from = from.parse::<crate::config::Name>().ok()?.to_string();
            (to, Some(from))
        }
        None => (head, None),
    };
    if to.is_empty() || to.contains(char::is_whitespace) {
        return None;
    }
    Some((date, to.to_string(), from, text.to_string()))
}

fn pending_in_scope(target: &str, scope: &Scope) -> bool {
    match scope {
        Scope::Project => target == "project" || target.starts_with("project:"),
        Scope::Space => target == "space" || target.starts_with("space:"),
        Scope::Global => target == "global",
        Scope::Repo(r) => target.strip_prefix("repo:") == Some(&**r),
    }
}

/// Unreviewed `inbox.md` candidates holding every query word, in file order, at most `n`.
/// `--scope` filters by each entry's `to=` target. Never part of trusted recall results.
pub fn pending(inbox: &str, query: &[String], scope: Option<&Scope>, n: usize) -> Vec<PendingHit> {
    let words = lower_words(query);
    if words.is_empty() {
        return Vec::new();
    }
    inbox
        .lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let (date, target, from, text) = pending_line(line)?;
            if scope.is_some_and(|sc| !pending_in_scope(&target, sc)) {
                return None;
            }
            if !has_all(&text.to_lowercase(), &words) {
                return None;
            }
            Some(PendingHit {
                unreviewed: true,
                path: "inbox.md".to_string(),
                line: i + 1,
                date: date.format("%Y-%m-%d").to_string(),
                target,
                from,
                text: cut(&text),
            })
        })
        .take(n)
        .collect()
}

/// `unreviewed  inbox.md:line  date  to=target from=from  text`, aligned.
pub fn render_pending(hits: &[PendingHit]) -> Vec<String> {
    let rows: Vec<Vec<String>> = hits
        .iter()
        .map(|h| {
            let meta = match &h.from {
                Some(f) => format!("to={} from={f}", h.target),
                None => format!("to={}", h.target),
            };
            vec![
                "unreviewed".to_string(),
                format!("{}:{}", h.path, h.line),
                h.date.clone(),
                meta,
                h.text.clone(),
            ]
        })
        .collect();
    out::table(&rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(label: &str, path: &str, text: &str) -> Source {
        Source {
            label: label.into(),
            path: path.into(),
            text: text.into(),
            description_only: false,
            knowledge: false,
        }
    }

    fn topic(label: &str, path: &str, text: &str) -> Source {
        Source {
            knowledge: true,
            ..src(label, path, text)
        }
    }

    fn target(repo: &str, rel: &str) -> Target {
        Target {
            repo: repo.into(),
            rel: rel
                .split('/')
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
            shown: format!("{repo}/{rel}"),
        }
    }

    fn topic_sources() -> Vec<Source> {
        vec![
            topic(
                "global",
                "global/knowledge/git.md",
                "---\ntitle: Git\ndescription: rebase rules\npaths: Cargo.toml\n---\n",
            ),
            topic(
                "repo:web",
                "spaces/s/repos/web/knowledge/encode.md",
                "---\ntitle: Encoding\ndescription: encode pipeline\npaths: src/encode\n---\nmetal body\n",
            ),
            topic(
                "repo:api",
                "spaces/s/repos/api/knowledge/encode.md",
                "---\ntitle: Api encode\ndescription: api side\npaths: src/encode\n---\n",
            ),
            topic(
                "repo:web",
                "spaces/t/repos/web/knowledge/other.md",
                "---\ndescription: other space\npaths: src\n---\n",
            ),
            topic(
                "project:other",
                "spaces/s/projects/other/knowledge/o.md",
                "---\ndescription: o\npaths: web:src\n---\n",
            ),
            topic(
                "space:s",
                "spaces/s/knowledge/layout.md",
                "---\ndescription: layout\npaths: web:src, api:src\n---\n",
            ),
        ]
    }

    #[test]
    fn topics_by_target_respect_repo_space_and_project() {
        let s = topic_sources();
        let hits = topics(
            &s,
            &[],
            &[target("web", "src/encode/a.rs")],
            Some("s"),
            None,
            30,
        );
        let got: Vec<(&str, &str)> = hits
            .iter()
            .map(|h| (h.path.as_str(), h.why[0].as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (
                    "spaces/s/repos/web/knowledge/encode.md",
                    "src/encode covers web/src/encode/a.rs"
                ),
                (
                    "spaces/s/knowledge/layout.md",
                    "web:src covers web/src/encode/a.rs"
                ),
            ]
        );
        assert_eq!(hits[0].covers, ["src/encode"]);
        // A folder about to change lists the topics inside it.
        let hits = topics(&s, &[], &[target("api", "")], Some("s"), None, 30);
        let why: Vec<&str> = hits.iter().map(|h| h.why[0].as_str()).collect();
        assert_eq!(
            why,
            [
                "src/encode is inside api/",
                "api:src is inside api/",
                "Cargo.toml is inside api/"
            ]
        );
        // Without a located space only global topics can match a target.
        let hits = topics(&s, &[], &[target("web", "Cargo.toml")], None, None, 30);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].layer, "global");
    }

    #[test]
    fn topics_by_words_scope_and_limit() {
        let s = topic_sources();
        let w = |q: &str| -> Vec<String> { q.split(' ').map(String::from).collect() };
        let hits = topics(&s, &w("ENCODE"), &[], None, None, 30);
        let paths: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "spaces/s/repos/api/knowledge/encode.md",
                "spaces/s/repos/web/knowledge/encode.md"
            ]
        );
        assert_eq!(hits[0].why, ["words in title or description"]);
        // Body words are line hits, not topic hits.
        assert!(topics(&s, &w("metal"), &[], None, None, 30).is_empty());
        assert_eq!(
            lines(&search(&s, &w("metal"), None, 30)),
            [("spaces/s/repos/web/knowledge/encode.md", 6)]
        );
        let scoped = topics(
            &s,
            &w("encode"),
            &[],
            None,
            Some(&Scope::Repo("web".parse().unwrap())),
            30,
        );
        assert_eq!(scoped.len(), 1);
        assert_eq!(topics(&s, &w("encode"), &[], None, None, 1).len(), 1);
    }

    #[test]
    fn render_topic_rows() {
        let hits = [TopicHit {
            layer: "repo:web".into(),
            path: "spaces/s/repos/web/knowledge/encode.md".into(),
            title: "Encoding".into(),
            description: "encode pipeline".into(),
            covers: vec!["src/encode".into()],
            why: vec!["a".into(), "b".into()],
        }];
        assert_eq!(
            render_topics(&hits),
            ["repo:web  spaces/s/repos/web/knowledge/encode.md  Encoding: encode pipeline  (a; b)"]
        );
    }

    fn q(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    fn lines(hits: &[Hit]) -> Vec<(&str, usize)> {
        hits.iter().map(|h| (h.path.as_str(), h.line)).collect()
    }

    #[test]
    fn line_hit_all_words() {
        let s = [src(
            "global",
            "learnings.md",
            "- Use FFmpeg for Encoding\n- ffmpeg only\n- encoding only",
        )];
        let hits = search(&s, &q("ffmpeg ENCODING"), None, 30);
        assert_eq!(lines(&hits), [("learnings.md", 1)]);
        assert_eq!(hits[0].text, "- Use FFmpeg for Encoding");
        assert_eq!(hits[0].layer, "global");
    }

    #[test]
    fn section_hit_uses_heading_line() {
        let text =
            "# Notes\n## Build\n- run cargo\n- needs metal\n### Other\n- metal\n## Next\n- cargo";
        let hits = search(
            &[src("project", "projects/p/notes.md", text)],
            &q("cargo metal"),
            None,
            30,
        );
        // `## Build` (line 2) holds both; `# Notes` ends at `## Build`; `### Other` and `## Next` hold one each.
        assert_eq!(lines(&hits), [("projects/p/notes.md", 2)]);
        assert_eq!(hits[0].text, "## Build");
    }

    #[test]
    fn no_duplicate_lines() {
        // The heading matches as a line and as a section; it is reported once.
        let text = "## cargo metal\n- cargo metal";
        let hits = search(
            &[src("global", "rules.md", text)],
            &q("cargo metal"),
            None,
            30,
        );
        assert_eq!(lines(&hits), [("rules.md", 1), ("rules.md", 2)]);
    }

    #[test]
    fn rank_project_before_global() {
        let s = [
            src("archive", "projects/_archive/a/notes.md", "x"),
            src("global", "learnings.md", "x"),
            src("project:other", "projects/other/notes.md", "x"),
            src("space:s", "spaces/s/learnings.md", "x"),
            src("repo:r", "repos/r/learnings.md", "x"),
            src("project", "projects/p/notes.md", "x"),
        ];
        let layers: Vec<String> = search(&s, &q("x"), None, 30)
            .into_iter()
            .map(|h| h.layer)
            .collect();
        assert_eq!(
            layers,
            [
                "project",
                "repo:r",
                "space:s",
                "global",
                "project:other",
                "archive"
            ]
        );
        assert_eq!(rank("project"), 0);
        assert_eq!(rank("archive"), 5);
    }

    #[test]
    fn scope_filters_layers() {
        let s = [
            src("project", "projects/p/notes.md", "x"),
            src("repo:a", "repos/a/learnings.md", "x"),
            src("repo:b", "repos/b/learnings.md", "x"),
            src("space:s", "spaces/s/learnings.md", "x"),
            src("global", "learnings.md", "x"),
        ];
        let layers = |sc: Scope| -> Vec<String> {
            search(&s, &q("x"), Some(&sc), 30)
                .into_iter()
                .map(|h| h.layer)
                .collect()
        };
        assert_eq!(layers(Scope::Project), ["project"]);
        assert_eq!(layers(Scope::Space), ["space:s"]);
        assert_eq!(layers(Scope::Global), ["global"]);
        assert_eq!(layers(Scope::Repo("b".parse().unwrap())), ["repo:b"]);
    }

    #[test]
    fn limit_n() {
        let s = [src("global", "learnings.md", "x1\nx2\nx3\nx4")];
        let hits = search(&s, &q("x"), None, 2);
        assert_eq!(lines(&hits), [("learnings.md", 1), ("learnings.md", 2)]);
    }

    #[test]
    fn description_only_sources() {
        let skill = "---\nname: wrap-up\ndescription: Wrap up a session and update notes\n---\n# Wrap up\n- update notes at session end";
        let s = [Source {
            description_only: true,
            ..src("global", "workflows/wrap-up/SKILL.md", skill)
        }];
        let hits = search(&s, &q("notes"), None, 30);
        assert_eq!(lines(&hits), [("workflows/wrap-up/SKILL.md", 3)]);
        // "wrap" is on the heading and section, but those cannot hit.
        assert_eq!(lines(&search(&s, &q("session end"), None, 30)), []);
    }

    #[test]
    fn description_only_reads_frontmatter_value() {
        let skill = "---\nname: ship\ndescription: Ship a release\n---\n# Ship\ndescription: deploy to prod\n";
        let s = [Source {
            description_only: true,
            ..src("global", "workflows/ship/SKILL.md", skill)
        }];
        assert_eq!(
            lines(&search(&s, &q("release"), None, 30)),
            [("workflows/ship/SKILL.md", 3)]
        );
        // A body line that looks like the key, and the key itself, never hit.
        assert_eq!(lines(&search(&s, &q("deploy"), None, 30)), []);
        assert_eq!(lines(&search(&s, &q("description"), None, 30)), []);
    }

    #[test]
    fn longer_fence_hides_inner_marker() {
        let text = "````md\n```\n## fenced cargo\n````\n## Real\n- cargo";
        let hits = search(&[src("global", "rules.md", text)], &q("cargo"), None, 30);
        assert_eq!(
            lines(&hits),
            [("rules.md", 3), ("rules.md", 5), ("rules.md", 6)]
        );
    }

    #[test]
    fn text_truncated_to_100() {
        let long = format!("   {} needle  ", "a".repeat(120));
        let hits = search(
            &[src("global", "learnings.md", &long)],
            &q("needle"),
            None,
            30,
        );
        let t = &hits[0].text;
        assert_eq!(t.chars().count(), 100);
        assert!(t.ends_with('…') && t.starts_with('a'));
        let short = search(
            &[src("global", "learnings.md", "  - needle  ")],
            &q("needle"),
            None,
            30,
        );
        assert_eq!(short[0].text, "- needle");
    }

    #[test]
    fn render_rows() {
        let hits = [
            Hit {
                layer: "project".into(),
                path: "projects/p/notes.md".into(),
                line: 4,
                text: "- a".into(),
            },
            Hit {
                layer: "repo:effectcraft".into(),
                path: "repos/effectcraft/learnings.md".into(),
                line: 12,
                text: "- b".into(),
            },
        ];
        assert_eq!(
            render_hits(&hits),
            [
                "project           projects/p/notes.md:4              - a",
                "repo:effectcraft  repos/effectcraft/learnings.md:12  - b",
            ]
        );
    }

    fn inbox_text() -> String {
        "# Inbox\n\
         \n\
         - [2026-12-01] to=repo:libs from=fix-x · linker is slow on metal\n\
         - [2026-12-02] to=global · prefer rebase for shared branches\n\
         - [2026-12-03] to=space:demo from=fix-y · metal tests need ffmpeg\n\
         - not an entry\n\
         - [2026-12-04] to=repo:libs from=Bad Name · malformed from\n"
            .to_string()
    }

    #[test]
    fn pending_matches_words_and_keeps_source_fields() {
        let got = pending(&inbox_text(), &q("METAL slow"), None, 30);
        assert_eq!(
            got,
            [PendingHit {
                unreviewed: true,
                path: "inbox.md".into(),
                line: 3,
                date: "2026-12-01".into(),
                target: "repo:libs".into(),
                from: Some("fix-x".into()),
                text: "linker is slow on metal".into(),
            },]
        );
        let global = pending(&inbox_text(), &q("rebase"), None, 30);
        assert_eq!(global.len(), 1);
        assert_eq!(global[0].line, 4);
        assert_eq!(global[0].from, None);
    }

    #[test]
    fn pending_scope_filters_targets() {
        let scoped = |sc: Scope| -> Vec<String> {
            pending(&inbox_text(), &q("metal"), Some(&sc), 30)
                .into_iter()
                .map(|p| p.target)
                .collect()
        };
        assert_eq!(scoped(Scope::Repo("libs".parse().unwrap())), ["repo:libs"]);
        assert!(scoped(Scope::Repo("other".parse().unwrap())).is_empty());
        assert_eq!(scoped(Scope::Space), ["space:demo"]);
        assert!(scoped(Scope::Global).is_empty());
        let rebase = pending(&inbox_text(), &q("rebase"), Some(&Scope::Global), 30);
        assert_eq!(rebase.len(), 1);
        assert_eq!(rebase[0].target, "global");
        assert!(scoped(Scope::Project).is_empty());
    }

    #[test]
    fn pending_bounds_n_and_ignores_bad_lines() {
        let all = pending(&inbox_text(), &q("metal"), None, 30);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].line, 3);
        assert_eq!(all[1].line, 5);
        let one = pending(&inbox_text(), &q("metal"), None, 1);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].line, 3);
        assert!(pending(&inbox_text(), &q("malformed"), None, 30).is_empty());
        assert!(pending(&inbox_text(), &[], None, 30).is_empty());
    }

    #[test]
    fn render_pending_rows() {
        let hits = pending(&inbox_text(), &q("metal"), None, 30);
        assert_eq!(
            render_pending(&hits),
            [
                "unreviewed  inbox.md:3  2026-12-01  to=repo:libs from=fix-x   linker is slow on metal",
                "unreviewed  inbox.md:5  2026-12-03  to=space:demo from=fix-y  metal tests need ffmpeg",
            ]
        );
    }
}
