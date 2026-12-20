//! Present state versus history in notes.md (SPEC §10.6, §8.5). Pure: text in, text out.
//!
//! `note` appends dated bullets, so a section's newest entries are at its bottom. `resume` shows the
//! newest entries of Status and Next steps and points at notes.md for the rest; `fork` hands the parent's
//! present state to the child without its history or paths that only exist in the parent's workspace.

/// Entries `resume` shows per notes section; older ones are left in notes.md.
pub const MAX_ENTRIES: usize = 6;
/// Bytes `resume` shows per notes section; the newest entry is always shown whole.
pub const MAX_BYTES: usize = 1200;
/// The Handoff section holds a bounded Status and Next steps plus a few lines of its own.
pub const HANDOFF_ENTRIES: usize = 3 * MAX_ENTRIES;
pub const HANDOFF_BYTES: usize = 3 * MAX_BYTES;

/// The newest entries of a notes section, and how many older non-blank lines were left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Current {
    pub lines: Vec<String>,
    pub earlier: usize,
}

/// Non-blank lines grouped into entries: an unindented line starts one, indented lines continue it.
fn entries(body: &str) -> Vec<Vec<&str>> {
    let mut out: Vec<Vec<&str>> = Vec::new();
    for l in body.lines().filter(|l| !l.trim().is_empty()) {
        match out.last_mut() {
            Some(e) if l.starts_with([' ', '\t']) => e.push(l),
            _ => out.push(vec![l]),
        }
    }
    out
}

/// The newest whole entries of `body` within `max_entries` and `max_bytes` (at least one entry).
/// A section within both limits comes back as all its non-blank lines, unchanged.
pub fn current(body: &str, max_entries: usize, max_bytes: usize) -> Current {
    let all = entries(body);
    let total: usize = all.iter().map(Vec::len).sum();
    let (mut kept, mut bytes) = (0, 0);
    for e in all.iter().rev() {
        let size: usize = e.iter().map(|l| l.len() + 1).sum();
        if kept > 0 && (kept == max_entries || bytes + size > max_bytes) {
            break;
        }
        kept += 1;
        bytes += size;
    }
    let lines: Vec<String> = all[all.len() - kept..]
        .iter()
        .flatten()
        .map(|l| l.to_string())
        .collect();
    Current {
        earlier: total - lines.len(),
        lines,
    }
}

/// `text` with every path under one of `prefixes` (the parent's workspace, as written in several
/// forms) made relative to it: `<ws>/app/src/x.rs` → `app/src/x.rs`, a bare `<ws>` → `the workspace`.
/// A prefix only matches as a whole path, so `<ws>-2/app` and `/private<ws>` are left alone.
pub fn portable(text: &str, prefixes: &[String]) -> String {
    let mut prefixes: Vec<&str> = prefixes
        .iter()
        .map(|p| p.trim_end_matches('/'))
        .filter(|p| !p.is_empty())
        .collect();
    // Longest first, so `/private/var/…` is handled before `/var/…`.
    prefixes.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let mut out = text.to_string();
    for p in prefixes {
        let mut done = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(i) = rest.find(p) {
            let after = &rest[i + p.len()..];
            done.push_str(&rest[..i]);
            let joined = done.chars().next_back().is_some_and(path_char);
            match after.chars().next() {
                _ if joined => {
                    done.push_str(p);
                    rest = after;
                }
                Some('/') => rest = &after[1..],
                Some(c) if path_char(c) && !ends_sentence(after) => {
                    done.push_str(p);
                    rest = after;
                }
                _ => {
                    done.push_str("the workspace");
                    rest = after;
                }
            }
        }
        done.push_str(rest);
        out = done;
    }
    out
}

/// A character that continues a path on either side of a match.
fn path_char(c: char) -> bool {
    c.is_alphanumeric() || "/-_.~".contains(c)
}

/// `.` followed by nothing or whitespace ends a sentence; any other `.` continues a path.
fn ends_sentence(after: &str) -> bool {
    let mut c = after.chars();
    c.next() == Some('.') && c.next().is_none_or(char::is_whitespace)
}

