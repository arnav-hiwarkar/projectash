# state: gather, merged detection, status, done
Tier: L (Opus, high; end-to-end, strict tests) · Depends on: worktree, gh-parse, views-render, inbox · Est: 50 min ·
PR: `feat(model): gather state, merged detection, status, done`

## Goal
Every project's live state is gathered once into model.rs; merged detection and the one safe-to-remove rule live here, and
`status` and `done` use them. One packet owns the whole "is this work safe to delete" area.

## Read
SPEC §7.6 (done), §7.7, §7.8, §11.2; M2b.md "Files" (model.rs, gh.rs), §1 (every field rule, `merged`, `is_safe_to_remove`),
§2 (status), §4 (done), §6; architecture.md "model.rs"; docs/plan/packets/gh-parse.md, views-render.md, inbox.md.

## Owns
- model.rs: below the `// --- gather (packet: state)` marker: `repo_state`, `project`, `projects`, `is_safe_to_remove`, plus
  pure helpers `has_work(ahead, reflog_entries) -> bool` and `merged_rule(pr: Option<&Pr>, tip: &str, has_work: bool, ahead: u32,
  cherry_clean: bool) -> bool`.
- gh.rs: below the `// --- wiring` marker: `available`, `run`, `pr_for_branch`, `cached`, `store` (prs.json in `state_dir()`).
- views.rs: the `status` handler. workspace.rs: the `done` handler.
- tests/cli/views.rs (status + merged tests), tests/cli/done.rs (new) + its line in tests/cli.rs.

## Behaviour
Exactly M2b.md §1 (repo_state commands, `local_only`, `merged` with `head_oid == tip`, `is_safe_to_remove` reasons, `net`
handling with the PR cache, ProjectSummary fields), §2 (status = gather with `net = !no_fetch`, `render_status`, `→ next_for`;
`--json` `{"project", "next"}`), §4 (done: brain lock → workspace lock → fetch (no TTL) → gather with net → refuse with exit 3
or `--force` + confirm → `hooks::run(BeforeDone)` → remove worktrees → delete merged local branches → remove folder → archive
under the brain lock with `## Closed` → commit `done(<name>): archived` → inbox count + next). Gather fns take explicit targets,
never `app.loc()`.

## Consumes
`gh::{parse_pr_list, cache_key, PrCache}`, `views::render::{render_status, next_for}`, `brain::inbox`, `workspace::Project`,
`git::{run, ok, raw, par_map, rev}`, `lock::{brain, workspace}`, `error::safety`, `Ask::confirm`.

## Tests
Unit: `merged_rule_table` (PR merged at tip; PR merged at older tip; ancestor; cherry-clean; fresh branch) · `has_work_cases` ·
`is_safe_to_remove_table` (dirty, op, local_only, merged overrides local_only, clean).
tests/cli/views.rs: every status/merged test in M2b.md §6 (`status_clean_snapshot` … `fresh_branch_not_merged`) +
`status_no_fetch_uses_cache` (gh stub called once, second run with `--no-fetch` makes no gh call).
tests/cli/done.rs: every done test in M2b.md §6 + `done_review_ref_counts_as_origin` (hand-write `pr = 7` in project.toml, push `refs/pull/7/head` to the remote, `open`, then `done` succeeds without `--force`) +
`done_force_noninteractive_needs_flag` (exit 3 without `--force`, even with `-y`).

## Done when
The queue.md done rule holds and the tests above pass. Say in the PR whether any model.rs type changed (wave D depends on them).

## Ship
Branch `p-state`, worktree `../projectash-state`, target clone `/Users/ash/Projects/.projectash-target-state` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
