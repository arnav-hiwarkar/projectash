# update: update state machine, leases and push
Tier: L (Opus, high; end-to-end, strict tests) · Depends on: state, worktree, topo · Est: 50 min · PR: `feat(sync): update and push with leases`

## Goal
`projectash update` rebases (or merges) every repo onto its base in dependency order, pausing on conflicts with
continue/skip/abort; `projectash push` publishes, force-pushing a rewritten branch only with the lease `update` recorded. One
packet owns the whole history-rewriting area.

## Read
SPEC §7.5, §7.8, §8.2, §14; M5.md §1 (leases), §2 (update), §3 (push), §8 (update.rs tests); docs/plan/packets/topo.md,
state.md (`model::{project, repo_state}`, `RepoState`).

## Owns
- src/sync/update_state.rs (new, pure): `#[derive(Serialize, Deserialize)] pub struct UpdateToml { strategy, autostash, current:
  Option<Name>, remaining: Vec<Name>, done: Vec<Name>, skipped: Vec<Name> }` and its transitions: `start(order) -> UpdateToml`,
  `next(&mut self) -> Option<Name>` (moves the head of `remaining` into `current`), `ok(&mut self)` (current → done),
  `skip(&mut self)` (current → skipped), `abort(self) -> Vec<Name>` (the done list, for `kept updates in: a, b`).
- src/multi/lease.rs (new): `<state>/leases.toml` mapping `"<mirror>#<branch>"` → oid; `lease_record`, `lease_take`
  (read without removing), `lease_clear`; atomic writes; `_in(file, …)` variants for unit tests.
- sync.rs: the `update` handler. multi.rs: the `push` handler, `pub enum PushResult { Pushed, UpToDate, Refused(String),
  Failed(String), Skipped(String) }`, `pub fn push_repos(app, space, p: &Project, only: &[Name]) -> Result<Vec<(Name, PushResult)>>`,
  and a pure `pub fn push_action(s: &RepoState, base: &str, default: &str, lease: Option<&str>) -> PushAction`
  (`Skip(reason) | UpToDate | Push | ForceWithLease(oid) | Refuse(msg)`).
- tests/cli/update.rs. Submodule mod lines in sync.rs / multi.rs.

## Behaviour
Exactly M5.md §2 and §3: workspace lock; paused state in `<ws>/.projectash/update.toml` (no flag → exit 4; a flag without the
file → exit 2); fresh run fetches (no TTL), preflight refuses missing worktree / op in progress / detached HEAD / dirty without
autostash (exit 3) before touching anything; per repo in `multi::topo` order skip `behind == 0`; record the lease *before*
rewriting a pushed branch; `GIT_EDITOR=true`; conflicts write update.toml and exit 4; continue/skip/abort as written; summary
rows and next. Push: topo order, never push a base or the repo default, `-u` on first push, `--force-with-lease=refs/heads/<b>:<oid>`
only with a lease, refuse a diverged branch without one (§7.8), clear the lease on success, exit 1 on any refused/failed.

## Tests
Unit: `update_toml_transitions` (start → next/ok/skip/abort sequences; serde round trip) · `push_action_table` (missing,
detached, base, default, no remote + ahead, unpushed, diverged with and without lease, up to date) · `lease_round_trip`.
tests/cli/update.rs: every test in M5.md §8's update.rs list (`update_rebases_in_dep_order` … `push_refuses_remote_rewrite_without_lease`)
plus `push_sets_upstream_and_skips_base` · `update_flag_without_pause_exits_2` · `update_paused_without_flag_exits_4` ·
`update_preflight_touches_nothing` (one repo dirty: no repo was rebased).

## Done when
The queue.md done rule holds and the tests above pass. State the final `push_repos` signature in the PR (packet pr uses it).

## Drift check (origin/main 3438305)
- `multi::topo(space, &[Name]) -> Result<Vec<Name>>`; `git::{run, ok, raw, rev, count}`; `git::par_map(&items, |item: &T| …)` takes a slice.
- `lock::workspace(&space.name, &p.name)`; `error::{paused, safety, usage}`; `paths::state_dir()`; `Out::step`.
- `RepoState` on main has `tip`, `local_only`, `unpushed: Option<u32>`, `diverged`, `op: Option<GitOp>`. `model::{project, repo_state}` (not on main yet: promised by packet state).

## Ship
Branch `p-update`, worktree `../projectash-update`, target clone `/Users/ash/Projects/.projectash-target-update` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(sync): update and push with leases' --body-file
   /tmp/projectash-pr-update.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
