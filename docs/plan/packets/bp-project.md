# bp-project: project blueprint accessors and built-ins
Tier: S (Opus, medium) · Depends on: m1 · Est: 10 min · PR: `feat(blueprint): project blueprint accessors`

## Goal
The four built-in project blueprints load from the binary and expose their project fields to `new`.

## Read
SPEC §9.3, §19; M2a.md "Files" (blueprint.rs and builtin bullets); src/blueprint.rs as M1 left it; the files under
src/builtin/blueprints/{fix,feature,review,explore}/ (already on main).

## Owns
- src/blueprint.rs: the accessor `impl Blueprint` block only (append below M1's code).
- src/builtin.rs: the `// M2 project blueprints` section: every file of fix, feature, review, explore, keyed
  `blueprints/<bp>/<rel>`, one entry per line (same style as M1's default entries).

## Provides
On `Blueprint` (reading `self.toml`): `repos() -> Result<Vec<Name>>` (invalid name → error naming the blueprint), `ask_repos() -> bool`,
`deps() -> bool`, `branch() -> String` (default `{{name}}`), `open() -> bool`. Missing keys → defaults (empty, false).
`blueprint::find(inst, Some(space), "fix")` etc. now succeeds because the files are registered.

## Consumes
M1's `Blueprint { name, kind, description, files, toml }`, `find`, `config::Name`.

## Tests (unit, in blueprint.rs)
`project_builtins_found` (fix, feature, review, explore have kind `project`) · `fix_opens` (`open() == true`) ·
`feature_deps_and_ask` · `accessor_defaults` (a blueprint built in the test with an empty table) · `review_notes_has_pr_vars`
(`notes.md` contains `{{pr_title}}`).

## Done when
The queue.md done rule holds and the tests above pass. If a blueprint.toml lacks a key the accessors need, say so in the PR.

## Ship
Branch `p-bp-project`, worktree `../projectash-bp-project`, target clone `/Users/ash/Projects/.projectash-target-bp-project` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
