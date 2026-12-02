# tui: the interactive dashboard (M8)
Tier: L (Opus, high; end-to-end, strict tests) · Depends on: board, layers, inbox · Est: 60 min · PR: `feat(ui): interactive dashboard`

## Goal
`projectash ui` shows spaces, projects, inbox and knowledge, and performs every action by running the CLI itself, so it can
never do anything the CLI can't.

## Read
SPEC §11.6 (layout, tabs, keys, footer, confirmation, worker threads), §16.4 (first paint < 200 ms), §16.5 (TUI tests);
architecture.md "model.rs" (TUI bullet) and Crate shape (M8 adds ratatui + crossterm); docs/plan/packets/board.md (`model::board`).

## Owns
src/ui/** (behind `#[cfg(feature = "tui")]`): `mod.rs` (the `ui` handler: terminal setup/restore, also on panic and error),
`app.rs` (state + key handling, pure), `view.rs` (rendering), `action.rs` (argv building + worker). Cargo.toml: `ratatui` and
`crossterm` as optional deps enabled by the default `tui` feature (take main's Cargo.lock on conflict and re-run `cargo check`).

## Behaviour
- Gather on a background std thread with `model::board(app, inst, spaces)` (explicit targets, never cwd) and
  `brain::{inbox, layers}`; paint placeholders first; refresh after each action.
- `App` state: tab (Projects, Inbox, Knowledge), selection, pending confirm, running action, last output. `fn on_key(&mut self,
  KeyEvent) -> Option<Action>` is pure. Keys per §11.6: j/k/arrows, Enter/o open, n new (inline form: name, repos), a add,
  u update, s sync, p push, r pr, f fork, d done, l learn, / find (Knowledge → recall), e edit inbox in `$EDITOR`, t triage, ? help, q quit.
- `fn argv(action, &selection) -> Vec<String>`: the exact CLI argv (`-C <ws>` or the project name), shown in the footer as
  `$ pa <args>`; d, p, r first show the CLI's confirmation text, then add `-y`. Run `current_exe()` with that argv on a worker
  thread capturing output; show a progress line; never block the UI loop.
- Without the feature, the M0 stub message stays.

## Tests (unit; ratatui `TestBackend` for frames)
`keys_move_and_switch_tabs` · `argv_for_every_action` (table: action × selection → argv) · `destructive_actions_need_confirm`
· `confirm_adds_yes` · `footer_shows_cli_command` · `projects_frame_snapshot` (insta of a fixed `Board`) · `inbox_frame_snapshot`
· `knowledge_frame_snapshot` · `placeholder_before_gather` · `worker_output_captured` (runs `/bin/echo` as the "exe").
`cargo check --no-default-features` must still pass (CI runs it).

## Done when
The queue.md done rule holds and the tests above pass. Smoke in a real terminal: `projectash ui` opens, `q` restores the terminal.

## Ship
Branch `p-tui`, worktree `../projectash-tui`, target clone `/Users/ash/Projects/.projectash-target-tui` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
