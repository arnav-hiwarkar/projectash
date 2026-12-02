# bp-merge: TOML merge and blueprint listing
Tier: S (Opus, medium) · Depends on: m0 · Est: 20 min · PR: `feat(blueprint): toml merge and listing`

## Goal
The pure parts of M4 blueprints: merging a space blueprint's TOML into the default space.toml, and the `blueprint ls` rows.

## Read
SPEC §9.3; M4.md §1 (space blueprint merge, `blueprint ls` rows and shadowing). M1 is editing blueprint.rs; you only add the mod line.

## Owns
src/blueprint/merge.rs (new). blueprint.rs gets (keep both sides on conflict) `mod merge; pub use merge::{mark_shadowed, merge_toml, render_ls, Listed, Origin};`.

## Provides
- `pub fn merge_toml(base: &mut toml_edit::DocumentMut, overlay: &toml_edit::DocumentMut)`: key by key; tables (standard or
  inline) merge recursively; any other value from the overlay replaces the base's; base comments and key order are kept, new
  keys are appended.
- `pub enum Origin { Space, Global, Builtin, Path }` (lookup order space → global → builtin) and
  `pub struct Listed { pub name: String, pub kind: String, pub origin: Origin, pub description: String }`.
- `pub fn mark_shadowed(items: Vec<Listed>) -> Vec<(Listed, bool)>`: sorted by name then origin order; an item is shadowed
  when an earlier-origin item has the same name.
- `pub fn render_ls(rows: &[(Listed, bool)]) -> Vec<String>`: `name  kind  space|global|builtin  description`, with
  ` (shadowed)` appended to shadowed rows; uses `out::table`.

## Tests (unit)
`merge_adds_repos_tables` · `merge_overrides_scalar_keeps_comment` · `merge_nested_hooks_table` · `merge_inline_table_into_table`
· `shadowing_marks_later_origins` · `render_ls_rows`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-bp-merge`, worktree `../projectash-bp-merge`, target clone `/Users/ash/Projects/.projectash-target-bp-merge` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
