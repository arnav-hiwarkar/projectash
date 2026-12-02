//! Pure parsing, filtering and rendering for `projectash log` (SPEC §11.5).
//!
//! Brain commit subjects look like `kind(scope): summary`. The caller reads them with
//! `git log --date=short --format=%ad%x1f%s` and hands each line to [`parse`].

use serde::Serialize;

use crate::cli::Scope;
use crate::out;

/// One brain commit, as shown by `projectash log`.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub date: String,
    pub kind: String,
    pub scope: String,
    pub summary: String,
}

/// Parse `<date>\x1f<subject>`. A line without the separator is not a log line.
pub fn parse(line: &str) -> Option<Entry> {
    let (date, subject) = line.split_once('\x1f')?;
    let (kind, scope, summary) = split_subject(subject).unwrap_or(("other", "", subject));
    Some(Entry {
        date: date.trim().to_string(),
        kind: kind.to_string(),
        scope: scope.to_string(),
        summary: summary.to_string(),
    })
}

/// `kind(scope): summary` or `kind: summary`; `None` for any other subject.
fn split_subject(subject: &str) -> Option<(&str, &str, &str)> {
    let (head, summary) = subject.split_once(": ")?;
    let (kind, scope) = match head.split_once('(') {
        Some((kind, rest)) => (kind, rest.strip_suffix(')')?),
        None => (head, ""),
    };
    let word = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ')
    };
    if !word(kind) || scope.contains(['(', ')']) {
        return None;
    }
    Some((kind, scope, summary))
}

/// The scope text a commit carries for a layer. The caller swaps `project` for the project name.
pub fn layer_text(scope: &Scope) -> String {
    scope.to_string()
}

/// Keep entries whose scope matches `project` and `layer` (when given), then the first `n`.
pub fn filter(
    entries: Vec<Entry>,
    project: Option<&str>,
    layer: Option<&str>,
    n: usize,
) -> Vec<Entry> {
    entries
        .into_iter()
        .filter(|e| project.is_none_or(|p| e.scope == p))
        .filter(|e| layer.is_none_or(|l| e.scope == l))
        .take(n)
        .collect()
}

/// Aligned `date  kind  scope  summary` rows.
pub fn render(entries: &[Entry]) -> Vec<String> {
    let rows: Vec<Vec<String>> = entries
        .iter()
        .map(|e| {
            vec![
                e.date.clone(),
                e.kind.clone(),
                e.scope.clone(),
                e.summary.clone(),
            ]
        })
        .collect();
    out::table(&rows)
}

/// Suggest triage when more than half the entries are raw learnings.
pub fn next(entries: &[Entry]) -> Option<String> {
    let learn = entries.iter().filter(|e| e.kind == "learn").count();
    (learn * 2 > entries.len()).then(|| "projectash triage".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(kind: &str, scope: &str) -> Entry {
        Entry {
            date: "2026-12-02".into(),
            kind: kind.into(),
            scope: scope.into(),
            summary: "s".into(),
        }
    }

    #[test]
    fn parse_kinds() {
        let a = parse("2026-12-01\x1flearn(repo:x): blur assumes premul").unwrap();
        assert_eq!(
            (a.date.as_str(), a.kind.as_str(), a.scope.as_str()),
            ("2026-12-01", "learn", "repo:x")
        );
        assert_eq!(a.summary, "blur assumes premul");

        let b = parse("2026-12-01\x1fsave: sync").unwrap();
        assert_eq!((b.kind.as_str(), b.scope.as_str()), ("save", ""));
        assert_eq!(b.summary, "sync");

        let c = parse("2026-12-01\x1fMerge branch 'main' of x").unwrap();
        assert_eq!((c.kind.as_str(), c.scope.as_str()), ("other", ""));
        assert_eq!(c.summary, "Merge branch 'main' of x");

        let d = parse("2026-12-01\x1fproject new(blur-edge): created").unwrap();
        assert_eq!(
            (d.kind.as_str(), d.scope.as_str()),
            ("project new", "blur-edge")
        );
    }

    #[test]
    fn parse_without_separator() {
        assert_eq!(parse("2026-12-01 learn(x): y"), None);
    }

    #[test]
    fn layer_texts() {
        assert_eq!(layer_text(&Scope::Global), "global");
        assert_eq!(layer_text(&"repo:x".parse().unwrap()), "repo:x");
    }

    #[test]
    fn filter_project_and_layer() {
        let all = vec![e("learn", "a"), e("note", "b"), e("learn", "global")];
        let p = filter(all.clone(), Some("a"), None, 10);
        assert_eq!(p, vec![e("learn", "a")]);
        let l = filter(all.clone(), None, Some("global"), 10);
        assert_eq!(l, vec![e("learn", "global")]);
        assert!(filter(all, Some("a"), Some("global"), 10).is_empty());
    }

    #[test]
    fn filter_limit() {
        let all = vec![e("learn", "a"), e("note", "b"), e("learn", "c")];
        let got = filter(all, None, None, 2);
        assert_eq!(got, vec![e("learn", "a"), e("note", "b")]);
    }

    #[test]
    fn render_rows() {
        let rows = render(&[
            Entry {
                date: "2026-12-01".into(),
                kind: "learn".into(),
                scope: "repo:effectcraft".into(),
                summary: "blur kernel".into(),
            },
            Entry {
                date: "2026-12-02".into(),
                kind: "save".into(),
                scope: String::new(),
                summary: "sync".into(),
            },
        ]);
        assert_eq!(
            rows,
            vec![
                "2026-12-01  learn  repo:effectcraft  blur kernel",
                "2026-12-02  save                     sync",
            ]
        );
    }

    #[test]
    fn next_when_learn_dominates() {
        assert_eq!(
            next(&[e("learn", "a"), e("learn", "b"), e("note", "c")]).as_deref(),
            Some("projectash triage")
        );
        assert_eq!(next(&[e("learn", "a"), e("note", "b")]), None);
        assert_eq!(next(&[]), None);
    }
}
