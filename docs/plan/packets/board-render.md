# board-render: board renderer
Tier: S (Opus, medium) · Depends on: types · Est: 20 min · PR: `feat(views): board renderer`

## Goal
Pure renderer and next-command rule for `projectash board`, ready before the board gather exists.

## Read
SPEC §11.4; M6.md §2 (exact lines, truncation, brain line, next priority); architecture.md "model.rs" M6 comment
(`SpaceSummary`, `BrainHealth`, `Board`); docs/plan/packets/types.md.

## Owns
src/views/board.rs (new). views.rs gets `pub mod board;`.

## Provides
- `pub fn render_board(b: &Board, now: DateTime<Utc>, o: &Out) -> Vec<String>`: per space a line
  `artcraft  ~/Projects/artCraft  synced 12m ago  8 repos` (`never synced` when `synced` is None), then one indented row per
  project `name  blueprint  ↑8  ● 1  PR 1 open · 1 draft  1d`, with `✓ merged … → done` or `stale` as SPEC §11.4 shows; names
  longer than 22 chars cut to 21 + `…`. Rows align across the whole board (`out::table`). Then the brain line
  `brain ~/projectash: inbox 7 (oldest 9d) · 1 import batch · 2 files over budget · 3 commits unpushed` with only non-zero
  parts, or `brain ~/projectash: ok`.
- `pub fn render_boards(bs: &[Board], now, o) -> Vec<String>` for `--all`: each block headed by the instance name.
- `pub fn next_for_board(b: &Board) -> String`: inbox, imports or over-budget → `projectash triage`; a merged project →
  `projectash done <p>`; unpushed brain → `projectash save`; no projects → `projectash new NAME REPO`; else
  `projectash open <most recently touched>`.

## Tests (unit + insta)
`board_snapshot` (two spaces, a merged project, an inbox entry) · `board_never_synced` · `brain_line_parts` (each part alone,
all zero → ok) · `long_name_truncated` · `boards_all_headers` · `next_for_board_priority_table`. Fix `now`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-board-render`, worktree `../projectash-board-render`, target clone `/Users/ash/Projects/.projectash-target-board-render` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
