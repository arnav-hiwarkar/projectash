# run: run a command in every repo
Tier: M (Opus, high) · Depends on: m1, topo, run-fmt · Est: 20 min · PR: `feat(multi): run`

## Goal
`projectash run [--repos a,b] [--parallel] [--keep-going] -- CMD…` runs a command in each repo of the workspace, without a shell.

## Read
SPEC §8.1, §14; M5.md §5; docs/plan/packets/run-fmt.md, topo.md.

## Owns
multi.rs: the `run` handler (body may go in src/multi/run.rs). tests/cli/multi.rs.

## Behaviour
Needs a located workspace. A project → its repos in `multi::topo` order; `work/main` → its subfolders in name order. `--repos`
filters (unknown names error with the list). Spawn `Command::new(CMD[0]).args(&CMD[1..])` with cwd = the repo, never a shell.
Sequential: print `header(repo)` to stdout, inherit stdio, stop at the first non-zero unless `--keep-going`. Parallel:
`git::par_map` with `.output()`, then print each repo's buffered stdout/stderr under its header, in order. Then
`render_summary` and exit 1 if any failed. A spawn error is exit 127 with the message.

## Tests (tests/cli/multi.rs; `Env::space` with two repos + `new`)
`run_sequential_stops_on_failure` · `run_keep_going_and_summary` · `run_parallel_groups_output` · `run_in_main_workspace` (hand-make
`work/main/<r>` with `git worktree add --detach` and a workspace.toml with project `main`) · `run_repos_filter` · `run_spawn_error_is_127` ·
`run_never_uses_a_shell` (`-- /bin/echo '$HOME'` prints the literal `$HOME`).

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `multi::{header(&str) -> String, RunResult { repo: String, code: i32, secs: f64, err: Option<String> }, render_summary(&[RunResult]) -> Vec<String>, any_failed(&[RunResult]) -> bool}`.
- `git::par_map(&repos, |r: &Name| …)` takes a slice and a `Fn(&T) -> R`. `RunArgs.cmd` is `Vec<OsString>`.
- **Can start before worktree merges:** tests hand-make the workspace (`git worktree add` from the M1 mirror + workspace.toml + project.toml), as `run_in_main_workspace` already does. Nothing here calls worktree's API.

## Ship
Branch `p-run`, worktree `../projectash-run`, target clone `/Users/ash/Projects/.projectash-target-run` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(multi): run' --body-file
   /tmp/projectash-pr-run.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
