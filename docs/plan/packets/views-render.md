# views-render: status and ls renderers
Tier: S (Opus, medium) · Depends on: types · Est: 25 min · PR: `feat(views): status and ls renderers`

## Goal
Pure renderers for `status` and `ls` plus the "what next" rule, so the `state` and `ls` packets only gather and print.

## Read
SPEC §11.1–11.3; M2b.md §2 and §3 (exact columns, cells, next-command priority); architecture.md "Output" (symbols, `table`);
docs/plan/packets/types.md (`ProjectSummary`, `RepoState`, `Pr`, `views::fmt::age`).

## Owns
src/views/render.rs (new). views.rs gets `pub mod render;`.

## Provides (all pure; `o: &Out` supplies `sym()`/`paint()`; tests use `Out::default()`, and `Out { ascii: true, ..Default::default() }`)
- `pub fn render_status(s: &ProjectSummary, now: DateTime<Utc>, o: &Out) -> Vec<String>`: header
  `fix-x · demo · fix · 6d · notes updated 1d ago`; table `repo  branch  ↑  ↓main  local  PR` (`↓<base>` when every base is the
  same, else `↓base` and the base in each cell); local = `clean` / `● 2` / `missing` / `rebase in progress` (also merge,
  cherry-pick); detached branch → `(detached)`; PR = `#88  open  ✓ checks` / `—` (draft → `draft`, merged → `merged`, failing
  → `✗ checks`, pending → `… checks`, none → no checks part); footer `inbox: N from this project · issues: a, b` with only the
  parts that exist. Uses `out::table`. Does not print the `→` line.
- `pub fn next_for(s: &ProjectSummary) -> String`: the M2b.md §2 priority list, exactly (update paused → missing worktree →
  op in progress → merged → behind → unpushed / unpublished ahead → ahead with no PR → `projectash resume`). Returns the command text without `→`.
- `pub fn render_ls(ps: &[ProjectSummary], now: DateTime<Utc>, o: &Out) -> Vec<String>`: columns
  `project  blueprint  repos  ↑  local  PRs  touched` + trailing `→ done` (merged) or `stale`. ↑ = sum of ahead; local =
  `clean` / `● n` (sum of dirty); PRs = `1 open 1 dr` / `✓ merged` / `—`; touched = `age`.
- `pub fn next_for_ls(ps: &[ProjectSummary]) -> String`: first merged → `projectash done <p>`; none → `projectash new NAME REPO`;
  else `projectash open <most recently touched>`.

## Consumes
`model::*` types, `views::fmt::age`, `out::{table, Out, Sym, Tone}`.

## Tests (unit + insta)
`status_clean_snapshot` · `status_ahead_behind_dirty_snapshot` · `status_mixed_bases` · `status_missing_and_rebase` ·
`status_pr_cells` (open ✓, draft, failing, merged) · `status_ascii_snapshot` · `next_for_priority_table` (one case per rule,
in priority order) · `ls_snapshot` (a merged row, a stale row, a clean row) · `next_for_ls_cases`. Fix `now` in every test.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-views-render`, worktree `../projectash-views-render`, target clone `/Users/ash/Projects/.projectash-target-views-render` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
