# md: markdown section helpers
Tier: S (Opus, medium) · Depends on: m0 · Est: 20 min · PR: `feat(md): markdown section helpers`

## Goal
One small, fence-aware module for the markdown operations context, memory, resume and pr all need.

## Read
SPEC §10.2 (embedding rules), §10.4 and §10.6 (notes sections); M2a.md §4 second bullet; M3.md §1 (append_to_section).

## Owns
src/md.rs (new). main.rs gets `mod md;`.

## Provides (all pure; a line inside a ``` or ~~~ fence is never a heading)
- `pub fn first_h1(doc: &str) -> Option<String>`: the text of the first `# ` line.
- `pub fn h2_headings(doc: &str) -> Vec<String>`: texts of `## ` lines, in order.
- `pub fn section_body(doc: &str, heading: &str) -> Option<String>`: the lines under `## <heading>` (exact text, case-sensitive)
  up to the next `## ` or `# `, trimmed of leading/trailing blank lines. `None` if the heading is absent.
- `pub fn append_to_section(doc: &str, heading: &str, bullet: &str) -> String`: inserts `bullet` as the last non-blank line of
  that section (before the blank lines that precede the next heading). Missing section → append `\n## <heading>\n\n<bullet>\n`
  (one blank line before it). The result always ends with exactly one `\n`.
- `pub fn demote(doc: &str, levels: usize) -> String`: drops a first-line `# ` title (and the blank lines after it), then adds
  `levels` `#` to every other ATX heading, capped at six.
- `pub fn frontmatter(doc: &str) -> (Option<String>, Option<String>)`: `name:` and `description:` from between a leading `---`
  line and the next `---` line; values trimmed, surrounding quotes removed.

## Tests (unit)
`first_h1_skips_fences` · `h2_headings_skips_fences` · `section_body_cases` (present, missing, last section, empty) ·
`append_to_existing_section` · `append_before_next_section` · `append_creates_missing_section` · `append_to_empty_doc` ·
`demote_drops_title_and_caps_at_six` · `demote_skips_fenced_code` · `frontmatter_cases` (quotes, missing, no frontmatter).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-md`, worktree `../projectash-md`, target clone `/Users/ash/Projects/.projectash-target-md` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
