//! Three-way merge of an append-mostly brain file (inbox.md, learnings.md): every line either side added
//! is kept, every base line either side removed stays removed (SPEC §10.8).
//!
//! git's `merge=union` keeps both sides of a conflicting hunk. When one clone triages (removes or rewrites
//! lines) while another appends next to them, union brings the removed lines back. `save` runs this merge
//! after its rebase and commits the difference, so triage sticks and no added line is lost.

/// Above this many base × side lines left after trimming the common ends, `merge` gives up (`None`) and
/// git's union result stands: the brain's budgets keep real files far below it.
const MAX_CELLS: usize = 4_000_000;

/// Merge `ours` (origin's version) and `theirs` (this clone's) against their common `base`. `None` when
/// the files are too large to diff here. Lines compare without their line ending; the result ends with a
/// newline unless it is empty.
pub fn merge(base: &str, ours: &str, theirs: &str) -> Option<String> {
    let base: Vec<&str> = base.lines().collect();
    let ours: Vec<&str> = ours.lines().collect();
    let theirs: Vec<&str> = theirs.lines().collect();
    let o = diff(&base, &ours)?;
    let t = diff(&base, &theirs)?;
    let mut out: Vec<&str> = Vec::new();
    for i in 0..=base.len() {
        both_inserted(&mut out, &o.inserted[i], &t.inserted[i]);
        if i < base.len() && o.kept[i] && t.kept[i] {
            out.push(base[i]);
        }
    }
    let mut s = out.join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    Some(s)
}

/// Like git's union: lines both sides inserted at the start or end of the same place once, then origin's
/// other lines, then this clone's.
fn both_inserted<'a>(out: &mut Vec<&'a str>, ours: &[&'a str], theirs: &[&'a str]) {
    let pre = ours.iter().zip(theirs).take_while(|(a, b)| a == b).count();
    let suf = ours[pre..]
        .iter()
        .rev()
        .zip(theirs[pre..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    out.extend(&ours[..ours.len() - suf]);
    out.extend(&theirs[pre..theirs.len() - suf]);
    out.extend(&ours[ours.len() - suf..]);
}

/// How one side changed the base: which base lines it kept, and the lines it inserted before each base
/// line (`inserted[base.len()]` holds what it appended).
struct Diff<'a> {
    kept: Vec<bool>,
    inserted: Vec<Vec<&'a str>>,
}

/// A longest-common-subsequence diff, after trimming the common prefix and suffix (an append-only change
/// leaves nothing to compare).
fn diff<'a>(base: &[&'a str], side: &[&'a str]) -> Option<Diff<'a>> {
    let pre = base.iter().zip(side).take_while(|(a, b)| a == b).count();
    let suf = base[pre..]
        .iter()
        .rev()
        .zip(side[pre..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let b = &base[pre..base.len() - suf];
    let s = &side[pre..side.len() - suf];
    let (n, m) = (b.len(), s.len());
    if n.saturating_mul(m) > MAX_CELLS {
        return None;
    }
    // lcs[i * (m + 1) + j]: the LCS length of b[i..] and s[j..].
    let w = m + 1;
    let mut lcs = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i * w + j] = if b[i] == s[j] {
                lcs[(i + 1) * w + j + 1] + 1
            } else {
                lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
            };
        }
    }
    let mut kept = vec![true; base.len()];
    let mut inserted: Vec<Vec<&str>> = vec![Vec::new(); base.len() + 1];
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && b[i] == s[j] {
            i += 1;
            j += 1;
        } else if j < m && (i == n || lcs[i * w + j + 1] >= lcs[(i + 1) * w + j]) {
            // Insert before deleting, so a rewritten line lands where the old one was.
            inserted[pre + i].push(s[j]);
            j += 1;
        } else {
            kept[pre + i] = false;
            i += 1;
        }
    }
    Some(Diff { kept, inserted })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(base: &str, ours: &str, theirs: &str) -> String {
        merge(base, ours, theirs).unwrap()
    }

    #[test]
    fn both_append() {
        let base = "# Inbox\n- a\n";
        assert_eq!(
            m(base, "# Inbox\n- a\n- b\n", "# Inbox\n- a\n- c\n"),
            "# Inbox\n- a\n- b\n- c\n"
        );
    }

    #[test]
    fn triage_on_one_side_sticks_while_the_other_appends() {
        let base = "# Inbox\n- a\n- b\n";
        let triaged = "# Inbox\n";
        let appended = "# Inbox\n- a\n- b\n- c\n";
        assert_eq!(m(base, triaged, appended), "# Inbox\n- c\n");
        assert_eq!(m(base, appended, triaged), "# Inbox\n- c\n");
    }

    #[test]
    fn an_edit_on_one_side_replaces_the_line() {
        let base = "# L\n- old\n";
        assert_eq!(
            m(base, "# L\n- new\n", "# L\n- old\n- more\n"),
            "# L\n- new\n- more\n"
        );
    }

    #[test]
    fn edits_on_both_sides_keep_both_versions() {
        let base = "# L\n- old\n";
        assert_eq!(
            m(base, "# L\n- ours\n", "# L\n- theirs\n"),
            "# L\n- ours\n- theirs\n"
        );
    }

    #[test]
    fn the_same_lines_added_on_both_sides_are_kept_once() {
        assert_eq!(
            m("# L\n", "# L\n- same\n", "# L\n- same\n"),
            "# L\n- same\n"
        );
        assert_eq!(
            m("# L\n", "# L\n- x\n- y\n", "# L\n- x\n- z\n"),
            "# L\n- x\n- y\n- z\n"
        );
    }

    #[test]
    fn a_line_added_under_a_heading_stays_there() {
        let base = "## A\n- a\n\n## B\n- b\n";
        assert_eq!(
            m(
                base,
                "## A\n- a\n- a2\n\n## B\n- b\n",
                "## A\n- a\n\n## B\n- b\n- b2\n"
            ),
            "## A\n- a\n- a2\n\n## B\n- b\n- b2\n"
        );
    }

    #[test]
    fn deleting_everything_on_both_sides_leaves_an_empty_file() {
        assert_eq!(m("- a\n", "", ""), "");
    }

    #[test]
    fn a_missing_final_newline_is_not_a_change() {
        assert_eq!(m("- a", "- a\n- b\n", "- a"), "- a\n- b\n");
    }
}
