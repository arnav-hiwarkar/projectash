//! Markdown section helpers shared by context, memory, resume and pr (SPEC §10.2, §10.4, §10.6).
//!
//! All functions are pure. A line inside a ``` or ~~~ fence is never a heading.

/// Tracks whether we are inside a fenced code block, line by line.
#[derive(Default)]
pub(crate) struct Fence {
    open: Option<(char, usize)>,
}

impl Fence {
    /// Feeds one line; returns true if the line is markdown (not part of a fence).
    pub(crate) fn is_markdown(&mut self, line: &str) -> bool {
        let t = line.trim_start();
        let marker = t.chars().next().filter(|c| *c == '`' || *c == '~');
        let run = marker.map_or(0, |c| t.chars().take_while(|x| *x == c).count());
        match (self.open, marker) {
            (None, Some(c)) if run >= 3 => {
                self.open = Some((c, run));
                false
            }
            (Some((c, n)), Some(m)) if m == c && run >= n && t[run..].trim().is_empty() => {
                self.open = None;
                false
            }
            (Some(_), _) => false,
            (None, _) => true,
        }
    }
}

/// Lines paired with whether each is markdown (outside any fence).
pub(crate) fn scan(doc: &str) -> Vec<(&str, bool)> {
    let mut fence = Fence::default();
    doc.lines().map(|l| (l, fence.is_markdown(l))).collect()
}

/// The line that closes the fence `doc` ends inside (same marker, same length), if it does.
pub fn unclosed_fence(doc: &str) -> Option<String> {
    let mut fence = Fence::default();
    doc.lines().for_each(|l| {
        fence.is_markdown(l);
    });
    fence.open.map(|(c, n)| c.to_string().repeat(n))
}

fn h1_text(line: &str) -> Option<&str> {
    line.strip_prefix("# ").map(str::trim)
}

fn h2_text(line: &str) -> Option<&str> {
    line.strip_prefix("## ").map(str::trim)
}

/// A `# ` or `## ` line: the end of a `##` section.
fn ends_section(line: &str) -> bool {
    h1_text(line).is_some() || h2_text(line).is_some()
}

/// The text of the first `# ` line.
pub fn first_h1(doc: &str) -> Option<String> {
    scan(doc)
        .into_iter()
        .filter(|(_, md)| *md)
        .find_map(|(l, _)| h1_text(l).map(str::to_string))
}

/// Texts of `## ` lines, in order.
pub fn h2_headings(doc: &str) -> Vec<String> {
    scan(doc)
        .into_iter()
        .filter(|(_, md)| *md)
        .filter_map(|(l, _)| h2_text(l).map(str::to_string))
        .collect()
}

/// Index range (start of body, end exclusive) of the section under `## <heading>`.
fn section_range(lines: &[(&str, bool)], heading: &str) -> Option<(usize, usize)> {
    let h = lines
        .iter()
        .position(|(l, md)| *md && h2_text(l) == Some(heading))?;
    let end = lines[h + 1..]
        .iter()
        .position(|(l, md)| *md && ends_section(l))
        .map_or(lines.len(), |i| h + 1 + i);
    Some((h + 1, end))
}

/// The lines under `## <heading>` up to the next `## ` or `# `, trimmed of
/// leading/trailing blank lines. `None` if the heading is absent.
pub fn section_body(doc: &str, heading: &str) -> Option<String> {
    let lines = scan(doc);
    let (start, end) = section_range(&lines, heading)?;
    let body: Vec<&str> = lines[start..end].iter().map(|(l, _)| *l).collect();
    let first = body.iter().position(|l| !l.trim().is_empty());
    let last = body.iter().rposition(|l| !l.trim().is_empty());
    Some(match (first, last) {
        (Some(a), Some(b)) => body[a..=b].join("\n"),
        _ => String::new(),
    })
}

