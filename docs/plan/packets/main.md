# main: the overview workspace and sync refresh
Tier: M (Opus, high) · Depends on: state, context, worktree · Est: 25 min · PR: `feat(workspace): main overview and sync refresh`

## Goal
`projectash main` keeps `work/main` as a detached, read-only overview of every repo, and `sync` keeps it and every workspace
context current and reports what fell behind or merged.

## Read
SPEC §7.3, §7.4; M2b.md §5; docs/plan/packets/context.md (`refresh`), context-render.md (`overview: true`), state.md
(`model::projects`); the `// M2:` comment M1 left in sync.rs.

## Owns
- workspace.rs: the `overview` handler and the `main` branch inside `open` (`open main` = overview + launch; a few lines in
  the open handler; keep the rest of open as packet worktree wrote it).
- sync.rs: the code at the `// M2:` comment only.
- tests/cli/main.rs (new) + its line in tests/cli.rs.

## Behaviour
M2b.md §5 exactly: overview under brain lock then `lock::workspace(space, main)`; missing → `git worktree add --detach <path>
origin/<default>` (prune first); clean and behind → `git checkout --detach origin/<default>`; dirty → warn and leave; write
workspace.toml (project `main`) and AGENTS.md via `context::render` with `overview: true` and every repo's layers, no project
layer. sync after fetching: refresh work/main if it exists (never create it); refresh every `work/*` with a workspace.toml
(warn and continue on error); gather all projects with `net = true` and print `behind: a (app 3)` and `merged: b → projectash
done b`; `hooks::run(AfterSync)`; then the existing save.

## Tests (tests/cli/main.rs)
`main_creates_detached_overview` (AGENTS.md title `# main · demo (overview)`) · `main_is_idempotent` · `open_main_launches`
(`--with '/usr/bin/touch {path}/opened'`) · `sync_moves_clean_main_skips_dirty` · `sync_regenerates_contexts` (edit
global/rules.md, sync, AGENTS.md changes) · `sync_reports_merged_projects` · `sync_reports_behind`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-main`, worktree `../projectash-main`, target clone `/Users/ash/Projects/.projectash-target-main` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
