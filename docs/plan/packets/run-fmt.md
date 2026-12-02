# run-fmt: run summary and fork/review names
Tier: S (Opus, medium) · Depends on: m0 · Est: 10 min · PR: `feat(multi): run summary and project names`

## Goal
Small pure helpers for `run`, `fork` and `review`.

## Read
SPEC §8.1, §8.4, §8.5; M5.md §5 (headers, summary, exit 127) and §7 (fork and review names).

## Owns
src/multi/fmt.rs (new). multi.rs gets `mod fmt;` (plus `pub use` of what you export).

## Provides
- `pub fn header(repo: &str) -> String` → `== repo ==`.
- `pub struct RunResult { pub repo: String, pub code: i32, pub secs: f64, pub err: Option<String> }`;
  `pub fn render_summary(rs: &[RunResult]) -> Vec<String>`: `repo  exit  time` rows (`0.4s`, `12s`, `2m03s`), a spawn error
  shows `127` and the message after the time; `pub fn any_failed(rs) -> bool`.
- `pub fn fork_name(parent: &str, taken: impl Fn(&str) -> bool) -> String` → first free `<parent>-2`, `-3`, ….
- `pub fn review_name(repo: &str, pr: u64) -> String` → `review-<repo>-<pr>`.

## Tests (unit)
`header_format` · `summary_rows_and_times` · `summary_spawn_error` · `fork_name_skips_taken` · `review_name_format`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-run-fmt`, worktree `../projectash-run-fmt`, target clone `/Users/ash/Projects/.projectash-target-run-fmt` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
