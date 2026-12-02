# done: finish a project safely
Tier: L (Opus, high; strict tests) · Depends on: state, worktree · Est: 25 min · PR: `feat(workspace): done`

## Goal
`projectash done [NAME] [--force]` removes a finished project's worktrees and archives its notes, and refuses (exit 3) whenever
work would be lost.

## Read
SPEC §7.6 (done), §7.7, §14; M2b.md §4 and its done tests in §6; docs/plan/packets/state.md (`is_safe_to_remove`, gather).

## Owns
workspace.rs: the `done` handler (body in src/workspace/done.rs if you like, with `mod done;`). tests/cli/done.rs (new) + its
line in tests/cli.rs.

## Behaviour
M2b.md §4 exactly: `project_name` → `Project::load` → brain lock → workspace lock → `step("fetching…")` + `git fetch origin
--prune` on the project's mirrors (no TTL) → `model::project(…, net = true)` → `is_safe_to_remove` per repo. Unsafe and no
`--force` → `error::safety` with `repo: reason` lines and `→ push them, or projectash done <p> --force` (exit 3, also under
`-y`). With `--force`: print the list; interactive → `confirm(…, Some(false), "--force")`. Then `hooks::run(BeforeDone)`;
`git worktree remove --force` per repo; `git branch -D` only for merged repos; remove the workspace folder; under the brain lock
move the project dir to `projects/_archive/<YYYY-MM-DD>-<name>/`, append `## Closed\n- <date>: merged|not merged; PRs #1, #2` to
its notes.md, commit `done(<name>): archived`. Print `archived <name>` and `inbox: N entries from <name>`; next `projectash triage`
if N > 0, else `projectash ls`.

## Tests (tests/cli/done.rs; `Env::space` + `new`)
Every done test in M2b.md §6 (`done_archives_merged_project`, `done_refuses_unpushed_exit_3`, `done_refuses_dirty_then_force`,
`done_safe_when_commits_on_origin`, `merged_pr_with_new_local_commits_is_unsafe`) + `done_force_with_yes_still_needs_force`
· `done_keeps_unmerged_branch_with_force` · `done_review_ref_counts_as_origin` (hand-write `pr = 7`, push `refs/pull/7/head`,
`open`, then `done` succeeds without `--force`) · `done_reports_inbox_entries` · `done_rebase_in_progress_refuses`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `app.ask.confirm(q, Some(false), "--force")`: the default is `Option<bool>`.
- `hooks::run(app, space, Event::BeforeDone, ws, &name, &repos)`; `brain::inbox(inst) -> Result<Vec<InboxEntry>>` (count `from == Some(name)`).
- `model::{project, is_safe_to_remove(&RepoState) -> Result<(), Vec<String>>}` (not on main yet: promised by packet state).

## Ship
Branch `p-done`, worktree `../projectash-done`, target clone `/Users/ash/Projects/.projectash-target-done` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(workspace): done' --body-file
   /tmp/projectash-pr-done.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