/// Inserts `bullet` as the last non-blank line of the `## <heading>` section.
/// A missing section is appended at the end, after one blank line.
/// The result always ends with exactly one `\n`.
pub fn append_to_section(doc: &str, heading: &str, bullet: &str) -> String {
    let scanned = scan(doc);
    let Some((start, end)) = section_range(&scanned, heading) else {
        let head = doc.trim_end();
        let sep = if head.is_empty() { "" } else { "\n\n" };
        return format!("{head}{sep}## {heading}\n\n{bullet}\n");
    };
    let mut lines: Vec<&str> = scanned.iter().map(|(l, _)| *l).collect();
    match lines[start..end].iter().rposition(|l| !l.trim().is_empty()) {
        Some(i) => lines.insert(start + i + 1, bullet),
        None => {
            let mut insert = vec!["", bullet];
            if end < lines.len() {
                insert.push("");
            }
            lines.splice(start..end, insert);
        }
    }
    let mut out = lines.join("\n").trim_end_matches('\n').to_string();
    out.push('\n');
    out
}

/// Level of an ATX heading line (1..=6), if it is one.
fn atx_level(line: &str) -> Option<usize> {
    let n = line.chars().take_while(|c| *c == '#').count();
    let rest = &line[n..];
    ((1..=6).contains(&n) && (rest.is_empty() || rest.starts_with(' '))).then_some(n)
}

/// Drops a first-line `# ` title (and the blank lines after it), then adds
/// `levels` `#` to every other ATX heading, capped at six. A later `# ` counts as a `## `, so no
/// heading lands above `levels + 2`. Fenced code is untouched.
pub fn demote(doc: &str, levels: usize) -> String {
    let lines = scan(doc);
    let mut skip = 0;
    if lines.first().is_some_and(|(l, _)| h1_text(l).is_some()) {
        skip = 1;
        while lines.get(skip).is_some_and(|(l, _)| l.trim().is_empty()) {
            skip += 1;
        }
    }
    let mut out: Vec<String> = lines[skip..]
        .iter()
        .map(|(l, md)| match atx_level(l).filter(|_| *md) {
            Some(n) => {
                let to = (n.max(2) + levels).min(6);
                format!("{}{}", "#".repeat(to), &l[n..])
            }
            None => (*l).to_string(),
        })
        .collect();
    if doc.ends_with('\n') && !out.is_empty() {
        out.push(String::new());
    }
    out.join("\n")
}

/// `name:` and `description:` from a leading `---` … `---` block.
/// Values are trimmed and surrounding quotes removed.
pub fn frontmatter(doc: &str) -> (Option<String>, Option<String>) {
    let mut lines = doc.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return (None, None);
    }
    let (mut name, mut description) = (None, None);
    for line in lines {
        if line.trim_end() == "---" {
            return (name, description);
        }
        if let Some((k, v)) = line.split_once(':') {
            let slot = match k.trim() {
                "name" => &mut name,
                "description" => &mut description,
                _ => continue,
            };
            *slot = Some(unquote(v.trim()).to_string());
        }
    }
    (None, None)
}

