# gc: gc [--apply]
Tier: M (Opus, high) · Depends on: state, done, gc-report · Est: 20 min · PR: `feat(gc): gc report and safe cleanup`

## Goal
`projectash gc` shows what can be cleaned up (merged and stale projects, leftover branches, disk use); `--apply` does only the
safe part and never touches a workspace.

## Read
SPEC §15.2; M7.md §3; docs/plan/packets/gc-report.md, state.md (`model::projects`, `is_safe_to_remove` rules).

## Owns
gc.rs: the `gc` handler and its gathering. tests/cli/gc.rs (new) + its line in tests/cli.rs.

## Behaviour
M7.md §3 exactly: `merged` / `stale` from `model::projects(app, space, false)`; `branches`: per mirror, local `refs/heads/*` not
checked out in any worktree (`git worktree list --porcelain -z`) whose tip is an ancestor of `origin/<base>` (ancestry only;
SPEC §7.6, §22), plus `refs/projectash/pr/*` whose project no longer exists; `disk`: `dir_size` per workspace and per
mirror, and `big_children` ≥ 100 MB inside repo worktrees. Print `render`, `→ next`. `--apply`: `git worktree prune`,
`model::delete_merged_branch` for each listed branch (never `git branch -D`; never an archive ref), `update-ref -d` the stale review refs, `git gc --auto` per mirror; print what was done.
`--json`: `{"gc": GcReport, "next"}`.

## Tests (tests/cli/gc.rs)
`gc_reports_merged_and_branches` · `gc_apply_deletes_merged_branch_only` (an unmerged branch survives) ·
`gc_never_removes_workspace` · `gc_stale_review_ref_removed` · `gc_json` · `gc_disk_section_lists_workspace`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- From gc-report (PR #88, not merged at the time of this check; re-check on main): `gc::report::{GcReport { merged: Vec<String>, stale: Vec<String>, branches: Vec<BranchItem { mirror, branch, reason }>, disk: Vec<DiskItem { path, bytes, big: Vec<(String, u64)> }> }, human(u64) -> String, dir_size(&Path) -> u64, big_children(&Path, min: u64) -> Vec<(PathBuf, u64)>, branch_safe(ancestor_of_default: bool, outside_origin: u32) -> bool, render(&GcReport) -> Vec<String>, next(&GcReport) -> Option<String>}`.
- `model::projects` (not on main yet: promised by packet state).

## Ship
Branch `p-gc`, worktree `../projectash-gc`, target clone `/Users/ash/Projects/.projectash-target-gc` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(gc): gc report and safe cleanup' --body-file
   /tmp/projectash-pr-gc.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
