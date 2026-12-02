# ls: the ls command
Tier: S (Opus, medium) · Depends on: state, worktree · Est: 15 min · PR: `feat(views): ls`

## Goal
`projectash ls [--archived] [--stale] [--names]` lists projects from cached state, with no network.

## Read
SPEC §11.3; M2b.md §3; docs/plan/packets/views-render.md (`render_ls`, `next_for_ls`) and state.md (`model::projects`).

## Owns
views.rs: the `ls` handler. tests/cli/ls.rs (new) + its line in tests/cli.rs.

## Behaviour
`--names`: project names only, no gathering (shell completion uses it). `--archived`: `_archive` folder names, newest first.
Otherwise `model::projects(app, space, false)` (cached PR state, never gh), `--stale` keeps stale or merged rows,
`render_ls`, then `→ next_for_ls`. `--json`: `{"projects": [ProjectSummary], "next"}`.

## Tests (tests/cli/ls.rs; `Env::space` + `new`)
`ls_columns_names_archived_stale` (`stale_days = 0`) · `ls_makes_no_gh_calls` (`gh_calls()` empty) · `ls_json` ·
`ls_names_without_gathering` (works while a repo folder is missing) · `ls_empty_next_suggests_new`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `views::render::{render_ls(&[ProjectSummary], now, &app.out) -> Vec<String>, next_for_ls(&[ProjectSummary]) -> String}`: the renderers take `&Out`.
- `model::projects(app, space, false)` (not on main yet: promised by packet state).

## Ship
Branch `p-ls`, worktree `../projectash-ls`, target clone `/Users/ash/Projects/.projectash-target-ls` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(views): ls' --body-file
   /tmp/projectash-pr-ls.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
