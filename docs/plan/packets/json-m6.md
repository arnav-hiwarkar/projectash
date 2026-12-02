# json-m6: board JSON docs and the --json audit
Tier: S (Opus, medium) · Depends on: board, json-m2 · Est: 10 min · PR: `docs(json): board and --json audit`

## Goal
docs/json.md documents `board`, and the PR says which read commands still lack `--json`.

## Read
M6.md §5; docs/json.md as json-m2 left it.

## Owns
docs/json.md: the `## M6` section, and the conventions section only if something there is wrong.

## Content
One real example each for `board` and `board --all` (trimmed, `~/` paths). Audit: run every read command (instance ls, space ls,
repo ls, blueprint ls, status, ls, board, recall, resume, log, doctor, gc) with `--json` against the current binary in a
scratch HOME and list in the PR which ones are missing or not implemented yet. Don't implement any.

## Done when
The PR is open with the section and the audit table (in a PR comment if long).

## Drift check (origin/main 3438305)
- No code consumed. `board --json` (not on main yet: promised by packet board).

## Ship
Branch `p-json-m6`, worktree `../projectash-json-m6`, target clone `/Users/ash/Projects/.projectash-target-json-m6` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'docs(json): board and --json audit' --body-file
   /tmp/projectash-pr-json-m6.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
