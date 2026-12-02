# board: board and the no-argument summary
Tier: M (Opus, high) · Depends on: state, worktree, board-render, inbox · Est: 25 min · PR: `feat(views): board and summary`

## Goal
`projectash board [--all]` shows everything in flight plus brain health, and bare `projectash` always answers "where am I,
what's next".

## Read
SPEC §6 (no-argument behaviour), §11.4; M6.md §1–3 and its views tests; architecture.md "model.rs" (M6 types);
docs/plan/packets/board-render.md, state.md (`model::projects`).

## Owns
model.rs: below the `// --- M6: Board` marker, `pub fn board(app: &App, inst: &Instance, spaces: &[Space]) -> Result<Board>`.
views.rs: the `board` and `summary` handlers. tests/cli/board.rs (new) + its line in tests/cli.rs.

## Behaviour
- `board()` per M6.md §1: per space `synced` = newest `sync::last_fetch` over its mirrors, `repos` = registered count,
  `projects` = `model::projects(app, space, false)` (no network). BrainHealth: inbox count + oldest date, `import_batches` =
  count of `spaces/*/imported/*`, `over_budget` paths, `unpushed` = `git rev-list --count @{u}..HEAD` in the brain when an
  upstream exists. Nothing from cwd inside `board()` (the TUI calls it).
- `board`: every space of the located instance; `--all` every registered instance (`render_boards`). Then `→ next_for_board`.
  `--json`: `{"board": Board, "next"}` (`--all`: `{"boards": [Board], "next"}`).
- `summary` (no subcommand) per M6.md §3: no instances → M0's message; located project ≠ `main` → `status`; located `main`
  workspace or cwd inside a space root → board for that space only; anywhere else → board for the instance. `--json` follows the view.

## Tests (tests/cli/board.rs)
`board_snapshot` (two spaces, one merged project, one inbox entry; insta, `env.redact`) · `board_all_instances` ·
`board_brain_line_parts` · `board_json` · `board_makes_no_gh_calls` · `summary_in_workspace_is_status` ·
`summary_in_space_root_is_space_board` · `summary_elsewhere_is_board` · `summary_without_setup_unchanged`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-board`, worktree `../projectash-board`, target clone `/Users/ash/Projects/.projectash-target-board` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
