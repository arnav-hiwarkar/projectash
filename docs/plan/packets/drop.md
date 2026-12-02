# drop: remove one repo from a project; remove rename
Tier: M (Opus, high) · Depends on: state, worktree · Est: 20 min · PR: `feat(workspace): drop; remove rename`

## Goal
`projectash drop REPO [--force]` takes one repo out of a project only when no work would be lost. `rename` leaves v1 (SPEC §20).

## Read
SPEC §7.2 (drop), §14; M5.md §6 and the rename deferral in "v1-essential"; docs/plan/packets/state.md (`repo_state`,
`is_safe_to_remove`).

## Owns
workspace.rs: the `drop` handler; delete the `rename` stub. cli.rs: delete `RenameArgs` and `Cmd::Rename`. main.rs: the rename
dispatch arm. tests/cli/drop.rs (new) + its line in tests/cli.rs.

## Behaviour
Needs a project containing REPO (else error listing its repos). Brain lock, then workspace lock. `repo_state` →
`is_safe_to_remove`; unsafe without `--force` → `error::safety` listing reasons + `→ push first, or projectash drop REPO --force`
(exit 3, also with `-y`); with `--force` and interactive, `confirm(…, false, "--force")`. `git worktree remove --force <path>`;
keep the branch. Remove `[repos.<r>]` from project.toml with `config::edit`; commit `drop(<p>): <r>`; `refresh`.

## Tests (tests/cli/drop.rs)
`drop_refuses_unpushed_then_force` · `drop_clean_pushed_repo` (AGENTS.md no longer lists it; branch kept in the mirror) ·
`drop_unknown_repo_errors` · `drop_dirty_refuses_exit_3` · `rename_is_gone` (exit 2).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-drop`, worktree `../projectash-drop`, target clone `/Users/ash/Projects/.projectash-target-drop` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
