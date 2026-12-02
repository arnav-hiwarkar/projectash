# bp-project: project blueprint accessors and built-ins
Tier: S (Opus, medium) · Depends on: m0 · Est: 10 min · PR: `feat(blueprint): project blueprint accessors`

## Goal
The four built-in project blueprints load from the binary and expose their project fields to `new`.

## Read
SPEC §9.3, §19; M2a.md "Files" (blueprint.rs and builtin bullets); the files under
src/builtin/blueprints/{fix,feature,review,explore}/ (already on main). M1 is building `Blueprint` in blueprint.rs right now,
so this packet does not touch that struct: it works on the parsed blueprint.toml table, which M1 keeps as `Blueprint.toml`.

## Owns
- src/blueprint/project.rs (new). blueprint.rs gets `pub mod project;` (M1 edits that file too: keep both on conflict).
- src/builtin.rs: the `// M2 project blueprints` section: every file of fix, feature, review, explore, keyed
  `blueprints/<bp>/<rel>`, one entry per line (same style as M1's default entries).

## Provides
Free functions over a parsed blueprint.toml (`&toml::Table`): `repos(t, bp_name) -> Result<Vec<Name>>` (an invalid name errors
naming the blueprint), `ask_repos(t) -> bool`, `deps(t) -> bool`, `branch(t) -> String` (default `{{name}}`), `open(t) -> bool`.
Missing keys → defaults (empty, false). Callers write `blueprint::project::deps(&bp.toml)`. Once M1 is on main,
`blueprint::find(inst, Some(space), "fix")` finds these because the files are registered.

## Consumes
`builtin::get`, `config::Name`, toml.

## Tests (unit, in project.rs; parse `builtin::get("blueprints/<bp>/blueprint.toml")` into a `toml::Table`)
`project_builtins_registered` (all four have `kind = "project"`) · `fix_opens` (`open() == true`) ·
`feature_deps_and_ask` · `accessor_defaults` (an empty table) · `review_notes_has_pr_vars`
(`builtin::get("blueprints/review/notes.md")` contains `{{pr_title}}`).

## Done when
The queue.md done rule holds and the tests above pass. If a blueprint.toml lacks a key the accessors need, say so in the PR.

## Ship
Branch `p-bp-project`, worktree `../projectash-bp-project`, target clone `/Users/ash/Projects/.projectash-target-bp-project` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
