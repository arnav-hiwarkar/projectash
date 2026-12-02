# state: gather, merged detection, safe-to-remove, status
Tier: L (Opus, high; end-to-end, strict tests) · Depends on: m1, types, gh-parse, views-render, inbox · Est: 40 min ·
PR: `feat(model): gather state, merged detection, status`

## Goal
Every project's live state is gathered once into model.rs. Merged detection and the one safe-to-remove rule (used by done,
drop and gc) live here, and `status` renders them. This packet runs beside `worktree`: its tests build workspaces by hand.

## Read
SPEC §7.7, §7.8, §11.2; M2b.md "Files" (model.rs, gh.rs), §1 (every field rule, `merged`, `is_safe_to_remove`, `net` and the
PR cache), §2 (status), §6; architecture.md "model.rs"; docs/plan/packets/gh-parse.md, views-render.md, inbox.md, types.md.

## Owns
- model.rs below the `// --- gather (packet: state)` marker: `repo_state`, `project`, `projects`, `is_safe_to_remove`, plus pure
  `has_work(ahead: u32, reflog_entries: u32) -> bool` and `merged_rule(pr: Option<&Pr>, tip: &str, has_work: bool, ahead: u32,
  cherry_clean: bool) -> bool`.
- gh.rs below the `// --- wiring` marker: `available`, `run`, `pr_for_branch`, `cached`, `store` (prs.json in `state_dir()`).
- views.rs: the `status` handler.
- tests/common/ws.rs (new; `pub mod ws;` in tests/common/mod.rs): `hand_workspace(env, code_root, space, project, repos) -> PathBuf`
  builds what `new` would without calling it: `git -C <root>/repos/<r>.git worktree add -b <project> <root>/work/<project>/<r>
  origin/main`, `branch.<b>.remote/merge`, `<brain>/spaces/<s>/projects/<p>/{project.toml (per-repo base + branch), notes.md}`
  and `.projectash/workspace.toml`. Mirrors come from M1's `Env::space`.
- tests/cli/views.rs (status and merged tests).

## Behaviour
Exactly M2b.md §1 and §2: the repo_state git commands, `local_only` (`rev-list --count HEAD --not --remotes=origin
--glob=refs/projectash/pr/*`), `merged` = (`pr.state == Merged` and `pr.head_oid == tip`) or (`has_work` and (`ahead == 0` or
`git cherry` has no `+`)), `is_safe_to_remove` reasons `N dirty files`, `<op> in progress`, `N commits exist only here`
(`local_only`, only when not merged); `net = true` → `pr_for_branch` in parallel + `store`; `net = false` → `cached`.
ProjectSummary fields per §1. Gather fns take explicit targets, never `app.loc()`. `status` gathers with `net = !no_fetch`,
prints `render_status`, then `→ next_for`; `--json` is `{"project", "next"}`.

## Consumes
`gh::{parse_pr_list, cache_key, PrCache}`, `views::render::{render_status, next_for}`, `brain::inbox`, `workspace::Project`,
`git::{run, ok, raw, par_map, rev}`, `paths::state_dir`, `config::read`.

## Tests
Unit: `merged_rule_table` (PR merged at tip; PR merged at an older tip; ancestor; cherry-clean; fresh branch) ·
`has_work_cases` · `is_safe_to_remove_table` (dirty, op, local_only, merged overrides local_only, clean) · `checks_from_cache`.
tests/cli/views.rs (all via `hand_workspace`): every status/merged test in M2b.md §6 (`status_clean_snapshot` …
`fresh_branch_not_merged`) + `status_no_fetch_uses_cache` (one gh call, then none with `--no-fetch`) +
`merged_pr_with_new_local_commits_is_unsafe` (gh stub `headRefOid` ≠ tip) + `local_only_ignores_review_refs`.

## Done when
The queue.md done rule holds and the tests above pass. Say in the PR whether any model.rs type changed (wave D depends on them).

## Ship
Branch `p-state`, worktree `../projectash-state`, target clone `/Users/ash/Projects/.projectash-target-state` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