/// The child's notes.md for `fork`: its title, the back-link, a Handoff with the parent's present Status
/// and Next steps (bounded as `resume` bounds them, workspace paths made relative), then the child's own
/// empty Status and Next steps. `parent_notes` is empty when the parent has no notes.md; `history` is the
/// brain-relative path of the parent's notes, which every clone of the brain resolves the same way.
pub fn fork_notes(
    name: &str,
    parent: &str,
    date: &str,
    parent_notes: &str,
    history: &str,
    ws: &[String],
) -> String {
    let mut out = format!("# {name}\n\nForked from {parent} at {date}.\n\n## Handoff\n\n");
    let mut body = Vec::new();
    for heading in ["Status", "Next steps"] {
        let section = crate::md::section_body(parent_notes, heading).unwrap_or_default();
        let c = current(&section, MAX_ENTRIES, MAX_BYTES);
        if !c.lines.is_empty() {
            body.push(format!("{heading}:"));
            body.extend(c.lines.iter().map(|l| portable(l, ws)));
        }
    }
    if body.is_empty() {
        out.push_str(&format!(
            "{parent} had no Status or Next steps when forked; its notes: {history}.\n"
        ));
    } else {
        out.push_str(&format!(
            "{parent}'s present state when forked; its full history stays in {history}.\n\n{}\n",
            body.join("\n")
        ));
    }
    out.push_str("\n## Status\n\n## Next steps\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bullets(n: usize) -> String {
        (1..=n)
            .map(|i| format!("- [2026-03-{i:02}] entry {i}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn short_section_is_unchanged() {
        let body = "- one\n\n- two\n  continued\nprose line";
        let c = current(body, MAX_ENTRIES, MAX_BYTES);
        assert_eq!(c.lines, ["- one", "- two", "  continued", "prose line"]);
        assert_eq!(c.earlier, 0);
        assert_eq!(current("", MAX_ENTRIES, MAX_BYTES), Current::default());
    }

    #[test]
    fn long_journal_keeps_newest_entries() {
        let c = current(&bullets(40), MAX_ENTRIES, MAX_BYTES);
        assert_eq!(c.lines.len(), MAX_ENTRIES);
        assert_eq!(c.lines[0], "- [2026-03-35] entry 35");
        assert_eq!(c.lines[5], "- [2026-03-40] entry 40");
        assert_eq!(c.earlier, 34);
    }

    #[test]
    fn byte_cap_keeps_whole_entries_and_at_least_one() {
        let big = format!(
            "- old\n- {}\n  tail\n- {}",
            "a".repeat(700),
            "b".repeat(700)
        );
        let c = current(&big, MAX_ENTRIES, MAX_BYTES);
        assert_eq!(c.lines, [format!("- {}", "b".repeat(700))]);
        assert_eq!(c.earlier, 3);
        let huge = format!("- {}", "c".repeat(5000));
        let c = current(&huge, MAX_ENTRIES, MAX_BYTES);
        assert_eq!((c.lines.len(), c.earlier), (1, 0));
    }

    #[test]
    fn continuation_lines_stay_with_their_entry() {
        let body = "- a\n  a2\n- b\n  b2\n  b3";
        let c = current(body, 1, MAX_BYTES);
        assert_eq!(c.lines, ["- b", "  b2", "  b3"]);
        assert_eq!(c.earlier, 2);
    }

    #[test]
    fn portable_strips_workspace_prefixes() {
        let ws = vec![
            "/Users/me/code/work/fix-x".to_string(),
            "~/code/work/fix-x".to_string(),
        ];
        assert_eq!(
            portable(
                "see /Users/me/code/work/fix-x/app/src/a.rs and ~/code/work/fix-x/libs/b.rs",
                &ws
            ),
            "see app/src/a.rs and libs/b.rs"
        );
        assert_eq!(
            portable("run tests in /Users/me/code/work/fix-x.", &ws),
            "run tests in the workspace."
        );
        assert_eq!(
            portable("sibling /Users/me/code/work/fix-x-2/app stays", &ws),
            "sibling /Users/me/code/work/fix-x-2/app stays"
        );
        assert_eq!(
            portable("elsewhere /mnt/Users/me/code/work/fix-x/app", &ws),
            "elsewhere /mnt/Users/me/code/work/fix-x/app"
        );
        let canon = vec![
            "/var/t/work/a".to_string(),
            "/private/var/t/work/a".to_string(),
        ];
        assert_eq!(portable("(/private/var/t/work/a/app)", &canon), "(app)");
        assert_eq!(portable("no paths here", &ws), "no paths here");
        assert_eq!(portable("x", &[String::new()]), "x");
    }

    #[test]
    fn fork_notes_hand_off_present_state() {
        let parent = format!(
            "# fix-x\n\n## Status\n\n{}\n\n## Decisions\n\n- keep the old API\n\n## Next steps\n\n- run /w/fix-x/app/test.sh\n",
            bullets(10)
        );
        let n = fork_notes(
            "fix-x-2",
            "fix-x",
            "2026-03-10",
            &parent,
            "spaces/demo/projects/fix-x/notes.md",
            &["/w/fix-x".into()],
        );
        insta::assert_snapshot!(n);
        assert!(
            !n.contains("entry 4\n") && !n.contains("keep the old API"),
            "{n}"
        );
        assert!(n.contains("- run app/test.sh"), "{n}");
    }

    #[test]
    fn fork_notes_without_parent_notes() {
        let n = fork_notes(
            "b",
            "a",
            "2026-03-10",
            "",
            "spaces/s/projects/a/notes.md",
            &[],
        );
        assert_eq!(
            n,
            "# b\n\nForked from a at 2026-03-10.\n\n## Handoff\n\na had no Status or Next steps when forked; its notes: spaces/s/projects/a/notes.md.\n\n## Status\n\n## Next steps\n"
        );
    }
}
