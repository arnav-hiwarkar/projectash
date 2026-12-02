# trust: hook trust decision and environment
Tier: S (Opus, medium) · Depends on: types · Est: 15 min · PR: `feat(hooks): trust decision and hook env`

## Goal
The pure half of hooks: decide whether a hook is trusted, and build its environment, before the hooks wiring exists.

## Read
SPEC §4.3 (hook env), §14 (trust); M7.md §1; docs/plan/packets/types.md (`hooks::Event`).

## Owns
src/hooks/trust.rs (new). hooks.rs gets `mod trust; pub use trust::{decide, hook_env, preview, Trust};`.

## Provides
- `#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)] #[serde(rename_all = "kebab-case")] pub enum Trust { Trusted, Untrusted, Changed, Missing }`.
- `pub fn decide(exists: bool, current_sha: Option<&str>, stored_sha: Option<&str>) -> Trust`: not exists → Missing; no stored
  → Untrusted; stored ≠ current → Changed; equal → Trusted.
- `pub fn hook_env(instance: &Name, space: &Name, project: &Name, ws: &Path, repos: &[Name], event: Event) -> Vec<(String, String)>`:
  `PROJECTASH_INSTANCE`, `PROJECTASH_SPACE`, `PROJECTASH_PROJECT`, `PROJECTASH_WORKSPACE`, `PROJECTASH_REPOS` (space-separated),
  `PROJECTASH_EVENT` (`event.key()`), in that order.
- `pub fn preview(text: &str, lines: usize) -> String`: the first `lines` lines, plus `… (N more lines)` when cut.
The sha256 itself is computed by the hooks wiring (it adds the sha2 dependency); this packet adds no dependency.

## Tests (unit)
`decide_table` (all four outcomes) · `hook_env_order_and_values` · `preview_cuts_and_counts`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-trust`, worktree `../projectash-trust`, target clone `/Users/ash/Projects/.projectash-target-trust` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
