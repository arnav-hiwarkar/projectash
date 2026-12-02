# shell: shell-init and completions commands
Tier: S (Opus, medium) · Depends on: m0, shell-init-text · Est: 15 min · PR: `feat(shell): shell-init and completions`

## Goal
`eval "$(projectash shell-init zsh)"` defines `pa` (with `pa cd`) and completion; `projectash completions SHELL` prints the script.

## Read
SPEC §12; M6.md §4 and its shell tests; docs/plan/packets/shell-init-text.md; architecture.md Crate shape (M6 adds clap_complete).

## Owns
- src/shell.rs: the `shell_init` and `completions` handlers (leave `prompt` as M0 wrote it).
- tests/cli/shell.rs.
- Cargo.toml: add `clap_complete` (same major as clap). On a Cargo.lock conflict take main's and re-run `cargo check`.

## Provides
- `completions SHELL`: `clap_complete::generate(shell, &mut Cli::command(), "projectash", &mut stdout)`.
- `shell-init SHELL`: name = `views.shortcut` of the located instance, `pa` when there is no instance or config (never fails).
  Print `init::function(kind, name)`, then the completion script, then `init::wiring(kind, name)`.

## Consumes
`shell::init::{function, wiring}`, `cli::{Cli, ShellKind}`, `App::instance` (errors → default name).

## Tests (tests/cli/shell.rs)
`shell_init_snapshots` (zsh, bash, fish; insta over the first and last 5 lines so the clap script can change freely) ·
`shell_init_uses_configured_shortcut` (`views.shortcut = "px"` in projectash.toml) · `shell_init_without_config` ·
`completions_mentions_subcommands` (bash output contains `space` and `learn`) · `pa_cd_works_in_bash`
(`/bin/bash -c 'eval "$(projectash shell-init bash)"; pa cd <name>; pwd'` with a hand-made `work/<name>` folder and
`.projectash/workspace.toml`, or skip with a note if `path` is not implemented yet on main; skip if /bin/bash is missing).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-shell`, worktree `../projectash-shell`, target clone `/Users/ash/Projects/.projectash-target-shell` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
