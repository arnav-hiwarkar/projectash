# starter: brain starter files and workflows
Tier: S (Opus, medium) · Depends on: p-m0fix (packet context for one test) · Est: 15 min · PR: `feat(brain): starter workflows in every brain`

## Goal
New brains get the brain AGENTS.md and the five starter workflows; running `init` on an existing brain adds whatever starter
file is missing, so old brains get them too.

## Read
SPEC §10.3, §19; M3.md §6; the workflows p-content wrote under src/builtin/workflows/<wf>/SKILL.md; brain.rs `init` as M0 and
p-m0fix left it.

## Owns
- src/builtin/brain/AGENTS.md: rewrite (≤ 40 lines: what the brain is, its layout, how to triage, budgets, never edit generated
  workspace files).
- builtin.rs `// M3 memory` section: `("brain/global/workflows/<wf>/SKILL.md", include_str!("builtin/workflows/<wf>/SKILL.md"))`
  for wrap-up, review-pr, triage, extract-to-shared, start-session (keep triage-log's entry on conflict).
- brain.rs: the `init` function only. tests/cli/starter.rs (new) + its line in tests/cli.rs.

## Behaviour
`init` writes every `builtin::dir("brain/")` entry (dotfile names as M0 maps them). On an already-registered brain it writes
only the *missing* starter files (never overwriting), commits `init(<name>): add starter files` if any were added, and prints
`added N starter files to <brain>`; otherwise keeps M0's "already registered" message.

## Tests (tests/cli/starter.rs)
`new_brain_has_workflows` · `init_adds_missing_starter_files` (delete one workflow, re-run init: it's back, others untouched,
one commit) · `init_never_overwrites_edited_files` · `context_lists_builtin_workflows` (a new project's AGENTS.md lists `wrap-up`
and the skill symlink exists) · `brain_agents_md_short` (≤ 40 lines).

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `init` already writes every `builtin::dir("brain")` entry (brain.rs, the files loop), so new brains get workflows as soon as the `brain/global/workflows/<wf>/SKILL.md` entries exist. Your work is the entries plus the missing-files path for registered brains.
- **Can start before worktree merges:** `context_lists_builtin_workflows` waits for packet context (or hand-write the workspace and run `context -C`); the rest needs only `init`. Nothing here calls worktree's API.

## Ship
Branch `p-starter`, worktree `../projectash-starter`, target clone `/Users/ash/Projects/.projectash-target-starter` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(brain): starter workflows in every brain' --body-file
   /tmp/projectash-pr-starter.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
