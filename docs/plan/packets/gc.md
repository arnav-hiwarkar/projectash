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
checked out in any worktree (`git worktree list --porcelain -z`) and `branch_safe` (ancestor of `origin/<default>`, or no
commits outside origin), plus `refs/projectash/pr/*` whose project no longer exists; `disk`: `dir_size` per workspace and per
mirror, and `big_children` ≥ 100 MB inside repo worktrees. Print `render`, `→ next`. `--apply`: `git worktree prune`,
`git branch -D` the listed branches, `update-ref -d` the stale review refs, `git gc --auto` per mirror; print what was done.
`--json`: `{"gc": GcReport, "next"}`.

## Tests (tests/cli/gc.rs)
`gc_reports_merged_and_branches` · `gc_apply_deletes_merged_branch_only` (an unmerged branch survives) ·
`gc_never_removes_workspace` · `gc_stale_review_ref_removed` · `gc_json` · `gc_disk_section_lists_workspace`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-gc`, worktree `../projectash-gc`, target clone `/Users/ash/Projects/.projectash-target-gc` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
