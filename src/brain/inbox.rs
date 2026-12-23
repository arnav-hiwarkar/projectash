//! Inbox lines (SPEC §10.4) and the brain budget scan (SPEC §10.7).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::Serialize;

use crate::config::Name;
use crate::locate::Instance;

/// One `inbox.md` line: `- [2026-12-02] to=repo:x from=fix-x · text`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InboxEntry {
    pub date: NaiveDate,
    pub to: String,
    pub from: Option<Name>,
    /// Self-reported label, never an authority or a credential.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<Name>,
    pub text: String,
}

const SEP: &str = " · ";

/// Render one entry as its inbox line (no trailing newline).
pub fn inbox_line(e: &InboxEntry) -> String {
    let from = e
        .from
        .as_ref()
        .map(|f| format!(" from={f}"))
        .unwrap_or_default();
    let by =
        e.by.as_ref()
            .map(|n| format!(" by={n}"))
            .unwrap_or_default();
    format!(
        "- [{}] to={}{from}{by}{SEP}{}",
        e.date.format("%Y-%m-%d"),
        e.to,
        e.text
    )
}

/// The exact inverse of [`inbox_line`]; anything that is not an entry is `None`.
pub fn parse_line(line: &str) -> Option<InboxEntry> {
    let rest = line.strip_prefix("- [")?;
    let (date, rest) = rest.split_once("] to=")?;
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let (head, text) = rest.split_once(SEP)?;
    let (head, by) = match head.split_once(" by=") {
        Some((prefix, by)) => (prefix, Some(by.parse::<Name>().ok()?)),
        None => (head, None),
    };
    let (to, from) = match head.split_once(" from=") {
        Some((to, from)) => (to, Some(from.parse::<Name>().ok()?)),
        None => (head, None),
    };
    if to.is_empty() || to.contains(char::is_whitespace) {
        return None;
    }
    Some(InboxEntry {
        date,
        to: to.to_string(),
        from,
        by,
        text: text.to_string(),
    })
}

/// Every entry in an inbox file's text, skipping headings and other lines.
pub fn parse_inbox(text: &str) -> Vec<InboxEntry> {
    text.lines().filter_map(parse_line).collect()
}

/// The instance's inbox entries; a missing `inbox.md` is empty.
pub fn inbox(inst: &Instance) -> Result<Vec<InboxEntry>> {
    let path = inst.inbox();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(parse_inbox(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e).with_context(|| {
            format!(
                "cannot read {}; check its permissions",
                crate::paths::contract(&path)
            )
        }),
    }
}

/// Every `rules.md` / `learnings.md` in the brain larger than its budget, as `(path, bytes, limit_kb)`,
/// sorted by path. Skips `.git` and archived projects (`projects/_archive`).
pub fn over_budget(inst: &Instance) -> Result<Vec<(PathBuf, u64, u32)>> {
    let mut out = Vec::new();
    walk(inst, &inst.root, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk(inst: &Instance, dir: &Path, out: &mut Vec<(PathBuf, u64, u32)>) -> Result<()> {
    let entries =
        std::fs::read_dir(dir).with_context(|| format!("cannot list {}", dir.display()))?;
    for entry in entries {
        let entry = entry.with_context(|| format!("cannot list {}", dir.display()))?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .with_context(|| format!("cannot stat {}", path.display()))?;
        let name = entry.file_name();
        if kind.is_dir() {
            let archived = name == "_archive" && dir.file_name().is_some_and(|p| p == "projects");
            if name != ".git" && !archived {
                walk(inst, &path, out)?;
            }
            continue;
        }
        let limit_kb = match name.to_str() {
            Some("rules.md") => inst.cfg.budget.rules_kb,
            Some("learnings.md") => inst.cfg.budget.learnings_kb,
            _ => continue,
        };
        if !kind.is_file() {
            continue;
        }
        let bytes = entry
            .metadata()
            .with_context(|| format!("cannot stat {}", path.display()))?
            .len();
        if bytes > u64::from(limit_kb) * 1024 {
            out.push((path, bytes, limit_kb));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(dir: &Path) -> Instance {
        std::fs::write(dir.join("projectash.toml"), "name = \"main\"\n").unwrap();
        Instance::load("main".parse().unwrap(), dir.to_path_buf()).unwrap()
    }

    fn entry(from: Option<&str>, text: &str) -> InboxEntry {
        InboxEntry {
            date: NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(),
            to: "repo:x".into(),
            by: None,
            from: from.map(|f| f.parse().unwrap()),
            text: text.into(),
        }
    }

    #[test]
    fn line_round_trip() {
        let with = entry(Some("fix-x"), "blur kernel assumes premul");
        let line = inbox_line(&with);
        assert_eq!(
            line,
            "- [2026-12-02] to=repo:x from=fix-x · blur kernel assumes premul"
        );
        assert_eq!(parse_line(&line), Some(with));

        let without = entry(None, "use the mirror");
        let line = inbox_line(&without);
        assert_eq!(line, "- [2026-12-02] to=repo:x · use the mirror");
        assert_eq!(parse_line(&line), Some(without));
    }

    #[test]
    fn contributor_round_trip() {
        for from in [None, Some("p")] {
            let mut e = entry(from, "sample · by=not-metadata");
            e.by = Some("muse".parse().unwrap());
            assert_eq!(parse_line(&inbox_line(&e)), Some(e));
        }
        assert!(parse_line("- [2026-12-02] to=global by=bad name · x").is_none());
    }

    #[test]
    fn parse_ignores_other_lines() {
        let text = "# Inbox\n\nsome prose\n- [2026-12-02] to=global · a\n- not an entry\n";
        let got = parse_inbox(text);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].to, "global");
        assert_eq!(got[0].text, "a");
    }

    #[test]
    fn text_may_contain_separator() {
        let e = entry(Some("fix-x"), "a · b · c");
        assert_eq!(parse_line(&inbox_line(&e)), Some(e));
    }

    #[test]
    fn bad_date_is_ignored() {
        assert_eq!(parse_line("- [2026-13-40] to=global · x"), None);
        assert_eq!(parse_line("- [yesterday] to=global · x"), None);
        assert_eq!(
            parse_line("- [2026-12-02] to=global from=Bad Name · x"),
            None
        );
    }

    #[test]
    fn inbox_missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let inst = instance(dir.path());
        assert!(inbox(&inst).unwrap().is_empty());
        std::fs::write(inst.inbox(), "# Inbox\n- [2026-12-02] to=global · hi\n").unwrap();
        assert_eq!(inbox(&inst).unwrap().len(), 1);
    }

    #[test]
    fn over_budget_lists_big_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let inst = instance(dir.path());
        let root = &inst.root;
        let big = "x".repeat(5 * 1024);
        let write = |rel: &str, text: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write("global/rules.md", &big);
        write("global/learnings.md", &big); // 12 KB limit
        write("spaces/a/repos/r/rules.md", "small");
        write("spaces/a/projects/_archive/old/rules.md", &big);
        write(".git/rules.md", &big);
        let got = over_budget(&inst).unwrap();
        assert_eq!(got, vec![(root.join("global/rules.md"), 5 * 1024, 4)]);
    }
}
