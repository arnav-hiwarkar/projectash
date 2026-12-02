//! Text of linked PRs (SPEC §8.3): the managed block, swapping it into a body, title and first body.
//! Pure: strings in, strings out.

use anyhow::{Result, bail};

use crate::md;

pub const BEGIN: &str = "<!-- projectash:begin -->";
pub const END: &str = "<!-- projectash:end -->";

/// The managed block for `project`. `chain` is `(owner/repo, PR number)` in merge order; a PR
/// without a number yet renders as plain `owner/repo`.
pub fn block(project: &str, chain: &[(String, Option<u64>)]) -> String {
    let links: Vec<String> = chain
        .iter()
        .map(|(repo, n)| match n {
            Some(n) => format!("{repo}#{n}"),
            None => repo.clone(),
        })
        .collect();
    format!(
        "{BEGIN}\nPart of **{project}** · merge in order: {}\n{END}",
        links.join(" → ")
    )
}

/// `body` with its managed block (BEGIN through END, inclusive) replaced by `block`. Markers count
/// only as standalone lines outside code fences. Without any, `block` is prepended. Text outside the
/// block is kept byte for byte. More than one marker of a kind, or END before BEGIN, is an error: the
/// caller must leave the body alone.
pub fn with_block(body: &str, block: &str) -> Result<String> {
    let mut fence = md::Fence::default();
    let (mut begins, mut ends) = (Vec::new(), Vec::new());
    let mut at = 0;
    for line in body.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let text = line.trim_end_matches(['\n', '\r']);
        if !fence.is_markdown(text) {
            continue;
        }
        let lead = text.len() - text.trim_start().len();
        match text.trim() {
            BEGIN => begins.push(start + lead),
            END => ends.push(start + lead + END.len()),
            _ => {}
        }
    }
    match (begins.as_slice(), ends.as_slice()) {
        ([], []) => Ok(format!("{block}\n\n{body}")),
        ([b], [e]) if b < e => Ok(format!("{}{block}{}", &body[..*b], &body[*e..])),
        _ => bail!(
            "the PR body has a broken or repeated projectash block; leave one {BEGIN} … {END} pair \
             (each on its own line) or none, then run projectash pr again"
        ),
    }
}

/// PR title: the notes' first `# ` heading, unless it is missing or equals the project name; then
/// the latest commit subject.
pub fn title(notes: &str, project: &str, last_subject: &str) -> String {
    notes
        .lines()
        .find_map(|l| l.strip_prefix("# "))
        .map(str::trim)
        .filter(|h| !h.is_empty() && *h != project)
        .unwrap_or(last_subject)
        .to_string()
}

/// First PR body: the block, a blank line, then one `- subject` line per commit.
pub fn body(block: &str, subjects: &[String]) -> String {
    let list: Vec<String> = subjects.iter().map(|s| format!("- {s}")).collect();
    format!("{block}\n\n{}", list.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(items: &[(&str, Option<u64>)]) -> Vec<(String, Option<u64>)> {
        items.iter().map(|(r, n)| (r.to_string(), *n)).collect()
    }

    #[test]
    fn block_with_and_without_numbers() {
        let full = block("hw", &chain(&[("o/a", Some(1)), ("o/b", Some(2))]));
        assert_eq!(
            full,
            "<!-- projectash:begin -->\nPart of **hw** · merge in order: o/a#1 → o/b#2\n<!-- projectash:end -->"
        );
        let first = block("hw", &chain(&[("o/a", Some(1)), ("o/b", None)]));
        assert!(first.contains("merge in order: o/a#1 → o/b\n"));
    }

    #[test]
    fn with_block_replaces_only_block() {
        let old = block("hw", &chain(&[("o/a", None)]));
        let new = block("hw", &chain(&[("o/a", Some(7))]));
        let body = format!("intro\r\n{old}\n\ntail  \n- x");
        assert_eq!(
            with_block(&body, &new).unwrap(),
            format!("intro\r\n{new}\n\ntail  \n- x")
        );
    }

    #[test]
    fn with_block_prepends_when_absent() {
        let b = block("hw", &chain(&[("o/a", Some(1))]));
        assert_eq!(with_block("hello", &b).unwrap(), format!("{b}\n\nhello"));
    }

    #[test]
    fn with_block_ambiguous_errors() {
        let b = block("hw", &chain(&[("o/a", Some(1))]));
        for body in [
            format!("{END}\nmid\n{BEGIN}"),
            format!("{b}\n\n{b}"),
            format!("{BEGIN}\nno end"),
            format!("no begin\n{END}"),
        ] {
            assert!(with_block(&body, &b).is_err(), "{body}");
        }
    }

    #[test]
    fn with_block_ignores_inline_and_fenced_markers() {
        let old = block("hw", &chain(&[("o/a", None)]));
        let new = block("hw", &chain(&[("o/a", Some(7))]));
        let prose = format!(
            "Docs: the block starts at `{BEGIN}` and ends at `{END}`.\n```\n{BEGIN}\n```\n"
        );
        let body = format!("{prose}\n{old}\n\ntail");
        assert_eq!(
            with_block(&body, &new).unwrap(),
            format!("{prose}\n{new}\n\ntail")
        );
        let inline_only = format!("see `{BEGIN}` … `{END}`");
        assert_eq!(
            with_block(&inline_only, &new).unwrap(),
            format!("{new}\n\n{inline_only}")
        );
    }

    #[test]
    fn with_block_idempotent() {
        let b = block("hw", &chain(&[("o/a", Some(1)), ("o/b", Some(2))]));
        let once = with_block("hello", &b).unwrap();
        assert_eq!(with_block(&once, &b).unwrap(), once);
    }

    #[test]
    fn title_rules() {
        assert_eq!(
            title("x\n# Faster encode\n# Other", "hw", "s"),
            "Faster encode"
        );
        assert_eq!(title("# hw\nbody", "hw", "last"), "last");
        assert_eq!(title("no heading\n## sub", "hw", "last"), "last");
        assert_eq!(title("", "hw", "last"), "last");
    }

    #[test]
    fn body_lists_subjects() {
        let b = block("hw", &chain(&[("o/a", None)]));
        let subjects = vec!["one".to_string(), "two".to_string()];
        assert_eq!(body(&b, &subjects), format!("{b}\n\n- one\n- two"));
    }
}
