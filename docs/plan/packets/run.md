# run: run a command in every repo
Tier: M (Opus, high) · Depends on: worktree, topo, run-fmt · Est: 20 min · PR: `feat(multi): run`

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

## Ship
Branch `p-run`, worktree `../projectash-run`, target clone `/Users/ash/Projects/.projectash-target-run` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
