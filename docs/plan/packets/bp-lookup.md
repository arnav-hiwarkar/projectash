# bp-lookup: user blueprints, space blueprints, blueprint ls/save
Tier: M (Opus, high) · Depends on: worktree, bp-merge, bp-project · Est: 30 min · PR: `feat(blueprint): user blueprints, ls and save`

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

## Ship
Branch `p-bp-lookup`, worktree `../projectash-bp-lookup`, target clone `/Users/ash/Projects/.projectash-target-bp-lookup` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
