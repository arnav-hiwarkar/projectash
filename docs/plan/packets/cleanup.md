# cleanup: remove allow(dead_code) (M9, last)
Tier: S (Opus, medium) · Depends on: every other packet · Est: 20 min · PR: `chore: remove dead code allowance`

## Goal
Remove `#![allow(dead_code)]` from main.rs and fix what that reveals, so v1 ships without unused code.

## Read
architecture.md Crate shape (first bullet); the clippy output after removing the attribute.

## Owns
Any file, for deletions and visibility changes only. No behaviour changes.

## Behaviour
Delete the attribute. For each warning: delete code nothing calls; if a pure helper is only used by tests, keep it behind
`#[cfg(test)]`; if something *should* be called (a wiring gap), don't wire it here: list it in the PR for the allocator.
Remove stale marker comments (`// --- gather (packet: state)`, `// bp-lookup …`).

## Tests
No new tests. CI (clippy -D warnings, full suite, `--no-default-features`) green.

## Done when
The queue.md done rule holds; the PR lists what was deleted and any wiring gaps found.

## Ship
Branch `p-cleanup`, worktree `../projectash-cleanup`, target clone `/Users/ash/Projects/.projectash-target-cleanup` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
