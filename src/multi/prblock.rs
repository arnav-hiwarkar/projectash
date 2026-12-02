//! Text of linked PRs (SPEC §8.3): the managed block, swapping it into a body, title and first body.
//! Pure: strings in, strings out.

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

/// `body` with its managed block (BEGIN through END, inclusive) replaced by `block`. Without a
/// well-ordered block, `block` is prepended. Text outside the block is kept byte for byte.
pub fn with_block(body: &str, block: &str) -> String {
    if let Some(start) = body.find(BEGIN)
        && let Some(rel) = body[start..].find(END)
    {
        let end = start + rel + END.len();
        return format!("{}{block}{}", &body[..start], &body[end..]);
    }
    format!("{block}\n\n{body}")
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
            with_block(&body, &new),
            format!("intro\r\n{new}\n\ntail  \n- x")
        );
    }

    #[test]
    fn with_block_prepends_when_absent() {
        let b = block("hw", &chain(&[("o/a", Some(1))]));
        assert_eq!(with_block("hello", &b), format!("{b}\n\nhello"));
    }

    #[test]
    fn with_block_end_before_begin_prepends() {
        let b = block("hw", &chain(&[("o/a", Some(1))]));
        let body = format!("{END}\nmid\n{BEGIN}");
        assert_eq!(with_block(&body, &b), format!("{b}\n\n{body}"));
    }

    #[test]
    fn with_block_idempotent() {
        let b = block("hw", &chain(&[("o/a", Some(1)), ("o/b", Some(2))]));
        let once = with_block("hello", &b);
        assert_eq!(with_block(&once, &b), once);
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
