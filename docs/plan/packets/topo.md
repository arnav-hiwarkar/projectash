# topo: dependency order and cycle check
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(multi): dependency order and cycle check`

## Goal
One pure place for repo dependency graphs: merge order (update/push/pr/run), transitive deps (`new --deps`), and cycle detection (`repo add`).

## Read
M5.md §1 first bullet; M2a.md §1 step 2 (transitive deps); M1.md §3 (cycle check under the lock); SPEC §4.3 (`deps`).

## Owns
src/multi/topo.rs (new). multi.rs gets `mod topo; pub use topo::{cycle_message, find_cycle, order, topo, with_deps};`.

## Provides
- `pub fn order(cfg: &BTreeMap<Name, RepoConfig>, repos: &[Name]) -> Result<Vec<Name>>`: dependencies first, restricted to
  `repos` (deps outside the set are ignored). Kahn's algorithm; among ready repos pick by name, so the result is stable.
  A cycle errors with `cycle_message`.
- `pub fn topo(space: &Space, repos: &[Name]) -> Result<Vec<Name>>` = `order(&space.cfg.repos, repos)`.
- `pub fn with_deps(cfg: &BTreeMap<Name, RepoConfig>, repos: &[Name]) -> Vec<Name>`: the given repos in their order, then
  every transitive dep not already listed, in name order per level (breadth first), no duplicates. Unknown names are skipped.
- `pub fn find_cycle(cfg: &BTreeMap<Name, RepoConfig>) -> Option<Vec<Name>>`: the first cycle found (search from names in
  order), as a closed path `[a, b, a]`. A self-dep is `[a, a]`.
- `pub fn cycle_message(path: &[Name]) -> String` → `dependency cycle: a → b → a; fix deps in space.toml`.

## Consumes
`config::{Name, RepoConfig}`, `locate::Space`.

## Tests (unit)
`order_chain` (app → libs gives libs, app) · `order_diamond` · `order_stable_by_name` · `order_ignores_deps_outside_set` ·
`order_cycle_message_exact` · `with_deps_transitive_no_dups` · `find_cycle_self_dep` · `find_cycle_none`.

## Note
M1 (running separately) may ship its own cycle check inside `repo add`. Don't touch space.rs; if both land, say in
the PR that `repo add` can switch to `find_cycle` later.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-topo`, worktree `../projectash-topo`, target clone `/Users/ash/Projects/.projectash-target-topo` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
