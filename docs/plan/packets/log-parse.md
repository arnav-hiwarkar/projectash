# log-parse: brain log parsing
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(memory): brain log parsing`

## Goal
Parse brain commit subjects (`kind(scope): summary`) into entries, filter them, and render `projectash log`.

## Read
SPEC §11.5; M3.md §5 second bullet; architecture.md "Output, errors, commits" (commit subject shapes).

## Owns
src/memory/log.rs (new). memory.rs gets `mod log;` (plus `pub use` of what you export).

## Provides
- `#[derive(Serialize)] pub struct Entry { pub date: String, pub kind: String, pub scope: String, pub summary: String }`.
- `pub fn parse(line: &str) -> Option<Entry>`: input is `<date>\x1f<subject>` (from `git log --date=short
  --format=%ad%x1f%s`). `kind(scope): summary` → all three; `kind: summary` → empty scope; anything else → kind `other`,
  summary = whole subject. A line without `\x1f` → `None`.
- `pub fn layer_text(scope: &Scope) -> String`: `global`, `space`, `repo:<r>`, `project` (the caller swaps `project` for the
  located project name).
- `pub fn filter(entries: Vec<Entry>, project: Option<&str>, layer: Option<&str>, n: usize) -> Vec<Entry>`: keep
  `scope == project` / `scope == layer` when given; first `n`.
- `pub fn render(entries: &[Entry]) -> Vec<String>`: `date  kind  scope  summary` via `out::table`.
- `pub fn next(entries: &[Entry]) -> Option<String>`: `projectash triage` when more than half the entries are `learn`.

## Tests (unit)
`parse_kinds` (`learn(repo:x): …`, `save: sync`, `Merge branch …` → other) · `parse_without_separator` · `filter_project_and_layer`
· `filter_limit` · `render_rows` · `next_when_learn_dominates`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-log-parse`, worktree `../projectash-log-parse`, target clone `/Users/ash/Projects/.projectash-target-log-parse` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
