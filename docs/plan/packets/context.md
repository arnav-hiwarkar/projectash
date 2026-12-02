# context: refresh, context and path
Tier: M (Opus, high) · Depends on: types, layers, context-render · Est: 25 min · PR: `feat(workspace): refresh, context and path`

## Goal
`refresh` writes every generated workspace file, `projectash context [--print|--explain]` regenerates or explains AGENTS.md, and
`projectash path` finds folders. `new`/`open`/`add` (packet worktree) call `refresh`.

## Read
SPEC §4.6, §10.2, §13; M2a.md §3 (refresh) and §5 (`path`, `context` bullets); docs/plan/packets/context-render.md and
layers.md; architecture.md Locking.

## Owns
- src/workspace/refresh.rs (new): `refresh`, and the bodies of the `context` and `path` handlers.
- workspace.rs: `mod refresh; pub use refresh::refresh;` and the `context` / `path` stubs become one-line calls into refresh.rs.
- tests/cli/context.rs (new) + its line in tests/cli.rs.

## Provides
- `pub fn refresh(app: &App, inst: &Instance, space: &Space, p: &Project) -> Result<()>` per M2a.md §3: `.projectash/workspace.toml`;
  absolute symlinks `.projectash/notes.md` and `.projectash/brain` (replace a symlink pointing elsewhere); AGENTS.md written
  atomically from `context::render` (layers from `brain::layers(inst, space, <project repos>, Some(p))`, RepoRow per project repo
  with `context::repo_slug(url)`, branch and base from project.toml, budget = `budget.context_kb * 1024`); `CLAUDE.md` →
  `AGENTS.md` absolute symlink; for each `agents.skills_dirs` entry, `<ws>/<dir>/<wf>` → each winning workflow dir; remove
  symlinks there that point into the brain but aren't wanted; never delete a real file (warn and skip).
- `context`: needs a located workspace (else `no workspace here; cd into one or pass -C`). No flag → refresh +
  `wrote <ws>/AGENTS.md (12 KB)`. `--print` → render to stdout, write nothing. `--explain` → table
  `layer  part  path  size  inlined|referenced`, then `workflow <name>  <layer>  (overrides <layer>)`, then `total N KB of M KB`.
- `path [NAME]` per M2a.md §5 (stdout only; `main` → `<root>/work/main`; missing folder → stderr warning, still prints).

## Consumes
`brain::layers`, `context::{render, repo_slug, ContextInput, RepoRow}`, `workspace::Project`, `App::{loc, instance, space}`,
`craft_atomic::atomic_write`, `paths::contract`.

## Tests (tests/cli/context.rs)
Set up without M1 or `new`, so this packet can run before both: `env.run(&["init"])`, then write
`<brain>/spaces/demo/space.toml` by hand (`root`, `owner`, and a `[repos.libs]` table with `url`, `default`), mkdir the root, write `projects/fix-x/{project.toml, notes.md}` and `work/fix-x/.projectash/workspace.toml`, then run
`context -C <ws>`. Tests: `context_writes_workspace_files` (both symlinks absolute, CLAUDE.md link, AGENTS.md has `# fix-x · demo`
and a `libs` row) · `context_layers_in_order` (rules/learnings/workflows in all four layers; assert section order) ·
`context_explain_lists_files` · `context_budget_references_global_learnings` (`context_kb = 1`) · `workflow_specific_layer_wins`
(skill symlink target) · `refresh_removes_stale_skill_links_keeps_real_files` · `context_print_writes_nothing` ·
`context_outside_workspace_errors` · `path_variants` (name, `main`, none inside a space, missing folder warns).

## Done when
The queue.md done rule holds and the tests above pass. State the final `refresh` signature in the PR (packet worktree calls it).

## Ship
Branch `p-context`, worktree `../projectash-context`, target clone `/Users/ash/Projects/.projectash-target-context` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
