# repo-create: repo create
Tier: M (Opus, high) · Depends on: bp-lookup, state, gh-parse · Est: 20 min · PR: `feat(setup): repo create`

## Goal
`projectash repo create NAME [--blueprint B] [--private|--public] [--owner O]` makes a new GitHub repo from a repo blueprint and
registers it in the space.

## Read
SPEC §9.4; M4.md §3; docs/plan/packets/bp-lookup.md (`find`, kind check, repo blueprint layout), gh-parse.md (`last_url_line`),
state.md (`gh::{available, run}`).

## Owns
setup.rs: the `repo_create` handler (body may go in src/setup/create.rs). tests/cli/create.rs (new) + its line in tests/cli.rs.

## Behaviour
M4.md §3 exactly: fail early without gh or when `gh auth status` fails (`→ gh auth login`); owner = `--owner`, else space owner,
else error; blueprint (default `basic`) must be `kind = "repo"`; render `files/**` with `substitute` (var `name`, `owner`) into
`state_dir()/tmp/create-<name>-<pid>/`; `git init -b main`, add, commit `Initial commit from projectash blueprint <b>`; `step`, then
`gh repo create <owner>/<NAME> --private|--public --source <tmp> --push` (default private; the blueprint's `visibility` when no
flag); URL = `last_url_line(stdout)` else `git@github.com:<owner>/<NAME>.git`; `ensure_mirrors`, `register_repo` (merging the
blueprint's repo.toml into `[repos.<name>]`), seed `spaces/<s>/repos/<name>/rules.md` from its rules.md, commit
`repo(<s>): create NAME`, remove the tmp dir (also on failure). Next `projectash new <something> NAME --open`.

## Tests (tests/cli/create.rs; gh stubbed: `auth status` → 0, `repo create` prints a file:// URL of a pre-made `env.bare()`)
`repo_create_with_stub_gh` (gh args recorded; registered; mirror exists; rules.md seeded) · `repo_create_without_gh_errors` ·
`repo_create_needs_owner` · `repo_create_wrong_kind_errors` · `repo_create_cleans_tmp_on_failure` (gh exits 1).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-repo-create`, worktree `../projectash-repo-create`, target clone `/Users/ash/Projects/.projectash-target-repo-create` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