fn unquote(v: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = v.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
            return inner;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_h1_skips_fences() {
        let doc = "```\n# not a title\n```\n~~~sh\n# comment\n~~~\n# Real\n# Second\n";
        assert_eq!(first_h1(doc).as_deref(), Some("Real"));
        assert_eq!(first_h1("no heading\n## h2\n"), None);
        assert_eq!(first_h1("````\n```\n# inside\n````\n"), None);
    }

    #[test]
    fn h2_headings_skips_fences() {
        let doc = "# T\n## One\n```md\n## Fenced\n```\n### Three\n## Two\n~~~\n## Tilde\n~~~\n";
        assert_eq!(h2_headings(doc), vec!["One", "Two"]);
    }

    #[test]
    fn section_body_cases() {
        let doc =
            "# T\n\n## Status\n\nworking\n### sub\ndetail\n\n## Empty\n\n## Last\n\n- a\n- b\n\n";
        assert_eq!(
            section_body(doc, "Status").as_deref(),
            Some("working\n### sub\ndetail")
        );
        assert_eq!(section_body(doc, "Empty").as_deref(), Some(""));
        assert_eq!(section_body(doc, "Last").as_deref(), Some("- a\n- b"));
        assert_eq!(section_body(doc, "Missing"), None);
        assert_eq!(section_body(doc, "status"), None);
        let fenced = "## A\n```\n## B\n```\nx\n# Top\ny\n";
        assert_eq!(
            section_body(fenced, "A").as_deref(),
            Some("```\n## B\n```\nx")
        );
    }

    #[test]
    fn append_to_existing_section() {
        let doc = "# T\n\n## Learnings\n\n- one\n";
        assert_eq!(
            append_to_section(doc, "Learnings", "- two"),
            "# T\n\n## Learnings\n\n- one\n- two\n"
        );
        let trailing = "## Learnings\n- one\n\n\n";
        assert_eq!(
            append_to_section(trailing, "Learnings", "- two"),
            "## Learnings\n- one\n- two\n"
        );
    }

    #[test]
    fn append_before_next_section() {
        let doc = "## Next steps\n\n- a\n\n## Learnings\n\n- l\n";
        assert_eq!(
            append_to_section(doc, "Next steps", "- b"),
            "## Next steps\n\n- a\n- b\n\n## Learnings\n\n- l\n"
        );
        let empty = "## Status\n## Next\n";
        assert_eq!(
            append_to_section(empty, "Status", "- s"),
            "## Status\n\n- s\n\n## Next\n"
        );
        let fenced = "## A\n```\n## B\n```\n\n## C\n";
        assert_eq!(
            append_to_section(fenced, "A", "- x"),
            "## A\n```\n## B\n```\n- x\n\n## C\n"
        );
    }

    #[test]
    fn append_creates_missing_section() {
        assert_eq!(
            append_to_section("# T\n\n## Status\n\nok\n\n\n", "Learnings", "- l"),
            "# T\n\n## Status\n\nok\n\n## Learnings\n\n- l\n"
        );
        assert_eq!(
            append_to_section("# T", "Learnings", "- l"),
            "# T\n\n## Learnings\n\n- l\n"
        );
    }

    #[test]
    fn append_to_empty_doc() {
        assert_eq!(
            append_to_section("", "Learnings", "- l"),
            "## Learnings\n\n- l\n"
        );
        assert_eq!(
            append_to_section("\n\n", "Learnings", "- l"),
            "## Learnings\n\n- l\n"
        );
    }

    #[test]
    fn demote_drops_title_and_caps_at_six() {
        let doc = "# Title\n\n\nIntro\n## A\n### B\n#### C\n##### D\n###### E\n#hashtag\n";
        assert_eq!(
            demote(doc, 3),
            "Intro\n##### A\n###### B\n###### C\n###### D\n###### E\n#hashtag\n"
        );
        assert_eq!(demote("Intro\n# Later\n", 1), "Intro\n### Later\n");
        assert_eq!(
            demote("# T\n# Later\n## Sub\n", 2),
            "#### Later\n#### Sub\n"
        );
        assert_eq!(demote("# Only", 2), "");
    }

    #[test]
    fn demote_skips_fenced_code() {
        let doc = "## Run\n```sh\n# comment\n## also\n```\n~~~\n# x\n~~~\n## After\n";
        assert_eq!(
            demote(doc, 3),
            "##### Run\n```sh\n# comment\n## also\n```\n~~~\n# x\n~~~\n##### After\n"
        );
    }

    #[test]
    fn unclosed_fence_cases() {
        assert_eq!(unclosed_fence("a\n```\nb\n```\n"), None);
        assert_eq!(
            unclosed_fence("a\n````sh\nb\n```\n").as_deref(),
            Some("````")
        );
        assert_eq!(unclosed_fence("~~~\nx").as_deref(), Some("~~~"));
        assert_eq!(unclosed_fence(""), None);
    }

    #[test]
    fn frontmatter_cases() {
        let quoted =
            "---\nname: \"review\"\ndescription: 'Review a PR: carefully'\nother: x\n---\n# Body\n";
        assert_eq!(
            frontmatter(quoted),
            (Some("review".into()), Some("Review a PR: carefully".into()))
        );
        let plain = "---\nname:  ship  \n---\n";
        assert_eq!(frontmatter(plain), (Some("ship".into()), None));
        assert_eq!(frontmatter("# No frontmatter\nname: x\n"), (None, None));
        assert_eq!(frontmatter("---\nname: x\n"), (None, None));
        assert_eq!(frontmatter(""), (None, None));
    }
}
