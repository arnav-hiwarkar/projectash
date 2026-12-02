# bp-lookup: user blueprints, space blueprints, blueprint ls/save
Tier: M (Opus, high) · Depends on: bp-merge, bp-project · Est: 30 min · PR: `feat(blueprint): user blueprints, ls and save`

## Goal
Blueprints resolve space → global → built-in (or a path), space blueprints shape `space new`, and recurring project shapes can
be saved and listed.

## Read
SPEC §9.3, §19; M4.md §1 (all bullets) and its blueprint tests in §5; docs/plan/packets/bp-merge.md, bp-project.md; blueprint.rs
and space.rs (`space::create`) as M1 left them.

## Owns
- blueprint.rs: `find` lookup, file loading from disk, the `blueprint_ls` and `blueprint_save` handlers. Add
  `pub exec: BTreeSet<PathBuf>` to `Blueprint` (files whose exec bit must be kept) rather than changing the `files` tuple;
  `apply` sets mode 0o755 on those.
- builtin.rs `// M4 repo blueprints`: every file of src/builtin/blueprints/basic/ (`files/.gitignore` keeps its dot in the key).
- space.rs: inside `space::create` only, the space-blueprint merge. tests/cli/blueprint.rs.

## Behaviour
- `find(inst, space, name)`: `name` with `/` or starting `.` or `~` → a path (blueprint.toml must exist). Otherwise
  `spaces/<s>/blueprints/<name>/`, then `global/blueprints/<name>/`, then built-ins; first match wins. Load every file
  recursively; record exec bits.
- Space blueprint: `space::create` renders the default space.toml, then `merge_toml`s the blueprint's space.toml into it, then
  copies rules.md, learnings.md, workflows/, hooks/ (modes kept) and blueprints/ into the space dir. `--blueprint` on
  `space new` accepts any `kind = "space"` blueprint.
- `blueprint ls`: collect from all three origins (plus nothing for paths), `mark_shadowed`, `render_ls`; `--json`
  `{"blueprints":[{"name","kind","origin","description","shadowed"}],"next"}`.
- `blueprint save NAME [--from PROJECT]` exactly per M4.md §1 (refuse an existing name; blueprint.toml fields; rules.md,
  workflows/, notes.md headings only; commit `blueprint(NAME): save from <p>`; next `projectash new NAME2 --blueprint NAME`).

## Tests (tests/cli/blueprint.rs)
`lookup_order_space_global_builtin` · `path_blueprint` · `space_blueprint_merges_toml_and_copies_hooks` (exec bit kept) ·
`blueprint_ls_marks_shadowed` · `blueprint_ls_json` · `blueprint_save_then_new_from_it` · `blueprint_save_refuses_existing` ·
`wrong_kind_errors` (exit 2) · `basic_is_listed`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `blueprint::{merge_toml(&mut DocumentMut, &DocumentMut), Listed { name, kind, origin: Origin, description }, Origin::{Space, Global, Builtin, Path}, mark_shadowed(Vec<Listed>) -> Vec<(Listed, bool)>, render_ls(&[(Listed, bool)]) -> Vec<String>}`.
- `find(inst, space: Option<&Space>, name)` (params are `_inst`/`_space` today). `space::create` calls `find(inst, None, b)` because the space doesn't exist yet, so `space new --blueprint` resolves from global/, built-in or a path only.
- `builtin::dir("blueprints/basic")` yields paths relative to the prefix; the `// M4 repo blueprints` section already exists in builtin.rs.
- **Can start before worktree merges:** `blueprint_save` reads a hand-written project; `blueprint_save_then_new_from_it` lands with only the save half, and the `new` half is added after worktree merges. Nothing here calls worktree's API.

## Ship
Branch `p-bp-lookup`, worktree `../projectash-bp-lookup`, target clone `/Users/ash/Projects/.projectash-target-bp-lookup` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(blueprint): user blueprints, ls and save' --body-file
   /tmp/projectash-pr-bp-lookup.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
