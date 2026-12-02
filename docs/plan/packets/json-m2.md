# json-m2: docs/json.md for M0–M2
Tier: S (Opus, medium) · Depends on: ls · Est: 10 min · PR: `docs(json): conventions and M0–M2 outputs`

## Goal
Document every `--json` output that exists on main after M2, in the file later milestones append to.

## Read
M2b.md "Files" (docs/json.md bullet); M6.md §5 (the conventions list); the `--json` outputs of `instance ls`, `space ls`,
`repo ls`, `status`, `ls` (run them in a scratch HOME as in M0.md's smoke, or read the handlers and tests).

## Owns
docs/json.md (new).

## Content
A short conventions section (one object per output, lists under plural keys, views include `next`, snake_case fields, kebab-case
enums, RFC3339 UTC timestamps, `YYYY-MM-DD` dates, additive changes only). Then `## M0–M2` with one real example per command
(trimmed, paths as `~/…`). Then empty headings `## M3`, `## M4`, `## M5`, `## M6`, `## M7` for later packets.

## Tests
None (docs only). Check every example against real output from the current binary.

## Done when
The PR is open with the file; examples match the binary's output.

## Drift check (origin/main 3438305)
- No code consumed. `instance ls`, `space ls` and `repo ls` already have `--json` on main; `status` comes with packet state, `ls` with packet ls.

## Ship
Branch `p-json-m2`, worktree `../projectash-json-m2`, target clone `/Users/ash/Projects/.projectash-target-json-m2` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'docs(json): conventions and M0–M2 outputs' --body-file
   /tmp/projectash-pr-json-m2.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
