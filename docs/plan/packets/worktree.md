# worktree: new, open, add (worktree lifecycle and locks)
Tier: L (Opus, high; end-to-end, strict tests) · Depends on: m1, context, topo, bp-project, cmdline, types · Est: 45 min ·
PR: `feat(workspace): new, open, add with worktree lifecycle`

## Goal
`projectash new fix-x app --deps` builds a workspace of worktrees on resolved branches; `open` rebuilds and launches it; `add`
grows it. This packet owns the whole worktree lifecycle and its locking, so there is no seam inside the risky part.

## Read
SPEC §4.4, §7.2, §9.3 (project blueprints), §14; M2a.md "Files" (workspace.rs: `Start`, `NewSpec`, `spawn`, `create`), §1,
§2, §5 (`open`, `add`), §6; architecture.md Locking; docs/plan/packets/context.md (`refresh`), cmdline.md, topo.md.

## Owns
- workspace.rs: the `new`, `open`, `add` handlers; `pub enum Start { Base, At(String), Pr(u64), Existing }`;
  `pub struct NewSpec` and `pub fn spawn(app, inst, space, spec: &NewSpec) -> Result<Project>` exactly as M2a.md lists them;
  `pub fn create(app, space, p: &Project, repos: &[(Name, Start)], reuse_branch: bool) -> Vec<(Name, Result<()>)>`.
  Put the bodies in src/workspace/spawn.rs if workspace.rs gets long (then `mod spawn; pub use spawn::*;`).
- cli.rs: `--reuse-branch` on `AddArgs`.
- tests/cli/workspace.rs.

## Behaviour
M2a.md §1 (new: blueprint via `blueprint::find`, then `kind == "project"` else usage error `blueprint 'x' is a <kind> blueprint; this needs a project blueprint`, repos, `multi::with_deps`, then `spawn`), §2 (create:
prune, branch collision policy, `--track` resume, start points, `branch.<b>.remote/merge`, submodules), §5 (open: rebuild every
repo with the start chosen from project.toml, launch via `cmdline::split` + `with_path`; add: resolve branch now, same collision
policy). Locks: BrainLock first (re-read space.toml after acquiring), then `lock::workspace(space, name)`; `create` and `refresh`
run under both; release, then `hooks::run(AfterWorkspace)`. Brain commits `new(<name>): <bp>, N repos` and `add(<p>): a, b`.
`open main` is not yours (packet main).

## Consumes
`blueprint::{find, substitute, apply, Blueprint}` + the `Blueprint::{repos, ask_repos, deps, branch, open}` accessors (bp-project), `multi::with_deps`, `sync::fetch_if_stale`, `workspace::{Project,
refresh}`, `workspace::cmdline::{split, with_path}`, `hooks::{run, Event}`, `git::{run, ok, rev}`, `lock::{brain, workspace}`,
`brain::commit`, `config::edit`, `Ask::{text, pick_many}`.

## Tests (tests/cli/workspace.rs; `Env::space`)
Every test named in M2a.md §6 for new/add/open (`new_creates_workspace` … `open_without_opener_prints_path`), plus:
`new_partial_failure_exit_1_then_open_repairs` (one mirror deleted before `new`) · `create_never_touches_existing_folder`
(a real folder where a repo would go survives) · `concurrent_new_two_projects` (two `new` processes at once both succeed; two
brain commits; no lock error) · `open_reuses_existing_local_branch` · `add_deps_pulls_transitive`.

## Done when
The queue.md done rule holds and the tests above pass. State the final `NewSpec` / `spawn` / `create` / `Start` signatures in
the PR (fork and review depend on them).

## Drift check (origin/main 3438305)
- `blueprint::find(inst, Some(space), name) -> Result<Blueprint>`; `Blueprint::repos()` returns `Result<Vec<Name>>`; `ask_repos()`, `deps()`, `open()` → `bool`; `branch()` → `String`.
- `multi::with_deps(&space.cfg.repos, &repos) -> Vec<Name>`: it takes the repo map, not the `Space`.
- `app.ask.text(q, default: Option<&str>, flag)`; `app.ask.pick_many(q, &[String], flag) -> Result<Vec<String>>` returns the picked *names*, not indices.
- `workspace::cmdline::{split(&str) -> Result<Vec<String>>, with_path(Vec<String>, &str) -> Vec<String>}`; `hooks::run(app, space, Event::AfterWorkspace, ws, project, repos)` returns `()`.
- `lock::brain(&inst.root) -> Result<BrainLock>`, `lock::workspace(&space.name, &name) -> Result<WorkspaceLock>` (file `<state>/locks/<space>/<project>.lock`). `brain::commit(&lock, inst, msg) -> Result<bool>`.
- `ProjectConfig`/`ProjectRepo { base, branch: String, pr: Option<u64> }` are already on main; `NewSpec` uses `bases: BTreeMap<Name, String>` (M2a.md), not a single `base`.
- `workspace::refresh(app, inst, space, &p) -> Result<()>` (not on main yet: promised by packet context).

## Ship
Branch `p-worktree`, worktree `../projectash-worktree`, target clone `/Users/ash/Projects/.projectash-target-worktree` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(workspace): new, open, add with worktree lifecycle' --body-file
   /tmp/projectash-pr-worktree.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
