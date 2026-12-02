# recall-match: recall matcher and ranking
Tier: M (Opus, high) · Depends on: m0 · Est: 20 min · PR: `feat(memory): recall matcher and ranking`

## Goal
Given brain files already read and labelled, find and rank the lines that answer a recall query.

## Read
SPEC §10.5; M3.md §3 (files, labels, rank order, line vs section hits, scope, `-n`, output and JSON).

## Owns
src/memory/recall.rs (new). memory.rs gets `mod recall;` (plus `pub use` of what you export).

## Provides
- `pub struct Source { pub label: String, pub path: String /*brain-relative*/, pub text: String, pub description_only: bool }`.
  Labels: `project`, `repo:<r>`, `space:<s>`, `global`, `project:<other>`, `archive`. `description_only` (workflow SKILL.md):
  only lines starting `description:` can hit, and there are no section hits.
- `pub fn rank(label: &str) -> u8`: project 0, repo:* 1, space:* 2, global 3, project:* 4, archive 5.
- `#[derive(Serialize)] pub struct Hit { pub layer: String, pub path: String, pub line: usize /*1-based*/, pub text: String }`.
- `pub fn search(sources: &[Source], query: &[String], scope: Option<&Scope>, n: usize) -> Vec<Hit>`: query words are
  case-insensitive substrings. A line with every word is a hit. A `#`-section (from a heading of any level to the next heading)
  whose lines together contain every word yields its heading line as a hit. Each (path, line) once. Sort by rank, then path,
  then line; stop at `n`. `text` trimmed and cut to 100 chars with `…`. Scope: `Project` → label `project`; `Space` → labels
  starting `space:`; `Global` → `global`; `Repo(r)` → `repo:<r>`.
- `pub fn render_hits(hits: &[Hit]) -> Vec<String>`: `layer  path:line  text` via `out::table`.

## Consumes
`cli::Scope`, `out::table`.

## Tests (unit)
`line_hit_all_words` · `section_hit_uses_heading_line` · `no_duplicate_lines` · `rank_project_before_global` ·
`scope_filters_layers` · `limit_n` · `description_only_sources` · `text_truncated_to_100` · `render_rows`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-recall-match`, worktree `../projectash-recall-match`, target clone `/Users/ash/Projects/.projectash-target-recall-match` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
